//! Third-party images of image cards and sticker shelves, fetched by the
//! server under the link-preview network rules. A message id or a shelf entry
//! names the image, never a URL, so this is not an open proxy.
use crate::{
    App, auth,
    delivery::{ReadProof, Scope},
    error::{Error, Result},
};
use axum::{
    body::Bytes,
    http::{StatusCode, header},
    response::Response,
};
use rv_link_preview as network;
use rv_protocol::social::{SocialCard, public_image};
use sqlx::types::Json;
use std::{
    collections::HashMap,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::Semaphore;

const CACHE_BYTES: usize = 32 * 1024 * 1024;
const KEPT: Duration = Duration::from_secs(60 * 60);
const REFUSED: Duration = Duration::from_secs(5 * 60);

#[derive(Clone)]
struct Image {
    bytes: Bytes,
    media_type: &'static str,
}
struct Entry {
    image: Option<Image>,
    until: Instant,
}
static CACHE: LazyLock<Mutex<HashMap<String, Entry>>> = LazyLock::new(Default::default);
static FETCHES: Semaphore = Semaphore::const_new(4);

fn cached(url: &str) -> Option<Option<Image>> {
    let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache
        .get(url)
        .filter(|entry| entry.until > Instant::now())
        .map(|entry| entry.image.clone())
}
fn remember(url: &str, image: Option<Image>) {
    let now = Instant::now();
    let until = now + if image.is_some() { KEPT } else { REFUSED };
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|_, entry| entry.until > now);
    cache.insert(url.to_owned(), Entry { image, until });
    let size = |cache: &HashMap<String, Entry>| -> usize {
        cache
            .values()
            .filter_map(|entry| entry.image.as_ref())
            .map(|image| image.bytes.len())
            .sum()
    };
    while size(&cache) > CACHE_BYTES {
        let Some(oldest) = cache
            .iter()
            .min_by_key(|(_, entry)| entry.until)
            .map(|(key, _)| key.clone())
        else {
            break;
        };
        cache.remove(&oldest);
    }
}
fn unavailable() -> Error {
    Error::new(StatusCode::BAD_GATEWAY, "image_unavailable")
}
async fn fetched(url: &str) -> Result<Image> {
    if let Some(known) = cached(url) {
        return known.ok_or_else(unavailable);
    }
    let _slot = FETCHES.acquire().await.map_err(|_| Error::internal())?;
    if let Some(known) = cached(url) {
        return known.ok_or_else(unavailable);
    }
    match network::image(url, "Vibez-CardImage/1").await {
        Ok(image) => {
            let image = Image {
                bytes: image.bytes.into(),
                media_type: image.media_type,
            };
            remember(url, Some(image.clone()));
            Ok(image)
        }
        Err(failure) => {
            if !failure.retry() {
                remember(url, None);
            }
            Err(unavailable())
        }
    }
}
fn finish(mut response: Response) -> Response {
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, "no-store".parse().unwrap());
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; sandbox".parse().unwrap(),
    );
    response
}
async fn card_url(
    executor: impl sqlx::PgExecutor<'_>,
    message: &str,
    room: &str,
) -> Result<String> {
    let social: Option<Option<Json<SocialCard>>> = sqlx::query_scalar(
        "SELECT social FROM messages WHERE id=$1 AND room_id=$2 AND NOT deleted FOR SHARE",
    )
    .bind(message)
    .bind(room)
    .fetch_optional(executor)
    .await?;
    match social.flatten().map(|card| card.0) {
        Some(SocialCard::Image { url, .. }) if public_image(&url) => Ok(url),
        _ => Err(Error::missing()),
    }
}

/// The image of the image card `message`, for a member of its room.
pub(crate) async fn card_response(
    app: &App,
    account: &auth::Account,
    hash: &str,
    message: &str,
) -> Result<Response> {
    if !auth::identifier(message) {
        return Err(Error::missing());
    }
    let room:Option<String> = sqlx::query_scalar("SELECT m.room_id FROM messages m JOIN members a ON a.room_id=m.room_id AND a.user_id=$2 WHERE m.id=$1 AND NOT m.deleted")
        .bind(message).bind(&account.id).fetch_optional(&app.pool).await?;
    let room = room.ok_or_else(Error::missing)?;
    let proof = ReadProof::capture(app, account, Scope::Room(&room)).await?;
    let url = card_url(&app.pool, message, &room).await?;
    let image = fetched(&url).await?;
    let mut lease = proof
        .lock(app, hash, std::slice::from_ref(&room), None)
        .await?;
    if card_url(&mut *lease, message, &room).await? != url {
        return Err(Error::missing());
    }
    Ok(finish(crate::delivery::leased_bytes(
        image.bytes,
        lease,
        image.media_type,
    )))
}

/// The image of the sticker `id` on the account's own shelf.
pub(crate) async fn sticker_response(
    app: &App,
    account: &auth::Account,
    id: &str,
) -> Result<Response> {
    if !auth::identifier(id) {
        return Err(Error::missing());
    }
    let url: Option<String> =
        sqlx::query_scalar("SELECT url FROM sticker_shelf WHERE id=$1 AND user_id=$2")
            .bind(id)
            .bind(&account.id)
            .fetch_optional(&app.pool)
            .await?;
    let url = url
        .filter(|url| public_image(url))
        .ok_or_else(Error::missing)?;
    let image = fetched(&url).await?;
    let mut response = Response::new(axum::body::Body::from(image.bytes));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, image.media_type.parse().unwrap());
    Ok(finish(response))
}

#[cfg(test)]
mod tests;
