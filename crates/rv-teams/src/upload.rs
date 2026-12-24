//! Storing a file in a room's folder on OneDrive or SharePoint: never over a
//! file already there, in one request when small, else through an upload
//! session, whose pieces resume where Microsoft says they stopped.

use std::time::Duration;

use reqwest::Method;
use serde_json::{Value, json};

use crate::auth::{GRAPH, refusal};
use crate::client;
use crate::service::{Service, encode_segment};
use rv_provider::rest::RestError;

/// Graph's documented ceiling for one plain upload is 250 MB, but Microsoft
/// asks for a session above 4 MiB.
const PLAIN_MAX: usize = 4 << 20;
/// A session's pieces are multiples of 320 KiB.
const PIECE: usize = 16 * 320 * 1024;
const PIECE_WAIT: Duration = Duration::from_secs(300);
const PIECE_TRIES: u32 = 5;
const NAMES: u32 = 50;
const REFUSED: [char; 9] = ['"', '*', ':', '<', '>', '?', '/', '\\', '|'];

/// `name` as OneDrive and SharePoint accept it.
pub fn stored_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if REFUSED.contains(&c) || c.is_control() { '_' } else { c }).collect();
    let clean = clean.trim().trim_end_matches('.').trim_end().replace("_vti_", "_vti-");
    let stem = clean.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    let reserved = device
        || clean.is_empty()
        || clean.starts_with("~$")
        || [".lock", "desktop.ini"].iter().any(|r| clean.eq_ignore_ascii_case(r));
    if reserved { format!("_{clean}") } else { clean }
}

/// `report.pdf`, then `report 1.pdf`, `report 2.pdf`, as Graph's own rename does.
fn numbered(name: &str, n: u32) -> String {
    match (n, name.rsplit_once('.')) {
        (0, _) => name.to_owned(),
        (n, Some((stem, ext))) if !stem.is_empty() => format!("{stem} {n}.{ext}"),
        _ => format!("{name} {n}"),
    }
}

/// Where Microsoft wants the next piece to start.
fn next_start(body: &Value) -> Option<usize> {
    body["nextExpectedRanges"].as_array()?.first()?.as_str()?.split('-').next()?.parse().ok()
}

fn upload_refusal(status: u16, retry_after: Option<u64>) -> RestError {
    RestError { retry_after, ..refusal(&format!("graph_upload_{status}"), status) }
}

fn item_id(item: &Value) -> Option<String> {
    item.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()).map(str::to_owned)
}

enum Piece {
    Next(usize),
    Done(String),
}

impl Service {
    /// Stores `bytes` as a new file of `folder`; answers its item id.
    pub(crate) async fn store(
        &self,
        drive: &str,
        folder: &str,
        name: &str,
        mime: &str,
        bytes: &[u8],
    ) -> Result<String, RestError> {
        let name = stored_name(name);
        if bytes.len() > PLAIN_MAX {
            return self.store_in_pieces(drive, folder, &name, bytes).await;
        }
        let put = self.graph_url(&format!(
            "drives/{drive}/items/{folder}:/{}:/content?@microsoft.graph.conflictBehavior=rename",
            encode_segment(&name)
        ));
        let response = self
            .with_bearer(GRAPH, |http| {
                http.put(&put).header("content-type", mime).timeout(PIECE_WAIT).body(bytes.to_vec())
            })
            .await?;
        let status = response.status().as_u16();
        let retry_after = crate::auth::retry_after(response.headers());
        let item: Value = response.json().await.unwrap_or(Value::Null);
        if status >= 300 {
            return Err(upload_refusal(status, retry_after));
        }
        item_id(&item).ok_or_else(|| refusal("teams_upload_no_id", status.max(200)))
    }

    /// A session's own `rename` is reported ignored, so the free name is found
    /// here and asked for with `fail`: whichever step meets a taken name, the
    /// next one is tried.
    async fn store_in_pieces(&self, drive: &str, folder: &str, name: &str, bytes: &[u8]) -> Result<String, RestError> {
        for n in 0..NAMES {
            let path = format!("drives/{drive}/items/{folder}:/{}", encode_segment(&numbered(name, n)));
            match self.graph_json(&self.graph_url(&format!("{path}?$select=id"))).await {
                Ok(_) => continue,
                Err(e) if e.status == 404 => {}
                Err(e) => return Err(e),
            }
            match self.store_named(&path, bytes).await {
                Err(e) if e.status == 409 => continue,
                other => return other,
            }
        }
        Err(upload_refusal(409, None))
    }

    async fn store_named(&self, path: &str, bytes: &[u8]) -> Result<String, RestError> {
        let create = self.graph_url(&format!("{path}:/createUploadSession"));
        let body = json!({ "item": { "@microsoft.graph.conflictBehavior": "fail" } });
        let response = self.with_bearer(GRAPH, |http| http.post(&create).json(&body)).await?;
        let status = response.status().as_u16();
        let retry_after = crate::auth::retry_after(response.headers());
        let session: Value = response.json().await.unwrap_or(Value::Null);
        if status >= 300 {
            return Err(upload_refusal(status, retry_after));
        }
        let target = session["uploadUrl"].as_str().ok_or_else(|| refusal("teams_upload_session", status))?;
        let (mut start, mut failed) = (0, 0);
        loop {
            match self.put_piece(target, start, bytes).await {
                Ok(Piece::Done(id)) => return Ok(id),
                Ok(Piece::Next(next)) if next > start && next < bytes.len() => {
                    start = next;
                    failed = 0;
                }
                Ok(Piece::Next(_)) => return Err(refusal("teams_upload_no_id", 200)),
                Err(e) if failed < PIECE_TRIES && (e.status == 0 || e.status == 429 || e.status >= 500) => {
                    let wait = e.retry_after.unwrap_or(1 << failed).min(60);
                    failed += 1;
                    tokio::time::sleep(Duration::from_secs(wait)).await;
                    start = self.resumed(target).await.filter(|at| *at < bytes.len()).unwrap_or(start);
                }
                Err(e) => {
                    let _ = self.http.request(Method::DELETE, target).send().await;
                    return Err(e);
                }
            }
        }
    }

    /// One piece, on the session's own pre-signed address: no bearer goes there.
    async fn put_piece(&self, target: &str, start: usize, bytes: &[u8]) -> Result<Piece, RestError> {
        let end = (start + PIECE).min(bytes.len());
        let response = self
            .http
            .put(target)
            .timeout(PIECE_WAIT)
            .header("content-range", format!("bytes {start}-{}/{}", end - 1, bytes.len()))
            .body(bytes[start..end].to_vec())
            .send()
            .await
            .map_err(|e| RestError::network(format!("teams upload: {}", e.without_url())))?;
        let status = response.status().as_u16();
        let retry_after = crate::auth::retry_after(response.headers());
        let body: Value = response.json().await.unwrap_or(Value::Null);
        match status {
            202 => Ok(Piece::Next(next_start(&body).unwrap_or(end))),
            200 | 201 => item_id(&body).map(Piece::Done).ok_or_else(|| refusal("teams_upload_no_id", status)),
            _ => Err(upload_refusal(status, retry_after)),
        }
    }

    async fn resumed(&self, target: &str) -> Option<usize> {
        next_start(&client::execute(self.http.get(target)).await.ok()?.body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_onedrive_refuses_is_cleaned() {
        assert_eq!(stored_name("Meeting 10:30?.png"), "Meeting 10_30_.png");
        assert_eq!(stored_name("  a/b\\c.txt. "), "a_b_c.txt");
        assert_eq!(stored_name("con.txt"), "_con.txt");
        assert_eq!(stored_name("COM1"), "_COM1");
        assert_eq!(stored_name("~$draft.docx"), "_~$draft.docx");
        assert_eq!(stored_name("..."), "_");
        assert_eq!(stored_name("console.log"), "console.log");
        assert_eq!(stored_name("été 2026.pdf"), "été 2026.pdf");
    }

    #[test]
    fn a_taken_name_is_numbered_before_its_extension() {
        assert_eq!(numbered("report.pdf", 0), "report.pdf");
        assert_eq!(numbered("report.pdf", 2), "report 2.pdf");
        assert_eq!(numbered("Makefile", 1), "Makefile 1");
        assert_eq!(numbered(".env", 1), ".env 1");
    }
}
