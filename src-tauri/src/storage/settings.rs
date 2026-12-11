//! Key/value settings in the encrypted database (`settings` table, schema v4).
//!
//! Values are plain strings; callers parse them. A missing key means the
//! default applies, so new settings need no migration.

use rusqlite::{params, OptionalExtension};

use super::{Result, Store};

impl Store {
    /// The stored value for `key`, or `None` when the default applies.
    pub fn setting(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0))
            .optional()?)
    }

    /// Stores `value` for `key`, replacing any earlier value.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::store;

    #[test]
    fn settings_round_trip_and_overwrite() {
        let s = store();
        assert_eq!(s.setting("menu_view").unwrap(), None);
        s.set_setting("menu_view", "list").unwrap();
        s.set_setting("menu_view", "ring").unwrap();
        assert_eq!(s.setting("menu_view").unwrap().as_deref(), Some("ring"));
    }
}
