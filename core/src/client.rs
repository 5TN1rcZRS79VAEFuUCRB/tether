//! The client: one signed-in device.

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use ed25519_dalek::SigningKey;
use openmls::prelude::{tls_codec::Serialize as _, *};
use openmls_basic_credential::SignatureKeyPair;
use openmls_rust_crypto::RustCrypto;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use tether_proto::{
    self as proto, KeyPackageCount, LinkApproval, LinkComplete, LinkCreated, LinkInfo, LinkRequest, NewDevice,
    RegisterRequest, SessionResponse, UploadKeyPackages, UserInfo, cert::DeviceCertificate,
};
use tokio::sync::broadcast;

use crate::{
    api::{Api, Login},
    backup::Unsaved,
    error::{Error, Result},
    provider::Provider,
    seal::{self, LinkKey},
    server::{not_an_address, server_name, server_url},
    store::{self, AccountRow},
    todo::{self, Task},
    views::{Account, Event, Person},
};

pub(crate) const CIPHERSUITE: Ciphersuite = Ciphersuite::MLS_128_DHKEMX25519_AES128GCM_SHA256_Ed25519;

/// Key packages to keep on the server for this device.
const KEY_PACKAGE_TARGET: u32 = 60;
const KEY_PACKAGE_LOW: u32 = 20;
/// The most the server keeps.
const KEY_PACKAGE_MOST: u32 = 200;
/// How long they're good for, in seconds: as long as the device may be in
/// use. A device that's off when somebody is added to a group, or whose clock
/// is wrong, checks this much later than whoever adds them, and one for which
/// they aren't good then can't follow the group any more.
const KEY_PACKAGE_LASTS: u64 = 10 * 365 * 24 * 60 * 60;

/// Where it says how to get Tether for each kind of device.
const GET_TETHER: &str = "https://github.com/5TN1rcZRS79VAEFuUCRB/tether#get-tether";

/// Where an account lives on this device.
#[derive(Debug, Clone)]
pub struct ClientConfig {
    pub server_url: String,
    /// The folder for the encrypted database.
    pub data_dir: PathBuf,
    /// The database key, kept by the app in the platform's key store.
    pub db_key: [u8; 32],
}

impl ClientConfig {
    pub(crate) fn db_path(&self) -> PathBuf {
        self.data_dir.join("tether.db")
    }
}

/// A signed-in device. Cheap to clone; clones share everything.
#[derive(Clone)]
pub struct Client {
    pub(crate) inner: Arc<Inner>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Client").field("account", &self.inner.account).finish_non_exhaustive()
    }
}

pub(crate) struct Inner {
    /// Whoever has waited for it gets it next (the standard mutex would let
    /// a long search take it again and again).
    pub db: parking_lot::Mutex<Connection>,
    pub crypto: RustCrypto,
    pub api: Api,
    /// Fixed for the device's life, except the username (see `username`).
    pub account: Account,
    /// The account's username now: it can change.
    pub username: Mutex<String>,
    pub identity: SigningKey,
    pub signer: SignatureKeyPair,
    /// Held while changing MLS state, so sending and syncing never interleave.
    pub op: OpLock,
    pub events: broadcast::Sender<Event>,
    pub typing: Mutex<crate::signals::Typing>,
    /// When this device last looked for a newer history backup; held while
    /// sharing history.
    pub backup: tokio::sync::Mutex<Option<std::time::Instant>>,
    /// Someone is using Tether on this device right now.
    pub in_use: tokio::sync::watch::Sender<bool>,
    /// Who's in the calls of groups, by conversation, as far as asked.
    pub in_calls: Mutex<BTreeMap<String, crate::ongoing::Known>>,
    /// Somebody joined or left one of them.
    pub calls_changed: tokio::sync::Notify,
    /// This device's copies of files.
    pub kept: crate::attachments::Kept,
    /// How far this process knows the inbox was applied. Another (the
    /// iPhone's notification extension) may have gone further.
    pub applied: std::sync::atomic::AtomicU64,
    /// Something is waiting to be sent, or might go now.
    pub outbox: tokio::sync::Notify,
    /// Something has arrived, or is to be told (see todo.rs).
    pub news: tokio::sync::Notify,
    /// Messages were fetched, and names and pictures may have to be.
    pub looks: tokio::sync::Notify,
    /// Held while fetching those.
    pub looking: tokio::sync::Mutex<()>,
    /// Messages were fetched, and the history may be due (see backup.rs).
    pub history: tokio::sync::Notify,
    /// What isn't backed up yet: an `Unsaved`.
    pub unsaved: std::sync::atomic::AtomicU8,
    /// Held while uploading a waiting message's file.
    pub uploading: tokio::sync::Mutex<()>,
    /// The message whose file is being uploaded, and how many percent of it
    /// have gone.
    pub uploaded: Mutex<Option<(String, u8)>>,
    /// How many percent of the files being downloaded are here, by where
    /// they'll be kept.
    pub downloaded: Mutex<HashMap<PathBuf, u8>>,
    /// And of a new version of the app.
    pub updating: Mutex<Option<u8>>,
    /// Tests only: preview links to this computer.
    pub local_links: std::sync::atomic::AtomicBool,
}

/// What an existing device hands a new one when linking.
#[derive(Serialize, Deserialize)]
struct LinkSecrets {
    user_id: String,
    username: String,
    identity_secret: Vec<u8>,
    /// The approving device's history, for the new one to start with.
    #[serde(default)]
    history: Option<crate::history::HistoryRef>,
}

/// A new device waiting for an existing one to approve it.
pub struct PendingLink {
    config: ClientConfig,
    api: Api,
    key: LinkKey,
    link_id: String,
    /// The secret half of the short code, and this side of the password check.
    password: String,
    pake: Spake2<Ed25519Group>,
    device_name: String,
    platform: String,
}

/// The two sides of the password check behind a short link code.
const NEW_DEVICE: &[u8] = b"tether link: new device";
const EXISTING_DEVICE: &[u8] = b"tether link: existing device";

impl PendingLink {
    /// Twelve digits to type on the existing device, like `1234-5678-9012`:
    /// the link's id, then a password the server never sees.
    pub fn code(&self) -> String {
        let digits = format!("{}{}", self.link_id, self.password);
        format!("{}-{}-{}", &digits[..4], &digits[4..8], &digits[8..])
    }

    /// Wait (up to 10 minutes) for the existing device, then set up this one.
    pub async fn wait(self) -> Result<Client> {
        let path = format!("/v1/link/{}/sealed", self.link_id);
        let approval = loop {
            if let Some(approval) = self.api.get_pending::<LinkApproval>(&path).await? {
                break approval;
            }
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        };
        let mistyped = || Error::Invalid("The code was typed wrong on the other device. Start again.".into());
        let code_key = self.pake.finish(&approval.pake.ok_or_else(mistyped)?).map_err(|_| mistyped())?;
        let opened = self.key.open(&approval.sealed, Some(&code_key)).map_err(|_| mistyped())?;
        let secrets: LinkSecrets =
            serde_json::from_slice(&opened).map_err(|_| Error::Crypto("the link answer is malformed".into()))?;
        let identity_secret: [u8; 32] = secrets
            .identity_secret
            .as_slice()
            .try_into()
            .map_err(|_| Error::Crypto("the identity key is malformed".into()))?;
        let identity = SigningKey::from_bytes(&identity_secret);
        let device_key = SigningKey::generate(&mut rand::rngs::OsRng);
        let signer = signer_for(&device_key);
        let device_id = uuid::Uuid::new_v4().to_string();
        let certificate = certificate(&identity, &secrets.user_id, &device_id, signer.public());
        let session: SessionResponse = self
            .api
            .post(
                &format!("/v1/link/{}/complete", self.link_id),
                &LinkComplete {
                    user_id: secrets.user_id.clone(),
                    device_id: device_id.clone(),
                    device: NewDevice {
                        name: self.device_name.clone(),
                        platform: self.platform.clone(),
                        signature_key: signer.public().to_vec(),
                    },
                    certificate,
                },
            )
            .await?;
        let client =
            Client::finish_setup(self.config, self.api, identity, device_key, session, &secrets.username).await?;
        // The conversations so far. The account works without them, so a
        // failure here only costs the old messages.
        if let Some(history) = &secrets.history
            && let Err(error) = client.import_history(history).await
        {
            tracing::warn!("couldn't bring over the other device's history: {error}");
        }
        Ok(client)
    }
}

/// The OpenMLS signer for a device key.
pub(crate) fn signer_for(device_key: &SigningKey) -> SignatureKeyPair {
    SignatureKeyPair::from_raw(
        SignatureScheme::ED25519,
        device_key.to_bytes().to_vec(),
        device_key.verifying_key().to_bytes().to_vec(),
    )
}

pub(crate) fn certificate(identity: &SigningKey, user_id: &str, device_id: &str, signature_key: &[u8]) -> Vec<u8> {
    DeviceCertificate {
        user_id: user_id.to_owned(),
        device_id: device_id.to_owned(),
        signature_key: signature_key.to_vec(),
        issued_at: crate::now_ms(),
    }
    .sign(identity)
}

pub(crate) fn check_platform(platform: &str) -> Result<()> {
    if matches!(platform, "linux" | "windows" | "android" | "ios" | "cli") {
        Ok(())
    } else {
        Err(Error::Invalid(format!("unknown platform {platform}")))
    }
}

/// The server somebody chose, once it's clear that there is one.
pub(crate) async fn reach(config: ClientConfig) -> Result<(ClientConfig, Api)> {
    let server_url = server_url(&config.server_url).ok_or_else(not_an_address)?;
    let api = Api::new(&server_url)?;
    api.greet().await?;
    Ok((ClientConfig { server_url, ..config }, api))
}

impl Client {
    /// Create a new account, with this device as its first. Some servers want
    /// an invite code for it.
    pub async fn register(
        config: ClientConfig,
        username: &str,
        device_name: &str,
        platform: &str,
        invite_code: Option<&str>,
    ) -> Result<Self> {
        let username = username.trim().to_lowercase();
        if !proto::valid_username(&username) {
            return Err(Error::Invalid(
                "Usernames are 3 to 32 lowercase letters, digits, _ or ., starting with a letter.".into(),
            ));
        }
        check_platform(platform)?;
        if config.db_path().exists() {
            return Err(Error::Invalid("This device already has an account.".into()));
        }
        let identity = SigningKey::generate(&mut rand::rngs::OsRng);
        let device_key = SigningKey::generate(&mut rand::rngs::OsRng);
        let signer = signer_for(&device_key);
        let user_id = uuid::Uuid::new_v4().to_string();
        let device_id = uuid::Uuid::new_v4().to_string();
        let (config, api) = reach(config).await?;
        let session: SessionResponse = api
            .post(
                "/v1/register",
                &RegisterRequest {
                    username: username.clone(),
                    identity_key: identity.verifying_key().to_bytes().to_vec(),
                    device: NewDevice {
                        name: device_name.to_owned(),
                        platform: platform.to_owned(),
                        signature_key: signer.public().to_vec(),
                    },
                    device_id: device_id.clone(),
                    user_id: user_id.clone(),
                    certificate: certificate(&identity, &user_id, &device_id, signer.public()),
                    invite_code: invite_code.map(|code| code.trim().to_owned()).filter(|code| !code.is_empty()),
                },
            )
            .await?;
        Self::finish_setup(config, api, identity, device_key, session, &username).await
    }

    /// Start linking this device to an account that exists on another device.
    pub async fn begin_link(config: ClientConfig, device_name: &str, platform: &str) -> Result<PendingLink> {
        check_platform(platform)?;
        if config.db_path().exists() {
            return Err(Error::Invalid("This device already has an account.".into()));
        }
        let (config, api) = reach(config).await?;
        let key = LinkKey::generate();
        let password = format!("{:06}", rand::random::<u32>() % 1_000_000);
        let (pake, message) = Spake2::<Ed25519Group>::start_a(
            &Password::new(password.as_bytes()),
            &Identity::new(NEW_DEVICE),
            &Identity::new(EXISTING_DEVICE),
        );
        let created: LinkCreated =
            api.post("/v1/link", &LinkRequest { ephemeral_key: key.public().to_vec(), pake: Some(message) }).await?;
        if created.link_id.len() != 6 || !created.link_id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Error::Invalid("The server needs updating before devices can link.".into()));
        }
        Ok(PendingLink {
            config,
            api,
            key,
            link_id: created.link_id,
            password,
            pake,
            device_name: device_name.to_owned(),
            platform: platform.to_owned(),
        })
    }

    pub(crate) async fn finish_setup(
        config: ClientConfig,
        api: Api,
        identity: SigningKey,
        device_key: SigningKey,
        session: SessionResponse,
        username: &str,
    ) -> Result<Self> {
        let connection = store::open(&config.db_path(), &config.db_key)?;
        store::save_account(
            &connection,
            &AccountRow {
                server_url: config.server_url.clone(),
                user_id: session.user_id.clone(),
                username: username.to_owned(),
                device_id: session.device_id.clone(),
                identity_secret: identity.to_bytes().to_vec(),
                device_secret: device_key.to_bytes().to_vec(),
                session_token: Some(session.session_token.clone()),
                inbox_seq: 0,
                signed_out: false,
            },
        )?;
        let client = Self::assemble(connection, api, &config.data_dir)?;
        // The account exists now. If the keys others need to reach this
        // device don't upload (no network, a wrong clock), the next sync
        // tries again; failing here would strand an account that can't be
        // set up a second time.
        if let Err(error) = client.replenish_key_packages().await {
            tracing::warn!("couldn't upload key packages yet: {error}");
            todo::add(&client.db(), Task::KeyPackages, "", "", "")?;
        }
        Ok(client)
    }

    /// A warning to show if this device's clock is too far from the
    /// server's for encryption to keep working, judged by the newest answer.
    pub fn clock_problem(&self) -> Option<String> {
        let skew = self.api().clock_skew()?;
        (skew.abs() > crate::api::CLOCK_TOLERANCE_SECONDS).then(|| crate::error::clock_message(skew))
    }

    /// The newest release, if it's newer than `current_version` (the app's
    /// own). The server finds it; this device never contacts GitHub.
    pub async fn newer_release(&self, current_version: &str) -> Result<Option<tether_proto::Release>> {
        let release: Option<tether_proto::Release> = self.api().get("/v1/updates").await?;
        Ok(release.filter(|release| tether_proto::is_newer_version(&release.version, current_version)))
    }

    /// Ask the server the time again, so `clock_problem` notices a fixed
    /// clock even when nothing else is being sent.
    pub async fn recheck_clock(&self) {
        let _ = self.api().check_clock().await;
    }

    /// Open the account already on this device.
    pub async fn open(config: ClientConfig) -> Result<Self> {
        if !config.db_path().exists() {
            return Err(Error::NotFound("An account on this device".into()));
        }
        let connection = store::open(&config.db_path(), &config.db_key)?;
        // The account stays on the server it was created on.
        let server_url =
            store::load_account(&connection)?.ok_or_else(|| Error::NotFound("The account".into()))?.server_url;
        let api = Api::new(&server_url)?;
        let client = Self::assemble(connection, api, &config.data_dir)?;
        client.note_unfinished()?;
        Ok(client)
    }

    /// Whether this device already has an account.
    pub fn exists(config: &ClientConfig) -> bool {
        config.db_path().exists()
    }

    /// Delete what an account left on this device, once nothing has it open
    /// any more.
    pub fn erase(config: &ClientConfig) -> std::io::Result<()> {
        let gone = |result: std::io::Result<()>| match result {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            result => result,
        };
        // The database last: while it's there, so is the account.
        gone(std::fs::remove_dir_all(config.data_dir.join("attachments")))?;
        for name in ["op.lock", "tether.db-wal", "tether.db-shm", "tether.db"] {
            gone(std::fs::remove_file(config.data_dir.join(name)))?;
        }
        Ok(())
    }

    fn assemble(connection: Connection, api: Api, data_dir: &Path) -> Result<Self> {
        let row = store::load_account(&connection)?.ok_or_else(|| Error::NotFound("The account".into()))?;
        // It may have been changed on another device.
        todo::add(&connection, Task::Name, "", &row.user_id, "")?;
        let identity_secret: [u8; 32] = row
            .identity_secret
            .as_slice()
            .try_into()
            .map_err(|_| Error::Storage("the identity key is malformed".into()))?;
        let device_secret: [u8; 32] = row
            .device_secret
            .as_slice()
            .try_into()
            .map_err(|_| Error::Storage("the device key is malformed".into()))?;
        let signing_key = SigningKey::from_bytes(&device_secret);
        let signer = signer_for(&signing_key);
        api.set_token(row.session_token.clone());
        api.set_login(Login { device_id: row.device_id.clone(), signing_key });
        api.signed_out.send_replace(row.signed_out);
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            inner: Arc::new(Inner {
                db: parking_lot::Mutex::new(connection),
                crypto: RustCrypto::default(),
                api,
                username: Mutex::new(row.username.clone()),
                account: Account {
                    user_id: row.user_id,
                    username: row.username,
                    device_id: row.device_id,
                    server_url: row.server_url,
                },
                identity: SigningKey::from_bytes(&identity_secret),
                signer,
                op: OpLock::new(data_dir),
                events,
                // A username change made on another device while this one
                // couldn't hear about it shows up here at the next start.
                local_links: Default::default(),
                kept: crate::attachments::Kept::new(data_dir),
                applied: row.inbox_seq.into(),
                news: tokio::sync::Notify::new(),
                looks: tokio::sync::Notify::new(),
                looking: tokio::sync::Mutex::default(),
                history: tokio::sync::Notify::new(),
                unsaved: (Unsaved::Came as u8).into(),
                outbox: tokio::sync::Notify::new(),
                uploading: tokio::sync::Mutex::default(),
                uploaded: Mutex::default(),
                downloaded: Mutex::default(),
                updating: Mutex::default(),
                typing: Mutex::default(),
                backup: tokio::sync::Mutex::default(),
                in_use: tokio::sync::watch::Sender::new(false),
                in_calls: Mutex::default(),
                calls_changed: tokio::sync::Notify::new(),
            }),
        })
    }

    pub fn account(&self) -> Account {
        Account { username: self.username(), ..self.inner.account.clone() }
    }

    /// This account's username (which can change).
    pub fn username(&self) -> String {
        self.inner.username.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
    }

    /// What people call the server this account is on, if it isn't `usual`:
    /// the one the apps use unless told otherwise.
    pub fn other_server(&self, usual: &str) -> Option<&str> {
        let server = &self.inner.account.server_url;
        (server_url(server) != server_url(usual)).then(|| server_name(server))
    }

    /// What to send someone who isn't on Tether yet: who to write to, and where
    /// to get it. For `usual`, see [`Self::other_server`].
    pub fn invitation(&self, usual: &str) -> String {
        let name = self.username();
        let (there, last) = match self.other_server(usual) {
            Some(server) => (
                format!("{name} on the server {server}"),
                format!(" On its first page, choose \"Use Another Server\" and type {server}."),
            ),
            None => (format!("{name} there"), String::new()),
        };
        format!(
            "Write to me on Tether: I'm {there}. It's an end-to-end encrypted messenger for iPhone, Android, Windows and Linux: {GET_TETHER}{last}"
        )
    }

    /// What to do with a device that's to be linked to this account.
    pub fn how_to_link(&self, usual: &str) -> String {
        match self.other_server(usual) {
            Some(server) => format!(
                "On the new device, choose “Use Another Server” and enter {server}, then choose “I Already Have One”. \
                 Here, type the 12-digit code it shows."
            ),
            None => "On the new device, choose “I Already Have One”, then type the 12-digit code it shows.".into(),
        }
    }

    /// Listen for things that happen.
    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.inner.events.subscribe()
    }

    pub(crate) fn emit(&self, event: Event) {
        if matches!(event, Event::Message { .. } | Event::MessageChanged { .. }) {
            self.not_saved(Unsaved::Came);
        }
        let _ = self.inner.events.send(event);
    }

    pub(crate) fn db(&self) -> parking_lot::MutexGuard<'_, Connection> {
        self.inner.db.lock()
    }

    pub(crate) fn api(&self) -> &Api {
        &self.inner.api
    }

    pub(crate) fn crypto(&self) -> &RustCrypto {
        &self.inner.crypto
    }

    pub(crate) fn signer(&self) -> &SignatureKeyPair {
        &self.inner.signer
    }

    pub(crate) fn credential_with_key(&self) -> CredentialWithKey {
        let identity = proto::credential_identity(&self.inner.account.user_id, &self.inner.account.device_id);
        CredentialWithKey {
            credential: BasicCredential::new(identity.into_bytes()).into(),
            signature_key: self.inner.signer.public().into(),
        }
    }

    /// Approve a new device of this account, given the code it shows: twelve
    /// digits, or the long `tether-link:` kind older apps show.
    pub async fn approve_link(&self, code: &str) -> Result<()> {
        let code = code.trim();
        let (link_id, key, code_key, answer) = if let Some(rest) = code.strip_prefix("tether-link:") {
            let (link_id, key) =
                rest.split_once(':').ok_or_else(|| Error::Invalid("That link code is incomplete.".into()))?;
            let key: [u8; 32] = proto::b64::decode(key)
                .ok()
                .and_then(|key| key.try_into().ok())
                .ok_or_else(|| Error::Invalid("That link code is damaged.".into()))?;
            (link_id.to_owned(), key, None, None)
        } else {
            let digits: String = code.chars().filter(char::is_ascii_digit).collect();
            if digits.len() != 12 || !code.chars().all(|c| c.is_ascii_digit() || c == '-' || c.is_whitespace()) {
                return Err(Error::Invalid("A link code is 12 digits, like 1234-5678-9012.".into()));
            }
            let (link_id, password) = digits.split_at(6);
            let info: LinkInfo = self.api().get(&format!("/v1/link/{link_id}")).await?;
            let theirs = info
                .pake
                .ok_or_else(|| Error::Invalid("That link code is damaged. Start again on the new device.".into()))?;
            let (pake, answer) = Spake2::<Ed25519Group>::start_b(
                &Password::new(password.as_bytes()),
                &Identity::new(NEW_DEVICE),
                &Identity::new(EXISTING_DEVICE),
            );
            let code_key =
                pake.finish(&theirs).map_err(|_| Error::Crypto("the new device's link message is damaged".into()))?;
            let key: [u8; 32] = info
                .ephemeral_key
                .try_into()
                .map_err(|_| Error::Crypto("the new device's link key is damaged".into()))?;
            (link_id.to_owned(), key, Some(code_key), Some(answer))
        };
        // The history so far goes along; linking still works without it.
        let history = match self.upload_history().await {
            Ok(history) => Some(history),
            Err(error) => {
                tracing::warn!("couldn't pack up the history for the new device: {error}");
                None
            }
        };
        let secrets = serde_json::to_vec(&LinkSecrets {
            user_id: self.inner.account.user_id.clone(),
            username: self.username(),
            identity_secret: self.inner.identity.to_bytes().to_vec(),
            history,
        })
        .map_err(|error| Error::Invalid(error.to_string()))?;
        // The key comes from the code itself, so the server can't swap in its own.
        // A short code's key goes in too: the server, which hands over that key,
        // can't swap in its own without knowing the code.
        let sealed = seal::seal_for_link(&key, code_key.as_deref(), &secrets)?;
        self.api().post_empty(&format!("/v1/link/{link_id}/approve"), &LinkApproval { sealed, pake: answer }).await
    }

    /// Keep enough key packages on the server for others to add this device.
    pub(crate) async fn replenish_key_packages(&self) -> Result<()> {
        let count: KeyPackageCount = self.api().get("/v1/keypackages/count").await?;
        // Versions up to 0.2.51 made ones that were good for 84 days: then
        // it's as if there were none.
        let lasting: bool =
            self.db().query_row("SELECT lasting_keys FROM account WHERE id = 1", [], |row| row.get(0))?;
        let there = if lasting { count.count } else { 0 };
        let has_last_resort = lasting && count.has_last_resort;
        if there >= KEY_PACKAGE_LOW && has_last_resort {
            return Ok(());
        }
        let wanted =
            KEY_PACKAGE_TARGET.saturating_sub(there).min(KEY_PACKAGE_MOST.saturating_sub(count.count)) as usize;
        let (key_packages, last_resort) = self.change_groups(|_, provider| {
            let mut key_packages = Vec::with_capacity(wanted);
            for _ in 0..wanted {
                key_packages.push(self.new_key_package(provider, false)?);
            }
            let last_resort = (!has_last_resort).then(|| self.new_key_package(provider, true)).transpose()?;
            Ok((key_packages, last_resort))
        })?;
        self.api().post_empty("/v1/keypackages", &UploadKeyPackages { key_packages, last_resort }).await?;
        self.db().execute("UPDATE account SET lasting_keys = 1 WHERE id = 1", [])?;
        Ok(())
    }

    fn new_key_package(&self, provider: &Provider, last_resort: bool) -> Result<Vec<u8>> {
        let capabilities =
            Capabilities::new(None, Some(&[CIPHERSUITE]), Some(&[ExtensionType::LastResort]), None, None);
        // From the beginning of time, for devices whose clock is slow.
        let until = crate::now_ms() as u64 / 1000 + KEY_PACKAGE_LASTS;
        let mut builder =
            KeyPackage::builder().leaf_node_capabilities(capabilities).key_package_lifetime(Lifetime::init(0, until));
        if last_resort {
            builder = builder.mark_as_last_resort();
        }
        let bundle =
            builder.build(CIPHERSUITE, provider, self.signer(), self.credential_with_key()).map_err(Error::crypto)?;
        bundle.key_package().tls_serialize_detached().map_err(Error::crypto)
    }

    /// Look someone up on the server and remember (or re-check) their keys.
    pub async fn find_user(&self, username: &str) -> Result<Person> {
        let username = username.trim().trim_start_matches('@').to_lowercase();
        let info: UserInfo = self.api().get(&format!("/v1/users/by-name/{username}")).await?;
        self.remember_user(&info)?;
        self.person(&info.user_id)
    }

    /// Write down what a previous run may have left: new devices of this
    /// account and used up key packages, groups with proposals to commit,
    /// those with a change of this device's that it doesn't know the outcome
    /// of, those with someone it hasn't looked up (their name would stay
    /// "…"), and announced pictures that never came.
    fn note_unfinished(&self) -> Result<()> {
        let mut connection = self.db();
        let transaction = connection.transaction()?;
        todo::add(&transaction, Task::OwnDevices, "", "", "")?;
        todo::add(&transaction, Task::KeyPackages, "", "", "")?;
        let ids: Vec<String> = transaction
            .prepare("SELECT group_id FROM conversations WHERE state != 'left'")?
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let without_picture: Vec<String> = transaction
            .prepare("SELECT user_id FROM pictures WHERE blob_id IS NOT NULL AND image IS NULL")?
            .query_map([], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for user in without_picture {
            todo::add(&transaction, Task::Picture, "", &user, "")?;
        }
        let provider = Provider::new(self.crypto(), &transaction);
        for id in ids {
            let Ok(group) = crate::groups::load_group(&provider, &id) else { continue };
            if group.pending_proposals().next().is_some() {
                todo::for_group(&transaction, Task::Proposals, &id)?;
            }
            if group.pending_commit().is_some() {
                todo::for_group(&transaction, Task::Settle, &id)?;
            }
            for user in crate::groups::member_ids(&provider, &transaction, &id) {
                if user != self.account().user_id && person(&transaction, &user)?.is_none() {
                    todo::for_group(&transaction, Task::Verify, &id)?;
                }
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// Change this account's username. Everyone in your conversations (and
    /// your other devices) picks up the new one; the old one stays reserved
    /// for you for 30 days. Once a week at most.
    pub async fn change_username(&self, username: &str) -> Result<()> {
        let username = username.trim().trim_start_matches('@').to_lowercase();
        if !proto::valid_username(&username) {
            return Err(Error::Invalid(
                "Usernames are 3 to 32 lowercase letters, digits, _ or ., starting with a letter.".into(),
            ));
        }
        if username == self.username() {
            return Ok(());
        }
        self.api().put_empty("/v1/account/username", &proto::ChangeUsername { username: username.clone() }).await?;
        self.set_own_username(&username)?;
        {
            let mut connection = self.db();
            let transaction = connection.transaction()?;
            let conversations: Vec<String> = transaction
                .prepare("SELECT group_id FROM conversations WHERE state = 'active'")?
                .query_map([], |row| row.get(0))?
                .collect::<std::result::Result<_, _>>()?;
            for id in conversations {
                todo::for_group(&transaction, Task::Renamed, &id)?;
            }
            transaction.commit()?;
        }
        // The rename is done; telling everyone is retried with later syncs.
        if let Err(error) = self.sync_messages().await {
            tracing::warn!("couldn't announce the new username yet: {error}");
        }
        Ok(())
    }

    fn set_own_username(&self, username: &str) -> Result<()> {
        {
            let connection = self.db();
            connection.execute("UPDATE account SET username = ?1", params![username])?;
            connection.execute(
                "UPDATE users SET username = ?2 WHERE user_id = ?1",
                params![self.inner.account.user_id, username],
            )?;
        }
        *self.inner.username.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = username.to_owned();
        self.emit(Event::ConversationsChanged);
        // Avatars show the name's first letter.
        self.emit(Event::PictureChanged { id: self.inner.account.user_id.clone() });
        Ok(())
    }

    /// Someone said their username changed (or joined): ask the server.
    pub(crate) async fn look_up_name(&self, user_id: &str) -> Result<()> {
        let info: UserInfo = self.api().get(&format!("/v1/users/{user_id}")).await?;
        if info.user_id == self.inner.account.user_id {
            if info.username != self.username() {
                self.set_own_username(&info.username)?;
            }
            return Ok(());
        }
        let before = crate::sync::username_or(&self.db(), user_id, "");
        self.remember_user(&info)?;
        if before != info.username {
            self.emit(Event::ConversationsChanged);
            self.emit(Event::PictureChanged { id: user_id.to_owned() });
        }
        Ok(())
    }

    pub(crate) async fn refresh_user(&self, user_id: &str) -> Result<()> {
        let info: UserInfo = self.api().get(&format!("/v1/users/{user_id}")).await?;
        self.remember_user(&info)
    }

    /// Store a user's identity key (trusting it the first time) and their
    /// devices whose certificates check out.
    fn remember_user(&self, info: &UserInfo) -> Result<()> {
        if info.user_id == self.inner.account.user_id
            && info.identity_key != self.inner.identity.verifying_key().to_bytes()
        {
            return Err(Error::Crypto("the server sent a different identity key for your own account".into()));
        }
        let mut connection = self.db();
        let transaction = connection.transaction()?;
        let known: Option<Vec<u8>> = transaction
            .query_row("SELECT identity_key FROM users WHERE user_id = ?1", params![info.user_id], |row| row.get(0))
            .optional()?;
        match known {
            None => {
                transaction.execute(
                    "INSERT INTO users (user_id, username, identity_key, fetched_at) VALUES (?1, ?2, ?3, ?4)",
                    params![info.user_id, info.username, info.identity_key, crate::now_ms()],
                )?;
            }
            Some(key) if key != info.identity_key => {
                transaction.execute(
                    "UPDATE users SET identity_key = ?2, username = ?3, key_changed = 1, verified = 0, fetched_at = ?4
                     WHERE user_id = ?1",
                    params![info.user_id, info.identity_key, info.username, crate::now_ms()],
                )?;
            }
            Some(_) => {
                transaction.execute(
                    "UPDATE users SET username = ?2, fetched_at = ?3 WHERE user_id = ?1",
                    params![info.user_id, info.username, crate::now_ms()],
                )?;
            }
        }
        transaction.execute("DELETE FROM devices WHERE user_id = ?1", params![info.user_id])?;
        for device in &info.devices {
            let valid = DeviceCertificate::verify(&device.certificate, &info.identity_key).is_ok_and(|certificate| {
                certificate.user_id == info.user_id
                    && certificate.device_id == device.device_id
                    && certificate.signature_key == device.signature_key
            });
            if !valid {
                tracing::warn!(user = %info.user_id, device = %device.device_id, "skipping a device with a bad certificate");
                continue;
            }
            transaction.execute(
                "INSERT OR REPLACE INTO devices (device_id, user_id, name, platform, signature_key) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![device.device_id, info.user_id, device.name, device.platform, device.signature_key],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Someone this device knows about.
    pub fn person(&self, user_id: &str) -> Result<Person> {
        person(&self.db(), user_id)?.ok_or_else(|| Error::NotFound(format!("User {user_id}")))
    }

    /// The safety number to compare with someone in person.
    pub fn safety_number(&self, user_id: &str) -> Result<String> {
        let theirs: Vec<u8> = self
            .db()
            .query_row("SELECT identity_key FROM users WHERE user_id = ?1", params![user_id], |row| row.get(0))
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("User {user_id}")))?;
        let ours = self.inner.identity.verifying_key().to_bytes();
        Ok(seal::safety_number((&self.inner.account.user_id, &ours), (user_id, &theirs)))
    }

    /// Mark someone's safety number as compared (or not).
    pub fn set_verified(&self, user_id: &str, verified: bool) -> Result<()> {
        self.db().execute(
            "UPDATE users SET verified = ?2, key_changed = 0, verified_at = ?3 WHERE user_id = ?1",
            params![user_id, verified, crate::now_ms()],
        )?;
        self.backup_soon()?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Block someone: they can't add you to conversations, and their messages are hidden.
    pub async fn block(&self, user_id: &str) -> Result<()> {
        self.api().post_empty("/v1/block", &proto::BlockRequest { user_id: user_id.to_owned() }).await?;
        self.db().execute(
            "UPDATE users SET blocked = 1, contact = 0, blocked_at = ?2 WHERE user_id = ?1",
            params![user_id, crate::now_ms()],
        )?;
        self.backup_soon()?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    pub async fn unblock(&self, user_id: &str) -> Result<()> {
        self.api().post_empty("/v1/unblock", &proto::BlockRequest { user_id: user_id.to_owned() }).await?;
        self.db().execute(
            "UPDATE users SET blocked = 0, blocked_at = ?2 WHERE user_id = ?1",
            params![user_id, crate::now_ms()],
        )?;
        self.backup_soon()?;
        self.emit(Event::ConversationsChanged);
        Ok(())
    }

    /// Everyone blocked here, by name: their chats are hidden, so this is
    /// where to find them again.
    pub fn blocked(&self) -> Result<Vec<Person>> {
        let connection = self.db();
        let ids: Vec<String> = connection
            .prepare("SELECT user_id FROM users WHERE blocked = 1 ORDER BY username")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        ids.iter().filter_map(|id| person(&connection, id).transpose()).collect()
    }

    /// What the app keeps for itself on this device, such as which
    /// conversation was open last.
    pub fn kept(&self, name: &str) -> Result<Option<String>> {
        let name = format!("app/{name}");
        Ok(self.db().query_row("SELECT value FROM preferences WHERE name = ?1", [name], |row| row.get(0)).optional()?)
    }

    pub fn keep(&self, name: &str, value: &str) -> Result<()> {
        self.db().execute(
            "INSERT INTO preferences (name, value) VALUES (?1, ?2)
             ON CONFLICT (name) DO UPDATE SET value = excluded.value",
            [format!("app/{name}").as_str(), value],
        )?;
        Ok(())
    }

    pub(crate) fn drop_kept(&self, name: &str) -> Result<()> {
        self.db().execute("DELETE FROM preferences WHERE name = ?1", [format!("app/{name}")])?;
        Ok(())
    }

    /// All that's kept under a name that begins like this, by the rest of it.
    pub(crate) fn all_kept(&self, name: &str) -> Result<Vec<(String, String)>> {
        let name = format!("app/{name}");
        let connection = self.db();
        let mut statement = connection.prepare(
            "SELECT substr(name, length(?1) + 1), value FROM preferences WHERE substr(name, 1, length(?1)) = ?1",
        )?;
        let kept = statement.query_map([name], |row| Ok((row.get(0)?, row.get(1)?)))?;
        Ok(kept.collect::<rusqlite::Result<_>>()?)
    }

    /// Say whether someone is using Tether on this device right now. While
    /// they are, the account's other devices don't notify them of messages.
    pub fn set_in_use(&self, in_use: bool) {
        if self.inner.in_use.send_if_modified(|current| std::mem::replace(current, in_use) != in_use) {
            tracing::debug!(in_use, "in use here changed");
        }
    }

    /// Tell whoever runs the server about someone. Only `messages` are
    /// shown to them; the rest stays end-to-end encrypted.
    pub async fn report(&self, user_id: &str, reason: &str, messages: Vec<String>) -> Result<()> {
        let report = proto::ReportRequest { user_id: user_id.to_owned(), reason: reason.to_owned(), messages };
        self.api().post_empty("/v1/report", &report).await
    }

    /// Delete this account from the server, for good; `username` is it typed
    /// out, to be sure. The app then deletes what's on this device.
    pub async fn delete_account(&self, username: &str) -> Result<()> {
        self.api().post_empty("/v1/account/delete", &proto::DeleteAccount { username: username.to_owned() }).await
    }

    /// Tell the server where to wake this device (phones).
    pub async fn register_push(&self, service: &str, token: Option<String>, voip_token: Option<String>) -> Result<()> {
        self.api().post_empty("/v1/push", &proto::RegisterPush { service: service.to_owned(), token, voip_token }).await
    }
}

pub(crate) fn person(connection: &Connection, user_id: &str) -> Result<Option<Person>> {
    Ok(connection
        .prepare_cached(
            "SELECT user_id, username, verified, key_changed, contact, blocked FROM users WHERE user_id = ?1",
        )?
        .query_row(params![user_id], |row| {
            Ok(Person {
                user_id: row.get(0)?,
                username: row.get(1)?,
                verified: row.get(2)?,
                key_changed: row.get(3)?,
                contact: row.get(4)?,
                blocked: row.get(5)?,
            })
        })
        .optional()?)
}

/// Held while changing encryption state. Within this process it's a mutex;
/// across processes (the iPhone app and its notification extension share
/// the account) a lock on a file next to the database, so only one of them
/// works on the inbox and the groups at a time.
pub(crate) struct OpLock {
    here: tokio::sync::Mutex<()>,
    path: PathBuf,
}

pub(crate) struct OpGuard<'a> {
    _here: tokio::sync::MutexGuard<'a, ()>,
    _file: Option<std::fs::File>,
}

impl OpLock {
    fn new(data_dir: &Path) -> Self {
        Self { here: tokio::sync::Mutex::new(()), path: data_dir.join("op.lock") }
    }

    pub async fn lock(&self) -> OpGuard<'_> {
        let here = self.here.lock().await;
        let file = match std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&self.path) {
            Ok(file) => file,
            Err(error) => {
                // Better on with only this process's lock than not at all.
                tracing::warn!("couldn't open {}: {error}", self.path.display());
                return OpGuard { _here: here, _file: None };
            }
        };
        // Not a blocking wait: that would hold up the async runtime. The
        // other process holds it for moments at a time; a lock it held
        // goes when it exits or is killed.
        let started = std::time::Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return OpGuard { _here: here, _file: Some(file) },
                Err(std::fs::TryLockError::WouldBlock) if started.elapsed() < std::time::Duration::from_secs(60) => {
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
                Err(error) => {
                    tracing::warn!("couldn't lock {}: {error}", self.path.display());
                    return OpGuard { _here: here, _file: None };
                }
            }
        }
    }
}
