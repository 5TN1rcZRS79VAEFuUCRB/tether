//! Work that what arrived calls for and that needs the network, such as
//! fetching someone's new picture. It's written down together with what
//! called for it, so it still gets done when the app is ended first, which
//! phones do all the time.

use rusqlite::{Connection, params};

use crate::error::Result;

/// How often something is tried again that didn't fail for want of a
/// connection.
const TRIES: i64 = 5;

/// In the order they're done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Task {
    /// A group with a change of this device's whose answer never came.
    Settle,
    /// A conversation whose new members haven't heard what it is.
    Meta,
    /// This account got a new device: add it to every conversation.
    OwnDevices,
    /// A device (`detail`) of `user` that the server says is gone from a group.
    GoneDevice,
    /// Someone who restored their account, whose new device should be added
    /// back to a group.
    AddBack,
    /// A group with someone's proposal (such as leaving) waiting to be committed.
    Proposals,
    /// A group whose new members should be checked against their certificates.
    Verify,
    /// Someone joined a group: written there once their name is known.
    Joined,
    /// Someone left it.
    Left,
    /// Someone's (or a group's) new picture should be downloaded.
    Picture,
    /// A conversation that should get this account's profile (new people in it).
    Profile,
    /// A conversation to tell that this account's username changed.
    Renamed,
    /// Someone (this account too) whose username should be looked up again.
    Name,
    /// A request accepted here: a "read" tells this account's other devices
    /// (and the people asking) so.
    Accepted,
    /// A key package was used up.
    KeyPackages,
}

impl Task {
    fn name(self) -> &'static str {
        match self {
            Self::Settle => "settle",
            Self::Meta => "meta",
            Self::OwnDevices => "own_devices",
            Self::GoneDevice => "gone_device",
            Self::AddBack => "add_back",
            Self::Proposals => "proposals",
            Self::Verify => "verify",
            Self::Joined => "joined",
            Self::Left => "left",
            Self::Picture => "picture",
            Self::Profile => "profile",
            Self::Renamed => "renamed",
            Self::Name => "name",
            Self::Accepted => "accepted",
            Self::KeyPackages => "key_packages",
        }
    }
}

/// One thing to do.
#[derive(Debug, Default)]
pub(crate) struct Todo {
    id: i64,
    pub group_id: String,
    pub user_id: String,
    pub detail: String,
}

/// Write down something to do. Something already there counts as new: it may
/// be being done right now, for how things were before.
pub(crate) fn add(connection: &Connection, task: Task, group_id: &str, user_id: &str, detail: &str) -> Result<()> {
    connection.execute(
        "INSERT OR REPLACE INTO todo (task, group_id, user_id, detail) VALUES (?1, ?2, ?3, ?4)",
        params![task.name(), group_id, user_id, detail],
    )?;
    Ok(())
}

/// Something to do for a conversation.
pub(crate) fn for_group(connection: &Connection, task: Task, group_id: &str) -> Result<()> {
    add(connection, task, group_id, "", "")
}

/// What there is to do of some kinds, the oldest first.
pub(crate) fn list(connection: &Connection, tasks: &[Task]) -> Result<Vec<(Task, Todo)>> {
    let mut found = Vec::new();
    for task in tasks {
        let mut statement =
            connection.prepare_cached("SELECT id, group_id, user_id, detail FROM todo WHERE task = ?1")?;
        let rows = statement.query_map(params![task.name()], |row| {
            Ok(Todo { id: row.get(0)?, group_id: row.get(1)?, user_id: row.get(2)?, detail: row.get(3)? })
        })?;
        for row in rows {
            found.push((*task, row?));
        }
    }
    found.sort_by_key(|(_, todo)| todo.id);
    Ok(found)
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
