//! Having this phone woken by its server.
//!
//! Only whoever made an app has the keys to wake it. A server without them
//! names one that has them. That one gives this phone tickets, which the
//! server then has it woken with (see the server's tickets.rs).

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tether_proto::{PushThrough, PushTickets, PushTicketsRequest, RegisterPush};

use crate::{Client, Error, Result, api::Api, now_ms, server::server_url};

const KEPT_MS: i64 = 24 * 60 * 60 * 1000;
const TICKETS: &str = "push_tickets";

/// A ticket this phone has, and for what.
#[derive(Serialize, Deserialize)]
struct Kept {
    of: String,
    ticket: String,
    at: i64,
}

impl Kept {
    /// A new one is asked for now and then, as they don't last for ever.
    fn still_good(&self, now: i64) -> bool {
        (0..KEPT_MS).contains(&(now - self.at))
    }
}

impl Client {
    /// Tell the server where to wake this device (phones). For `app`, see
    /// [`RegisterPush`].
    pub async fn register_push(
        &self,
        service: &str,
        token: Option<String>,
        voip_token: Option<String>,
        app: Option<String>,
    ) -> Result<()> {
        let request = RegisterPush { service: service.to_owned(), token, voip_token, app, tickets: false };
        let Some(PushThrough { through }) = self.api().post_maybe("/v1/push", &request).await? else { return Ok(()) };
        let PushTickets { token, voip_token } = self.push_tickets(&through, &request).await?;
        let request = RegisterPush { token, voip_token, tickets: true, ..request };
        self.api().post_maybe::<_, PushThrough>("/v1/push", &request).await?;
        Ok(())
    }

    /// Tickets for these tokens from the server at `through`.
    async fn push_tickets(&self, through: &str, request: &RegisterPush) -> Result<PushTickets> {
        let server = self.api().base();
        let through = woken_by(through, server)
            .ok_or_else(|| Error::Invalid("The server named a bad address for notifications.".into()))?;
        let of = |kind: &str, token: &Option<String>| {
            token.as_ref().map(|token| digest(&[&through, &request.service, kind, token]))
        };
        let (token, voip) = (of("token", &request.token), of("voip", &request.voip_token));
        let kept: Vec<Kept> = self.kept(TICKETS)?.and_then(|kept| serde_json::from_str(&kept).ok()).unwrap_or_default();
        let now = now_ms();
        let here = |of: &Option<String>| {
            let here = |kept: &&Kept| Some(&kept.of) == of.as_ref() && kept.still_good(now);
            kept.iter().find(here).map(|kept| kept.ticket.clone())
        };
        let (have, have_voip) = (here(&token), here(&voip));
        if have.is_some() == token.is_some() && have_voip.is_some() == voip.is_some() {
            return Ok(PushTickets { token: have, voip_token: have_voip });
        }
        let wanted = PushTicketsRequest {
            service: request.service.clone(),
            token: request.token.clone(),
            voip_token: request.voip_token.clone(),
            app: request.app.clone(),
            apart: digest(&["server", server]),
        };
        let given: PushTickets = Api::new(&through)?.post("/v1/push/tickets", &wanted).await?;
        let new: Vec<Kept> = [(token, &given.token), (voip, &given.voip_token)]
            .into_iter()
            .filter_map(|(of, ticket)| Some(Kept { of: of?, ticket: ticket.clone()?, at: now }))
            .collect();
        // iOS hands out the two tokens one at a time.
        let mut all = kept;
        all.retain(|kept| kept.still_good(now) && new.iter().all(|new| new.of != kept.of));
        all.truncate(3);
        all.extend(new);
        self.keep(TICKETS, &serde_json::to_string(&all).map_err(|error| Error::Invalid(error.to_string()))?)?;
        Ok(given)
    }
}

/// The server that `server` has its phones woken by. A phone's token doesn't
/// go there unencrypted, unless everything does already (on one's own network).
fn woken_by(through: &str, server: &str) -> Option<String> {
    server_url(through).filter(|through| through.starts_with("https://") || server.starts_with("http://"))
}

fn digest(parts: &[&str]) -> String {
    let mut digest = Sha256::new();
    for part in parts {
        digest.update((part.len() as u64).to_be_bytes());
        digest.update(part);
    }
    hex::encode(digest.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ticket_is_kept_for_a_day() {
        let day = 24 * 60 * 60 * 1000;
        let kept = Kept { of: String::new(), ticket: String::new(), at: 10 * day };
        assert!(kept.still_good(10 * day) && kept.still_good(11 * day - 1));
        assert!(!kept.still_good(11 * day));
        assert!(!kept.still_good(9 * day), "the clock was wrong then or is now");
    }

    #[test]
    fn tokens_go_over_a_safe_line() {
        let (safe, open) = ("https://chat.example.org", "http://192.0.2.1:8095");
        assert_eq!(woken_by("https://tether.example/", safe).as_deref(), Some("https://tether.example"));
        assert_eq!(woken_by("http://192.0.2.1:8096", open).as_deref(), Some("http://192.0.2.1:8096"));
        assert_eq!(woken_by("http://tether.example", safe), None);
        assert_eq!(woken_by("somewhere", open), None);
    }
}
