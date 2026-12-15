//! Projeler: kopyalar, kaydedildikleri sırada etkin olan projenin etiketini alır.
//!
//! "Genel" varsayılan projedir ve silinemez. Bir öğe birden fazla projede
//! olabilir. Proje silinince kopyalar kalır, yalnızca etiketleri kalkar.

use rusqlite::{params, Connection, OptionalExtension};

use super::{Result, Store, StoreError};

/// Varsayılan projenin kimliği ("Genel").
pub const DEFAULT_PROJECT_ID: i64 = 1;

const DEFAULT_PROJECT_NAME: &str = "Genel";

/// Proje adının en fazla karakter sayısı.
const MAX_NAME_CHARS: usize = 40;

/// Etkin projenin kimliğini veren SQL ifadesi; ayar yoksa varsayılan proje.
pub(super) const ACTIVE_SQL: &str =
    "(SELECT COALESCE((SELECT CAST(value AS INTEGER) FROM settings WHERE key = 'active_project'), 1))";

/// Projelere sırayla verilen renkler; varsayılan proje ilk rengi alır.
const PALETTE: [&str; 8] = ["#0a64d8", "#d8430a", "#0a8f5c", "#8e44d8", "#c9177e", "#b88a00", "#0a8fa8", "#5b6b7f"];

#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub is_default: bool,
    /// Bu projede etiketli öğe sayısı.
    pub items: usize,
    /// Adın önünde gösterilen tek emoji; boş olabilir (OQ-106).
    pub icon: String,
    /// Kopyaları bu projeye de eklenen uygulamalar, `app_key` biçiminde (OQ-105).
    pub apps: Vec<String>,
}

/// Simgenin en fazla karakter sayısı: birleşik emojiler (aile, ten rengi) birkaç karakterdir.
const MAX_ICON_CHARS: usize = 8;

/// Proje simgesi ve kurallar (OQ-103–106): simge sütunu ve proje ↔ uygulama tablosu.
/// Proje silinince kuralları da silinir.
pub(super) fn migrate_v13(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "ALTER TABLE projects ADD COLUMN icon TEXT NOT NULL DEFAULT '';
         CREATE TABLE project_apps (
             project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
             app        TEXT    NOT NULL,
             PRIMARY KEY (project_id, app)
         ) WITHOUT ROWID;
         CREATE INDEX project_apps_by_app ON project_apps (app);
         PRAGMA user_version = 13;",
    )?;
    tx.commit()
}

pub(super) fn migrate_v4(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        "CREATE TABLE projects (
             id            INTEGER PRIMARY KEY,
             name          TEXT    NOT NULL UNIQUE COLLATE NOCASE,
             color         TEXT    NOT NULL,
             created_at_ms INTEGER NOT NULL
         );
         CREATE TABLE item_projects (
             item_id    INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
             project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
             PRIMARY KEY (item_id, project_id)
         ) WITHOUT ROWID;
         CREATE INDEX item_projects_by_project ON item_projects (project_id, item_id);
         CREATE TABLE settings (
             key   TEXT PRIMARY KEY,
             value TEXT NOT NULL
         );",
    )?;
    tx.execute(
        "INSERT INTO projects (id, name, color, created_at_ms) VALUES (?1, ?2, ?3, 0)",
        params![DEFAULT_PROJECT_ID, DEFAULT_PROJECT_NAME, PALETTE[0]],
    )?;
    // Eski kopyaların hepsi varsayılan projeye girer.
    tx.execute(
        "INSERT INTO item_projects (item_id, project_id) SELECT id, ?1 FROM items",
        [DEFAULT_PROJECT_ID],
    )?;
    tx.execute_batch("PRAGMA user_version = 4;")?;
    tx.commit()
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    let chars = name.chars().count();
    if chars == 0 || chars > MAX_NAME_CHARS || name.contains(['\n', '\r', '\t']) {
        return Err(StoreError::InvalidProjectName);
    }
    Ok(name.to_string())
}

fn name_taken(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

impl Store {
    /// Tüm projeler: önce varsayılan, sonra oluşturulma sırasıyla.
    pub fn projects(&self) -> Result<Vec<Project>> {
        let mut stmt = self.conn.prepare(
            "SELECT p.id, p.name, p.color,
                    (SELECT COUNT(*) FROM item_projects ip WHERE ip.project_id = p.id),
                    p.icon
             FROM projects p
             ORDER BY p.id = ?1 DESC, p.created_at_ms, p.id",
        )?;
        let rows = stmt.query_map([DEFAULT_PROJECT_ID], |r| {
            let id: i64 = r.get(0)?;
            Ok(Project {
                id,
                name: r.get(1)?,
                color: r.get(2)?,
                is_default: id == DEFAULT_PROJECT_ID,
                items: r.get::<_, i64>(3)? as usize,
                icon: r.get(4)?,
                apps: Vec::new(),
            })
        })?;
        let mut projects: Vec<Project> = rows.collect::<rusqlite::Result<_>>()?;
        let mut stmt = self.conn.prepare("SELECT project_id, app FROM project_apps ORDER BY app")?;
        let rules = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for rule in rules {
            let (id, app) = rule?;
            if let Some(p) = projects.iter_mut().find(|p| p.id == id) {
                p.apps.push(app);
            }
        }
        Ok(projects)
    }

    fn require_project(changed: usize) -> Result<()> {
        if changed == 0 {
            return Err(StoreError::ProjectNotFound);
        }
        Ok(())
    }

    /// Proje rengi: `#rrggbb` (küçük harfe çevrilir).
    pub fn set_project_color(&self, id: i64, color: &str) -> Result<()> {
        let color = color.trim().to_ascii_lowercase();
        let ok = color.len() == 7 && color.starts_with('#') && color[1..].chars().all(|c| c.is_ascii_hexdigit());
        if !ok {
            return Err(StoreError::InvalidProjectStyle);
        }
        let changed = self.conn.execute("UPDATE projects SET color = ?2 WHERE id = ?1", params![id, color])?;
        Self::require_project(changed)
    }

    /// Proje simgesi: tek bir emoji ya da boş.
    pub fn set_project_icon(&self, id: i64, icon: &str) -> Result<()> {
        let icon = icon.trim();
        if icon.chars().count() > MAX_ICON_CHARS || icon.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(StoreError::InvalidProjectStyle);
        }
        let changed = self.conn.execute("UPDATE projects SET icon = ?2 WHERE id = ?1", params![id, icon])?;
        Self::require_project(changed)
    }

    /// Projenin uygulama kurallarını değiştirir: adlar `app_key` biçimine getirilir,
    /// boşlar ve tekrarlar atılır.
    pub fn set_project_apps(&self, id: i64, apps: &[String]) -> Result<()> {
        if self.project(id)?.is_none() {
            return Err(StoreError::ProjectNotFound);
        }
        let mut keys: Vec<String> = apps
            .iter()
            .map(|a| crate::user_category::app_key(a))
            .filter(|k| !k.is_empty())
            .collect();
        keys.sort();
        keys.dedup();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM project_apps WHERE project_id = ?1", [id])?;
        for key in &keys {
            tx.execute("INSERT INTO project_apps (project_id, app) VALUES (?1, ?2)", params![id, key])?;
        }
        tx.commit()?;
        Ok(())
    }

    fn project(&self, id: i64) -> Result<Option<Project>> {
        Ok(self.projects()?.into_iter().find(|p| p.id == id))
    }

    /// Yeni proje oluşturur; renk sırayla atanır.
    pub fn create_project(&self, name: &str) -> Result<Project> {
        let name = clean_name(name)?;
        let used: i64 = self.conn.query_row("SELECT COUNT(*) FROM projects", [], |r| r.get(0))?;
        let color = PALETTE[used as usize % PALETTE.len()];
        self.conn
            .execute(
                "INSERT INTO projects (name, color, created_at_ms) VALUES (?1, ?2, ?3)",
                params![name, color, now_ms()],
            )
            .map_err(|e| if name_taken(&e) { StoreError::ProjectNameTaken } else { e.into() })?;
        let id = self.conn.last_insert_rowid();
        self.project(id)?.ok_or(StoreError::ProjectNotFound)
    }

    pub fn rename_project(&self, id: i64, name: &str) -> Result<()> {
        let name = clean_name(name)?;
        let changed = self
            .conn
            .execute("UPDATE projects SET name = ?2 WHERE id = ?1", params![id, name])
            .map_err(|e| if name_taken(&e) { StoreError::ProjectNameTaken } else { e.into() })?;
        if changed == 0 {
            return Err(StoreError::ProjectNotFound);
        }
        Ok(())
    }

    /// Projeyi siler; kopyalar kalır. Etkin proje silinirse varsayılana dönülür.
    pub fn delete_project(&self, id: i64) -> Result<()> {
        if id == DEFAULT_PROJECT_ID {
            return Err(StoreError::DefaultProjectLocked);
        }
        let tx = self.conn.unchecked_transaction()?;
        if self.active_project_id()? == id {
            tx.execute("DELETE FROM settings WHERE key = 'active_project'", [])?;
        }
        if tx.execute("DELETE FROM projects WHERE id = ?1", [id])? == 0 {
            return Err(StoreError::ProjectNotFound);
        }
        tx.commit()?;
        Ok(())
    }

    fn active_project_id(&self) -> Result<i64> {
        Ok(self.conn.query_row(&format!("SELECT {ACTIVE_SQL}"), [], |r| r.get(0))?)
    }

    /// Etkin proje. Ayar bozuksa (silinmiş proje) varsayılan proje döner.
    pub fn active_project(&self) -> Result<Project> {
        let id = self.active_project_id()?;
        match self.project(id)? {
            Some(p) => Ok(p),
            None => self.project(DEFAULT_PROJECT_ID)?.ok_or(StoreError::ProjectNotFound),
        }
    }

    /// Etkin projeyi değiştirir; seçim yeniden açılışta da korunur.
    pub fn set_active_project(&self, id: i64) -> Result<()> {
        let exists = self
            .conn
            .query_row("SELECT 1 FROM projects WHERE id = ?1", [id], |_| Ok(()))
            .optional()?
            .is_some();
        if !exists {
            return Err(StoreError::ProjectNotFound);
        }
        self.conn.execute(
            "INSERT INTO settings (key, value) VALUES ('active_project', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [id.to_string()],
        )?;
        Ok(())
    }

    /// Bir öğenin etiketli olduğu projelerin kimlikleri.
    /// Bildirimden proje değiştirme (OQ-70): etkin proje `to` olur ve az önce
    /// kaydedilen öğe eski etkin projeden çıkıp `to`'ya geçer. Yeni etkin projeyi döndürür.
    pub fn switch_project_for(&self, item_id: i64, to: i64) -> Result<Project> {
        let from = self.active_project_id()?;
        let tx = self.conn.unchecked_transaction()?;
        self.set_active_project(to)?;
        if from != to {
            tx.execute(
                "DELETE FROM item_projects WHERE item_id = ?1 AND project_id = ?2",
                [item_id, from],
            )?;
            tx.execute(
                "INSERT OR IGNORE INTO item_projects (item_id, project_id) VALUES (?1, ?2)",
                [item_id, to],
            )?;
        }
        tx.commit()?;
        self.active_project()
    }

    pub fn item_projects(&self, item_id: i64) -> Result<Vec<i64>> {
        let mut stmt = self
            .conn
            .prepare("SELECT project_id FROM item_projects WHERE item_id = ?1 ORDER BY project_id")?;
        let rows = stmt.query_map([item_id], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{at, store, text_item};
    use super::super::Slice;
    use super::*;

    #[test]
    fn default_project_exists_and_is_active() {
        let s = store();
        let active = s.active_project().unwrap();
        assert_eq!(active.id, DEFAULT_PROJECT_ID);
        assert_eq!(active.name, "Genel");
        assert!(active.is_default);
        assert_eq!(s.projects().unwrap().len(), 1);
    }

    #[test]
    fn copies_are_tagged_with_every_project_they_were_copied_in() {
        let mut s = store();
        let tez = s.create_project("Tez").unwrap();
        let a = s.record(&text_item("ortak", at(1))).unwrap().id();
        s.set_active_project(tez.id).unwrap();
        s.record(&text_item("ortak", at(2))).unwrap();
        let b = s.record(&text_item("yalnız tez", at(3))).unwrap().id();

        assert_eq!(s.item_projects(a).unwrap(), [DEFAULT_PROJECT_ID, tez.id]);
        assert_eq!(s.item_projects(b).unwrap(), [tez.id]);
        let in_tez: Vec<_> = s.by_slice(Slice::Project, 10).unwrap().into_iter().map(|r| r.id).collect();
        assert_eq!(in_tez, [b, a]);
        // Genel'e dönünce proje dilimi Genel'i gösterir.
        s.set_active_project(DEFAULT_PROJECT_ID).unwrap();
        assert_eq!(s.by_slice(Slice::Project, 10).unwrap().len(), 1);
    }

    #[test]
    fn slices_show_only_the_active_project_but_genel_and_search_see_all() {
        let mut s = store();
        let genel = s.record(&text_item("genel notu", at(1))).unwrap().id();
        let tez = s.create_project("Tez").unwrap();
        s.set_active_project(tez.id).unwrap();
        let t = s.record(&text_item("tez notu", at(2))).unwrap().id();
        let ids = |rows: Vec<super::super::Row>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();

        assert_eq!(ids(s.by_slice(Slice::Recent, 10).unwrap()), [t]);
        assert_eq!(ids(s.by_slice(Slice::Text, 10).unwrap()), [t]);
        let counts: std::collections::HashMap<_, _> = s.slice_counts().unwrap().into_iter().collect();
        assert_eq!(counts[&Slice::Recent], 1);
        // Yazarak arama bütün projelere bakar, dilim içinde de.
        assert_eq!(ids(s.search("notu", None, 10).unwrap()), [t, genel]);
        assert_eq!(ids(s.search("notu", Some(Slice::Text), 10).unwrap()), [t, genel]);

        // Genel bütün kopyaları gösterir.
        s.set_active_project(DEFAULT_PROJECT_ID).unwrap();
        assert_eq!(ids(s.by_slice(Slice::Recent, 10).unwrap()), [t, genel]);
        let counts: std::collections::HashMap<_, _> = s.slice_counts().unwrap().into_iter().collect();
        assert_eq!(counts[&Slice::Recent], 2);
    }

    #[test]
    fn switching_from_the_toast_moves_the_item_and_later_copies() {
        let mut s = store();
        let tez = s.create_project("Tez").unwrap();
        let a = s.record(&text_item("yanlış projede", at(1))).unwrap().id();
        assert_eq!(s.item_projects(a).unwrap(), [DEFAULT_PROJECT_ID]);

        let active = s.switch_project_for(a, tez.id).unwrap();
        assert_eq!(active.id, tez.id);
        assert_eq!(s.item_projects(a).unwrap(), [tez.id]);
        let b = s.record(&text_item("sonraki", at(2))).unwrap().id();
        assert_eq!(s.item_projects(b).unwrap(), [tez.id]);

        // Aynı projeyi seçmek bir şey değiştirmez; olmayan proje reddedilir.
        s.switch_project_for(a, tez.id).unwrap();
        assert_eq!(s.item_projects(a).unwrap(), [tez.id]);
        assert!(matches!(s.switch_project_for(a, 999), Err(StoreError::ProjectNotFound)));
        assert_eq!(s.item_projects(a).unwrap(), [tez.id]);
    }

    #[test]
    fn deleting_an_item_removes_its_project_tags() {
        let mut s = store();
        let a = s.record(&text_item("şifre", at(1))).unwrap().id();
        assert_eq!(s.active_project().unwrap().items, 1);
        assert!(s.delete(a).unwrap());
        assert!(s.item_projects(a).unwrap().is_empty());
        assert_eq!(s.active_project().unwrap().items, 0);
    }

    #[test]
    fn names_are_trimmed_unique_and_bounded() {
        let s = store();
        assert_eq!(s.create_project("  Tez  ").unwrap().name, "Tez");
        assert!(matches!(s.create_project("tez"), Err(StoreError::ProjectNameTaken)));
        assert!(matches!(s.create_project("   "), Err(StoreError::InvalidProjectName)));
        assert!(matches!(s.create_project(&"x".repeat(41)), Err(StoreError::InvalidProjectName)));
        assert!(matches!(s.rename_project(DEFAULT_PROJECT_ID, "TEZ"), Err(StoreError::ProjectNameTaken)));
        s.rename_project(DEFAULT_PROJECT_ID, "Kişisel").unwrap();
        assert_eq!(s.active_project().unwrap().name, "Kişisel");
    }

    #[test]
    fn projects_get_different_colors() {
        let s = store();
        let a = s.create_project("A").unwrap();
        let b = s.create_project("B").unwrap();
        let default = s.active_project().unwrap();
        assert_ne!(a.color, default.color);
        assert_ne!(a.color, b.color);
    }

    #[test]
    fn deleting_a_project_keeps_its_copies_and_falls_back_to_default() {
        let mut s = store();
        let tez = s.create_project("Tez").unwrap();
        s.set_active_project(tez.id).unwrap();
        let a = s.record(&text_item("not", at(1))).unwrap().id();
        s.delete_project(tez.id).unwrap();

        assert_eq!(s.count().unwrap(), 1);
        assert!(s.item_projects(a).unwrap().is_empty());
        assert_eq!(s.active_project().unwrap().id, DEFAULT_PROJECT_ID);
        assert!(matches!(s.delete_project(DEFAULT_PROJECT_ID), Err(StoreError::DefaultProjectLocked)));
        assert!(matches!(s.delete_project(tez.id), Err(StoreError::ProjectNotFound)));
        assert!(matches!(s.set_active_project(tez.id), Err(StoreError::ProjectNotFound)));
    }

    #[test]
    fn deleting_an_item_removes_its_tags() {
        let mut s = store();
        let a = s.record(&text_item("x", at(1))).unwrap().id();
        s.delete(a).unwrap();
        assert_eq!(s.projects().unwrap()[0].items, 0);
    }

    #[test]
    fn upgrading_from_v3_puts_old_copies_in_the_default_project() {
        let s = store();
        s.conn
            .execute_batch(
                "DROP TABLE item_notes; DROP TABLE item_images; DROP TABLE item_keys; DROP TABLE item_vectors; DROP INDEX items_context_at; ALTER TABLE items DROP COLUMN context; ALTER TABLE items DROP COLUMN context_at_ms; DROP TABLE snippets; ALTER TABLE items DROP COLUMN vault_id; DROP TABLE vault; DROP TABLE item_links; ALTER TABLE items DROP COLUMN sensitive; DROP TABLE image_text; DROP TABLE thumbnails; DROP TABLE item_user_categories; DROP TABLE user_categories;
                 DROP TABLE project_apps; DROP TABLE item_projects; DROP TABLE projects; DROP TABLE settings;
                 INSERT INTO items (hash, kind, plain, size_bytes, created_at_ms, last_used_at_ms)
                 VALUES (x'01', 'text', 'eski', 4, 1, 1);
                 PRAGMA user_version = 3;",
            )
            .unwrap();
        s.migrate(3).unwrap();
        assert_eq!(s.projects().unwrap()[0].items, 1);
    }

    #[test]
    fn a_project_can_get_a_colour_and_an_emoji() {
        let s = store();
        let tez = s.create_project("Tez").unwrap();
        s.set_project_color(tez.id, "#FF8800").unwrap();
        s.set_project_icon(tez.id, " 📚 ").unwrap();
        let p = s.projects().unwrap().into_iter().find(|p| p.id == tez.id).unwrap();
        assert_eq!(p.color, "#ff8800");
        assert_eq!(p.icon, "📚");
        // Simge boş bırakılabilir.
        s.set_project_icon(tez.id, "").unwrap();
        assert_eq!(s.projects().unwrap()[1].icon, "");
    }

    #[test]
    fn bad_colours_and_icons_are_refused() {
        let s = store();
        for bad in ["red", "#12345", "#1234567", "#gg0000", ""] {
            assert!(matches!(s.set_project_color(DEFAULT_PROJECT_ID, bad), Err(StoreError::InvalidProjectStyle)), "{bad}");
        }
        for bad in ["a b", "çok uzun bir simge", "x\ny"] {
            assert!(matches!(s.set_project_icon(DEFAULT_PROJECT_ID, bad), Err(StoreError::InvalidProjectStyle)), "{bad}");
        }
        assert!(matches!(s.set_project_color(999, "#000000"), Err(StoreError::ProjectNotFound)));
    }

    #[test]
    fn app_rules_are_cleaned_and_kept_per_project() {
        let s = store();
        let tez = s.create_project("Tez").unwrap();
        s.set_project_apps(tez.id, &["C:\\Apps\\Code.exe".into(), "code".into(), " ".into(), "WINWORD.EXE".into()])
            .unwrap();
        let p = s.projects().unwrap().into_iter().find(|p| p.id == tez.id).unwrap();
        assert_eq!(p.apps, ["code", "winword"]);
        assert!(s.projects().unwrap()[0].apps.is_empty());
    }

    #[test]
    fn a_copy_from_a_ruled_app_also_goes_to_that_project() {
        let mut s = store();
        let tez = s.create_project("Tez").unwrap();
        let kod = s.create_project("Kod").unwrap();
        s.set_project_apps(tez.id, &["notepad".into()]).unwrap();
        s.set_project_apps(kod.id, &["notepad".into()]).unwrap();
        // Etkin proje Genel; kopya notepad.exe'den: Genel + iki kural projesi.
        let a = s.record(&text_item("not", at(1))).unwrap().id();
        assert_eq!(s.item_projects(a).unwrap(), [DEFAULT_PROJECT_ID, tez.id, kod.id]);
        // Başka uygulamadan gelen kopya yalnızca etkin projeye gider.
        let mut other = text_item("başka", at(2));
        other.source_app = Some("chrome.exe".into());
        let b = s.record(&other).unwrap().id();
        assert_eq!(s.item_projects(b).unwrap(), [DEFAULT_PROJECT_ID]);
    }

    #[test]
    fn deleting_a_project_removes_its_rules() {
        let mut s = store();
        let tez = s.create_project("Tez").unwrap();
        s.set_project_apps(tez.id, &["notepad".into()]).unwrap();
        s.delete_project(tez.id).unwrap();
        let a = s.record(&text_item("not", at(1))).unwrap().id();
        assert_eq!(s.item_projects(a).unwrap(), [DEFAULT_PROJECT_ID]);
        let rules: i64 = s.conn.query_row("SELECT COUNT(*) FROM project_apps", [], |r| r.get(0)).unwrap();
        assert_eq!(rules, 0);
    }
}
