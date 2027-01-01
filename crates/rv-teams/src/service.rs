//! Every call to Teams' services once signed in: the chat service, the CSA
//! aggregator, presence, the middle tier's profiles, Substrate search, the
//! templates service and Microsoft Graph for files. A refused token is renewed
//! once. What the answers become in an app's store is the app's.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::auth::{AGGREGATOR, CALLING, GRAPH, ORIGIN, PRESENCE_SCOPE, SPACES, SUBSTRATE, TEMPLATES, Tokens, refusal};
use crate::client::{self, Answer};
use crate::compose::{compose_edit, compose_post, escape};
use crate::media;
use crate::previews;
use crate::translate::{self, Directory, split_id, str_of};
use rv_provider::live::Presence;
use rv_provider::normalize::Message;
use rv_provider::rest::RestError;

/// The chat service's message view, with the properties reactions and pins live in.
pub const VIEW: &str = "msnp24Equivalent|supportsMessageProperties";

/// The OneDrive folder Teams keeps a chat's files in.
const CHAT_FILES: &str = "Microsoft Teams Chat Files";
const CLIENT_VERSION: &str = "1415/26.10.0.0";
const CONVERSATION_PAGE: usize = 100;
const CONVERSATION_PAGES: usize = 10;
const TYPING_EVERY: std::time::Duration = std::time::Duration::from_secs(20);
/// How long a message just sent may stay unknown to the service's reads.
const SETTLING: i64 = 60_000;
const PEOPLE_PAGE: usize = 20;
const CALL_LIMIT: std::time::Duration = std::time::Duration::from_secs(15);
const POLL_LIMIT: std::time::Duration = std::time::Duration::from_secs(45);

async fn within<T>(
    limit: std::time::Duration,
    work: impl Future<Output = Result<T, RestError>>,
) -> Result<T, RestError> {
    tokio::time::timeout(limit, work).await.map_err(|_| RestError::network("Teams call timed out".to_owned()))?
}

const PREVIEW_WAIT: std::time::Duration = std::time::Duration::from_secs(4);

/// A file uploaded to a room's files folder, as the chat-service message's
/// `properties.files` entry needs it.
pub struct FileRef {
    pub item_id: String,
    /// The stored name, which OneDrive may have changed.
    pub name: String,
    pub web_url: String,
    pub site: String,
    pub unique: String,
    preview: Option<FilePreview>,
}

struct FilePreview {
    object: String,
    url: String,
    width: u64,
    height: u64,
}

/// Where a room's files go: a channel's team (its Graph group, when the
/// aggregator named it), or a chat (my OneDrive).
pub enum FilesHome<'a> {
    Channel { group: Option<&'a str> },
    Chat,
}

/// What the chat service listed, and whether that is all of it.
#[derive(Debug, Default)]
pub struct Listing {
    pub rows: Vec<Value>,
    pub complete: bool,
}

pub struct Service {
    tokens: Arc<Tokens>,
    pub(crate) http: reqwest::Client,
    /// For a file's bytes: no deadline on the whole, one on each silence.
    transfers: reqwest::Client,
    me: String,
    pub directory: Arc<Directory>,
    customs: Mutex<HashMap<String, (String, String)>>,
    /// A room's files folder (Graph drive id, folder item id), cached per room.
    drives: Mutex<HashMap<String, (String, String)>>,
    /// When I was last said to type in a room.
    typed: Mutex<HashMap<String, std::time::Instant>>,
}

impl Service {
    pub fn new(tokens: Arc<Tokens>, me: &str, directory: Arc<Directory>) -> Self {
        Service {
            tokens,
            http: client::http(),
            transfers: client::transfers(),
            me: me.to_owned(),
            directory,
            customs: Mutex::default(),
            drives: Mutex::default(),
            typed: Mutex::default(),
        }
    }

    pub fn me(&self) -> &str {
        &self.me
    }

    /// A chat service call; a refused Skype token is renewed once.
    pub async fn chat(&self, method: Method, url: url::Url, body: Option<&Value>) -> Result<Answer, RestError> {
        for attempt in 0..2 {
            let (token, _) = self.tokens.chat().await?;
            let header = format!("skypetoken={}", token.as_str());
            match client::call(&self.http, method.clone(), url.clone(), ("authentication", &header), body).await {
                Err(e) if e.status == 401 && attempt == 0 => self.tokens.forget_chat().await,
                other => return other,
            }
        }
        unreachable!("the second attempt returns")
    }

    /// A request with `audience`'s bearer; a refused bearer is renewed once.
    pub(crate) async fn with_bearer(
        &self,
        audience: &str,
        request: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, RestError> {
        for attempt in 0..2 {
            let token = self.tokens.bearer(audience).await?;
            let response = client::send(request(&self.http).bearer_auth(token.as_str())).await?;
            if response.status().as_u16() == 401 && attempt == 0 {
                self.tokens.forget(audience, token.as_str()).await;
                continue;
            }
            return Ok(response);
        }
        unreachable!("the second attempt returns")
    }

    async fn bearer_call(
        &self,
        audience: &str,
        method: Method,
        url: url::Url,
        body: Option<&Value>,
    ) -> Result<Answer, RestError> {
        let response = self
            .with_bearer(audience, |http| {
                let request = http.request(method.clone(), url.clone());
                match body {
                    Some(body) => request.json(body),
                    None => request,
                }
            })
            .await?;
        client::answer(response).await
    }

    async fn chat_url(&self, segments: &[&str], query: &str) -> Result<url::Url, RestError> {
        let (_, routes) = self.tokens.chat().await?;
        client::service_url(&format!("{}/v1", routes.chat), segments, query)
    }

    pub async fn conversation_url(&self, rid: &str, tail: &[&str], query: &str) -> Result<url::Url, RestError> {
        let mut segments = vec!["users", "ME", "conversations", rid];
        segments.extend_from_slice(tail);
        self.chat_url(&segments, query).await
    }

    /// A chat's notes page, read whole (see [`crate::notes`]).
    pub async fn notes(&self, page: &crate::notes::Page) -> Result<crate::notes::Text, RestError> {
        let token = self.tokens.sharepoint(&page.host).await?;
        match crate::notes::fetch(&self.http, token.as_str(), page).await {
            Err(e) if e.status == 401 => {
                self.tokens.forget(&page.host, token.as_str()).await;
                let token = self.tokens.sharepoint(&page.host).await?;
                crate::notes::fetch(&self.http, token.as_str(), page).await
            }
            other => other,
        }
    }

    pub async fn follow_notes(&self, page: crate::notes::Page, mut peer: crate::notes::live::Peer) {
        let updates = peer.updates.clone();
        let run = async {
            loop {
                if let Ok(token) = self.tokens.sharepoint(&page.host).await
                    && let Ok(push) = self.tokens.push().await
                {
                    let followed = peer
                        .follow(&self.http, token.as_str(), push.as_str(), &page, &self.directory.shown(&self.me))
                        .await;
                    if followed.is_err_and(|e| e.status == 401) {
                        self.tokens.forget(&page.host, token.as_str()).await;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        };
        tokio::select! { _ = updates.closed()=>{}, _ = run=>{} }
    }

    /// Saves a chat's notes over the version read at `expected`, as me (see
    /// [`crate::notes::save`]); a page changed since answers
    /// [`crate::notes::CONFLICT`].
    pub async fn save_notes(
        &self,
        page: &crate::notes::Page,
        expected: i64,
        markdown: &str,
    ) -> Result<crate::notes::Text, RestError> {
        let token = self.tokens.sharepoint(&page.host).await?;
        let push = self.tokens.push().await?;
        let author = serde_json::json!({
            "id": self.me,
            "name": self.directory.shown(&self.me),
            "timestamp": chrono::Utc::now().timestamp_millis(),
            "dataSource": 0,
        });
        crate::notes::save(&self.http, token.as_str(), push.as_str(), page, expected, markdown, &author).await
    }

    /// The aggregator's list of chats and teams.
    pub async fn snapshot(&self) -> Result<Value, RestError> {
        self.aggregator_call(
            Method::GET,
            &["api", "v2", "teams", "users", "me"],
            "isPrefetch=false&enableMembershipSummary=true",
            None,
        )
        .await
        .map(|answer| answer.body)
    }

    /// The conversations the chat service lists for me, newest first, walked
    /// back through `_metadata.backwardLink` on its own host, at most
    /// `CONVERSATION_PAGES` pages: the aggregator's snapshot leaves many chats
    /// out. A page refused after the first keeps those read before it.
    pub async fn conversations(&self) -> Result<Listing, RestError> {
        let query = format!("view={VIEW}&pageSize={CONVERSATION_PAGE}&startTime=1");
        let mut url = self.chat_url(&["users", "ME", "conversations"], &query).await?;
        let mut out: Vec<Value> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for page in 0..CONVERSATION_PAGES {
            let body = match self.chat(Method::GET, url, None).await {
                Ok(answer) => answer.body,
                Err(e) if page == 0 => return Err(e),
                Err(_) => return Ok(Listing { rows: out, complete: false }),
            };
            let rows = body.get("conversations").and_then(Value::as_array).cloned().unwrap_or_default();
            let fresh: Vec<Value> =
                rows.into_iter().filter(|c| str_of(c, "id").is_some_and(|id| seen.insert(id.to_owned()))).collect();
            let ended = fresh.is_empty();
            out.extend(fresh);
            let total = body.pointer("/_metadata/totalCount").and_then(Value::as_u64).filter(|total| *total > 0);
            let link = body.pointer("/_metadata/backwardLink").and_then(Value::as_str);
            let next = match link {
                Some(link) if !ended && total.is_none_or(|total| (out.len() as u64) < total) => {
                    self.trusted(link).await
                }
                _ => None,
            };
            let Some(next) = next else { return Ok(Listing { rows: out, complete: true }) };
            url = next;
        }
        Ok(Listing { rows: out, complete: false })
    }

    /// A CSA aggregator call with its bearer; a refused token is renewed once.
    pub async fn aggregator_call(
        &self,
        method: Method,
        segments: &[&str],
        query: &str,
        body: Option<&Value>,
    ) -> Result<Answer, RestError> {
        let (_, routes) = self.tokens.chat().await?;
        let url = client::service_url(&routes.aggregator, segments, query)?;
        self.bearer_call(AGGREGATOR, method, url, body).await
    }

    /// An image on Teams' object store (`translate::is_teams_image`), whole.
    pub async fn fetch_image(&self, url: &str) -> Result<(Vec<u8>, String), RestError> {
        let response = self.stored(url).await?;
        let kind = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("application/octet-stream")
            .to_owned();
        let bytes = response.bytes().await.map_err(|e| RestError::network(format!("teams image: {e}")))?;
        Ok((bytes.to_vec(), kind))
    }

    /// An object of Teams' store, with the skype token in asyncgw's own form; a
    /// refused token is renewed once.
    async fn stored(&self, url: &str) -> Result<reqwest::Response, RestError> {
        if !translate::is_teams_image(url) {
            return Err(RestError::network(format!("{url}: not a Teams image.")));
        }
        let (_, routes) = self.tokens.chat().await?;
        let url = media::routed(url, &routes.ams);
        let response = self.with_skype(|_| self.transfers.get(&url)).await?;
        let status = response.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(RestError { status, ..RestError::network(format!("teams image: {status}")) });
        }
        Ok(response)
    }

    /// A request to asyncgw, which takes the Skype token in a form of its own; a
    /// refused token is renewed once.
    async fn with_skype(
        &self,
        request: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, RestError> {
        for attempt in 0..2 {
            let (token, _) = self.tokens.chat().await?;
            let header = format!("skype_token {}", token.as_str());
            let response = client::send(request(&self.http).header("authorization", header)).await?;
            if response.status().as_u16() == 401 && attempt == 0 {
                self.tokens.forget_chat().await;
                continue;
            }
            return Ok(response);
        }
        unreachable!("the second attempt returns")
    }

    pub async fn profile_photo(&self, mri: &str) -> Result<(Vec<u8>, String), RestError> {
        let oid = translate::object_id(mri)
            .filter(|id| crate::auth::guid(id))
            .ok_or_else(|| refusal("teams_photo_id", 404))?;
        let url = self.graph_url(&format!("users/{oid}/photos/96x96/$value"));
        let net = |e: reqwest::Error| RestError::network(format!("teams photo: {e}"));
        let response = self.with_bearer(GRAPH, |http| http.get(&url)).await?;
        if !response.status().is_success() {
            return Err(refusal("teams_photo", response.status().as_u16()));
        }
        let mime = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .filter(|s| s.starts_with("image/"))
            .ok_or_else(|| refusal("teams_photo_type", 415))?
            .to_owned();
        Ok((response.bytes().await.map_err(net)?.to_vec(), mime))
    }

    /// One history page, newest first, and the link to the page before it.
    pub async fn page(&self, url: url::Url) -> Result<(Vec<Value>, Option<String>), RestError> {
        let body = self.chat(Method::GET, url, None).await?.body;
        let messages = body.get("messages").and_then(Value::as_array).cloned().unwrap_or_default();
        let older = body.pointer("/_metadata/backwardLink").and_then(Value::as_str).map(str::to_owned);
        Ok((messages, older))
    }

    /// The page of a conversation's messages `query` asks for.
    pub async fn messages(&self, rid: &str, query: &str) -> Result<(Vec<Value>, Option<String>), RestError> {
        self.page(self.conversation_url(rid, &["messages"], query).await?).await
    }

    /// A backward link is followed only on the chat service's own host.
    pub async fn trusted(&self, link: &str) -> Option<url::Url> {
        let (_, routes) = self.tokens.chat().await.ok()?;
        let url = url::Url::parse(link).ok()?;
        let base = url::Url::parse(&routes.chat).ok()?;
        (url.scheme() == base.scheme()
            && url.host_str() == base.host_str()
            && url.port() == base.port()
            && url.path().starts_with(base.path()))
        .then_some(url)
    }

    /// The service's copy of one message (`<rid>/<server id>`); None when it answers 404.
    pub async fn message(&self, id: &str) -> Result<Option<(String, Value)>, RestError> {
        let Some((rid, server)) = split_id(id) else { return Ok(None) };
        let url = self.conversation_url(rid, &["messages", server], &format!("view={VIEW}")).await?;
        match self.chat(Method::GET, url, None).await {
            Ok(answer) => Ok(Some((rid.to_owned(), answer.body))),
            Err(e) if e.status == 404 => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// The chat service's conversation document, best effort.
    pub async fn conversation(&self, rid: &str) -> Option<Value> {
        let url = self.conversation_url(rid, &[], "view=msnp24Equivalent").await.ok()?;
        self.chat(Method::GET, url, None).await.ok().map(|a| a.body)
    }

    /// The room's roster, from the threads service: each member is `{id: <mri>, role}`.
    pub async fn roster(&self, rid: &str) -> Result<Value, RestError> {
        let url = self.chat_url(&["threads", rid], "view=msnp24Equivalent&threadProperties=1").await?;
        Ok(self.chat(Method::GET, url, None).await?.body)
    }

    /// Presence for a batch of people (UPS getpresence), best effort.
    pub async fn get_presence(&self, mris: &[String]) -> Vec<(String, Presence)> {
        if mris.is_empty() {
            return Vec::new();
        }
        let Ok((_, routes)) = self.tokens.chat().await else { return Vec::new() };
        if routes.presence.is_empty() {
            return Vec::new();
        }
        let Ok(url) = url::Url::parse(&format!("{}/v1/presence/getpresence/", routes.presence)) else {
            return Vec::new();
        };
        let body = Value::Array(mris.iter().map(|m| json!({ "mri": m })).collect());
        match self.bearer_call(PRESENCE_SCOPE, Method::POST, url, Some(&body)).await {
            Ok(answer) => presence_rows(&answer.body),
            Err(_) => Vec::new(),
        }
    }

    /// Asks Unified Presence to push these people's changes to the chat
    /// registration's `unifiedPresenceService` path (`trouter_uri`), as Teams'
    /// web app does; `registration` is that registration's id. Best effort.
    pub async fn subscribe_presence(&self, trouter_uri: &str, registration: &str, mris: &[String]) -> bool {
        if mris.is_empty() {
            return true;
        }
        let Ok((_, routes)) = self.tokens.chat().await else { return false };
        if routes.presence.is_empty() {
            return false;
        }
        let Ok(url) = url::Url::parse(&format!("{}/v1/pubsub/subscriptions/{registration}", routes.presence)) else {
            return false;
        };
        let correlation = crate::live::endpoint_id().unwrap_or_default();
        let body = presence_subscription(trouter_uri, mris);
        let sent = self
            .with_bearer(PRESENCE_SCOPE, |http| {
                presence_subscription_headers(registration, &correlation)
                    .into_iter()
                    .fold(http.post(url.clone()), |request, (name, value)| request.header(name, value))
                    .json(&body)
            })
            .await;
        sent.is_ok_and(|r| r.status().is_success())
    }

    /// Declares this connection as one of my presence endpoints, keyed by the
    /// chat registration's id and kept alive by the socket (`Transport`), as
    /// Teams' web app does (`PUT {ups}/v1/me/endpoints/`, HAR 2026-11-01):
    /// without it my status follows only my other clients, offline once they
    /// close. `online` false declares it Away, an idle device.
    pub async fn announce_endpoint(&self, registration: &str, online: bool) -> Result<(), RestError> {
        let (_, routes) = self.tokens.chat().await?;
        if routes.presence.is_empty() {
            return Ok(());
        }
        let url = url::Url::parse(&format!("{}/v1/me/endpoints/", routes.presence))
            .map_err(|_| refusal("presence_url", 0))?;
        self.bearer_call(PRESENCE_SCOPE, Method::PUT, url, Some(&endpoint_body(registration, online))).await?;
        Ok(())
    }

    /// Sets my availability (UPS forceavailability), with the presence bearer.
    pub async fn set_presence(&self, availability: &str) -> Result<(), RestError> {
        let (_, routes) = self.tokens.chat().await?;
        if routes.presence.is_empty() {
            return Ok(());
        }
        let url = url::Url::parse(&format!("{}/v1/me/forceavailability/", routes.presence))
            .map_err(|_| refusal("presence_url", 0))?;
        self.bearer_call(PRESENCE_SCOPE, Method::PUT, url, Some(&forced_availability(availability))).await?;
        Ok(())
    }

    /// Short profiles (name, title) by MRI, via the middle tier with the Spaces
    /// bearer. Best effort: [] when the route or token is absent. Only
    /// directory ids are asked for, since one it does not know (a personal
    /// account, a visitor, a bot) refuses the whole batch; the people it leaves
    /// out are asked for as another organisation's.
    pub async fn profiles(&self, mris: &[String]) -> Vec<Value> {
        let people: Vec<&str> = mris.iter().map(String::as_str).filter(|m| m.starts_with("8:orgid:")).collect();
        if people.is_empty() {
            return Vec::new();
        }
        let Ok((_, routes)) = self.tokens.chat().await else { return Vec::new() };
        if routes.middle_tier.is_empty() {
            return Vec::new();
        }
        let users = format!("{}/beta/users", routes.middle_tier);
        let short = format!(
            "{users}/fetchShortProfile?isMailAddress=false&enableGuest=true&canBeSmtpAddress=false&skypeTeamsInfo=true"
        );
        let mut rows = match self.profile_batch(&short, &people).await {
            Ok(rows) => rows,
            Err(e) if e.status == 400 && people.len() > 1 => {
                let mut rows = Vec::new();
                for one in &people {
                    rows.extend(self.profile_batch(&short, &[*one]).await.unwrap_or_default());
                }
                rows
            }
            Err(e) if e.status == 400 => Vec::new(),
            Err(_) => return Vec::new(),
        };
        let left: Vec<&str> =
            people.into_iter().filter(|mri| !rows.iter().any(|row| str_of(row, "mri") == Some(mri))).collect();
        if !left.is_empty() {
            rows.extend(self.profile_batch(&format!("{users}/fetchFederated"), &left).await.unwrap_or_default());
        }
        rows
    }

    async fn profile_batch(&self, url: &str, mris: &[&str]) -> Result<Vec<Value>, RestError> {
        let url = url::Url::parse(url).map_err(|_| refusal("profiles_url", 0))?;
        Ok(profile_rows(self.bearer_call(SPACES, Method::POST, url, Some(&json!(mris))).await?.body))
    }

    pub async fn new_chat_suggestions(&self, query: &str) -> Result<Value, RestError> {
        let url =
            url::Url::parse("https://substrate.office.com/search/api/v1/suggestions?scenario=peoplepicker.newChat")
                .map_err(|_| refusal("substrate_url", 0))?;
        let mut cvid = [0u8; 16];
        getrandom::fill(&mut cvid).ok();
        let cvid: String = cvid.iter().map(|b| format!("{b:02x}")).collect();
        let body = people_request(query, &cvid);
        let response = self
            .with_bearer(SUBSTRATE, |http| http.post(url.clone()).header("x-client-version", "T2.1").json(&body))
            .await?;
        Ok(client::answer(response).await?.body)
    }

    /// Messages in one room matching `text`, through the Substrate search API.
    /// Substrate indexes Teams messages from Exchange, so a hit carries the
    /// conversation id, author display name, preview and time but no
    /// chat-service message id: the results open the room, they do not jump to
    /// the exact message, and the id is synthetic.
    pub async fn search(&self, rid: &str, text: &str) -> Result<Vec<Message>, RestError> {
        let url = url::Url::parse("https://substrate.office.com/search/api/v2/query")
            .map_err(|_| refusal("substrate_url", 0))?;
        let mut cvid = [0u8; 16];
        getrandom::fill(&mut cvid).ok();
        let cvid: String = cvid.iter().map(|b| format!("{b:02x}")).collect();
        let body = json!({
            "Cvid": cvid,
            "Scenario": { "Name": "teamsmessages" },
            "EntityRequests": [{
                "EntityType": "Message",
                "ContentSources": ["Teams"],
                "Query": { "QueryString": text },
                "Size": 50,
            }],
        });
        let answer = self.bearer_call(SUBSTRATE, Method::POST, url, Some(&body)).await?;
        Ok(search_hits(&answer.body, rid, &self.directory))
    }

    /// Download a Teams shared file: its SharePoint/OneDrive url resolved
    /// through Graph `GET /shares/u!{base64url}/driveItem/content`, which
    /// answers 302 to a pre-signed url we follow WITHOUT the bearer. Streams to
    /// `dest`, reporting bytes. The chat token cannot reach this; the Graph
    /// token can (verified live 2026-10-22). A clip, a voice note or a file on
    /// Teams' own store is read from there.
    pub async fn download_file(
        &self,
        url: &str,
        dest: &std::path::Path,
        progress: impl Fn(u64) + Send,
    ) -> Result<(), RestError> {
        use base64::Engine;
        if translate::is_teams_image(url) {
            return stream_response(self.stored(url).await?, dest, progress).await;
        }
        let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(url.as_bytes());
        let share = self.graph_url(&format!("shares/u!{enc}/driveItem/content"));
        let net = |e: reqwest::Error| RestError::network(format!("teams file: {e}"));
        let first = self.with_bearer(GRAPH, |_| self.transfers.get(&share)).await?;
        let status = first.status().as_u16();
        let response = if (300..400).contains(&status) {
            let location = first
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| RestError::network("teams file: redirect without a location".to_owned()))?
                .to_owned();
            self.transfers.get(&location).send().await.map_err(net)?
        } else {
            first
        };
        stream_response(response, dest, progress).await
    }

    /// The preview of a file shared from SharePoint or OneDrive: Graph's large
    /// thumbnail of the item, else, for an image, the file itself; both answer a
    /// redirect to a pre-signed url, followed without the bearer. A document's
    /// url carries `THUMBNAIL_ONLY`: it is never downloaded whole for a preview.
    pub async fn fetch_share_preview(&self, url: &str) -> Result<(Vec<u8>, String), RestError> {
        use base64::Engine;
        let (url, thumbnail_only) = translate::thumbnail_only(url);
        if !translate::is_graph_share(url) {
            return Err(RestError::network(format!("{url}: not a shared file.")));
        }
        let enc = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(url.as_bytes());
        let net = |e: reqwest::Error| RestError::network(format!("teams preview: {e}"));
        let mut last = 0;
        let tails: &[&str] = if thumbnail_only {
            &["driveItem/thumbnails/0/large/content"]
        } else {
            &["driveItem/thumbnails/0/large/content", "driveItem/content"]
        };
        for tail in tails {
            let item = self.graph_url(&format!("shares/u!{enc}/{tail}"));
            let first = self.with_bearer(GRAPH, |_| self.transfers.get(&item)).await?;
            let status = first.status().as_u16();
            let response = if (300..400).contains(&status) {
                let Some(location) = first.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_owned)
                else {
                    last = status;
                    continue;
                };
                self.transfers.get(&location).send().await.map_err(net)?
            } else {
                first
            };
            let status = response.status().as_u16();
            if !(200..300).contains(&status) {
                last = status;
                continue;
            }
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .unwrap_or("application/octet-stream")
                .to_owned();
            let bytes = response.bytes().await.map_err(net)?.to_vec();
            return Ok((bytes, content_type));
        }
        Err(refusal(&format!("graph_{last}"), last))
    }

    pub(crate) fn graph_url(&self, path: &str) -> String {
        format!("{}/v1.0/{path}", self.tokens.endpoints().graph)
    }

    /// A GET against Microsoft Graph with the Graph bearer, as JSON.
    pub(crate) async fn graph_json(&self, url: &str) -> Result<Value, RestError> {
        let r = self.with_bearer(GRAPH, |http| http.get(url)).await?;
        let status = r.status().as_u16();
        let body: Value = r.json().await.unwrap_or(Value::Null);
        if status >= 400 {
            return Err(refusal(&format!("graph_{status}"), status));
        }
        Ok(body)
    }

    /// The Graph group id of the team a channel belongs to: `known` when the
    /// aggregator named it, else found by scanning my joined teams for the one
    /// whose channels include it.
    pub async fn parent_team(&self, channel: &str, known: Option<&str>) -> Result<String, RestError> {
        if let Some(group) = known {
            return Ok(group.to_owned());
        }
        let teams = self.graph_json(&self.graph_url("me/joinedTeams?$select=id")).await?;
        for team in teams.get("value").and_then(Value::as_array).into_iter().flatten() {
            let Some(gid) = team.get("id").and_then(Value::as_str) else { continue };
            let url = self.graph_url(&format!("teams/{gid}/channels?$select=id"));
            let chans = self.graph_json(&url).await?;
            let here = chans
                .get("value")
                .and_then(Value::as_array)
                .is_some_and(|cs| cs.iter().any(|c| c.get("id").and_then(Value::as_str) == Some(channel)));
            if here {
                return Ok(gid.to_owned());
            }
        }
        Err(refusal("teams_team_not_found", 0))
    }

    /// The organizer's object id of a channel call, from its start message's author.
    pub async fn call_organizer(&self, rid: &str, server: &str) -> Result<Option<String>, RestError> {
        let url = self.conversation_url(rid, &["messages", server], &format!("view={VIEW}")).await?;
        let start = self.chat(Method::GET, url, None).await?.body;
        Ok(str_of(&start, "from").map(translate::mri_of).and_then(translate::object_id).map(str::to_owned))
    }

    /// Creates a group chat of me and `others` (MRIs), as Teams' web app does:
    /// the chat service's threads, which answer the new chat's id.
    pub async fn create_group_chat(&self, others: &[String]) -> Result<String, RestError> {
        let body = translate::group_thread(&self.me, others);
        for attempt in 0..2 {
            let (skype, routes) = self.tokens.chat().await?;
            let spaces = self.tokens.spaces().await?;
            let url = client::service_url(&format!("{}/v1", routes.chat), &["threads"], "")?;
            let request = self
                .http
                .post(url)
                .header("authentication", format!("skypetoken={}", skype.as_str()))
                .bearer_auth(spaces.as_str())
                .header("x-ms-client-version", CLIENT_VERSION)
                .header("accept", "application/json")
                .header("origin", ORIGIN)
                .header("referer", format!("{ORIGIN}/"))
                .json(&body);
            let answer = match client::execute(request).await {
                Err(e) if e.status == 401 && attempt == 0 => {
                    self.tokens.forget_chat().await;
                    continue;
                }
                result => result?,
            };
            return translate::created_group_id(
                &answer.body,
                answer.location.as_deref().filter(|_| answer.status == 201),
            )
            .ok_or_else(|| refusal("group_chat_answer", answer.status));
        }
        unreachable!("the second attempt returns")
    }

    /// Names a chat (its topic), as Teams' web app does.
    pub async fn set_topic(&self, rid: &str, topic: &str) -> Result<(), RestError> {
        let url = self.chat_url(&["threads", rid, "properties"], "name=topic").await?;
        self.chat(Method::PUT, url, Some(&json!({"topic": topic}))).await?;
        Ok(())
    }

    /// Renames a channel as Teams' web app does: its templates service,
    /// addressed by the team's Graph group and the channel's Substrate group.
    pub async fn rename(&self, group: &str, substrate: &str, tenant: &str, name: &str) -> Result<(), RestError> {
        let (_, routes) = self.tokens.chat().await?;
        let base = format!("{}/templates", routes.aggregator.replace("/api/csa/", "/fabric/"));
        let channel = format!("OID:{substrate}@{tenant}");
        let url = client::service_url(&base, &["api", "teams", group, "channels", &channel], "forceSync=false")?;
        let body = json!({ "displayName": name });
        self.bearer_call(TEMPLATES, Method::PATCH, url, Some(&body)).await?;
        Ok(())
    }

    /// (Graph drive id, folder item id) where a room's files go, cached per
    /// room: a channel's SharePoint files folder, a chat's `Microsoft Teams
    /// Chat Files` folder in my OneDrive (as Teams' own clients do), made
    /// when it does not exist yet.
    async fn files_folder(&self, rid: &str, home: &FilesHome<'_>) -> Result<(String, String), RestError> {
        if let Some(found) = self.drives.lock().unwrap().get(rid).cloned() {
            return Ok(found);
        }
        let pair = match home {
            FilesHome::Chat => self.chat_files_folder().await?,
            FilesHome::Channel { group } => {
                let group = self.parent_team(rid, *group).await?;
                let url =
                    self.graph_url(&format!("teams/{group}/channels/{rid}/filesFolder?$select=id,parentReference"));
                let folder = self.graph_json(&url).await?;
                let drive = folder.pointer("/parentReference/driveId").and_then(Value::as_str);
                let item = folder.get("id").and_then(Value::as_str);
                let (Some(drive), Some(item)) = (drive, item) else {
                    return Err(refusal("teams_files_folder", 0));
                };
                (drive.to_owned(), item.to_owned())
            }
        };
        self.drives.lock().unwrap().insert(rid.to_owned(), pair.clone());
        Ok(pair)
    }

    async fn chat_files_folder(&self) -> Result<(String, String), RestError> {
        let pair = |v: &Value| {
            Some((
                v.pointer("/parentReference/driveId").and_then(Value::as_str)?.to_owned(),
                v.get("id").and_then(Value::as_str)?.to_owned(),
            ))
        };
        let path = self.graph_url(&format!("me/drive/root:/{}?$select=id,parentReference", encode_segment(CHAT_FILES)));
        if let Ok(found) = self.graph_json(&path).await
            && let Some(found) = pair(&found)
        {
            return Ok(found);
        }
        let body = json!({ "name": CHAT_FILES, "folder": {}, "@microsoft.graph.conflictBehavior": "fail" });
        let children = self.graph_url("me/drive/root/children");
        let made = self.with_bearer(GRAPH, |http| http.post(&children).json(&body)).await?;
        let status = made.status().as_u16();
        let made: Value = made.json().await.unwrap_or(Value::Null);
        match pair(&made) {
            Some(found) => Ok(found),
            None if status == 409 => {
                pair(&self.graph_json(&path).await?).ok_or_else(|| refusal("teams_chat_files", status))
            }
            None => Err(refusal("teams_chat_files", status)),
        }
    }

    /// Grants a chat's other members read on a file in my OneDrive, as Teams'
    /// clients do for a chat's files, without Microsoft's invitation mail
    /// (`driveItem/invite`, verified live 2026-10-24). A one-to-one chat's
    /// members come from its id, since it has no roster before its first
    /// message, and my chat with myself has none. One refused member (another
    /// organisation's) fails a whole invitation, so each is then asked alone.
    async fn share_with_chat(&self, rid: &str, drive: &str, item_id: &str) -> Result<(), RestError> {
        if rid == translate::SELF_CHAT {
            return Ok(());
        }
        let members: Vec<String> = match translate::one_on_one_members(rid) {
            Some(pair) => pair.to_vec(),
            None => {
                let roster = self.roster(rid).await?;
                let rows = roster.get("members").and_then(Value::as_array).into_iter().flatten();
                rows.filter_map(|m| str_of(m, "id")).map(str::to_owned).collect()
            }
        };
        let others: Vec<Value> = members
            .iter()
            .filter(|mri| !mri.eq_ignore_ascii_case(&self.me))
            .filter_map(|mri| mri.strip_prefix("8:orgid:"))
            .map(|oid| json!({ "objectId": oid }))
            .collect();
        if others.is_empty() {
            return Ok(());
        }
        let refused = match self.invite(drive, item_id, &others).await {
            Err(e) if others.len() > 1 && matches!(e.status, 400 | 403 | 404) => e,
            other => return other,
        };
        let mut shared = false;
        for other in &others {
            match self.invite(drive, item_id, std::slice::from_ref(other)).await {
                Ok(()) => shared = true,
                Err(e) if matches!(e.status, 400 | 403 | 404) => {}
                Err(e) => return Err(e),
            }
        }
        if shared { Ok(()) } else { Err(refused) }
    }

    async fn invite(&self, drive: &str, item_id: &str, recipients: &[Value]) -> Result<(), RestError> {
        let url = self.graph_url(&format!("drives/{drive}/items/{item_id}/invite"));
        let body =
            json!({ "requireSignIn": true, "sendInvitation": false, "roles": ["read"], "recipients": recipients });
        let response = self.with_bearer(GRAPH, |http| http.post(&url).json(&body)).await?;
        let status = response.status().as_u16();
        if status >= 300 {
            let retry_after = crate::auth::retry_after(response.headers());
            return Err(RestError { retry_after, ..refusal(&format!("graph_invite_{status}"), status) });
        }
        Ok(())
    }

    /// Stores `bytes` in a room's files folder as a new file, and returns its
    /// item id: `file_ref` then shares and describes it, again as often as needed.
    pub async fn upload_file(
        &self,
        rid: &str,
        home: &FilesHome<'_>,
        name: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Result<String, RestError> {
        let (drive, folder) = self.files_folder(rid, home).await?;
        self.store(&drive, &folder, name, mime, bytes).await
    }

    /// The stored file's message fields, re-read for its SharePoint ids; a
    /// chat's file is shared with the chat's members first.
    pub async fn file_ref(&self, rid: &str, home: &FilesHome<'_>, item_id: &str) -> Result<FileRef, RestError> {
        let (drive, _) = self.files_folder(rid, home).await?;
        if matches!(home, FilesHome::Chat) {
            self.share_with_chat(rid, &drive, item_id).await?;
        }
        let url = self.graph_url(&format!("drives/{drive}/items/{item_id}?$select=id,name,webUrl,sharepointIds"));
        let item = self.graph_json(&url).await?;
        let text = |p: &str| item.pointer(p).and_then(Value::as_str).unwrap_or_default().to_owned();
        Ok(FileRef {
            item_id: item_id.to_owned(),
            name: text("/name"),
            web_url: text("/webUrl"),
            site: text("/sharepointIds/siteUrl"),
            unique: text("/sharepointIds/listItemUniqueId"),
            preview: tokio::time::timeout(PREVIEW_WAIT, self.file_preview(rid, &drive, item_id)).await.ok().flatten(),
        })
    }

    async fn file_preview(&self, rid: &str, drive: &str, item: &str) -> Option<FilePreview> {
        let (_, routes) = self.tokens.chat().await.ok()?;
        let ams = routes.ams.trim_end_matches('/');
        if ams.is_empty() {
            return None;
        }
        let url = self.graph_url(&format!("drives/{drive}/items/{item}/thumbnails?select=medium"));
        let mut thumbnails = self.graph_json(&url).await.ok()?;
        if thumbnails["value"].as_array()?.is_empty() {
            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
            thumbnails = self.graph_json(&url).await.ok()?;
        }
        let thumb = thumbnails.pointer("/value/0/medium")?;
        let width = thumb["width"].as_u64().filter(|n| (1..=1024).contains(n))?;
        let height = thumb["height"].as_u64().filter(|n| (1..=1024).contains(n))?;
        let signed = url::Url::parse(thumb["url"].as_str()?).ok()?;
        if signed.scheme() != "https" && !self.tokens.endpoints().stands_in(&signed) {
            return None;
        }
        let mut response = self.http.get(signed).send().await.ok()?;
        if !response.status().is_success() {
            return None;
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if bytes.len() + chunk.len() > 512 * 1024 {
                return None;
            }
            bytes.extend_from_slice(&chunk);
        }
        let filename = if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
            "preview.jpg"
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "preview.png"
        } else {
            return None;
        };
        let create = json!({
            "type": "pish/image", "permissions": { (rid): ["read"] },
            "sharingMode": "Attached", "filename": filename,
        });
        let created = self
            .with_bearer(CALLING, |http| {
                http.post(format!("{ams}/v1/objects/"))
                    .header("x-ams-post-sharing-mode", "Attached")
                    .header("x-ms-client-version", "1415/26100212011")
                    .header("x-ms-migration", "True")
                    .header("origin", "https://teams.cloud.microsoft")
                    .header("referer", "https://teams.cloud.microsoft/")
                    .json(&create)
            })
            .await
            .ok()?;
        if !created.status().is_success() {
            return None;
        }
        let object = created.json::<Value>().await.ok()?["id"].as_str()?.to_owned();
        if object.is_empty() || !object.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')) {
            return None;
        }
        let base = format!("{ams}/v1/objects/{object}");
        let uploaded = self
            .with_bearer(CALLING, |http| {
                http.put(format!("{base}/content/imgpsh"))
                    .header("content-type", "application/octet-stream")
                    .body(bytes.clone())
            })
            .await
            .ok()?;
        uploaded.status().is_success().then(|| FilePreview { object, url: format!("{base}/views/imgo"), width, height })
    }

    /// Declines a ringing call through the `reject` link its ring carried (a
    /// `DELETE` with a `callEnd`, as Teams' web client sends it). The calling
    /// service takes the Skype token when it asks for no other.
    pub async fn decline_call(&self, reject: &str) -> Result<(), RestError> {
        let mut url = calling_url(reject).ok_or_else(|| RestError::incomplete("decline: not a Teams calling link"))?;
        within(CALL_LIMIT, async {
            self.stand_in(&mut url).await;
            for attempt in 0..2 {
                let (skype, _) = self.tokens.chat().await?;
                let result = client::call(
                    &self.http,
                    Method::DELETE,
                    url.clone(),
                    ("X-Skypetoken", skype.as_str()),
                    Some(&crate::frames::decline_body()),
                )
                .await;
                match result {
                    Err(e) if e.status == 401 && attempt == 0 => self.tokens.forget_chat().await,
                    Err(e) if matches!(e.status, 404 | 410) => return Ok(()),
                    other => return other.map(|_| ()),
                }
            }
            unreachable!("the second attempt returns")
        })
        .await
    }

    /// Turns a calling address to the test server standing for its host, if any.
    async fn stand_in(&self, url: &mut url::Url) {
        let Some(base) = self.tokens.calling_stand_in().await else { return };
        let query = url.query().map(|q| format!("?{q}")).unwrap_or_default();
        *url = format!("{base}{}{query}", url.path()).parse().expect("a test server's address");
    }

    /// A request to the calling stack (`epconv`, or a link it gave) with its bearer
    /// and client headers: its answer's text.
    async fn calling(&self, method: Method, url: &str, chain: &str, body: Option<&Value>) -> Result<String, RestError> {
        let limit = if method == Method::GET { POLL_LIMIT } else { CALL_LIMIT };
        within(limit, async {
            let mut url = calling_url(url).ok_or_else(|| RestError::incomplete("call: not a Teams calling link"))?;
            self.stand_in(&mut url).await;
            let mut renewed = false;
            loop {
                let bearer = self.tokens.calling().await?;
                let mut request = self
                    .http
                    .request(method.clone(), url.clone())
                    .timeout(limit)
                    .bearer_auth(bearer.as_str())
                    .header("x-microsoft-skype-chain-id", chain)
                    .header("x-microsoft-skype-message-id", crate::calling::random_id())
                    .header("x-microsoft-skype-client", crate::calling::CLIENT)
                    .header("x-ms-migration", "True")
                    .header("origin", "https://teams.cloud.microsoft")
                    .header("referer", "https://teams.cloud.microsoft/");
                request = match body {
                    Some(body) => request.json(body),
                    None => request.header("x-usebatching", "1"),
                };
                let response =
                    request.send().await.map_err(|e| RestError::network(format!("call: {}", e.without_url())))?;
                let status = response.status();
                if status == StatusCode::UNAUTHORIZED && !renewed {
                    renewed = true;
                    self.tokens.forget(CALLING, bearer.as_str()).await;
                    continue;
                }
                if !status.is_success() {
                    return Err(RestError {
                        status: status.as_u16(),
                        ..RestError::incomplete(&format!("call: {status}"))
                    });
                }
                return response.text().await.map_err(|e| RestError::network(format!("call: {}", e.without_url())));
            }
        })
        .await
    }

    /// A POST to the calling stack: its JSON answer, `Null` when it has none.
    pub async fn calling_post(&self, url: &str, chain: &str, body: &Value) -> Result<Value, RestError> {
        let text = self.calling(Method::POST, url, chain, Some(body)).await?;
        Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    /// The media relays' credentials (`trap/tokens`), as Teams' web client asks for them.
    pub async fn relay_tokens(&self) -> Result<Value, RestError> {
        within(CALL_LIMIT, async {
            let mut url = crate::calling::RELAY_TOKENS.parse().expect("the relays' address");
            self.stand_in(&mut url).await;
            let response = self
                .with_bearer(CALLING, |http| {
                    http.get(url.clone())
                        .header("api-version", "2")
                        .header("x-ms-migration", "True")
                        .header("origin", "https://teams.cloud.microsoft")
                        .header("referer", "https://teams.cloud.microsoft/")
                })
                .await?;
            let status = response.status();
            if !status.is_success() {
                return Err(RestError {
                    status: status.as_u16(),
                    ..RestError::incomplete(&format!("relays: {status}"))
                });
            }
            response.json().await.map_err(|e| RestError::incomplete(&format!("relays: {}", e.without_url())))
        })
        .await
    }

    /// A long poll of the conversation's broker, on the calling stack: its answer.
    pub async fn calling_poll(&self, url: &str, chain: &str) -> Result<Value, RestError> {
        let text = self.calling(Method::GET, url, chain, None).await?;
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    /// A PUT to the calling stack (`updateEndpointMetadata`).
    pub async fn calling_put(&self, url: &str, chain: &str, body: &Value) -> Result<(), RestError> {
        self.calling(Method::PUT, url, chain, Some(body)).await.map(|_| ())
    }

    /// How far each member read a conversation (the chat service's
    /// `consumptionhorizons`): each member's MRI and the arrival time of the
    /// last message they read, as Teams' web app reads it for its receipts.
    pub async fn read_positions(&self, rid: &str) -> Result<Vec<(String, i64)>, RestError> {
        let url = self.chat_url(&["threads", rid, "consumptionhorizons"], "").await?;
        Ok(read_positions(&self.chat(Method::GET, url, None).await?.body))
    }

    async fn youtube_card(&self, rid: &str, link: &str) -> Option<Value> {
        let (_, routes) = self.tokens.chat().await.ok()?;
        let url =
            client::service_url(&routes.middle_tier, &["beta", "chats", rid, "apps", "chatentitlements"], "").ok()?;
        let entitlements = self.bearer_call(SPACES, Method::GET, url, None).await.ok()?;
        let (app, bot) = previews::youtube_app(&entitlements.body)?;
        let url = self.chat_url(&["agents", &format!("28:{bot}"), "invoke"], "").await.ok()?;
        let request = json!({"name":"composeExtension/queryLink","appId":previews::YOUTUBE,
            "value":{"url":link},"conversation":{"id":rid},"imdisplayname":self.directory.shown(&self.me)});
        let answer = self.chat(Method::POST, url, Some(&request)).await.ok()?;
        previews::youtube_card(app, &answer.body)
    }

    /// The quote a reply's leading link asks for, and the text after it.
    async fn quoted<'a>(&self, rid: &str, text: &'a str) -> Result<(Option<Value>, &'a str), RestError> {
        let Some((id, rest)) = translate::reply_target(rid, text) else { return Ok((None, text)) };
        let original = match self.message(&translate::message_id(rid, &id)).await {
            Err(e) if matches!(e.status, 0 | 429 | 500..) => return Err(refusal("quote_unread", 429)),
            answer => answer.ok().flatten(),
        };
        Ok((original.map(|(_, raw)| raw), rest))
    }

    fn insert_quote(&self, body: &mut Value, original: Option<&Value>) {
        let Some(original) = original else { return };
        let Some(quote) = translate::reply_quote(original, &self.directory) else { return };
        body["content"] = json!(format!("{quote}{}", body["content"].as_str().unwrap_or_default()));
        if let Some(row) = translate::quoted_row(original) {
            body["properties"]["qtdMsgs"] = json!(json!([row]).to_string());
        }
    }

    /// Posts a message's body; a one-to-one chat nobody wrote in yet answers
    /// 404 and is created first.
    async fn post(&self, rid: &str, root: Option<&str>, body: &Value) -> Result<Answer, RestError> {
        let url = self.conversation_url(&thread_target(rid, root), &["messages"], "").await?;
        match self.chat(Method::POST, url.clone(), Some(body)).await {
            Err(e) if e.status == 404 && root.is_none() => {
                let Some(thread) = translate::one_on_one_thread(rid) else { return Err(e) };
                // 409: the other person's first message created it meanwhile.
                match self.chat(Method::POST, self.chat_url(&["threads"], "").await?, Some(&thread)).await {
                    Err(created) if created.status != 409 => return Err(created),
                    _ => {}
                }
                self.chat(Method::POST, url, Some(body)).await
            }
            other => other,
        }
    }

    /// Posts text into a room, or into a channel thread under `root`; answers
    /// the new message's server id. A reply whose original cannot be read for
    /// now is deferred, as a busy service would.
    pub async fn send(&self, rid: &str, root: Option<&str>, text: &str, client_id: &str) -> Result<String, RestError> {
        let (subject, text) = translate::outgoing_post(rid, root, text);
        let (quote, text) = self.quoted(rid, text).await?;
        let mut body = json!({
            "messagetype": "RichText/Html",
            "contenttype": "text",
            "clientmessageid": client_id,
            "imdisplayname": self.directory.shown(&self.me),
        });
        compose_post(&mut body, rid, subject, text, &self.directory);
        self.insert_emojis(&mut body);
        let link = previews::first_link(body["content"].as_str().unwrap_or_default());
        self.insert_quote(&mut body, quote.as_ref());
        let mut link = link;
        if let Some(video) = link.as_deref().filter(|url| previews::youtube_id(url).is_some())
            && let Ok(Some(card)) =
                tokio::time::timeout(std::time::Duration::from_secs(2), self.youtube_card(rid, video)).await
            && let Some(uuid) = crate::live::endpoint_id()
        {
            let id = format!("app-preview-card-ps{}", uuid.replace('-', ""));
            previews::attach_card(&mut body, video, card, &id);
            link = None;
        }
        let answer = self.post(rid, root, &body).await?;
        let id = translate::int_of(&answer.body, "OriginalArrivalTime")
            .or_else(|| answer.location.as_deref()?.rsplit('/').next()?.parse().ok())
            .ok_or_else(|| refusal("send_answer", answer.status))?;
        if let Some(link) = link {
            let _ = tokio::time::timeout(PREVIEW_WAIT, self.add_preview(rid, &id.to_string(), &link)).await;
        }
        Ok(id.to_string())
    }

    /// Puts the preview Teams' clients show for `link` on a message just sent,
    /// as they do after posting it; best effort.
    async fn add_preview(&self, rid: &str, server: &str, link: &str) -> Option<()> {
        let entry = self.preview_entry(link).await?;
        let url = self.conversation_url(rid, &["messages", server, "properties"], "name=links").await.ok()?;
        self.chat(Method::PUT, url, Some(&previews::links_property(&entry))).await.ok().map(|_| ())
    }

    /// The `properties.links` entry for a link, from YouTube's oEmbed for a
    /// video, else from Teams' URL preview service.
    pub async fn preview_entry(&self, link: &str) -> Option<Value> {
        let (_, routes) = self.tokens.chat().await.ok()?;
        if routes.ams.is_empty() {
            return None;
        }
        if let Some(id) = previews::youtube_id(link) {
            let watch = format!("https://www.youtube.com/watch?v={id}");
            let oembed = format!("https://www.youtube.com/oembed?url={}&format=json", previews::encode(&watch));
            if let Ok(answer) = self.http.get(&oembed).send().await
                && answer.status().is_success()
                && let Ok(meta) = answer.json::<Value>().await
                && let Some(entry) = previews::youtube_entry(&routes.ams, link, &id, &meta)
            {
                return Some(entry);
            }
        }
        let answer = self.with_skype(|http| http.get(previews::info_url(&routes.ams, link))).await.ok()?;
        if !answer.status().is_success() {
            return None;
        }
        previews::link_entry(link, &answer.json().await.ok()?)
    }

    /// Posts an uploaded file, with an optional caption, as Teams' clients do;
    /// `title` is the name it was sent under.
    pub async fn send_file(
        &self,
        rid: &str,
        root: Option<&str>,
        file: &FileRef,
        title: &str,
        caption: Option<&str>,
        client_id: &str,
    ) -> Result<(), RestError> {
        let ext = file.name.rsplit('.').next().filter(|e| *e != file.name).unwrap_or("");
        let mut attachment = json!({
            "@type": "http://schema.skype.com/File",
            "version": 2,
            "id": file.unique,
            "itemid": file.unique,
            "fileName": file.name,
            "fileType": ext,
            "title": title,
            "type": ext,
            "state": "active",
            "fileInfo": {"fileUrl": file.web_url, "siteUrl": file.site, "serverRelativeUrl": "", "itemId": null, "shareUrl": null, "shareId": null},
            "fileChicletState": {"serviceName": "teams", "state": "active"},
            "baseUrl": file.site,
            "objectUrl": file.web_url,
        });
        if let Some(preview) = &file.preview {
            attachment["filePreview"] = json!({
                "previewUrl": preview.url, "previewWidth": preview.width, "previewHeight": preview.height,
            });
        }
        let files = json!([attachment]).to_string();
        let mut body = json!({
            "content": "",
            "messagetype": "RichText/Html",
            "contenttype": "Text",
            "clientmessageid": client_id,
            "imdisplayname": self.directory.shown(&self.me),
            "properties": {"files": files},
        });
        if let Some(preview) = &file.preview {
            body["amsreferences"] = json!([preview.object]);
        }
        if let Some(caption) = caption.filter(|c| !c.is_empty()) {
            let (subject, text) = translate::outgoing_post(rid, root, caption);
            let (quote, text) = self.quoted(rid, text).await?;
            compose_post(&mut body, rid, subject, text, &self.directory);
            self.insert_emojis(&mut body);
            self.insert_quote(&mut body, quote.as_ref());
        }
        self.post(rid, root, &body).await?;
        Ok(())
    }

    /// Teams' own pace: one typing message each 20 seconds and room, none in a
    /// channel. They share the quota of the messages themselves.
    pub async fn set_typing(&self, rid: &str, active: bool) -> Result<(), RestError> {
        if translate::is_channel(rid) {
            return Ok(());
        }
        let send = {
            let mut typed = self.typed.lock().unwrap();
            if active {
                let due = typed.get(rid).is_none_or(|at| at.elapsed() >= TYPING_EVERY);
                if due {
                    typed.insert(rid.to_owned(), std::time::Instant::now());
                }
                due
            } else {
                typed.remove(rid).is_some()
            }
        };
        if !send {
            return Ok(());
        }
        let body = json!({
            "content": "",
            "messagetype": if active { "Control/Typing" } else { "Control/ClearTyping" },
            "contenttype": "Application/Message",
            "imdisplayname": self.directory.shown(&self.me),
        });
        let url = self.conversation_url(rid, &["messages"], "").await?;
        self.chat(Method::POST, url, Some(&body)).await?;
        Ok(())
    }

    pub async fn edit(&self, msg_id: &str, text: &str) -> Result<(), RestError> {
        let (rid, server) = ids(msg_id)?;
        let mut current = self.message(msg_id).await?;
        let settling = server.parse::<i64>().is_ok_and(|at| chrono::Utc::now().timestamp_millis() - at < SETTLING);
        if current.is_none() && settling {
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
            current = self.message(msg_id).await?;
        }
        let (_, current) = current.ok_or_else(|| refusal("message_not_found", 404))?;
        self.directory.learn_mentioned(&current);
        let (subject, text) = translate::outgoing_post(rid, None, text);
        let mut body = compose_edit(&current, rid, subject, text, &self.directory)?;
        self.insert_emojis(&mut body);
        let url = self.conversation_url(rid, &["messages", server], "").await?;
        self.chat(Method::PUT, url, Some(&body)).await?;
        Ok(())
    }

    pub async fn delete(&self, msg_id: &str) -> Result<(), RestError> {
        let (rid, server) = ids(msg_id)?;
        let url = self.conversation_url(rid, &["messages", server], "").await?;
        self.chat(Method::DELETE, url, None).await?;
        Ok(())
    }

    pub async fn custom_emojis(&self) -> Result<Vec<(String, String)>, RestError> {
        let (_, routes) = self.tokens.chat().await?;
        let body = self.aggregator_call(Method::GET, &["api", "v1", "customemoji", "metadata"], "", None).await?.body;
        let mut index = Vec::new();
        let mut keys = HashMap::new();
        for (code, id, url) in tenant_emojis(&body, &routes.ams) {
            if keys.contains_key(&code) {
                continue;
            }
            index.push((code.clone(), url.clone()));
            keys.insert(code, (id, url));
        }
        *self.customs.lock().unwrap() = keys;
        Ok(index)
    }

    fn insert_emojis(&self, body: &mut Value) {
        if let Value::String(html) = &mut body["content"] {
            expand_emojis(html, &self.customs.lock().unwrap());
        }
    }

    pub async fn react(&self, msg_id: &str, shortcode: &str, add: bool) -> Result<(), RestError> {
        let (rid, server) = ids(msg_id)?;
        let code = shortcode.trim_matches(':');
        let key = translate::reaction_key(code).or_else(|| self.customs.lock().unwrap().get(code).map(|v| v.0.clone()));
        let current = self.message(msg_id).await?.map_or(Value::Null, |(_, raw)| raw);
        let keys = translate::reaction_change(&current, code, key.as_deref(), &self.me, add)
            .ok_or_else(|| refusal("reaction_not_supported", 0))?;
        let url = self.conversation_url(rid, &["messages", server, "properties"], "name=emotions").await?;
        for key in keys {
            let (method, emotion) = if add {
                (Method::PUT, json!({"key": key, "value": chrono::Utc::now().timestamp_millis()}))
            } else {
                (Method::DELETE, json!({"key": key}))
            };
            self.chat(method, url.clone(), Some(&json!({ "emotions": emotion }))).await?;
        }
        Ok(())
    }

    /// Pins or unpins a channel post, through the aggregator (channels only).
    pub async fn set_pinned(&self, team: &str, msg_id: &str, pinned: bool) -> Result<(), RestError> {
        let (rid, post) = ids(msg_id)?;
        let method = if pinned { Method::POST } else { Method::DELETE };
        let segments = ["api", "v1", "teams", team, "channels", rid, "posts", post, "pin"];
        self.aggregator_call(method, &segments, "", None).await?;
        Ok(())
    }

    /// Moves the room's read horizon to message `newest`; `marked` also clears
    /// Teams' "Mark as unread", a bookmark the horizon does not clear.
    pub async fn mark_read(&self, rid: &str, newest: i64, marked: bool) -> Result<(), RestError> {
        let now = chrono::Utc::now().timestamp_millis();
        let horizon = format!("{newest};{now};{newest}");
        let url = self.conversation_url(rid, &["properties"], "name=consumptionhorizon").await?;
        self.chat(Method::PUT, url, Some(&json!({"consumptionhorizon": horizon}))).await?;
        if marked {
            let url = self.conversation_url(rid, &["properties"], "name=consumptionHorizonBookmark").await?;
            self.chat(Method::PUT, url, Some(&json!({"consumptionHorizonBookmark": format!("0;{now};0")}))).await?;
        }
        Ok(())
    }

    /// My message carrying `client_id` among the room's messages since
    /// `since`, and whether the page was full (more may have come).
    pub async fn mine_since(&self, rid: &str, since: i64, client_id: &str) -> Result<(Option<Value>, bool), RestError> {
        let query = format!("view={VIEW}&pageSize=200&startTime={}", since.max(0));
        let (messages, _) = self.messages(rid, &query).await?;
        let full = messages.len() >= 200;
        let found = messages
            .into_iter()
            .find(|m| echoes(m, client_id) && str_of(m, "from").is_some_and(|f| translate::mri_of(f) == self.me));
        Ok((found, full))
    }
}

fn ids(id: &str) -> Result<(&str, &str), RestError> {
    split_id(id).ok_or_else(|| refusal("message_id", 0))
}

/// A link of Teams' calling service: https on its own hosts only, since the
/// Skype token goes with it.
fn calling_url(raw: &str) -> Option<url::Url> {
    let url = url::Url::parse(raw).ok()?;
    let host = url.host_str()?;
    let ours = [".teams.microsoft.com", ".skype.com"].iter().any(|d| host.ends_with(d));
    (url.scheme() == "https" && url.username().is_empty() && ours).then_some(url)
}

fn thread_target(rid: &str, root: Option<&str>) -> String {
    match root.and_then(split_id) {
        Some((_, root)) => format!("{rid};messageid={root}"),
        None => rid.to_owned(),
    }
}

/// Percent-encode one URL path segment (RFC 3986 unreserved kept), for a file
/// name in a Graph path-addressed upload.
pub(crate) fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// The `(mri, arrival time)` rows of a `consumptionhorizons` body; the first
/// field of `consumptionhorizon` is the last read message's arrival time.
pub fn read_positions(body: &Value) -> Vec<(String, i64)> {
    body.get("consumptionhorizons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|h| {
            let mri = str_of(h, "id")?;
            let at = str_of(h, "consumptionhorizon")?.split(';').next()?.parse::<i64>().ok()?;
            (at > 0).then(|| (mri.to_owned(), at))
        })
        .collect()
}

fn tenant_emojis(body: &Value, ams: &str) -> Vec<(String, String, String)> {
    let mut entries = Vec::new();
    let valid = |s: &str| {
        !s.is_empty()
            && s.len() <= 128
            && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'+'))
    };
    for category in body["categories"].as_array().into_iter().flatten() {
        for row in category["emoticons"].as_array().into_iter().flatten() {
            if row["isDeleted"] == true {
                continue;
            }
            let Some(id) = str_of(row, "id") else { continue };
            let Some((name, object)) = id.split_once(';') else { continue };
            if !valid(object) || !valid(name) {
                continue;
            }
            let url = format!("{}/v1/objects/{object}/views/imgt2_anim", ams.trim_end_matches('/'));
            if !translate::is_teams_image(&url) {
                continue;
            }
            let aliases = row["shortcuts"].as_array().into_iter().flatten().filter_map(Value::as_str);
            for code in std::iter::once(name).chain(aliases) {
                let code = code.trim_matches(':');
                if valid(code) && translate::reaction_key(code).is_none() {
                    entries.push((code.to_owned(), id.to_owned(), url.clone()));
                }
            }
        }
    }
    entries
}

fn expand_emojis(html: &mut String, customs: &HashMap<String, (String, String)>) {
    if customs.is_empty() || !html.contains(':') {
        return;
    }
    let mut out = String::new();
    let mut skip = 0usize;
    for part in html.split_inclusive('>') {
        let (mut text, tag) = part.split_once('<').unwrap_or((part, ""));
        while skip == 0
            && let Some((before, rest)) = text.split_once(':')
        {
            out.push_str(before);
            if let Some((code, after)) = rest.split_once(':')
                && let Some((id, url)) = customs.get(code)
            {
                let name = id.split(';').next().unwrap_or(code);
                out.push_str(&format!(r#"<span contenteditable="false"><img itemtype="http://schema.skype.com/CustomEmoji" itemid="{id}" alt="{name}" src="{}"></span>"#,escape(url)));
                text = after;
            } else {
                out.push(':');
                text = rest;
            }
        }
        out.push_str(text);
        if !tag.is_empty() {
            if matches!(
                tag.trim_start_matches('/').split([' ', '>']).next(),
                Some("a" | "code" | "pre" | "blockquote" | "span")
            ) {
                if tag.starts_with('/') {
                    skip = skip.saturating_sub(1);
                } else {
                    skip += 1;
                }
            }
            out.push('<');
            out.push_str(tag);
        }
    }
    *html = out;
}

pub fn client_message_id(entry_id: &str) -> String {
    let digits: String = entry_id.chars().filter(char::is_ascii_hexdigit).take(15).collect();
    u64::from_str_radix(&digits, 16).map(|n| n.to_string()).unwrap_or_else(|_| entry_id.to_owned())
}

pub fn echoes(raw: &Value, client_id: &str) -> bool {
    str_of(raw, "clientmessageid") == Some(client_id)
}

pub fn availability_presence(availability: &str) -> Presence {
    match availability {
        "Available" | "AvailableIdle" => Presence::Online,
        "Away" | "BeRightBack" => Presence::Away,
        "Busy" | "BusyIdle" | "DoNotDisturb" | "InAMeeting" | "InACall" | "Presenting" | "Focusing" => Presence::Busy,
        _ => Presence::Offline,
    }
}

pub fn presence_availability(p: Presence) -> &'static str {
    match p {
        Presence::Online => "Available",
        Presence::Away => "Away",
        Presence::Busy => "Busy",
        Presence::Offline => "Offline",
    }
}

/// The body that sets my availability: Teams answers 200 to Offline alone and ignores it.
fn forced_availability(availability: &str) -> Value {
    match availability {
        "Offline" => json!({ "availability": availability, "activity": "OffWork" }),
        _ => json!({ "availability": availability }),
    }
}

/// Someone typing or stopping in a room: (room, typist's MRI, shown name, active).
pub struct Typing {
    pub rid: String,
    pub from_mri: String,
    pub display: Option<String>,
    pub active: bool,
}

/// A typing push (`Control/Typing`, `Control/ClearTyping`), or None.
pub fn typing(name: &str, resource: &Value) -> Option<Typing> {
    if name != "NewMessage" {
        return None;
    }
    let active = match resource.get("messagetype").and_then(Value::as_str)? {
        "Control/Typing" => true,
        "Control/ClearTyping" => false,
        _ => return None,
    };
    let rid = translate::conversation_of(resource)?;
    let from_mri = translate::mri_of(resource.get("from").and_then(Value::as_str).unwrap_or_default()).to_owned();
    let display = resource.get("imdisplayname").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    Some(Typing { rid, from_mri, display, active })
}

/// The subscription request for `mris`, pushed to `trouter_uri`.
pub fn presence_subscription(trouter_uri: &str, mris: &[String]) -> Value {
    json!({
        "trouterUri": trouter_uri,
        "shouldPurgePreviousSubscriptions": false,
        "subscriptionsToAdd": mris.iter().map(|m| json!({"mri": m, "source": "ups"})).collect::<Vec<_>>(),
        "subscriptionsToRemove": [],
    })
}

/// The headers Unified Presence demands on a subscription since December
/// 2026 (each missing one answers 400 `Missing mandatory header`).
pub fn presence_subscription_headers(registration: &str, correlation: &str) -> [(&'static str, String); 4] {
    [
        ("x-ms-client-user-agent", "Teams-V2-Web".to_owned()),
        ("x-ms-client-version", CLIENT_VERSION.to_owned()),
        ("x-ms-correlation-id", correlation.to_owned()),
        ("x-ms-endpoint-id", registration.to_owned()),
    ]
}

/// A presence endpoint as Teams' web app declares it: Available while kept
/// online, Away otherwise, its liveness reported by the socket.
pub fn endpoint_body(registration: &str, online: bool) -> Value {
    let state = if online { "Available" } else { "Away" };
    json!({
        "id": registration,
        "availability": state,
        "activity": state,
        "activityReporting": "Transport",
        "deviceType": "Desktop",
    })
}

/// (mri, presence) rows from a getpresence response (array or
/// {responses:[]}) or a pushed change ({presence:[]}).
pub fn presence_rows(body: &Value) -> Vec<(String, Presence)> {
    let rows = body
        .as_array()
        .cloned()
        .or_else(|| body.get("responses").and_then(Value::as_array).cloned())
        .or_else(|| body.get("presence").and_then(Value::as_array).cloned())
        .unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let mri = r.get("mri").and_then(Value::as_str)?.to_owned();
            let availability = r.pointer("/presence/availability").or_else(|| r.get("availability"))?.as_str()?;
            let status = availability_presence(availability);
            if status == Presence::Offline && !matches!(availability, "Offline" | "AppearOffline") {
                return None;
            }
            Some((mri, status))
        })
        .collect()
}

/// A person a people search found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub mri: String,
    pub name: String,
    pub upn: Option<String>,
}

/// The people suggestions request for `query`, as Teams' web app words it.
pub fn people_request(query: &str, cvid: &str) -> Value {
    let any = |field: &str, values: &[&str]| json!({ "Or": values.iter().map(|v| json!({ "Term": { field: v } })).collect::<Vec<_>>() });
    json!({
        "EntityRequests": [{
            "Query": { "QueryString": query, "DisplayQueryString": query },
            "EntityType": "People",
            "Size": PEOPLE_PAGE,
            "Fields": ["Id", "MRI", "DisplayName", "EmailAddresses", "PeopleType", "PeopleSubtype", "UserPrincipalName", "JobTitle", "ExternalDirectoryObjectId"],
            "Filter": { "And": [
                any("PeopleType", &["Person", "Other"]),
                any("PeopleSubtype", &["OrganizationUser", "MTOUser", "Guest"]),
                any("Flags", &["NonHidden"]),
            ] },
            "Provenances": ["Mailbox", "Directory"],
            "From": 0,
            "ServeNoEmailContacts": true,
        }, {
            "Query": { "QueryString": query },
            "EntityType": "Chat",
            "Size": PEOPLE_PAGE,
        }],
        "Scenario": { "Name": "peoplepicker.newChat" },
        "Cvid": cvid,
        "AppName": "Microsoft Teams",
        "LogicalId": cvid,
    })
}

/// The people of a suggestions body (`Groups[].Suggestions[]` of type
/// People), me left out.
pub fn people(body: &Value, me: &str) -> Vec<Person> {
    body.get("Groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|group| str_of(group, "Type").is_none_or(|t| t == "People"))
        .flat_map(|group| group.get("Suggestions").and_then(Value::as_array).into_iter().flatten())
        .filter_map(|row| {
            if matches!(str_of(row, "PeopleSubtype"), Some("PublicDistributionList" | "UnifiedGroup")) {
                return None;
            }
            let mri = str_of(row, "MRI")
                .map(str::to_owned)
                .or_else(|| str_of(row, "ExternalDirectoryObjectId").map(|oid| format!("8:orgid:{oid}")))?;
            let mri = match mri.strip_prefix("8:orgid:") {
                Some(oid) => format!("8:orgid:{}", oid.to_ascii_lowercase()),
                None => mri,
            };
            (mri != me).then(|| Person {
                name: str_of(row, "DisplayName").unwrap_or(&mri).to_owned(),
                upn: str_of(row, "UserPrincipalName").map(str::to_owned),
                mri,
            })
        })
        .collect()
}

/// The `value[]` rows of a `fetchShortProfile` body, whether the body is the
/// array itself or wraps it under `value`.
fn profile_rows(body: Value) -> Vec<Value> {
    if let Value::Array(rows) = body {
        return rows;
    }
    body.get("value").and_then(Value::as_array).cloned().unwrap_or_default()
}

/// The `threadProperties.topic` of a chat-service conversation, when set.
pub fn conversation_topic(body: &Value) -> Option<String> {
    body.get("threadProperties").and_then(|p| str_of(p, "topic")).filter(|t| !t.is_empty()).map(str::to_owned)
}

/// Stream an HTTP response body to `dest`, reporting bytes received.
async fn stream_response(
    mut response: reqwest::Response,
    dest: &std::path::Path,
    progress: impl Fn(u64) + Send,
) -> Result<(), RestError> {
    use tokio::io::AsyncWriteExt as _;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(RestError {
            status,
            message: format!("teams file: HTTP {status}"),
            ..RestError::network(String::new())
        });
    }
    let written = |e: std::io::Error| RestError::incomplete(&format!("{}: {e}", dest.display()));
    let mut file = tokio::fs::File::create(dest).await.map_err(written)?;
    let mut received = 0u64;
    while let Some(chunk) = response.chunk().await.map_err(|e| RestError::network(format!("teams file: {e}")))? {
        file.write_all(&chunk).await.map_err(written)?;
        received += chunk.len() as u64;
        progress(received);
    }
    file.flush().await.map_err(written)
}

/// Substrate search hits for one room as messages. Keeps only hits whose
/// conversation is `rid`; the id is synthetic (the Exchange item id, prefixed
/// so it never collides with a real `rid/<number>` message), the author id is
/// resolved from the display name when the directory knows it.
fn search_hits(body: &Value, rid: &str, directory: &Directory) -> Vec<Message> {
    let results = body
        .get("EntitySets")
        .and_then(Value::as_array)
        .and_then(|s| s.first())
        .and_then(|e| e.get("ResultSets"))
        .and_then(Value::as_array)
        .and_then(|r| r.first())
        .and_then(|rs| rs.get("Results"))
        .and_then(Value::as_array);
    let Some(results) = results else { return Vec::new() };
    results
        .iter()
        .filter_map(|hit| {
            let source = hit.get("Source")?;
            let here =
                str_of(source, "ClientConversationId") == Some(rid) || str_of(source, "ClientThreadId") == Some(rid);
            if !here {
                return None;
            }
            let ts = chrono::DateTime::parse_from_rfc3339(str_of(source, "DateTimeSent")?).ok()?.timestamp_millis();
            let name = source
                .get("From")
                .and_then(|from| from.get("EmailAddress"))
                .and_then(|email| str_of(email, "Name"))
                .map(str::to_owned);
            let author_id = name.as_deref().and_then(|n| directory.mri_for(n)).unwrap_or_default();
            let item = str_of(source, "ImmutableId")
                .or_else(|| str_of(source, "ItemId"))
                .or_else(|| str_of(source, "Id"))
                .unwrap_or("hit");
            Some(Message {
                id: format!("{rid}/search:{item}"),
                rid: rid.to_owned(),
                text: str_of(source, "Preview").map(str::to_owned),
                ts,
                author_id,
                author_name: name,
                updated_at: ts,
                ..Default::default()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_emoji_roundtrip_outside_code_and_links() {
        let entries = tenant_emojis(
            &json!({"categories":[{"emoticons":[{"id":"rvbird;0-a","shortcuts":[":rvbirb:"]},{"id":"gone;0-b","isDeleted":true},{"id":"bad;../evil"}]}]}),
            "https://fr-prod.asyncgw.teams.microsoft.com",
        );
        assert_eq!(entries.len(), 2);
        let customs = entries.into_iter().map(|(code, id, url)| (code, (id, url))).collect();
        let mut html = "<p>:rvbirb: <code>:rvbird:</code><a href='https://x'>:rvbird:</a></p>".to_owned();
        expand_emojis(&mut html, &customs);
        assert_eq!(html.matches("/CustomEmoji").count(), 1);
        assert!(html.contains("rvbird;0-a"));
        let raw = json!({"messagetype":"RichText/Html","content":html});
        assert!(crate::compose::undrawn(raw["content"].as_str().unwrap()).is_empty());
        assert!(translate::body_text(&raw).contains(":rvbird:"));
    }

    #[test]
    fn a_decline_only_goes_to_teams_calling_hosts() {
        assert!(calling_url("https://api.flightproxy.teams.microsoft.com/api/v2/ep/cc/forked/x/reject?i=1").is_some());
        assert!(calling_url("https://cc-euwe-01-prod-aks.cc.skype.com/cc/v1/forked/x/reject").is_some());
        for bad in [
            "http://api.flightproxy.teams.microsoft.com/reject",
            "https://teams.microsoft.com.evil.example/reject",
            "https://user@api.flightproxy.teams.microsoft.com/reject",
            "https://evil.example/reject",
        ] {
            assert!(calling_url(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn people_are_the_suggestions_with_an_id_me_left_out() {
        let me = "8:orgid:f1c9871e-4fe6-43b1-aa6f-5151f41cb073";
        let body = json!({"Groups": [
            {"Type": "People", "Suggestions": [
                {"DisplayName": "Fairouz Lemkaddem", "MRI": "8:orgid:e91438dc-73eb-4dd2-9689-2d77b9bd5fcc",
                    "UserPrincipalName": "faye.lemkaddem@axxone.fr"},
                {"DisplayName": "No MRI", "ExternalDirectoryObjectId": "7afa87cf-addf-4913-ba83-bbb4171f2573"},
                {"DisplayName": "Me", "MRI": me},
                {"DisplayName": "Nothing"},
            ]},
            {"Type": "Topic", "Suggestions": [{"DisplayName": "A topic", "MRI": "8:orgid:x"}]},
        ]});
        let found = people(&body, me);
        assert_eq!(
            found,
            vec![
                Person {
                    mri: "8:orgid:e91438dc-73eb-4dd2-9689-2d77b9bd5fcc".into(),
                    name: "Fairouz Lemkaddem".into(),
                    upn: Some("faye.lemkaddem@axxone.fr".into()),
                },
                Person { mri: "8:orgid:7afa87cf-addf-4913-ba83-bbb4171f2573".into(), name: "No MRI".into(), upn: None },
            ]
        );
    }

    #[test]
    fn the_new_chat_request_asks_for_people_and_chats() {
        let body = people_request("Fai", "c1");
        let entity = &body["EntityRequests"][0];
        assert_eq!(entity["EntityType"], "People");
        assert_eq!(entity["Query"]["QueryString"], "Fai");
        assert!(entity["Fields"].as_array().unwrap().iter().any(|f| f == "MRI"));
        assert_eq!(body["Scenario"]["Name"], "peoplepicker.newChat");
        assert_eq!(body["EntityRequests"][1]["EntityType"], "Chat");
        assert_eq!(body["EntityRequests"][1]["Query"]["QueryString"], "Fai");
        assert_eq!(body["Cvid"], "c1");
    }

    #[test]
    fn profile_rows_read_an_array_or_a_value_wrapper() {
        let bare = serde_json::json!([{ "mri": "8:a" }]);
        assert_eq!(profile_rows(bare).len(), 1);
        let wrapped = serde_json::json!({ "value": [{ "mri": "8:a" }, { "mri": "8:b" }] });
        assert_eq!(profile_rows(wrapped).len(), 2);
        assert!(profile_rows(serde_json::json!({})).is_empty());
    }

    #[test]
    fn conversation_topic_reads_thread_properties() {
        let with_topic = serde_json::json!({ "threadProperties": { "topic": "Launch", "rosterVersion": "9" } });
        assert_eq!(conversation_topic(&with_topic).as_deref(), Some("Launch"));
        assert_eq!(conversation_topic(&serde_json::json!({ "threadProperties": { "topic": "" } })), None);
        assert_eq!(conversation_topic(&serde_json::json!({})), None);
    }

    #[test]
    fn search_hits_keep_the_room_and_map_the_source() {
        let dir = Directory::default();
        dir.remember("8:orgid:aaaa", "Ada Lovelace");
        let body = serde_json::json!({
            "EntitySets": [{ "ResultSets": [{ "Results": [
                { "Source": {
                    "ClientConversationId": "19:room@thread.tacv2",
                    "ClientThreadId": "19:room@thread.tacv2",
                    "Preview": "found this",
                    "DateTimeSent": "2026-10-22T08:01:52Z",
                    "ImmutableId": "AAItem1",
                    "From": { "EmailAddress": { "Name": "Ada Lovelace" } },
                } },
                { "Source": {
                    "ClientConversationId": "19:other@thread.tacv2",
                    "Preview": "not this room",
                    "DateTimeSent": "2026-10-22T09:00:00Z",
                    "From": { "EmailAddress": { "Name": "Someone Else" } },
                } },
            ] }] }],
        });
        let hits = search_hits(&body, "19:room@thread.tacv2", &dir);
        assert_eq!(hits.len(), 1);
        let hit = &hits[0];
        assert_eq!(hit.rid, "19:room@thread.tacv2");
        assert_eq!(hit.text.as_deref(), Some("found this"));
        assert_eq!(hit.author_name.as_deref(), Some("Ada Lovelace"));
        assert_eq!(hit.author_id, "8:orgid:aaaa");
        assert_eq!(hit.id, "19:room@thread.tacv2/search:AAItem1");
        assert!(hit.ts > 0);
        assert!(search_hits(&serde_json::json!({}), "19:room@thread.tacv2", &dir).is_empty());
    }

    #[test]
    fn an_endpoint_is_declared_as_the_web_app_does() {
        let online = endpoint_body("reg-1", true);
        assert_eq!(online["id"], "reg-1");
        assert_eq!(online["availability"], "Available");
        assert_eq!(online["activityReporting"], "Transport");
        assert_eq!(endpoint_body("reg-1", false)["availability"], "Away");
    }

    #[test]
    fn availability_maps_onto_presence() {
        use rv_provider::live::Presence;
        assert_eq!(availability_presence("Available"), Presence::Online);
        assert_eq!(availability_presence("Away"), Presence::Away);
        assert_eq!(availability_presence("BeRightBack"), Presence::Away);
        assert_eq!(availability_presence("DoNotDisturb"), Presence::Busy);
        assert_eq!(availability_presence("InAMeeting"), Presence::Busy);
        assert_eq!(availability_presence("Offline"), Presence::Offline);
        assert_eq!(availability_presence("PresenceUnknown"), Presence::Offline);
        assert_eq!(presence_availability(Presence::Online), "Available");
        assert_eq!(presence_availability(Presence::Busy), "Busy");
        assert_eq!(forced_availability("Busy"), json!({"availability": "Busy"}));
        assert_eq!(forced_availability("Offline"), json!({"availability": "Offline", "activity": "OffWork"}));
        let pushed = json!({"presence": [{"mri": "8:orgid:a", "presence": {"availability": "Available"}}, {"mri": "8:orgid:b", "presence": {"availability": "BusyIdle"}}]});
        assert_eq!(
            presence_rows(&pushed),
            vec![("8:orgid:a".to_owned(), Presence::Online), ("8:orgid:b".to_owned(), Presence::Busy)]
        );
        let request = presence_subscription(
            "https://x.trouter.teams.microsoft.com:3443/v4/f/k/unifiedPresenceService",
            &["8:orgid:a".to_owned()],
        );
        assert_eq!(request["subscriptionsToAdd"][0], json!({"mri": "8:orgid:a", "source": "ups"}));
        assert_eq!(request["shouldPurgePreviousSubscriptions"], false);
    }

    #[test]
    fn a_presence_subscription_carries_the_headers_unified_presence_demands() {
        let headers = presence_subscription_headers("reg-1", "cor-1");
        let names: Vec<&str> = headers.iter().map(|(n, _)| *n).collect();
        for needed in ["x-ms-client-user-agent", "x-ms-client-version", "x-ms-correlation-id"] {
            assert!(names.contains(&needed), "{needed}");
        }
        assert!(headers.contains(&("x-ms-endpoint-id", "reg-1".to_owned())));
        assert!(headers.contains(&("x-ms-correlation-id", "cor-1".to_owned())));
    }

    #[test]
    fn client_ids_are_stable_digits() {
        let id = client_message_id("65f0a1b2c3d4e5f6a7b8c9d0");
        assert!(id.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(id, client_message_id("65f0a1b2c3d4e5f6a7b8c9d0"));
        assert_eq!(thread_target("19:c@thread.tacv2", Some("19:c@thread.tacv2/10")), "19:c@thread.tacv2;messageid=10");
        assert_eq!(thread_target("19:c@thread.v2", None), "19:c@thread.v2");
    }

    #[test]
    fn a_control_typing_push_is_detected_with_its_room_and_typist() {
        let resource = json!({
            "messagetype": "Control/Typing",
            "from": "https://x/v1/users/ME/contacts/8:orgid:ada",
            "imdisplayname": "Ada",
            "conversationLink": "https://x/v1/users/ME/conversations/19:c@thread.v2"
        });
        let f = typing("NewMessage", &resource).expect("typing");
        assert_eq!(f.rid, "19:c@thread.v2");
        assert_eq!(f.from_mri, "8:orgid:ada");
        assert_eq!(f.display.as_deref(), Some("Ada"));
        assert!(f.active);
        let mut clear = resource.clone();
        clear["messagetype"] = json!("Control/ClearTyping");
        assert!(!typing("NewMessage", &clear).unwrap().active);
        // An ordinary message is not typing.
        let mut msg = resource.clone();
        msg["messagetype"] = json!("RichText/Html");
        assert!(typing("NewMessage", &msg).is_none());
        // Only NewMessage carries typing.
        assert!(typing("MessageUpdate", &resource).is_none());
    }

    #[test]
    fn read_positions_are_each_members_last_read_arrival() {
        let body = json!({"id": "19:c@thread.v2", "consumptionhorizons": [
            {"id": "8:orgid:a", "consumptionhorizon": "1793586249089;1793586249674;1793586249033"},
            {"id": "8:orgid:b", "consumptionhorizon": "0;0;0"},
            {"id": "8:orgid:c"}]});
        assert_eq!(read_positions(&body), [("8:orgid:a".to_owned(), 1793586249089)]);
        assert!(read_positions(&json!({"consumptionhorizons": []})).is_empty());
    }
}
