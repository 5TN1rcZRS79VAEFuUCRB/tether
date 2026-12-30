//! What's written in a conversation but not sent yet. It's kept on this
//! device alone, in its encrypted database, so it's still there after the
//! app was closed.

use rusqlite::params;

use crate::{Client, error::Result};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Draft {
    pub conversation_id: String,
    pub text: String,
    /// The message it answers.
    pub reply_to: Option<String>,
}

impl Client {
    /// Every conversation's draft, but for those nothing can be sent to.
    pub fn drafts(&self) -> Result<Vec<Draft>> {
        let connection = self.db();
        let mut query = connection.prepare_cached(
            "SELECT group_id, text, reply_to FROM drafts JOIN conversations USING (group_id)
             WHERE state = 'active' AND merged_into IS NULL",
        )?;
        let drafts = query
            .query_map([], |row| Ok(Draft { conversation_id: row.get(0)?, text: row.get(1)?, reply_to: row.get(2)? }))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(drafts)
    }

    /// Keep a draft in place of the conversation's last one; an empty one
    /// takes that away.
    pub fn keep_draft(&self, draft: &Draft) -> Result<()> {
        let connection = self.db();
        // It may have become part of another while this was written.
        let conversation_id = crate::merge::shown_in(&connection, &draft.conversation_id)?;
        if draft.text.trim().is_empty() && draft.reply_to.is_none() {
            connection.execute("DELETE FROM drafts WHERE group_id = ?1", params![conversation_id])?;
        } else {
            connection.execute(
                "INSERT INTO drafts (group_id, text, reply_to) VALUES (?1, ?2, ?3)
                 ON CONFLICT (group_id) DO UPDATE SET text = excluded.text, reply_to = excluded.reply_to",
                params![conversation_id, draft.text, draft.reply_to],
            )?;
        }
        Ok(())
    }
}
