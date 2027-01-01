//! The chat service's URLs and the HTTP calls the sync makes.

use std::time::Duration;

use reqwest::Method;
use serde_json::Value;

use super::auth::{refusal, retry_after};
use rv_provider::rest::RestError;

/// A path under a service base, its opaque segments (conversation ids) percent-encoded.
pub fn service_url(base: &str, segments: &[&str], query: &str) -> Result<url::Url, RestError> {
    let mut url = url::Url::parse(base).map_err(|_| refusal("route", 0))?;
    url.path_segments_mut().map_err(|_| refusal("route", 0))?.pop_if_empty().extend(segments);
    if !query.is_empty() {
        url.set_query(Some(query));
    }
    Ok(url)
}

/// What a call answered: its status and body (Null when empty or not JSON).
pub struct Answer {
    pub status: u16,
    pub body: Value,
    pub location: Option<String>,
}

pub fn http() -> reqwest::Client {
    http_builder().build().expect("Teams HTTP client")
}

pub(crate) fn http_builder() -> reqwest::ClientBuilder {
    rv_provider::tls::ensure_provider();
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(30))
}

/// For a file's bytes, however long they take: only a silence ends them.
pub fn transfers() -> reqwest::Client {
    rv_provider::tls::ensure_provider();
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .expect("Teams HTTP client")
}

/// One call with the given header; a status of 400 or more is an error.
pub async fn call(
    http: &reqwest::Client,
    method: Method,
    url: url::Url,
    header: (&str, &str),
    body: Option<&Value>,
) -> Result<Answer, RestError> {
    let empty_delete = method == Method::DELETE && body.is_none();
    let mut request = http.request(method, url).header(header.0, header.1);
    if let Some(body) = body {
        request = request.json(body);
    } else if empty_delete {
        request = request.header(reqwest::header::CONTENT_LENGTH, "0");
    }
    execute(request).await
}

const PACED_TRIES: u32 = 3;
const PACED_WAIT: u64 = 5;

/// Sends a request. A read, or a write that leaves the same state sent twice,
/// waits out a throttling Microsoft says is short; a POST never does: its
/// caller keeps the message.
pub(crate) async fn send(request: reqwest::RequestBuilder) -> Result<reqwest::Response, RestError> {
    let (http, request) = request.build_split();
    let net = |e: reqwest::Error| RestError::network(e.to_string());
    let mut request = request.map_err(net)?;
    let repeatable = [Method::GET, Method::PUT, Method::DELETE].contains(request.method());
    let mut tries = 0;
    loop {
        let again = (repeatable && tries < PACED_TRIES).then(|| request.try_clone()).flatten();
        let response = http.execute(request).await.map_err(net)?;
        let wait = retry_after(response.headers());
        let throttled = response.status().as_u16() == 429 || (response.status().as_u16() == 503 && wait.is_some());
        match (again, wait.unwrap_or(1)) {
            (Some(next), wait) if throttled && wait <= PACED_WAIT => {
                tokio::time::sleep(Duration::from_secs(wait)).await;
                request = next;
                tries += 1;
            }
            _ => return Ok(response),
        }
    }
}

pub(crate) async fn execute(request: reqwest::RequestBuilder) -> Result<Answer, RestError> {
    answer(send(request).await?).await
}

/// Reads a response. A redirect is never followed, so it did not do what was asked.
pub(crate) async fn answer(response: reqwest::Response) -> Result<Answer, RestError> {
    let status = response.status().as_u16();
    let retry_after = retry_after(response.headers());
    let location = response.headers().get(reqwest::header::LOCATION).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let bytes = response.bytes().await.map_err(|e| RestError::network(e.to_string()))?;
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if status >= 300 {
        return Err(RestError { retry_after, ..refusal(&format!("http_{status}"), status) });
    }
    Ok(Answer { status, body, location })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conversation_ids_are_encoded_as_segments() {
        let url = service_url(
            "https://teams.microsoft.com/api/chatsvc/fr/v1",
            &["users", "ME", "conversations", "19:a/b@thread.v2", "messages"],
            "pageSize=50",
        )
        .unwrap();
        assert_eq!(
            url.as_str(),
            "https://teams.microsoft.com/api/chatsvc/fr/v1/users/ME/conversations/19:a%2Fb@thread.v2/messages?pageSize=50"
        );
    }
}
