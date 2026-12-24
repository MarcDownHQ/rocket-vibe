//! Incoming calls to Apple devices. FCM cannot carry a VoIP push, the only one that
//! wakes the app to ring full screen, so these go to APNs directly.
use crate::push::Outcome;
use data_encoding::{BASE64, BASE64URL_NOPAD};
use ring::{rand::SystemRandom, signature};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io::Read, path::Path, time::Duration};
use zeroize::Zeroizing;

const LIMIT: u64 = 16 * 1024;
/// Apple refuses a token older than an hour, and one renewed within 20 minutes.
const TOKEN_LIFE: i64 = 40 * 60;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    team_id: String,
    key_id: String,
    bundle_id: String,
    private_key: String,
}

pub struct Apns {
    team: String,
    key_id: String,
    topic: String,
    key: signature::EcdsaKeyPair,
    random: SystemRandom,
    http: reqwest::Client,
    hosts: [String; 2],
    bearer: std::sync::Mutex<Option<(i64, String)>>,
}

impl Apns {
    pub fn from_file(path: &Path) -> std::result::Result<Self, &'static str> {
        let metadata =
            std::fs::symlink_metadata(path).map_err(|_| "Cannot read VIBEZ_APNS_CONFIG_FILE")?;
        if !metadata.is_file() || metadata.len() > LIMIT {
            return Err("VIBEZ_APNS_CONFIG_FILE must be a regular file of at most 16 KiB");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o077 != 0 {
                return Err("VIBEZ_APNS_CONFIG_FILE must not be readable by group or others");
            }
        }
        let mut bytes = Zeroizing::new(Vec::new());
        std::fs::File::open(path)
            .map_err(|_| "Cannot read VIBEZ_APNS_CONFIG_FILE")?
            .take(LIMIT)
            .read_to_end(&mut bytes)
            .map_err(|_| "Cannot read VIBEZ_APNS_CONFIG_FILE")?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> std::result::Result<Self, &'static str> {
        let config: Configuration =
            serde_json::from_slice(bytes).map_err(|_| "Invalid VIBEZ_APNS_CONFIG_FILE JSON")?;
        let pem = Zeroizing::new(config.private_key);
        let apple_id = |id: &str| id.len() == 10 && id.bytes().all(|b| b.is_ascii_alphanumeric());
        if !apple_id(&config.team_id) || !apple_id(&config.key_id) {
            return Err("VIBEZ_APNS_CONFIG_FILE needs Apple's 10-character team_id and key_id");
        }
        if config.bundle_id.is_empty()
            || !config
                .bundle_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
        {
            return Err("VIBEZ_APNS_CONFIG_FILE has an invalid bundle_id");
        }
        let body: Zeroizing<String> = Zeroizing::new(
            pem.lines()
                .filter(|line| !line.starts_with("-----"))
                .map(str::trim)
                .collect(),
        );
        let der = Zeroizing::new(
            BASE64
                .decode(body.as_bytes())
                .map_err(|_| "VIBEZ_APNS_CONFIG_FILE private_key is not a PEM key")?,
        );
        let random = SystemRandom::new();
        let key = signature::EcdsaKeyPair::from_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &der,
            &random,
        )
        .map_err(|_| "VIBEZ_APNS_CONFIG_FILE private_key is not an APNs .p8 key")?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "APNs HTTP initialization failed")?;
        Ok(Self {
            topic: format!("{}.voip", config.bundle_id),
            team: config.team_id,
            key_id: config.key_id,
            key,
            random,
            http,
            hosts: [
                "https://api.push.apple.com".into(),
                "https://api.sandbox.push.apple.com".into(),
            ],
            bearer: std::sync::Mutex::new(None),
        })
    }

    fn bearer(&self, now: i64) -> Option<String> {
        let mut cached = self.bearer.lock().ok()?;
        if let Some((issued, token)) = cached.as_ref()
            && (0..TOKEN_LIFE).contains(&(now - issued))
        {
            return Some(token.clone());
        }
        let part = |value: Value| BASE64URL_NOPAD.encode(value.to_string().as_bytes());
        let signed = format!(
            "{}.{}",
            part(json!({"alg":"ES256","kid":self.key_id})),
            part(json!({"iss":self.team,"iat":now}))
        );
        let signature = self.key.sign(&self.random, signed.as_bytes()).ok()?;
        let token = format!("{signed}.{}", BASE64URL_NOPAD.encode(signature.as_ref()));
        *cached = Some((now, token.clone()));
        Some(token)
    }

    pub(crate) async fn deliver(&self, token: &str, sandbox: bool, body: &Value) -> Outcome {
        let now = chrono::Utc::now().timestamp();
        let Some(bearer) = self.bearer(now) else {
            return Outcome::Retry(60);
        };
        let Ok(response) = self
            .http
            .post(format!(
                "{}/3/device/{token}",
                self.hosts[usize::from(sandbox)]
            ))
            .bearer_auth(bearer)
            .header("apns-topic", &self.topic)
            .header("apns-push-type", "voip")
            .header("apns-priority", "10")
            .header("apns-expiration", (now + 30).to_string())
            .json(body)
            .send()
            .await
        else {
            return Outcome::Retry(60);
        };
        let status = response.status().as_u16();
        if status == 200 {
            return Outcome::Delivered;
        }
        let reason = response
            .json::<Value>()
            .await
            .ok()
            .and_then(|body| body["reason"].as_str().map(str::to_owned))
            .unwrap_or_default();
        // Apple's reason names no token.
        tracing::warn!(status, reason, "APNs refused a call");
        match (status, reason.as_str()) {
            (410, _) | (400, "BadDeviceToken" | "DeviceTokenNotForTopic") => Outcome::InvalidToken,
            (400 | 404 | 405 | 413, _) => Outcome::Retired,
            _ => Outcome::Retry(60),
        }
    }
}

#[cfg(test)]
impl Apns {
    pub(crate) fn fixture(host: &str) -> Self {
        let document = signature::EcdsaKeyPair::generate_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &SystemRandom::new(),
        )
        .unwrap();
        let mut apns = Self::parse(&fixture_config(document.as_ref())).unwrap();
        apns.hosts = [format!("{host}/production"), format!("{host}/sandbox")];
        apns
    }
}

#[cfg(test)]
fn fixture_config(der: &[u8]) -> Vec<u8> {
    let body = BASE64.encode(der);
    let lines = body
        .as_bytes()
        .chunks(64)
        .map(|line| std::str::from_utf8(line).unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let edge = |word: &str| format!("-----{word} PRIVATE KEY-----");
    let pem = [edge("BEGIN"), lines, edge("END")].join("\n");
    json!({"team_id":"TEAM123456","key_id":"KEY1234567","bundle_id":"com.example.app",
        "private_key":pem})
    .to_string()
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::KeyPair;

    #[test]
    fn the_provider_token_is_signed_and_kept_forty_minutes() {
        let apns = Apns::fixture("http://127.0.0.1:1");
        let token = apns.bearer(1_000_000).unwrap();
        let (signed, signature) = token.rsplit_once('.').unwrap();
        signature::UnparsedPublicKey::new(
            &signature::ECDSA_P256_SHA256_FIXED,
            apns.key.public_key().as_ref(),
        )
        .verify(
            signed.as_bytes(),
            &BASE64URL_NOPAD.decode(signature.as_bytes()).unwrap(),
        )
        .unwrap();
        let (header, claims) = signed.split_once('.').unwrap();
        let read = |part: &str| {
            serde_json::from_slice::<Value>(&BASE64URL_NOPAD.decode(part.as_bytes()).unwrap())
                .unwrap()
        };
        assert_eq!(read(header), json!({"alg":"ES256","kid":"KEY1234567"}));
        assert_eq!(read(claims), json!({"iss":"TEAM123456","iat":1_000_000}));
        assert_eq!(apns.bearer(1_000_000 + TOKEN_LIFE - 1).unwrap(), token);
        assert_ne!(apns.bearer(1_000_000 + TOKEN_LIFE).unwrap(), token);
    }

    #[test]
    fn a_configuration_needs_apple_ids_and_a_p256_key() {
        let document = signature::EcdsaKeyPair::generate_pkcs8(
            &signature::ECDSA_P256_SHA256_FIXED_SIGNING,
            &SystemRandom::new(),
        )
        .unwrap();
        let good: Value = serde_json::from_slice(&fixture_config(document.as_ref())).unwrap();
        assert!(Apns::parse(good.to_string().as_bytes()).is_ok());
        for (field, value) in [
            ("team_id", "short"),
            ("key_id", "KEY/234567"),
            ("bundle_id", "com.example/app"),
            ("private_key", "AAAA"),
        ] {
            let mut bad = good.clone();
            bad[field] = value.into();
            assert!(Apns::parse(bad.to_string().as_bytes()).is_err(), "{field}");
        }
    }
}
