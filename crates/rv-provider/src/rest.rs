//! REST client. REST to act, DDP to listen: DDP method calls are deprecated
//! since Rocket.Chat 8.0. The same client speaks Mattermost's `/api/v4/`
//! (`Api::Mattermost`): bearer token, its own error envelope, and the media
//! authenticated by header since that server refuses a token in the URL.
//! `Api::Slack` posts forms to Slack's `/api/<method>`, with the `d` cookie
//! beside the bearer, and only for the methods `slack::METHODS` lists.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::broadcast;
use url::Url;

pub mod slack;

pub const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_RATE_LIMIT_RETRIES: u32 = 3;
const MAX_RETRY_DELAY_MS: i64 = 30_000;
const NETWORK_RETRY_DELAY: Duration = Duration::from_millis(400);
// Spread added to 429 retries, so that concurrent calls sharing the same
// `x-ratelimit-reset` do not wake up on the same millisecond and collide again.
const RATE_LIMIT_JITTER_MS: u64 = 500;
/// Below this a reset value is a count of seconds, not an instant (2001 in epoch ms).
const EPOCH_MS_FLOOR: i64 = 1_000_000_000_000;

/// The most `fetch_protected` holds in memory: a larger file goes to disk
/// through `download_protected`.
pub const PROTECTED_FILE_CAP: usize = 20 * 1024 * 1024;

/// `RestError::error_type` of a Teams refusal that ends the session.
pub const TEAMS_SESSION_REJECTED: &str = "teams-session-rejected";

const TWO_FACTOR_METHODS: [&str; 3] = ["totp", "email", "password"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub auth_token: String,
    pub user_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwoFactorCode {
    pub code: String,
    pub method: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwoFactorChallenge {
    pub method: String,
    pub methods: Vec<String>,
    pub code_generated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct RestError {
    /// 0 means no HTTP response at all: unreachable, timed out.
    pub status: u16,
    pub message: String,
    pub error: Option<String>,
    pub error_type: Option<String>,
    /// The body carried a recognized provider envelope, rather than a proxy's page.
    pub understood: bool,
    pub two_factor: Option<TwoFactorChallenge>,
    /// Provider diagnostics, independent of the server's user-facing message.
    pub request_id: Option<String>,
    pub retry_after: Option<u64>,
    /// The failure's `details`, when the server explains it (`user-last-owner`
    /// names the rooms).
    pub details: Option<Value>,
    /// The connection never opened, so the request cannot have reached the
    /// server: replaying it is safe even for a call that is not idempotent.
    pub nothing_sent: bool,
}

impl RestError {
    pub fn network(message: String) -> Self {
        RestError {
            status: 0,
            message,
            error: None,
            error_type: None,
            understood: false,
            two_factor: None,
            request_id: None,
            retry_after: None,
            details: None,
            nothing_sent: false,
        }
    }

    /// A success whose body lacks what the call exists for.
    pub fn incomplete(message: &str) -> Self {
        RestError {
            status: 200,
            message: message.to_owned(),
            error: None,
            error_type: None,
            understood: true,
            two_factor: None,
            request_id: None,
            retry_after: None,
            details: None,
            nothing_sent: false,
        }
    }
}

/// The only predicate allowed to trigger an automatic logout. On 8.5 a 401
/// means "not authenticated" and nothing else, but a 401 without a
/// Rocket.Chat envelope comes from something on the path, and a 2FA
/// challenge is not a refusal.
/// A 401 that judges a password typed now, not the session's token (probed on Mattermost 11.11).
const MATTERMOST_PASSWORD_REFUSED: &str = "api.user.check_user_password.invalid.app_error";

pub fn is_token_rejected(e: &RestError) -> bool {
    e.two_factor.is_none()
        && e.understood
        && (e.status == 401
            || e.error_type.as_deref() == Some(slack::SESSION_REJECTED)
            || e.error_type.as_deref() == Some(TEAMS_SESSION_REJECTED))
}

/// Which server's REST dialect the client speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Api {
    #[default]
    RocketChat,
    Mattermost,
    Slack,
    /// A Teams account: its own client (`teams::sync`) does every call; this one sends none.
    Teams,
}

#[derive(Debug, Clone, Default)]
pub struct CallOptions {
    pub params: Vec<(String, String)>,
    pub body: Option<Value>,
    pub anonymous: bool,
    pub two_factor: Option<TwoFactorCode>,
    /// `/api/info` is the only useful route outside `/api/v1/`.
    pub outside_api_v1: bool,
    /// Replay once on a network failure. Only for idempotent writes: never
    /// for `chat.sendMessage`, whose dedup lives in the outbox.
    pub retry_on_network_error: bool,
}

impl CallOptions {
    pub fn params<K: Into<String>, V: Into<String>>(pairs: impl IntoIterator<Item = (K, V)>) -> Self {
        CallOptions { params: pairs.into_iter().map(|(k, v)| (k.into(), v.into())).collect(), ..Default::default() }
    }

    pub fn body(body: Value) -> Self {
        CallOptions { body: Some(body), ..Default::default() }
    }
}

/// The token only ever goes to OUR server. An attachment URL comes from a
/// message field, so ultimately from anyone: `chat.sendMessage` accepts
/// arbitrary `attachments`, and an absolute link to a third-party host would
/// otherwise leave with our credentials on it. Off-origin, the URL stays bare:
/// a protected file then fails to load, which is the right failure.
pub fn protected_url(base: &Url, credentials: Option<&Credentials>, path_or_url: &str) -> Option<Url> {
    let mut url = if path_or_url.starts_with("http://") || path_or_url.starts_with("https://") {
        Url::parse(path_or_url).ok()?
    } else {
        // Concatenated, not joined: a server under a sub-path already puts it in its file paths.
        Url::parse(&format!("{}{path_or_url}", base.as_str().trim_end_matches('/'))).ok()?
    };
    if let Some(c) = credentials
        && url.origin() == base.origin()
    {
        url.query_pairs_mut().append_pair("rc_uid", &c.user_id).append_pair("rc_token", &c.auth_token);
    }
    Some(url)
}

fn redirect_keeps_credentials_home(from: &Url, to: &Url) -> bool {
    from.origin() == to.origin()
        || (from.scheme() == "http" && to.scheme() == "https" && from.host_str() == to.host_str())
}

fn same_origin_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let home =
            attempt.previous().first().is_some_and(|first| redirect_keeps_credentials_home(first, attempt.url()));
        if attempt.previous().len() >= 10 {
            attempt.error("too many redirects")
        } else if home {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

#[derive(Clone)]
pub struct RestClient {
    http: reqwest::Client,
    /// Slack's public media (photos, custom emoji): a default photo redirects
    /// through Gravatar, which the API client, never following one, refused.
    public: reqwest::Client,
    base: Url,
    credentials: Arc<RwLock<Option<Credentials>>>,
    token_rejected: broadcast::Sender<String>,
    api: Api,
    /// kChat: a `{message}` error body is believed (`interpret_mattermost`).
    plain_errors: bool,
    slack_cookie: Option<Arc<zeroize::Zeroizing<String>>>,
}

impl RestClient {
    pub fn new(base: Url) -> Self {
        Self::with_api(base, Api::RocketChat)
    }

    /// A client for a Mattermost (or kChat) server's `/api/v4/`.
    pub fn mattermost(base: Url) -> Self {
        Self::with_api(base, Api::Mattermost)
    }

    /// kChat: Mattermost's API, but errors are `{message}` without `id`.
    pub fn kchat(base: Url) -> Self {
        RestClient { plain_errors: true, ..Self::with_api(base, Api::Mattermost) }
    }

    /// Slack's API at `base` (`https://slack.com` but in tests), the `d`
    /// cookie sent byte for byte with every call.
    pub fn slack(base: Url, cookie: zeroize::Zeroizing<String>) -> Self {
        RestClient { slack_cookie: Some(Arc::new(cookie)), ..Self::with_api(base, Api::Slack) }
    }

    /// A Teams account's placeholder: every generic call is refused before it leaves.
    pub fn teams(base: Url) -> Self {
        Self::with_api(base, Api::Teams)
    }

    fn with_api(base: Url, api: Api) -> Self {
        let redirects = match api {
            Api::Slack | Api::Teams => reqwest::redirect::Policy::none(),
            Api::RocketChat => same_origin_redirects(),
            Api::Mattermost => reqwest::redirect::Policy::default(),
        };
        let http = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(redirects)
            .user_agent(crate::user_agent())
            .build()
            .expect("HTTP client");
        let public = reqwest::Client::builder()
            .timeout(TIMEOUT)
            .redirect(reqwest::redirect::Policy::limited(5))
            .user_agent(crate::user_agent())
            .build()
            .expect("HTTP client");
        let (token_rejected, _) = broadcast::channel(8);
        RestClient {
            http,
            public,
            base,
            credentials: Arc::default(),
            token_rejected,
            api,
            plain_errors: false,
            slack_cookie: None,
        }
    }

    pub fn base(&self) -> &Url {
        &self.base
    }

    pub fn api(&self) -> Api {
        self.api
    }

    fn authenticate(&self, request: reqwest::RequestBuilder, credentials: &Credentials) -> reqwest::RequestBuilder {
        match self.api {
            Api::RocketChat => {
                request.header("X-Auth-Token", &credentials.auth_token).header("X-User-Id", &credentials.user_id)
            }
            Api::Mattermost => request.bearer_auth(&credentials.auth_token),
            Api::Slack => {
                let request = request.bearer_auth(&credentials.auth_token);
                match &self.slack_cookie {
                    Some(cookie) => request.header(reqwest::header::COOKIE, format!("d={}", cookie.as_str())),
                    None => request,
                }
            }
            Api::Teams => request,
        }
    }

    /// The URL of a server file, authenticated in its query on Rocket.Chat
    /// only: Mattermost takes the bearer header (`authenticate`).
    fn file_url(&self, path_or_url: &str) -> Option<Url> {
        let credentials = self.credentials();
        let in_query = credentials.as_ref().filter(|_| self.api == Api::RocketChat);
        protected_url(&self.base, in_query, path_or_url)
    }

    /// The bearer goes with our own server's files only (Slack's: its file
    /// host): attachment URLs come from message fields, so from anyone.
    fn file_request(&self, url: Url) -> reqwest::RequestBuilder {
        let same_origin = url.origin() == self.base.origin();
        let slack_files = slack::file_host(&url);
        let request = match self.api {
            Api::Slack if !slack_files && !same_origin => self.public.get(url),
            Api::Teams | Api::RocketChat => self.public.get(url),
            _ => self.http.get(url),
        };
        match self.credentials() {
            Some(c) if self.api == Api::Mattermost && same_origin => self.authenticate(request, &c),
            Some(c) if self.api == Api::Slack && slack_files => self.authenticate(request, &c),
            _ => request,
        }
    }

    pub fn set_credentials(&self, credentials: Option<Credentials>) {
        *self.credentials.write().unwrap() = credentials;
    }

    pub fn credentials(&self) -> Option<Credentials> {
        self.credentials.read().unwrap().clone()
    }

    /// Carries the token actually sent, so a late 401 on a replaced session
    /// can be told apart from a refusal of the current one.
    pub fn token_rejected(&self) -> broadcast::Receiver<String> {
        self.token_rejected.subscribe()
    }

    pub async fn get(&self, path: &str, options: CallOptions) -> Result<Value, RestError> {
        self.call(reqwest::Method::GET, path, options).await
    }

    pub async fn post(&self, path: &str, options: CallOptions) -> Result<Value, RestError> {
        self.call(reqwest::Method::POST, path, options).await
    }

    pub async fn put(&self, path: &str, options: CallOptions) -> Result<Value, RestError> {
        self.call(reqwest::Method::PUT, path, options).await
    }

    pub async fn delete(&self, path: &str, options: CallOptions) -> Result<Value, RestError> {
        self.call(reqwest::Method::DELETE, path, options).await
    }

    /// POSTs a file as a `multipart/form-data` field, with `texts` beside it,
    /// reporting `(sent, total)` bytes as the body streams out. The client's
    /// 15 s cap would cut any real upload: the timeout here grows with the size.
    #[allow(clippy::too_many_arguments)]
    pub async fn upload(
        &self,
        path: &str,
        field: &str,
        bytes: Vec<u8>,
        name: &str,
        mime: &str,
        texts: Vec<(String, String)>,
        progress: impl Fn(u64, u64) + Send + Sync + 'static,
    ) -> Result<Value, RestError> {
        if matches!(self.api, Api::Slack | Api::Teams) {
            return Err(slack::not_supported(path));
        }
        const CHUNK: usize = 64 * 1024;
        let total = bytes.len() as u64;
        let progress = Arc::new(progress);
        let chunks: Vec<Vec<u8>> = bytes.chunks(CHUNK).map(<[u8]>::to_vec).collect();
        let mut sent = 0u64;
        let stream = futures_util::stream::iter(chunks.into_iter().map(move |chunk| {
            sent += chunk.len() as u64;
            progress(sent, total);
            Ok::<_, std::io::Error>(chunk)
        }));
        let part = reqwest::multipart::Part::stream_with_length(reqwest::Body::wrap_stream(stream), total)
            .file_name(name.to_owned())
            .mime_str(mime)
            .map_err(|_| RestError::incomplete(&format!("{mime}: not a media type")))?;
        let form = texts
            .into_iter()
            .fold(reqwest::multipart::Form::new(), |form, (k, v)| form.text(k, v))
            .part(field.to_owned(), part);
        let mut request = self
            .http
            .post(self.url_for(path, &CallOptions::default()))
            .timeout(Duration::from_secs(60 + total / (32 * 1024)))
            .multipart(form);
        let sent_credentials = self.credentials();
        if let Some(c) = &sent_credentials {
            request = self.authenticate(request, c);
        }
        let response = request.send().await.map_err(|_| RestError::network(format!("{path}: upload interrupted.")))?;
        let status = response.status().as_u16();
        let text =
            response.text().await.map_err(|_| RestError::network(format!("{path}: connection lost while reading.")))?;
        let result = self.interpret(path, status, &text);
        if let (Err(e), Some(c)) = (&result, &sent_credentials)
            && is_token_rejected(e)
        {
            let _ = self.token_rejected.send(c.auth_token.clone());
        }
        result
    }

    /// POSTs a file's bytes to the one-off address Slack hands out for it
    /// (`files.getUploadURLExternal`): the address is the authorization, so
    /// no credential goes with them.
    pub async fn upload_external(
        &self,
        url: Url,
        bytes: Vec<u8>,
        name: &str,
        mime: &str,
        progress: impl Fn(u64, u64) + Send + Sync + 'static,
    ) -> Result<(), RestError> {
        const CHUNK: usize = 64 * 1024;
        let total = bytes.len() as u64;
        let progress = Arc::new(progress);
        let chunks: Vec<Vec<u8>> = bytes.chunks(CHUNK).map(<[u8]>::to_vec).collect();
        let mut sent = 0u64;
        let stream = futures_util::stream::iter(chunks.into_iter().map(move |chunk| {
            sent += chunk.len() as u64;
            progress(sent, total);
            Ok::<_, std::io::Error>(chunk)
        }));
        let part = reqwest::multipart::Part::stream_with_length(reqwest::Body::wrap_stream(stream), total)
            .file_name(name.to_owned())
            .mime_str(mime)
            .map_err(|_| RestError::incomplete(&format!("{mime}: not a media type")))?;
        let host = url.host_str().unwrap_or_default().to_owned();
        let response = self
            .http
            .post(url)
            .timeout(Duration::from_secs(60 + total / (32 * 1024)))
            .multipart(reqwest::multipart::Form::new().part("file", part))
            .send()
            .await
            .map_err(|_| RestError::network(format!("{host}: upload interrupted.")))?;
        let status = response.status().as_u16();
        if (200..300).contains(&status) {
            Ok(())
        } else {
            Err(RestError { status, message: format!("{host}: HTTP {status}."), ..RestError::network(String::new()) })
        }
    }

    /// A form POST to Slack's canvas service (`/canvas/-/<path>`), its answer a
    /// protobuf: the session's token goes in the form, as the web client sends it.
    pub async fn slack_canvas(&self, path: &str, mut form: Vec<(String, String)>) -> Result<Vec<u8>, RestError> {
        if self.api != Api::Slack || !slack::CANVAS_PATHS.contains(&path) {
            return Err(slack::not_supported(path));
        }
        let Some(credentials) = self.credentials() else {
            return Err(RestError::incomplete(&format!("{path}: not signed in.")));
        };
        form.push(("token".to_owned(), credentials.auth_token.clone()));
        let mut url = slack::canvas_origin(&self.base);
        url.set_path(&format!("/canvas/-/{path}"));
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form.iter()).finish();
        let request = self
            .http
            .post(url)
            .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded; charset=utf-8")
            .body(body);
        let response = self
            .authenticate(request, &credentials)
            .send()
            .await
            .map_err(|_| RestError::network(format!("{path}: server unreachable.")))?;
        let status = response.status().as_u16();
        let bytes = response
            .bytes()
            .await
            .map_err(|_| RestError::network(format!("{path}: connection lost while reading.")))?;
        if bytes.len() > slack::RESPONSE_CAP {
            return Err(RestError::incomplete(&format!("{path}: response too large.")));
        }
        if !(200..300).contains(&status) {
            return Err(RestError {
                status,
                message: format!("{path}: HTTP {status}."),
                ..RestError::network(String::new())
            });
        }
        Ok(bytes.to_vec())
    }

    /// GET a protected file (avatar, upload). Returns its bytes and content
    /// type; past `PROTECTED_FILE_CAP` the transfer stops with an error.
    pub async fn fetch_protected(&self, path_or_url: &str) -> Result<(Vec<u8>, String), RestError> {
        let Some(url) = self.file_url(path_or_url) else {
            return Err(RestError::network(format!("{path_or_url}: not a URL.")));
        };
        let mut response = self
            .file_request(url)
            .send()
            .await
            .map_err(|_| RestError::network(format!("{path_or_url}: server unreachable.")))?;
        let status = response.status().as_u16();
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        if !(200..300).contains(&status) {
            return Err(RestError {
                status,
                message: format!("{path_or_url}: HTTP {status}."),
                ..RestError::network(String::new())
            });
        }
        let too_large = || RestError::incomplete(&format!("{path_or_url}: file too large."));
        if response.content_length().is_some_and(|n| n > PROTECTED_FILE_CAP as u64) {
            return Err(too_large());
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| RestError::network(format!("{path_or_url}: connection lost while reading.")))?
        {
            if bytes.len() + chunk.len() > PROTECTED_FILE_CAP {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok((bytes, content_type))
    }

    /// Streams a server file into `dest`, reporting the bytes received so
    /// far. The client's 15 s cap would cut any large file: here only a
    /// silence of `STALL` ends the transfer.
    pub async fn download_protected(
        &self,
        path_or_url: &str,
        dest: &std::path::Path,
        progress: impl Fn(u64) + Send,
    ) -> Result<(), RestError> {
        use tokio::io::AsyncWriteExt as _;
        const STALL: Duration = Duration::from_secs(30);
        let Some(url) = self.file_url(path_or_url) else {
            return Err(RestError::network(format!("{path_or_url}: not a URL.")));
        };
        let lost = || RestError::network(format!("{path_or_url}: connection lost while reading."));
        let request = self.file_request(url).timeout(Duration::from_secs(24 * 3600)).send();
        let mut response = tokio::time::timeout(STALL, request)
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(|| RestError::network(format!("{path_or_url}: server unreachable.")))?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(RestError {
                status,
                message: format!("{path_or_url}: HTTP {status}."),
                ..RestError::network(String::new())
            });
        }
        let written = |e: std::io::Error| RestError::incomplete(&format!("{}: {e}", dest.display()));
        let mut file = tokio::fs::File::create(dest).await.map_err(written)?;
        let mut received = 0u64;
        while let Some(chunk) =
            tokio::time::timeout(STALL, response.chunk()).await.map_err(|_| lost())?.map_err(|_| lost())?
        {
            file.write_all(&chunk).await.map_err(written)?;
            received += chunk.len() as u64;
            progress(received);
        }
        file.flush().await.map_err(written)
    }

    fn url_for(&self, path: &str, options: &CallOptions) -> Url {
        let mut url = self.base.clone();
        let prefix = match (options.outside_api_v1, self.api) {
            (true, _) => "/",
            (false, Api::RocketChat) => "/api/v1/",
            (false, Api::Mattermost) => "/api/v4/",
            (false, Api::Slack | Api::Teams) => "/api/",
        };
        url.set_path(&format!("{}{prefix}{path}", self.base.path().trim_end_matches('/')));
        if !options.params.is_empty() {
            url.query_pairs_mut().extend_pairs(options.params.iter());
        }
        url
    }

    async fn call(&self, method: reqwest::Method, path: &str, options: CallOptions) -> Result<Value, RestError> {
        if self.api == Api::Slack {
            return self.call_slack(path, &options).await;
        }
        if self.api == Api::Teams {
            return Err(slack::not_supported(path));
        }
        let mut rate_limit_attempt = 0;
        let mut network_attempt = 0;
        loop {
            // Captured before the request leaves: reading it at reception would
            // give the CURRENT token, and a late 401 would wipe a new session.
            let sent = if options.anonymous { None } else { self.credentials() };
            let mut request = self
                .http
                .request(method.clone(), self.url_for(path, &options))
                .header("Content-Type", "application/json");
            if let Some(c) = &sent {
                request = self.authenticate(request, c);
            }
            if let Some(tf) = &options.two_factor {
                request = request.header("x-2fa-code", &tf.code).header("x-2fa-method", &tf.method);
            }
            if let Some(body) = &options.body {
                request = request.body(body.to_string());
            }

            let response = match request.send().await {
                Ok(r) => r,
                Err(e) => {
                    if options.retry_on_network_error && network_attempt < 1 {
                        network_attempt += 1;
                        tokio::time::sleep(NETWORK_RETRY_DELAY).await;
                        continue;
                    }
                    let message = if e.is_timeout() {
                        format!("{path}: no response in {} s.", TIMEOUT.as_secs())
                    } else {
                        format!("{path}: server unreachable.")
                    };
                    return Err(RestError { nothing_sent: e.is_connect(), ..RestError::network(message) });
                }
            };

            let status = response.status().as_u16();
            if status == 429 && rate_limit_attempt < MAX_RATE_LIMIT_RETRIES {
                let delay = delay_after_429(
                    response.headers().get("x-ratelimit-reset"),
                    server_now(response.headers().get(reqwest::header::DATE)),
                    rate_limit_attempt,
                );
                rate_limit_attempt += 1;
                tokio::time::sleep(delay).await;
                continue;
            }

            let text = match response.text().await {
                Ok(t) => t,
                Err(_) => return Err(RestError::network(format!("{path}: connection lost while reading."))),
            };
            let result = self.interpret(path, status, &text);
            if let (Err(e), Some(c)) = (&result, &sent)
                && is_token_rejected(e)
            {
                let _ = self.token_rejected.send(c.auth_token.clone());
            }
            return result;
        }
    }
}

impl RestClient {
    fn interpret(&self, path: &str, status: u16, text: &str) -> Result<Value, RestError> {
        match self.api {
            Api::RocketChat => interpret(path, status, text),
            Api::Mattermost => interpret_mattermost(path, status, text, self.plain_errors),
            Api::Slack => slack::interpret(path, status, text.as_bytes(), None),
            Api::Teams => Err(slack::not_supported(path)),
        }
    }

    /// Every Slack method is a form POST; arrays and objects of `body` travel
    /// as JSON strings. One retry after a rate limit, at most 30 s later.
    async fn call_slack(&self, method: &str, options: &CallOptions) -> Result<Value, RestError> {
        if !slack::METHODS.contains(&method) {
            return Err(slack::not_supported(method));
        }
        let mut form = options.params.clone();
        if let Some(Value::Object(fields)) = &options.body {
            form.extend(
                fields.iter().map(|(k, v)| (k.clone(), v.as_str().map_or_else(|| v.to_string(), str::to_owned))),
            );
        }
        let body = url::form_urlencoded::Serializer::new(String::new()).extend_pairs(form.iter()).finish();
        let mut rate_limited = false;
        loop {
            let sent = self.credentials();
            let mut request = self
                .http
                .post(self.url_for(method, &CallOptions::default()))
                .header(reqwest::header::CONTENT_TYPE, "application/x-www-form-urlencoded; charset=utf-8")
                .body(body.clone());
            if let Some(c) = &sent {
                request = self.authenticate(request, c);
            }
            let mut response = request.send().await.map_err(|e| {
                RestError::network(if e.is_timeout() {
                    format!("{method}: no response in {} s.", TIMEOUT.as_secs())
                } else {
                    format!("{method}: server unreachable.")
                })
            })?;
            let status = response.status().as_u16();
            let retry_after = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.trim().parse::<u64>().ok());
            let lost = || RestError::network(format!("{method}: connection lost while reading."));
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| lost())? {
                if bytes.len() + chunk.len() > slack::RESPONSE_CAP {
                    return Err(RestError::incomplete(&format!("{method}: response too large.")));
                }
                bytes.extend_from_slice(&chunk);
            }
            let result = slack::interpret(method, status, &bytes, retry_after);
            if let Err(e) = &result
                && e.error.as_deref() == Some(slack::RATE_LIMITED)
                && !rate_limited
            {
                rate_limited = true;
                let wait = retry_after
                    .unwrap_or(1)
                    .saturating_mul(1000)
                    .saturating_add(fastrand::u64(0..RATE_LIMIT_JITTER_MS));
                tokio::time::sleep(Duration::from_millis(wait.min(MAX_RETRY_DELAY_MS as u64))).await;
                continue;
            }
            if let (Err(e), Some(c)) = (&result, &sent)
                && is_token_rejected(e)
            {
                let _ = self.token_rejected.send(c.auth_token.clone());
            }
            return result;
        }
    }
}

/// Mattermost answers lists as JSON arrays and errors as
/// `{id, message, status_code}`; that envelope is what makes a 401 believable.
/// kChat (`plain`) answers `{message}` alone, a revoked token included
/// (`401 {"message": "Unauthorized"}`, probed).
pub fn interpret_mattermost(path: &str, status: u16, text: &str, plain: bool) -> Result<Value, RestError> {
    let http_ok = (200..300).contains(&status);
    if text.trim().is_empty() && http_ok {
        return Ok(json!({}));
    }
    let parsed: Option<Value> = serde_json::from_str(text).ok();
    if http_ok {
        return parsed.ok_or_else(|| RestError {
            status,
            message: format!("{path}: non-JSON response ({status}, {} bytes).", text.len()),
            ..RestError::network(String::new())
        });
    }
    let str_of = |key: &str| parsed.as_ref().and_then(|v| v.get(key)).and_then(Value::as_str).map(str::to_owned);
    if status == 401
        && plain
        && let Some(body) = parsed.as_ref()
    {
        let detail = &body["error"];
        if body["id"] == "product_locked"
            || body["server_error_id"] == "product_locked"
            || detail["code"] == "product_locked"
            || (detail["code"] == "not_authorized"
                && detail["description"] == "You are autologged but do not have the right to access this route")
        {
            return Err(RestError {
                status,
                error: Some("product_locked".to_owned()),
                ..RestError::network("kChat workspace access is locked".to_owned())
            });
        }
    }
    let error = str_of("id");
    let enveloped = (error.is_some() && parsed.as_ref().and_then(|v| v.get("status_code")).is_some())
        || (plain && str_of("message").is_some());
    let understood = enveloped && error.as_deref() != Some(MATTERMOST_PASSWORD_REFUSED);
    Err(RestError {
        status,
        message: str_of("message").unwrap_or_else(|| format!("{path} failed")),
        error,
        error_type: None,
        understood,
        two_factor: None,
        request_id: str_of("request_id"),
        retry_after: None,
        details: None,
        nothing_sent: false,
    })
}

/// The server's clock from the response's `Date` header, else the local one.
fn server_now(date: Option<&reqwest::header::HeaderValue>) -> i64 {
    date.and_then(|h| h.to_str().ok())
        .and_then(|s| chrono::DateTime::parse_from_rfc2822(s).ok())
        .map_or_else(|| chrono::Utc::now().timestamp_millis(), |d| d.timestamp_millis())
}

/// Rocket.Chat's `x-ratelimit-reset` is an instant in epoch milliseconds of
/// the server's clock (`now`), Mattermost's the seconds left until the reset.
fn delay_after_429(reset: Option<&reqwest::header::HeaderValue>, now: i64, attempt: u32) -> Duration {
    let wait = reset
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.parse::<i64>().ok())
        .map(|reset| if reset < EPOCH_MS_FLOOR { reset * 1000 } else { reset - now })
        .unwrap_or(0);
    let base = if wait > 0 { wait + 250 } else { 1000 << attempt };
    let jitter = fastrand::u64(0..RATE_LIMIT_JITTER_MS) as i64;
    Duration::from_millis((base + jitter).min(MAX_RETRY_DELAY_MS) as u64)
}

fn interpret(path: &str, status: u16, text: &str) -> Result<Value, RestError> {
    let http_ok = (200..300).contains(&status);
    // `POST /api/v1/logout` answers 200 with an empty body.
    if text.trim().is_empty() && http_ok {
        return Ok(json!({}));
    }
    let json: Value = match serde_json::from_str(text) {
        Ok(v @ Value::Object(_)) => v,
        _ => {
            return Err(RestError {
                status,
                message: format!("{path}: non-JSON response ({status}, {} bytes).", text.len()),
                error: None,
                error_type: None,
                understood: false,
                two_factor: None,
                request_id: None,
                retry_after: None,
                details: None,
                nothing_sent: false,
            });
        }
    };
    let str_of = |key: &str| json.get(key).and_then(Value::as_str).map(str::to_owned);

    // 8.5 flags 2FA two ways: `error` on /login, `errorType` elsewhere.
    if str_of("errorType").as_deref() == Some("totp-required") || str_of("error").as_deref() == Some("totp-required") {
        let details = json.get("details");
        let method = details
            .and_then(|d| d.get("method"))
            .and_then(Value::as_str)
            .filter(|m| TWO_FACTOR_METHODS.contains(m))
            .unwrap_or("password")
            .to_owned();
        let methods = details
            .and_then(|d| d.get("availableMethods"))
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .filter(|m| TWO_FACTOR_METHODS.contains(m))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let code_generated = details.and_then(|d| d.get("codeGenerated")).and_then(Value::as_bool).unwrap_or(false);
        return Err(RestError {
            status,
            message: format!("Two-factor authentication required ({method})."),
            error: None,
            error_type: Some("totp-required".into()),
            understood: true,
            two_factor: Some(TwoFactorChallenge { method, methods, code_generated }),
            request_id: None,
            retry_after: None,
            details: None,
            nothing_sent: false,
        });
    }

    // `success: false` on /api/v1/*, `status: 'error'` on /api/v1/login.
    let failed =
        !http_ok || json.get("success") == Some(&Value::Bool(false)) || str_of("status").as_deref() == Some("error");
    if failed {
        let error = str_of("error");
        let error_type = str_of("errorType");
        // "JSON" is not "Rocket.Chat": a gateway happily answers
        // `401 {"message":"Unauthorized"}`. Require a mark of the envelope.
        let understood = json.get("success").is_some_and(Value::is_boolean)
            || str_of("status").as_deref() == Some("error")
            || error_type.is_some();
        return Err(RestError {
            status,
            message: error.clone().or_else(|| str_of("message")).unwrap_or_else(|| format!("{path} failed")),
            error,
            error_type,
            understood,
            two_factor: None,
            request_id: None,
            retry_after: None,
            details: json.get("details").cloned(),
            nothing_sent: false,
        });
    }
    Ok(json)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn creds() -> Credentials {
        Credentials { auth_token: "tok".into(), user_id: "uid".into() }
    }

    #[test]
    fn token_only_goes_to_our_origin() {
        let base: Url = "https://chat.example.com".parse().unwrap();
        let ours = protected_url(&base, Some(&creds()), "/file-upload/f/a.png").unwrap();
        assert_eq!(ours.as_str(), "https://chat.example.com/file-upload/f/a.png?rc_uid=uid&rc_token=tok");
        let with_query = protected_url(&base, Some(&creds()), "/avatar/bob?etag=e1").unwrap();
        assert_eq!(with_query.as_str(), "https://chat.example.com/avatar/bob?etag=e1&rc_uid=uid&rc_token=tok");
        let theirs = protected_url(&base, Some(&creds()), "https://evil.example.org/x.png").unwrap();
        assert_eq!(theirs.as_str(), "https://evil.example.org/x.png");
        let other_port = protected_url(&base, Some(&creds()), "https://chat.example.com:8443/x.png").unwrap();
        assert!(other_port.query().is_none());
        assert!(protected_url(&base, None, "/x.png").unwrap().query().is_none());
    }

    fn serving(head: String, body_bytes: usize) -> (Url, std::thread::JoinHandle<()>) {
        use std::io::{Read as _, Write as _};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base: Url = format!("http://{}/", listener.local_addr().unwrap()).parse().unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = [0u8; 4096];
            let _ = socket.read(&mut request);
            if socket.write_all(head.as_bytes()).is_err() {
                return;
            }
            let block = vec![b'x'; 64 * 1024];
            let mut left = body_bytes;
            while left > 0 {
                let n = left.min(block.len());
                if socket.write_all(&block[..n]).is_err() {
                    return;
                }
                left -= n;
            }
        });
        (base, server)
    }

    #[tokio::test]
    async fn a_protected_file_within_the_cap_is_read_whole() {
        let (base, server) = serving(
            "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 5\r\nConnection: close\r\n\r\n".into(),
            5,
        );
        let (bytes, content_type) = RestClient::new(base).fetch_protected("/f.png").await.unwrap();
        assert_eq!((bytes, content_type.as_str()), (b"xxxxx".to_vec(), "image/png"));
        server.join().unwrap();
    }

    #[tokio::test]
    async fn a_protected_file_announced_past_the_cap_is_refused_before_its_body() {
        let head =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", PROTECTED_FILE_CAP + 1);
        let (base, server) = serving(head, 0);
        let error = RestClient::new(base).fetch_protected("/big.bin").await.unwrap_err();
        assert!(error.message.contains("too large"), "{error}");
        server.join().unwrap();
    }

    #[tokio::test]
    async fn a_chunked_protected_file_stops_at_the_cap() {
        let head = "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_owned();
        let (base, server) = serving(head, PROTECTED_FILE_CAP + 64 * 1024);
        let error = RestClient::new(base).fetch_protected("/endless.bin").await.unwrap_err();
        assert!(error.message.contains("too large"), "{error}");
        server.join().unwrap();
    }

    #[tokio::test]
    async fn a_call_that_never_connected_says_nothing_was_sent() {
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base: Url = format!("http://{}/", closed.local_addr().unwrap()).parse().unwrap();
        drop(closed);
        let error = RestClient::new(base).post("rooms.mediaConfirm/r/f", CallOptions::default()).await.unwrap_err();
        assert_eq!(error.status, 0);
        assert!(error.nothing_sent);
    }

    #[tokio::test]
    async fn a_call_cut_after_sending_may_have_reached_the_server() {
        let (base, server) = serving(String::new(), 0);
        let error = RestClient::new(base).post("rooms.mediaConfirm/r/f", CallOptions::default()).await.unwrap_err();
        assert_eq!(error.status, 0);
        assert!(!error.nothing_sent);
        server.join().unwrap();
    }

    #[test]
    fn credential_headers_only_follow_redirects_home() {
        let url = |s: &str| -> Url { s.parse().unwrap() };
        let home = url("https://chat.example.com/api/v1/me");
        assert!(redirect_keeps_credentials_home(&home, &url("https://chat.example.com/other")));
        assert!(redirect_keeps_credentials_home(
            &url("http://chat.example.com/api"),
            &url("https://chat.example.com/api")
        ));
        assert!(!redirect_keeps_credentials_home(&home, &url("https://evil.example.org/api")));
        assert!(!redirect_keeps_credentials_home(&home, &url("https://chat.example.com:8443/api")));
        assert!(!redirect_keeps_credentials_home(&home, &url("http://chat.example.com/api")));
    }

    #[test]
    fn an_epoch_reset_is_measured_against_the_response_date() {
        let date = reqwest::header::HeaderValue::from_static("Tue, 01 Dec 2026 10:00:00 GMT");
        let server = server_now(Some(&date));
        assert_eq!(server, chrono::DateTime::parse_from_rfc3339("2026-12-01T10:00:00Z").unwrap().timestamp_millis());
        let reset = reqwest::header::HeaderValue::from_str(&(server + 2_000).to_string()).unwrap();
        let delay = delay_after_429(Some(&reset), server, 0).as_millis();
        assert!((2_250..2_250 + RATE_LIMIT_JITTER_MS as u128).contains(&delay), "{delay}");
        let local = chrono::Utc::now().timestamp_millis();
        assert!((local..=local + 1_000).contains(&server_now(None)));
        let garbled = reqwest::header::HeaderValue::from_static("yesterday");
        assert!(server_now(Some(&garbled)) >= local);
        let seconds = reqwest::header::HeaderValue::from_static("3");
        let delay = delay_after_429(Some(&seconds), server, 0).as_millis();
        assert!((3_250..3_250 + RATE_LIMIT_JITTER_MS as u128).contains(&delay), "{delay}");
    }
}
