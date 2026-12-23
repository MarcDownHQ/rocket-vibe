//! Microsoft Teams: an account signed in with a device code (`auth`), its
//! service calls (`client`), translation and the Trouter live connection.
pub mod auth;
pub mod calling;
pub mod cards;
pub mod client;
pub mod compose;
pub mod datachannel;
pub mod entities;
pub mod frames;
mod html;
mod kinds;
pub mod live;
pub mod marks;
pub mod media;
pub mod notes;
pub mod previews;
pub mod sdp;
pub mod service;
pub mod translate;
mod upload;

pub use auth::{SESSION_REJECTED, Session, TeamsAccount};
