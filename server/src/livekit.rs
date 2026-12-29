//! Tokens and rooms on the LiveKit server that carries call media.

use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use jsonwebtoken::{EncodingKey, Header, encode};
use serde::Serialize;
use tether_proto::{credential_identity, parse_credential_identity};

use crate::{
    config::LivekitConfig,
    ds::DeviceRef,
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
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    room_list: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    room_admin: bool,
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

fn sign(
    config: &LivekitConfig,
    identity: &str,
    name: Option<&str>,
    video: VideoGrant,
    ttl: u64,
) -> anyhow::Result<String> {
    let claims = Claims {
        iss: config.api_key.clone(),
        sub: identity.to_owned(),
        nbf: now().saturating_sub(10),
        exp: now() + ttl,
        name: name.map(str::to_owned),
        video,
    };
    Ok(encode(&Header::default(), &claims, &EncodingKey::from_secret(config.api_secret.as_bytes()))?)
}

/// How long a token is good for joining with. The apps get one right before
/// each try, and LiveKit hands those in the room newer ones to come back with;
/// so somebody taken out of a conversation can't come back for long either.
const JOIN_WITHIN: u64 = 10 * 60;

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
    Ok(sign(config, identity, Some(name), video, JOIN_WITHIN)?)
}

/// Ask LiveKit's API for something.
async fn ask(
    http: &reqwest::Client,
    config: &LivekitConfig,
    method: &str,
    grant: VideoGrant,
    body: serde_json::Value,
) -> anyhow::Result<reqwest::Response> {
    let token = sign(config, "tether-server", None, grant, 60)?;
    let url = format!("{}/twirp/livekit.RoomService/{method}", config.api_url.trim_end_matches('/'));
    let response = http.post(url).bearer_auth(token).json(&body).send().await?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        anyhow::bail!("LiveKit {method} failed: {status} {body}");
    }
    Ok(response)
}

/// Create the room if it isn't there yet (LiveKit runs with `auto_create: false`).
pub async fn ensure_room(http: &reqwest::Client, config: &LivekitConfig, room: &str) -> AppResult<()> {
    let body = serde_json::json!({ "name": room, "emptyTimeout": 300, "departureTimeout": 20 });
    ask(http, config, "CreateRoom", VideoGrant { room_create: true, ..Default::default() }, body).await?;
    Ok(())
}

/// What the room of a call is called.
pub fn room_name(group_id: &str, call_id: &str) -> String {
    format!("tether-{group_id}-{call_id}")
}

/// Put devices out of the calls of conversations they aren't in any more.
pub async fn put_out(http: &reqwest::Client, config: &LivekitConfig, gone: &[(String, DeviceRef)]) -> AppResult<()> {
    let rooms = live_rooms(http, config, "tether-").await?;
    for (group_id, device) in gone {
        for room in rooms.iter().filter(|room| room.starts_with(&room_name(group_id, ""))) {
            let grant = VideoGrant { room: Some(room.clone()), room_admin: true, ..Default::default() };
            let identity = credential_identity(&device.user_id, &device.device_id);
            let body = serde_json::json!({ "room": room, "identity": identity });
            // Mostly they weren't in it.
            if ask(http, config, "RemoveParticipant", grant, body).await.is_ok() {
                tracing::info!("put a device out of a call: it isn't in the conversation any more");
            }
        }
    }
    Ok(())
}

/// LiveKit writes 64-bit numbers as strings.
fn number(value: Option<&serde_json::Value>) -> Option<u64> {
    value.and_then(|value| value.as_u64().or_else(|| value.as_str().and_then(|text| text.parse().ok())))
}

/// Rooms whose names start with `prefix` that are in use: someone is in, or
/// the room is under half a minute old (whoever made it is still joining).
/// Oldest first: that's the call people are most likely in.
pub async fn live_rooms(http: &reqwest::Client, config: &LivekitConfig, prefix: &str) -> AppResult<Vec<String>> {
    let grant = VideoGrant { room_list: true, ..Default::default() };
    let response = ask(http, config, "ListRooms", grant, serde_json::json!({})).await?;
    let body: serde_json::Value = response.json().await.map_err(AppError::internal)?;
    let mut rooms: Vec<(u64, String)> = body["rooms"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|room| {
            let name = room["name"].as_str()?;
            let people = number(room.get("num_participants").or(room.get("numParticipants"))).unwrap_or(0);
            let created = number(room.get("creation_time").or(room.get("creationTime"))).unwrap_or(0);
            (name.starts_with(prefix) && (people > 0 || now().saturating_sub(created) < 30))
                .then(|| (created, name.to_owned()))
        })
        .collect();
    rooms.sort();
    Ok(rooms.into_iter().map(|(_, name)| name).collect())
}

/// Who's in which call. Everybody who could join one asks every few seconds,
/// and LiveKit isn't asked again for each of them.
#[derive(Clone, Default)]
pub struct Calls(Arc<Mutex<HashMap<String, There>>>);

struct There {
    asked: Instant,
    people: Vec<String>,
}

impl Calls {
    const NEW_FOR: Duration = Duration::from_secs(2);

    /// The user ids of whoever is in a room, the first one in at the front.
    pub async fn people(&self, http: &reqwest::Client, config: &LivekitConfig, room: &str) -> AppResult<Vec<String>> {
        {
            let mut known = self.0.lock().unwrap();
            known.retain(|_, there| there.asked.elapsed() < Self::NEW_FOR);
            if let Some(there) = known.get(room) {
                return Ok(there.people.clone());
            }
        }
        let people = people_in(http, config, room).await?;
        self.0.lock().unwrap().insert(room.to_owned(), There { asked: Instant::now(), people: people.clone() });
        Ok(people)
    }
}

async fn people_in(http: &reqwest::Client, config: &LivekitConfig, room: &str) -> AppResult<Vec<String>> {
    let grant = VideoGrant { room: Some(room.to_owned()), room_admin: true, ..Default::default() };
    let response = ask(http, config, "ListParticipants", grant, serde_json::json!({ "room": room })).await?;
    let body: serde_json::Value = response.json().await.map_err(AppError::internal)?;
    let mut people: Vec<(u64, String)> = body["participants"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|one| one["state"].as_str() != Some("DISCONNECTED"))
        .filter_map(|one| {
            let (user_id, _) = parse_credential_identity(one["identity"].as_str()?.as_bytes())?;
            Some((number(one.get("joined_at").or(one.get("joinedAt"))).unwrap_or(0), user_id))
        })
        .collect();
    people.sort();
    // Somebody can be there with two devices.
    let mut seen = HashSet::new();
    Ok(people.into_iter().map(|(_, user_id)| user_id).filter(|user_id| seen.insert(user_id.clone())).collect())
}
