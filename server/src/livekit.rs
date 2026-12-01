//! Tokens and rooms on the LiveKit server that carries call media.

use std::time::{SystemTime, UNIX_EPOCH};

use jsonwebtoken::{EncodingKey, Header, encode};
use serde::Serialize;

use crate::{
    config::LivekitConfig,
    error::{AppError, AppResult},
};

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct VideoGrant {
    #[serde(skip_serializing_if = "Option::is_none")]
    room: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    room_join: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    room_create: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_publish: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_subscribe: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    can_publish_data: Option<bool>,
}

#[derive(Serialize)]
struct Claims {
    iss: String,
    sub: String,
    nbf: u64,
    exp: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    video: VideoGrant,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default()
}

fn sign(config: &LivekitConfig, identity: &str, name: Option<&str>, video: VideoGrant, ttl: u64) -> AppResult<String> {
    let claims = Claims {
        iss: config.api_key.clone(),
        sub: identity.to_owned(),
        nbf: now().saturating_sub(10),
        exp: now() + ttl,
        name: name.map(str::to_owned),
        video,
    };
    encode(&Header::default(), &claims, &EncodingKey::from_secret(config.api_secret.as_bytes()))
        .map_err(AppError::internal)
}

/// A token that lets one device join one room.
pub fn join_token(config: &LivekitConfig, room: &str, identity: &str, name: &str) -> AppResult<String> {
    let video = VideoGrant {
        room: Some(room.to_owned()),
        room_join: true,
        can_publish: Some(true),
        can_subscribe: Some(true),
        can_publish_data: Some(true),
        ..Default::default()
    };
    sign(config, identity, Some(name), video, 3600)
}

/// Create the room if it isn't there yet (LiveKit runs with `auto_create: false`).
pub async fn ensure_room(http: &reqwest::Client, config: &LivekitConfig, room: &str) -> AppResult<()> {
    let token = sign(
        config,
        "tether-server",
        None,
        VideoGrant { room_create: true, ..Default::default() },
        60,
    )?;
    let url = format!("{}/twirp/livekit.RoomService/CreateRoom", config.api_url.trim_end_matches('/'));
    let response = http
        .post(url)
        .bearer_auth(token)
        .json(&serde_json::json!({ "name": room, "emptyTimeout": 300, "departureTimeout": 20 }))
        .send()
        .await
        .map_err(AppError::internal)?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(AppError::internal(format!("LiveKit CreateRoom failed: {status} {body}")));
    }
    Ok(())
}
