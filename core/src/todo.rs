//! Work that needs the network: what something that arrived calls for (such
//! as fetching someone's new picture), and telling others what was changed
//! here (such as a reaction). It's written down together with what calls for
//! it, so it's done once there's a connection, even if the app is ended
//! first, which phones do all the time. Messages have outbox.rs instead.

use rusqlite::{Connection, params};

use crate::{
    error::{Error, Result},
    payload::{Body, Envelope},
};

/// How often something is tried again that didn't fail for want of a
/// connection.
const TRIES: i64 = 5;

/// In the order they're done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Task {
    /// A group with a change of this device's whose answer never came.
    Settle,
    /// A conversation left here, which the others in it haven't heard.
    /// `detail` is what was sent to say so, if it may have got through.
    Leave,
    /// Someone a new group was made with, to be added to it.
    AddPerson,
    /// A conversation whose members haven't heard what it is (now).
    Meta,
    /// What this account did to a message: an envelope to send (`detail`).
    Say,
    /// How far this account has read a conversation (`detail`).
    Read,
    /// A call (`about`) joined here (at `detail`) before hearing that it began.
    Answer,
    /// This account got a new device: add it to every conversation.
    OwnDevices,
    /// A device (`detail`) of someone that the server says is gone from a group.
    GoneDevice,
    /// A group this device missed a change to (see behind.rs): when it last
    /// asked to be put back into it is in `detail`.
    Behind,
    /// A device that asked for that, to be taken out and put back. `detail`:
    /// the key it was in the group with then.
    PutBack,
    /// Nothing to do, but to know that a device which is taken out of a group
    /// comes back: since when, in `detail`.
    Returning,
    /// Someone whose device should be added back to a group: a new one, as
    /// they restored their account, or one that was just taken out for that.
    AddBack,
    /// A group with someone's proposal (such as leaving) waiting to be committed.
    Proposals,
    /// A group whose new members should be checked against their certificates.
    Verify,
    /// Someone another device of yours chose to talk to, who isn't known here yet.
    Contact,
    /// Someone joined a group: written there once their name is known.
    Joined,
    /// Someone left it.
    Left,
    /// Someone's (or a group's) new picture should be downloaded.
    Picture,
    /// What an emoji looks like that somebody made (see own.rs).
    Emoji,
    /// One of this account's own emoji that its other devices should hear of.
    Own,
    /// A conversation that should get this account's profile (new people in it).
    Profile,
    /// A conversation to tell that this account's username changed.
    Renamed,
    /// Someone (this account too) whose username should be looked up again.
    Name,
    /// A request accepted here: a "read" tells this account's other devices
    /// (and the people asking) so.
    Accepted,
    /// Ask in a conversation what was said there since a time (`detail`).
    Missed,
    /// Say that again to a device that asked (see missed.rs).
    SayAgain,
    /// Take in what someone said again.
    HearAgain,
    /// A key package was used up.
    KeyPackages,
}

impl Task {
    fn name(self) -> &'static str {
        match self {
            Self::Settle => "settle",
            Self::Leave => "leave",
            Self::AddPerson => "add_person",
            Self::Meta => "meta",
            Self::Say => "say",
            Self::Read => "read",
            Self::Answer => "answer",
            Self::OwnDevices => "own_devices",
            Self::GoneDevice => "gone_device",
            Self::Behind => "behind",
            Self::PutBack => "put_back",
            Self::Returning => "returning",
            Self::AddBack => "add_back",
            Self::Proposals => "proposals",
            Self::Verify => "verify",
            Self::Contact => "contact",
            Self::Joined => "joined",
            Self::Left => "left",
            Self::Picture => "picture",
            Self::Emoji => "emoji",
            Self::Own => "own",
            Self::Profile => "profile",
            Self::Renamed => "renamed",
            Self::Name => "name",
            Self::Accepted => "accepted",
            Self::Missed => "missed",
            Self::SayAgain => "say_again",
            Self::HearAgain => "hear_again",
            Self::KeyPackages => "key_packages",
        }
    }
}

/// One thing to do.
#[derive(Debug)]
pub(crate) struct Todo {
    id: i64,
    pub task: Task,
    pub group_id: String,
    /// The person or the message it's about.
    pub about: String,
    pub detail: String,
}

/// Write down something to do. Something already there counts as new: it may
/// be being done right now, for how things were before.
pub(crate) fn add(connection: &Connection, task: Task, group_id: &str, about: &str, detail: &str) -> Result<()> {
    connection.execute(
        "INSERT OR REPLACE INTO todo (task, group_id, about, detail) VALUES (?1, ?2, ?3, ?4)",
        params![task.name(), group_id, about, detail],
    )?;
    Ok(())
}

/// Whether something is to be done.
pub(crate) fn is_there(connection: &Connection, task: Task, group_id: &str, about: &str) -> Result<bool> {
    Ok(connection
        .prepare_cached("SELECT 1 FROM todo WHERE task = ?1 AND group_id = ?2 AND about = ?3")?
        .exists(params![task.name(), group_id, about])?)
}

/// It isn't to be done any more. Returns whether it was.
pub(crate) fn forget(connection: &Connection, task: Task, group_id: &str, about: &str) -> Result<bool> {
    let gone = connection.execute(
        "DELETE FROM todo WHERE task = ?1 AND group_id = ?2 AND about = ?3",
        params![task.name(), group_id, about],
    )?;
    Ok(gone > 0)
}

/// Something to do for a conversation.
pub(crate) fn for_group(connection: &Connection, task: Task, group_id: &str) -> Result<()> {
    add(connection, task, group_id, "", "")
}

/// Nothing is left to do for a conversation, but to write there who came and
/// went before that.
pub(crate) fn drop_for(connection: &Connection, group_id: &str) -> Result<()> {
    connection.execute(
        "DELETE FROM todo WHERE group_id = ?1 AND task NOT IN (?2, ?3)",
        params![group_id, Task::Joined.name(), Task::Left.name()],
    )?;
    Ok(())
}

/// Tell a conversation what changed about a message.
pub(crate) fn say(connection: &Connection, group_id: &str, message_id: &str, body: Body) -> Result<()> {
    if matches!(body, Body::Delete { .. }) {
        // Nobody needs to hear anything else about it.
        connection.execute(
            "DELETE FROM todo WHERE task = ?1 AND group_id = ?2 AND about = ?3",
            params![Task::Say.name(), group_id, message_id],
        )?;
    }
    let envelope = serde_json::to_string(&Envelope::new(body)).map_err(|error| Error::Invalid(error.to_string()))?;
    add(connection, Task::Say, group_id, message_id, &envelope)
}

/// Don't say any more that a call was declined here. Returns whether that was
/// still to be told.
pub(crate) fn forget_decline(connection: &Connection, call_id: &str) -> Result<bool> {
    let gone = connection.execute(
        "DELETE FROM todo WHERE task = ?1 AND about = ?2 AND json_extract(detail, '$.body.action') = 'decline'",
        params![Task::Say.name(), call_id],
    )?;
    Ok(gone > 0)
}

/// Whether something done to a message here (`edit` or `reaction`) is still
/// to be told.
pub(crate) fn to_say(connection: &Connection, message_id: &str, what: &str) -> Result<bool> {
    Ok(connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM todo WHERE task = ?1 AND about = ?2 AND json_extract(detail, '$.body.t') = ?3)",
        params![Task::Say.name(), message_id, what],
        |row| row.get(0),
    )?)
}

/// Tell a conversation that you've read up to here.
pub(crate) fn read(connection: &Connection, group_id: &str, until: i64) -> Result<()> {
    connection.execute("DELETE FROM todo WHERE task = ?1 AND group_id = ?2", params![Task::Read.name(), group_id])?;
    add(connection, Task::Read, group_id, "", &until.to_string())
}

/// What there is to do of some kinds (for one conversation, if given), the
/// oldest first.
pub(crate) fn list(connection: &Connection, tasks: &[Task], group_id: Option<&str>) -> Result<Vec<Todo>> {
    let mut found = Vec::new();
    for task in tasks {
        let mut statement = connection.prepare_cached(
            "SELECT id, group_id, about, detail FROM todo WHERE task = ?1 AND (?2 IS NULL OR group_id = ?2)",
        )?;
        let rows = statement.query_map(params![task.name(), group_id], |row| {
            Ok(Todo { id: row.get(0)?, task: *task, group_id: row.get(1)?, about: row.get(2)?, detail: row.get(3)? })
        })?;
        for row in rows {
            found.push(row?);
        }
    }
    found.sort_by_key(|todo| todo.id);
    Ok(found)
}

/// Whether anything is to be told about a message.
pub(crate) fn anything_about(connection: &Connection, group_id: &str, message_id: &str) -> Result<bool> {
    Ok(connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM todo WHERE group_id = ?1 AND about = ?2)",
        params![group_id, message_id],
        |row| row.get(0),
    )?)
}

/// Whether others still have to hear of something. Not of what was done to a
/// message that couldn't be sent itself, nor in a group this device can't say
/// anything in for now.
pub(crate) fn anything_to_tell(connection: &Connection) -> Result<bool> {
    let tasks = [
        Task::Leave,
        Task::AddPerson,
        Task::Meta,
        Task::Say,
        Task::Read,
        Task::Own,
        Task::Profile,
        Task::Renamed,
        Task::Accepted,
        Task::SayAgain,
    ];
    let names: Vec<&str> = tasks.iter().map(|task| task.name()).collect();
    Ok(connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM todo WHERE task IN (SELECT value FROM json_each(?1)) AND NOT EXISTS (
             SELECT 1 FROM messages WHERE group_id = todo.group_id AND id = todo.about AND status = 'failed')
         AND group_id NOT IN (SELECT group_id FROM todo WHERE task = 'behind'))",
        params![serde_json::json!(names).to_string()],
        |row| row.get(0),
    )?)
}

/// Remember more about something that's being done.
pub(crate) fn keep_detail(connection: &Connection, todo: &Todo, detail: &str) -> Result<()> {
    connection.execute("UPDATE todo SET detail = ?2 WHERE id = ?1", params![todo.id, detail])?;
    Ok(())
}

/// It's done, or can't be. One written down again meanwhile stays.
pub(crate) fn done(connection: &Connection, todo: &Todo) -> Result<()> {
    connection.execute("DELETE FROM todo WHERE id = ?1", params![todo.id])?;
    Ok(())
}

/// It failed, and not for want of a connection. After a few times it's let go.
pub(crate) fn failed(connection: &Connection, todo: &Todo) -> Result<()> {
    connection.execute("UPDATE todo SET tries = tries + 1 WHERE id = ?1", params![todo.id])?;
    connection.execute("DELETE FROM todo WHERE id = ?1 AND tries >= ?2", params![todo.id, TRIES])?;
    Ok(())
}
