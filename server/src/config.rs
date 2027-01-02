//! The server's settings, read from a TOML file.

use std::{net::SocketAddr, path::PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Where to listen. Keep it on loopback behind a tunnel or reverse proxy.
    #[serde(default = "default_listen")]
    pub listen: SocketAddr,
    /// Holds `tether.db` and the `blobs/` folder.
    pub data_dir: PathBuf,
    /// Take the client's address from the `CF-Connecting-IP` header (set by
    /// Cloudflare). Only turn this on when the server is reachable through
    /// Cloudflare alone.
    #[serde(default)]
    pub trust_cloudflare_ip: bool,
    /// Take it from the `X-Forwarded-For` header instead. Only turn this on
    /// when the server is reachable through a reverse proxy alone.
    #[serde(default)]
    pub trust_proxy: bool,
    #[serde(default)]
    pub signup: SignupConfig,
    #[serde(default)]
    pub quota: QuotaConfig,
    /// Without this, calls are turned off.
    pub livekit: Option<LivekitConfig>,
    #[serde(default)]
    pub push: PushConfig,
    #[serde(default)]
    pub updates: UpdatesConfig,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatesConfig {
    /// The GitHub repository ("owner/name") whose newest release the apps
    /// are told about. Without it, apps hear of no updates.
    pub github_repo: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushConfig {
    /// A Firebase service account key (JSON) for waking Android phones.
    /// Without it, Android only hears about messages while Tether is open.
    pub fcm_credentials: Option<PathBuf>,
    /// For notifications and calls on iPhones.
    pub apns: Option<ApnsConfig>,
    /// The Tether server that wakes the phones this one has no keys for, such
    /// as `https://t.3500000.xyz` for the apps in the stores.
    pub through: Option<String>,
    /// Wake phones for other servers.
    #[serde(default)]
    pub pass_on: bool,
    /// How long a message is kept quiet on a phone while its owner is using
    /// another device, before the phone announces it after all.
    #[serde(default = "hold_seconds")]
    pub hold_seconds: u64,
    /// How long a phone with a live connection has to take a message before
    /// it's pushed after all.
    #[serde(default = "taken_seconds")]
    pub taken_seconds: u64,
}

fn hold_seconds() -> u64 {
    60
}

fn taken_seconds() -> u64 {
    10
}

impl Default for PushConfig {
    fn default() -> Self {
        Self {
            fcm_credentials: None,
            apns: None,
            through: None,
            pass_on: false,
            hold_seconds: hold_seconds(),
            taken_seconds: taken_seconds(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApnsConfig {
    /// The APNs key from Apple (AuthKey_….p8).
    pub key: PathBuf,
    pub key_id: String,
    pub team_id: String,
    /// The app's bundle id.
    pub topic: String,
    #[serde(default = "apns_url")]
    pub url: String,
}

fn apns_url() -> String {
    "https://api.push.apple.com".into()
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SignupConfig {
    /// Need an invite code to sign up. `tether-server admin signups` overrides this.
    #[serde(default)]
    pub invite_only: bool,
    /// Accounts one address may create per day.
    #[serde(default = "default_per_ip_per_day")]
    pub per_ip_per_day: u32,
    /// Accounts everyone together may create in an hour: a wave of sign-ups
    /// from many addresses stops here.
    #[serde(default = "default_per_hour")]
    pub per_hour: u32,
    /// New people (no conversation together yet) an account may reach per day...
    #[serde(default = "default_new_people_per_day")]
    pub new_people_per_day: u32,
    /// ...and in its first day.
    #[serde(default = "default_new_people_first_day")]
    pub new_people_first_day: u32,
}

impl Default for SignupConfig {
    fn default() -> Self {
        Self {
            invite_only: false,
            per_ip_per_day: default_per_ip_per_day(),
            per_hour: default_per_hour(),
            new_people_per_day: default_new_people_per_day(),
            new_people_first_day: default_new_people_first_day(),
        }
    }
}

fn default_per_hour() -> u32 {
    30
}

fn default_new_people_per_day() -> u32 {
    50
}

fn default_new_people_first_day() -> u32 {
    10
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QuotaConfig {
    /// Attachment bytes one account may keep on the server.
    #[serde(default = "default_storage_bytes")]
    pub storage_bytes: u64,
    /// Attachments are deleted after this many days.
    #[serde(default = "default_blob_days")]
    pub blob_days: u32,
    /// Inbox items one device may have waiting before new ones are refused.
    #[serde(default = "default_inbox_items")]
    pub inbox_items: u32,
}

impl Default for QuotaConfig {
    fn default() -> Self {
        Self {
            storage_bytes: default_storage_bytes(),
            blob_days: default_blob_days(),
            inbox_items: default_inbox_items(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LivekitConfig {
    /// The address clients connect to, such as `wss://l.example.com`.
    pub ws_url: String,
    /// The address this server reaches LiveKit's API at, such as `http://127.0.0.1:7880`.
    pub api_url: String,
    pub api_key: String,
    pub api_secret: String,
    /// How long someone taken out of a conversation has to be put back in
    /// before they're put out of its calls.
    #[serde(default = "back_seconds")]
    pub back_seconds: u64,
}

fn back_seconds() -> u64 {
    20
}

fn default_listen() -> SocketAddr {
    "127.0.0.1:8095".parse().expect("valid address")
}

fn default_per_ip_per_day() -> u32 {
    5
}

fn default_storage_bytes() -> u64 {
    2 * 1024 * 1024 * 1024
}

fn default_blob_days() -> u32 {
    30
}

fn default_inbox_items() -> u32 {
    50_000
}

impl Config {
    pub fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| anyhow::anyhow!("could not read {}: {error}", path.display()))?;
        Ok(toml::from_str(&text)?)
    }
}
