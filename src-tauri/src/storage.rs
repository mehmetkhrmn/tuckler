//! Şifreli geçmiş deposu (SQLCipher).
//!
//! Her kopya tek satırdır; aynı içerik (aynı özet) yeniden kopyalanınca yeni
//! satır açılmaz, mevcut satırın `last_used_at_ms` değeri güncellenir ve
//! öğe listenin en üstüne çıkar. Sabitlenmiş öğeler saklama süresinden muaftır.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

mod projects;
mod edit;
mod backup;
mod notes;
pub use notes::MAX_NOTE;
pub use edit::Edited;
mod quota;
mod image_text;
mod links;
mod sensitive;
mod snippets;
mod settings;
mod images;
mod thumbnails;
mod topics;
mod vault;
pub use links::RelatedRow;
pub use vault::VaultEntry;
mod user_categories;
pub use projects::{Project, DEFAULT_PROJECT_ID};

use crate::category::{self, Category};
use crate::watcher::{ClipContent, ClipItem};

/// Saklama süresi: 3 ay (90 gün). Sabitlenmiş öğeler silinmez.
/// Bulanık aramada taranan en fazla öğe ve her öğeden bakılan karakter sayısı.
const FUZZY_ITEMS: usize = 5000;
const FUZZY_CHARS: usize = 1000;

pub const RETENTION: Duration = Duration::from_secs(90 * 24 * 60 * 60);

/// Veritabanı şemasının sürümü; `PRAGMA user_version` içinde tutulur.
const SCHEMA_VERSION: i32 = 19;

/// SQLCipher anahtarı: 32 bayt ham anahtar (türetme yapılmaz).
pub type Key = [u8; 32];

#[derive(Debug)]
pub enum StoreError {
    /// Anahtar yanlış ya da dosya bir Tuckler veritabanı değil.
    WrongKeyOrNotADatabase,
    /// SQLCipher olmadan derlenmiş SQLite; şifreleme yok, açmayı reddederiz.
    CipherUnavailable,
    /// Dosya bu sürümün bilmediği daha yeni bir şemayla yazılmış.
    SchemaTooNew { found: i32 },
    /// Proje adı boş ya da çok uzun.
    InvalidProjectName,
    /// Bu adda bir proje zaten var.
    ProjectNameTaken,
    /// Proje rengi `#rrggbb` değil ya da simge tek bir emoji değil.
    InvalidProjectStyle,
    /// Varsayılan proje silinemez.
    DefaultProjectLocked,
    ProjectNotFound,
    /// Kullanıcı kategorisinin kuralı geçersiz; ileti kullanıcıya gösterilir.
    InvalidCategory(String),
    CategoryNameTaken,
    CategoryNotFound,
    /// Snippet adı ya da metni geçersiz; ileti kullanıcıya gösterilir.
    InvalidSnippet(String),
    SnippetNameTaken,
    SnippetNotFound,
    Sql(rusqlite::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongKeyOrNotADatabase => write!(f, "wrong key or not a Tuckler database"),
            Self::CipherUnavailable => write!(f, "SQLite was built without SQLCipher"),
            Self::SchemaTooNew { found } => write!(f, "database schema {found} is newer than supported"),
            Self::InvalidProjectName => write!(f, "project name must be 1-40 characters"),
            Self::ProjectNameTaken => write!(f, "a project with this name already exists"),
            Self::InvalidProjectStyle => write!(f, "project colour must be #rrggbb and the icon a single emoji"),
            Self::DefaultProjectLocked => write!(f, "the default project cannot be deleted"),
            Self::ProjectNotFound => write!(f, "project not found"),
            Self::InvalidCategory(why) => write!(f, "{why}"),
            Self::CategoryNameTaken => write!(f, "A category with this name already exists"),
            Self::CategoryNotFound => write!(f, "category not found"),
            Self::InvalidSnippet(why) => write!(f, "{why}"),
            Self::SnippetNameTaken => write!(f, "A snippet with this name already exists"),
            Self::SnippetNotFound => write!(f, "snippet not found"),
            Self::Sql(e) => write!(f, "sqlite: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sql(e)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// `record` çağrısının sonucu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recorded {
    /// Yeni satır açıldı.
    Inserted(i64),
    /// Aynı içerik zaten vardı; en üste taşındı.
    Bumped(i64),
}

impl Recorded {
    pub fn id(self) -> i64 {
        match self {
            Self::Inserted(id) | Self::Bumped(id) => id,
        }
    }
}

/// Listeleme için içeriksiz satır özeti.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: i64,
    pub kind: String,
    pub preview: String,
    pub size_bytes: usize,
    pub source_app: Option<String>,
    pub created_at_ms: u64,
    pub last_used_at_ms: u64,
    pub pinned: bool,
    /// Metnin akıllı kategorisi; düz metin, resim ve dosyalarda yok.
    pub category: Option<Category>,
    /// "Save anyway" ile kaydedilen gizli içerik; süresi dolunca silinir.
    pub sensitive: bool,
    /// Kasa token'ı: metin yalnızca maskeli etiket; gerçek değer kasada.
    pub vault: bool,
    /// Kullanıcının kopyaya yazdığı not.
    pub note: Option<String>,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Dosyayı açar (yoksa oluşturur), anahtarı uygular ve şemayı hazırlar.
    pub fn open(path: &Path, key: &Key) -> Result<Self> {
        Self::init(Connection::open(path)?, key)
    }

    /// Testler için bellek içi, yine şifreli veritabanı.
    pub fn open_in_memory(key: &Key) -> Result<Self> {
        Self::init(Connection::open_in_memory()?, key)
    }

    fn init(conn: Connection, key: &Key) -> Result<Self> {
        // Anahtar ilk komut olmalı. Ham anahtar biçimi: x'<64 hex>'.
        conn.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex(key)))?;

        let cipher: Option<String> = conn
            .query_row("PRAGMA cipher_version", [], |r| r.get(0))
            .optional()?;
        if cipher.is_none_or(|v| v.is_empty()) {
            return Err(StoreError::CipherUnavailable);
        }

        // Yanlış anahtar ilk okumada ortaya çıkar.
        let version: i32 = match conn.query_row("PRAGMA user_version", [], |r| r.get(0)) {
            Ok(v) => v,
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.code == rusqlite::ErrorCode::NotADatabase =>
            {
                return Err(StoreError::WrongKeyOrNotADatabase);
            }
            Err(e) => return Err(e.into()),
        };
        if version > SCHEMA_VERSION {
            return Err(StoreError::SchemaTooNew { found: version });
        }

        // Silinen veri dosyada iz bırakmasın.
        conn.execute_batch(
            "PRAGMA secure_delete = ON;
             PRAGMA foreign_keys = ON;",
        )?;

        let store = Self { conn };
        store.migrate(version)?;
        Ok(store)
    }

    fn migrate(&self, from: i32) -> Result<()> {
        if from < 1 {
            self.conn.execute_batch(
                "BEGIN;
                 CREATE TABLE items (
                     id              INTEGER PRIMARY KEY,
                     hash            BLOB    NOT NULL UNIQUE,
                     kind            TEXT    NOT NULL CHECK (kind IN ('text', 'files', 'image')),
                     plain           TEXT,
                     html            TEXT,
                     rtf             TEXT,
                     files           TEXT,
                     image           BLOB,
                     size_bytes      INTEGER NOT NULL,
                     source_app      TEXT,
                     created_at_ms   INTEGER NOT NULL,
                     last_used_at_ms INTEGER NOT NULL,
                     pinned          INTEGER NOT NULL DEFAULT 0
                 );
                 CREATE INDEX items_recent ON items (last_used_at_ms DESC);
                 PRAGMA user_version = 1;
                 COMMIT;",
            )?;
        }
        if from < 2 {
            // Dairesel menünün kullanıma göre sıralanması için dilim kullanım sayıları.
            self.conn.execute_batch(
                "BEGIN;
                 CREATE TABLE slice_usage (
                     slice TEXT PRIMARY KEY,
                     uses  INTEGER NOT NULL DEFAULT 0
                 );
                 PRAGMA user_version = 2;
                 COMMIT;",
            )?;
        }
        if from < 3 {
            // Akıllı kategori sütunu; mevcut metinler bir kez sınıflandırılır.
            let tx = self.conn.unchecked_transaction()?;
            tx.execute_batch("ALTER TABLE items ADD COLUMN category TEXT;")?;
            let texts: Vec<(i64, String)> = {
                let mut stmt = tx.prepare("SELECT id, plain FROM items WHERE kind = 'text' AND plain IS NOT NULL")?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for (id, plain) in texts {
                if let Some(cat) = category::classify_on_disk(&plain) {
                    tx.execute("UPDATE items SET category = ?2 WHERE id = ?1", params![id, cat.id()])?;
                }
            }
            tx.execute_batch("PRAGMA user_version = 3;")?;
            tx.commit()?;
        }
        if from < 4 {
            projects::migrate_v4(&self.conn)?;
        }
        if from < 5 {
            // Resim kategorileri (ekran görüntüsü / fotoğraf); mevcut resimler bir kez ayrılır.
            let tx = self.conn.unchecked_transaction()?;
            let screens = category::screen_sizes();
            let images: Vec<(i64, Vec<u8>, Option<String>)> = {
                let mut stmt = tx.prepare("SELECT id, image, source_app FROM items WHERE kind = 'image' AND image IS NOT NULL")?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for (id, bmp, app) in images {
                if let Some(cat) = category::classify_image(&bmp, app.as_deref(), &screens) {
                    tx.execute("UPDATE items SET category = ?2 WHERE id = ?1", params![id, cat.id()])?;
                }
            }
            tx.execute_batch("PRAGMA user_version = 5;")?;
            tx.commit()?;
        }
        if from < 6 {
            user_categories::migrate_v6(&self.conn)?;
        }
        if from < 7 {
            thumbnails::migrate_v7(&self.conn)?;
        }
        if from < 8 {
            image_text::migrate_v8(&self.conn)?;
        }
        if from < 9 {
            sensitive::migrate_v9(&self.conn)?;
        }
        if from < 10 {
            links::migrate_v10(&self.conn)?;
        }
        if from < 11 {
            vault::migrate_v11(&self.conn)?;
        }
        if from < 12 {
            snippets::migrate_v12(&self.conn)?;
        }
        if from < 13 {
            projects::migrate_v13(&self.conn)?;
        }
        if from < 14 {
            snippets::migrate_v14(&self.conn)?;
        }
        if from < 15 {
            topics::migrate_v15(&self.conn)?;
        }
        if from < 16 {
            links::migrate_v16(&self.conn)?;
        }
        if from < 17 {
            images::migrate_v17(&self.conn)?;
        }
        if from < 18 {
            notes::migrate_v18(&self.conn)?;
        }
        if from < 19 {
            // IP adresi kategorisi: daha önce sayı ya da düz metin sayılan adresler bir kez taşınır.
            let tx = self.conn.unchecked_transaction()?;
            let texts: Vec<(i64, String)> = {
                let mut stmt = tx.prepare(
                    "SELECT id, plain FROM items
                     WHERE kind = 'text' AND plain IS NOT NULL AND (category IS NULL OR category = 'number')",
                )?;
                let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
                rows.collect::<rusqlite::Result<_>>()?
            };
            for (id, plain) in texts {
                if category::is_ip(plain.trim()) {
                    tx.execute("UPDATE items SET category = ?2 WHERE id = ?1", params![id, Category::Ip.id()])?;
                }
            }
            tx.execute_batch("PRAGMA user_version = 19;")?;
            tx.commit()?;
        }
        Ok(())
    }

    /// Kopyayı kaydeder; aynı içerik varsa en üste taşır.
    pub fn record(&mut self, item: &ClipItem) -> Result<Recorded> {
        let at = to_ms(item.captured_at);
        let tx = self.conn.transaction()?;

        let existing: Option<i64> = tx
            .query_row("SELECT id FROM items WHERE hash = ?1", [&item.hash[..]], |r| r.get(0))
            .optional()?;

        let outcome = if let Some(id) = existing {
            // Kaynak uygulama en son kopyalayan olur; içerik aynı kalır.
            tx.execute(
                "UPDATE items SET last_used_at_ms = ?2, source_app = ?3 WHERE id = ?1",
                params![id, at, item.source_app],
            )?;
            Recorded::Bumped(id)
        } else {
            let (kind, plain, html, rtf, files, image) = columns(&item.content);
            let category = match &item.content {
                // Kendi aracımızın görüntüsü, alındığı uygulamayla etiketlense de ekran görüntüsüdür.
                ClipContent::Image { .. } if item.origin.screenshot => Some(Category::Screenshot),
                ClipContent::Image { bmp } => category::classify_image_now(bmp, item.source_app.as_deref()),
                _ => plain.and_then(category::classify_on_disk),
            }
            .map(Category::id);
            tx.execute(
                "INSERT INTO items (hash, kind, plain, html, rtf, files, size_bytes,
                                    source_app, created_at_ms, last_used_at_ms, category)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10)",
                params![
                    &item.hash[..],
                    kind,
                    plain,
                    html,
                    rtf,
                    files,
                    item.content.size_bytes() as i64,
                    item.source_app,
                    at,
                    category,
                ],
            )?;
            let id = tx.last_insert_rowid();
            // Resim ayrı tabloda: satırın ortasındaki büyük blob her liste sorgusunu yavaşlatırdı.
            if let Some(bmp) = image {
                tx.execute("INSERT INTO item_images (item_id, image) VALUES (?1, ?2)", params![id, bmp])?;
            }
            user_categories::classify_new(&tx, id)?;
            Recorded::Inserted(id)
        };
        // Kopyanın yapıldığı pencere (aynı sekme bağı); her kopyada yenilenir.
        tx.execute(
            "UPDATE items SET context = ?2, context_at_ms = ?3 WHERE id = ?1",
            params![outcome.id(), item.origin.context, at],
        )?;
        // Etkin projenin etiketi; aynı içerik başka projede kopyalanırsa o da eklenir.
        tx.execute(
            &format!("INSERT OR IGNORE INTO item_projects (item_id, project_id) VALUES (?1, {})", projects::ACTIVE_SQL),
            [outcome.id()],
        )?;
        // Proje kuralları (OQ-105): kaynak uygulamayı isteyen her projeye de eklenir.
        if let Some(app) = item.source_app.as_deref() {
            tx.execute(
                "INSERT OR IGNORE INTO item_projects (item_id, project_id)
                 SELECT ?1, project_id FROM project_apps WHERE app = ?2",
                params![outcome.id(), crate::user_category::app_key(app)],
            )?;
        }

        tx.commit()?;
        Ok(outcome)
    }

    /// En son kullanılandan başlayarak en fazla `limit` satır.
    pub fn recent(&self, limit: usize) -> Result<Vec<Row>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROW_COLUMNS} FROM items ORDER BY last_used_at_ms DESC, id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], read_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Tek bir satırın özeti.
    pub fn row(&self, id: i64) -> Result<Option<Row>> {
        self.conn
            .query_row(&format!("SELECT {ROW_COLUMNS} FROM items WHERE id = ?1"), [id], read_row)
            .optional()
            .map_err(Into::into)
    }

    /// Bir dilimdeki öğeler, en son kullanılan önce. Yalnızca etkin projenin
    /// kopyaları gelir; projeler birbirinden ayrı durur (aramada değil).
    pub fn by_slice(&self, slice: Slice, limit: usize) -> Result<Vec<Row>> {
        let filter = slice.sql_filter();
        let project = project_scope();
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROW_COLUMNS} FROM items WHERE ({filter}) AND {project}
             ORDER BY last_used_at_ms DESC, id DESC LIMIT ?1"
        ))?;
        let rows = stmt.query_map([limit as i64], read_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Metin, dosya adları ve resimlerdeki yazıda arama. Önce aynen geçenler (en son
    /// kullanılan önce), sonra yer kalırsa bulanık eşleşenler (yazım hatası, eksik harf;
    /// en iyi eşleşen önce). `within` verilirse yalnızca o dilimin içinde aranır.
    /// Arama bütün projelere bakar.
    pub fn search(&self, query: &str, within: Option<Slice>, limit: usize) -> Result<Vec<Row>> {
        self.search_with(query, within, limit, true)
    }

    /// `search` gibi; `fuzzy` kapalıysa yalnızca aynen geçenler döner (ayar).
    pub fn search_with(&self, query: &str, within: Option<Slice>, limit: usize, fuzzy: bool) -> Result<Vec<Row>> {
        let mut rows = self.search_exact(query, within, limit)?;
        if !fuzzy {
            return Ok(rows);
        }
        if rows.len() >= limit || query.trim().is_empty() {
            return Ok(rows);
        }
        let found: std::collections::HashSet<i64> = rows.iter().map(|r| r.id).collect();
        let scope = within.unwrap_or(Slice::Recent).sql_filter();
        // Her öğenin başı yeter; dev metinlerin tamamını taramak aramayı yavaşlatırdı.
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, substr(COALESCE(plain, ''), 1, {FUZZY_CHARS}) || ' ' || substr(COALESCE(files, ''), 1, {FUZZY_CHARS})
                    || ' ' || COALESCE((SELECT substr(text, 1, {FUZZY_CHARS}) FROM image_text WHERE item_id = items.id), '')
             FROM items WHERE ({scope})
             ORDER BY last_used_at_ms DESC, id DESC LIMIT {FUZZY_ITEMS}"
        ))?;
        let candidates = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        let mut scored = Vec::new();
        for (order, c) in candidates.enumerate() {
            let (id, text) = c?;
            if found.contains(&id) {
                continue;
            }
            if let Some(s) = crate::fuzzy::score(query, &text) {
                scored.push((s, order, id));
            }
        }
        // En iyi puan önce; eşitlikte en son kullanılan önce.
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, _, id) in scored.into_iter().take(limit - rows.len()) {
            if let Some(row) = self.row(id)? {
                rows.push(row);
            }
        }
        Ok(rows)
    }

    fn search_exact(&self, query: &str, within: Option<Slice>, limit: usize) -> Result<Vec<Row>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let escaped: String = query
            .chars()
            .flat_map(|c| match c {
                '%' | '_' | '\\' => vec!['\\', c],
                c => vec![c],
            })
            .collect();
        let pattern = format!("%{escaped}%");
        let scope = within.unwrap_or(Slice::Recent).sql_filter();
        let ocr = image_text::SEARCH_SQL;
        let notes = notes::SEARCH_SQL;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ROW_COLUMNS} FROM items
             WHERE (plain LIKE ?1 ESCAPE '\\' OR files LIKE ?1 ESCAPE '\\' OR {ocr} OR {notes}) AND ({scope})
             ORDER BY last_used_at_ms DESC, id DESC LIMIT ?2"
        ))?;
        let rows = stmt.query_map(params![pattern, limit as i64], read_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Her dilimdeki öğe sayısı (boş dilimleri soluk göstermek için); etkin projede.
    pub fn slice_counts(&self) -> Result<Vec<(Slice, usize)>> {
        let project = project_scope();
        self.all_slices()?
            .into_iter()
            .map(|slice| {
                let n: i64 = self.conn.query_row(
                    &format!("SELECT COUNT(*) FROM items WHERE ({}) AND {project}", slice.sql_filter()),
                    [],
                    |r| r.get(0),
                )?;
                Ok((slice, n as usize))
            })
            .collect()
    }

    /// Bir dilimden yapıştırma yapıldığını kaydeder.
    pub fn note_slice_use(&self, slice: Slice) -> Result<()> {
        self.conn.execute(
            "INSERT INTO slice_usage (slice, uses) VALUES (?1, 1)
             ON CONFLICT(slice) DO UPDATE SET uses = uses + 1",
            [slice.id()],
        )?;
        Ok(())
    }

    /// Dilimlerin çemberdeki sırası: "Son kopyalananlar" hep ilk, "Konular" hep ikinci (ilk
    /// sayfada kalsın diye); sonra dolu
    /// dilimler en çok kullanılandan aza, boş dilimler en sonda. Eşitlikte
    /// varsayılan sıra korunur. Çember bunu 8'lik sayfalar halinde gösterir.
    pub fn slice_order(&self) -> Result<Vec<Slice>> {
        let mut uses = std::collections::HashMap::new();
        let mut stmt = self.conn.prepare("SELECT slice, uses FROM slice_usage")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))?;
        for row in rows {
            let (slice, n) = row?;
            uses.insert(slice, n);
        }
        let counts: std::collections::HashMap<_, _> = self.slice_counts()?.into_iter().collect();
        let mut rest: Vec<Slice> = self
            .all_slices()?
            .into_iter()
            .filter(|s| !matches!(s, Slice::Recent | Slice::Project | Slice::Topics))
            .collect();
        // sort_by_key kararlıdır: eşit anahtarda ALL sırası kalır.
        rest.sort_by_key(|s| {
            let empty = counts.get(s).copied().unwrap_or(0) == 0;
            (empty, std::cmp::Reverse(uses.get(&s.id()).copied().unwrap_or(0)))
        });
        // Ayrı bir proje dilimi yok: bütün dilimler zaten etkin projenin.
        let mut order = vec![Slice::Recent, Slice::Topics];
        order.extend(rest);
        Ok(order)
    }

    /// Sabit dilimler ve her kullanıcı kategorisi için bir dilim.
    pub fn all_slices(&self) -> Result<Vec<Slice>> {
        let mut all: Vec<Slice> = Slice::ALL.into_iter().filter(|s| *s != Slice::Project).collect();
        all.extend(self.user_categories()?.into_iter().map(|c| Slice::User(c.id)));
        Ok(all)
    }

    /// Bir öğenin tam içeriği (yapıştırma için).
    pub fn content(&self, id: i64) -> Result<Option<ClipContent>> {
        self.conn
            .query_row(
                "SELECT kind, plain, html, rtf, files, (SELECT image FROM item_images WHERE item_id = items.id)
                 FROM items WHERE id = ?1",
                [id],
                |r| {
                    let kind: String = r.get(0)?;
                    Ok(match kind.as_str() {
                        "files" => {
                            let joined: String = r.get::<_, Option<String>>(4)?.unwrap_or_default();
                            ClipContent::Files(split_files(&joined))
                        }
                        "image" => ClipContent::Image { bmp: r.get::<_, Option<Vec<u8>>>(5)?.unwrap_or_default() },
                        _ => ClipContent::Text {
                            plain: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                            html: r.get(2)?,
                            rtf: r.get(3)?,
                        },
                    })
                },
            )
            .optional()
            .map_err(Into::into)
    }

    pub fn set_pinned(&self, id: i64, pinned: bool) -> Result<bool> {
        let n = self
            .conn
            .execute("UPDATE items SET pinned = ?2 WHERE id = ?1", params![id, pinned as i64])?;
        Ok(n == 1)
    }

    pub fn delete(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM items WHERE id = ?1", [id])? == 1)
    }

    /// `now - RETENTION` öncesinde son kez kullanılmış, sabitlenmemiş öğeleri siler.
    /// Açılışta çağrılır. Silinen satır sayısını döndürür.
    pub fn purge_expired(&self, now: SystemTime) -> Result<usize> {
        let cutoff = to_ms(now.checked_sub(RETENTION).unwrap_or(UNIX_EPOCH));
        Ok(self.conn.execute(
            "DELETE FROM items WHERE pinned = 0 AND vault_id IS NULL AND last_used_at_ms < ?1",
            [cutoff],
        )?)
    }

    pub fn count(&self) -> Result<usize> {
        Ok(self.conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get::<_, i64>(0))? as usize)
    }
}

/// Dairesel menünün dilimleri: sabit dilimler, her akıllı kategori ve her
/// kullanıcı kategorisi için bir dilim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slice {
    Recent,
    Pinned,
    /// Hiçbir kategoriye uymayan düz metin.
    Text,
    Category(Category),
    Image,
    Files,
    /// Etkin projenin kopyaları; çemberde projenin adıyla görünür.
    Project,
    /// Kullanıcı kategorisi (kimliğiyle).
    User(i64),
    /// Konusu olan bütün kopyalar; çemberde konuların alt halkasını açar.
    Topics,
    /// Tek bir konu (`topic::LABELS` sırası).
    Topic(u8),
}

impl Slice {
    /// Varsayılan sıra; kullanım ve doluluk bu sırayı değiştirir.
    pub const ALL: [Slice; 19] = [
        Slice::Recent,
        Slice::Project,
        Slice::Topics,
        Slice::Pinned,
        Slice::Text,
        Slice::Category(Category::Link),
        Slice::Image,
        Slice::Category(Category::Screenshot),
        Slice::Category(Category::Photo),
        Slice::Files,
        Slice::Category(Category::Email),
        Slice::Category(Category::Phone),
        Slice::Category(Category::Iban),
        Slice::Category(Category::Color),
        Slice::Category(Category::Json),
        Slice::Category(Category::Path),
        Slice::Category(Category::Ip),
        Slice::Category(Category::Number),
        Slice::Category(Category::Date),
    ];

    pub fn id(self) -> String {
        match self {
            Slice::Recent => "recent".into(),
            Slice::Pinned => "pinned".into(),
            Slice::Text => "text".into(),
            Slice::Category(c) => c.id().into(),
            Slice::Image => "image".into(),
            Slice::Files => "files".into(),
            Slice::Project => "project".into(),
            Slice::User(id) => format!("user-{id}"),
            Slice::Topics => "topics".into(),
            Slice::Topic(t) => format!("topic-{}", crate::topic::LABELS[t as usize]),
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        if let Some(n) = id.strip_prefix("user-") {
            return n.parse().ok().filter(|n| *n > 0).map(Slice::User);
        }
        if let Some(t) = id.strip_prefix("topic-") {
            return crate::topic::label_index(t).map(|t| Slice::Topic(t as u8));
        }
        Self::ALL.into_iter().find(|s| s.id() == id)
    }

    fn sql_filter(self) -> String {
        match self {
            Slice::Recent => "1".into(),
            Slice::Pinned => "pinned = 1".into(),
            Slice::Text => "kind = 'text' AND category IS NULL".into(),
            // Kimlikler sabit dizgelerdir; kullanıcı girdisi değildir.
            Slice::Category(c) => format!("category = '{}'", c.id()),
            Slice::Image => "kind = 'image'".into(),
            Slice::Files => "kind = 'files'".into(),
            Slice::Project => format!(
                "id IN (SELECT item_id FROM item_projects WHERE project_id = {})",
                projects::ACTIVE_SQL
            ),
            // Kimlik bir sayıdır; SQL'e güvenle girer.
            Slice::User(id) => user_categories::member_sql(id),
            Slice::Topics => topics::ANY_SQL.into(),
            Slice::Topic(t) => topics::member_sql(t as usize),
        }
    }
}

/// Dilimlerin proje sınırı: varsayılan proje ("Genel") etkinse bütün kopyalar,
/// başka bir proje etkinse yalnızca onun kopyaları.
fn project_scope() -> String {
    format!(
        "({active} = {default} OR {own})",
        active = projects::ACTIVE_SQL,
        default = DEFAULT_PROJECT_ID,
        own = Slice::Project.sql_filter()
    )
}

const ROW_COLUMNS: &str = "id, kind, plain, files, size_bytes, source_app, \
                           created_at_ms, last_used_at_ms, pinned, category, sensitive, vault_id, \
                           (SELECT note FROM item_notes WHERE item_id = items.id)";

fn read_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Row> {
    let kind: String = r.get(1)?;
    let plain: Option<String> = r.get(2)?;
    let files: Option<String> = r.get(3)?;
    let size = r.get::<_, i64>(4)? as usize;
    Ok(Row {
        id: r.get(0)?,
        preview: preview(&kind, plain.as_deref(), files.as_deref(), size),
        kind,
        size_bytes: size,
        source_app: r.get(5)?,
        created_at_ms: r.get::<_, i64>(6)? as u64,
        last_used_at_ms: r.get::<_, i64>(7)? as u64,
        pinned: r.get::<_, i64>(8)? != 0,
        category: r.get::<_, Option<String>>(9)?.as_deref().and_then(Category::from_id),
        sensitive: r.get::<_, i64>(10)? != 0,
        vault: r.get::<_, Option<i64>>(11)?.is_some(),
        note: r.get(12)?,
    })
}

type Columns<'a> = (
    &'static str,
    Option<&'a str>,
    Option<&'a str>,
    Option<&'a str>,
    Option<String>,
    Option<&'a [u8]>,
);

fn columns(content: &ClipContent) -> Columns<'_> {
    match content {
        ClipContent::Text { plain, html, rtf } => {
            ("text", Some(plain), html.as_deref(), rtf.as_deref(), None, None)
        }
        ClipContent::Files(paths) => ("files", None, None, None, Some(join_files(paths)), None),
        ClipContent::Image { bmp } => ("image", None, None, None, None, Some(bmp)),
    }
}

/// Windows yolları satır sonu içeremez; satır başına bir yol yeterli.
fn join_files(paths: &[PathBuf]) -> String {
    paths.iter().map(|p| p.to_string_lossy()).collect::<Vec<_>>().join("\n")
}

fn split_files(joined: &str) -> Vec<PathBuf> {
    joined.lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect()
}

const PREVIEW_CHARS: usize = 200;

fn preview(kind: &str, plain: Option<&str>, files: Option<&str>, size: usize) -> String {
    match kind {
        "files" => files_preview(&split_files(files.unwrap_or_default())),
        "image" => format!("Image ({} KB)", size.div_ceil(1024)),
        _ => truncate_chars(plain.unwrap_or_default().trim(), PREVIEW_CHARS),
    }
}

/// Dosya listesinin önizlemesi: yalnızca dosya adları, virgülle.
pub(crate) fn files_preview(paths: &[PathBuf]) -> String {
    let names: Vec<String> = paths
        .iter()
        .map(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| p.display().to_string())
        })
        .collect();
    truncate_chars(&names.join(", "), PREVIEW_CHARS)
}

fn truncate_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((idx, _)) => format!("{}…", &s[..idx]),
        None => s.to_string(),
    }
}

fn to_ms(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: Key = [7; 32];
    const DAY: Duration = Duration::from_secs(24 * 60 * 60);

    pub(super) fn at(ms: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_millis(ms)
    }

    pub(super) fn text_item(s: &str, when: SystemTime) -> ClipItem {
        let content = ClipContent::Text { plain: s.into(), html: None, rtf: None };
        ClipItem { hash: content.content_hash(), content, source_app: Some("notepad.exe".into()), captured_at: when, origin: Default::default() }
    }

    pub(super) fn store() -> Store {
        Store::open_in_memory(&KEY).unwrap()
    }

    #[test]
    fn new_text_is_inserted_and_listed() {
        let mut s = store();
        let r = s.record(&text_item("merhaba", at(1_000))).unwrap();
        assert!(matches!(r, Recorded::Inserted(_)));
        let rows = s.recent(10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].preview, "merhaba");
        assert_eq!(rows[0].kind, "text");
        assert_eq!(rows[0].source_app.as_deref(), Some("notepad.exe"));
        assert_eq!(rows[0].created_at_ms, 1_000);
    }

    #[test]
    fn same_content_moves_to_top_without_duplicate() {
        let mut s = store();
        let first = s.record(&text_item("a", at(1_000))).unwrap();
        s.record(&text_item("b", at(2_000))).unwrap();

        let mut again = text_item("a", at(3_000));
        again.source_app = Some("code.exe".into());
        let bumped = s.record(&again).unwrap();

        assert_eq!(bumped, Recorded::Bumped(first.id()));
        assert_eq!(s.count().unwrap(), 2);
        let rows = s.recent(10).unwrap();
        assert_eq!(rows[0].preview, "a");
        assert_eq!(rows[0].last_used_at_ms, 3_000);
        assert_eq!(rows[0].created_at_ms, 1_000);
        assert_eq!(rows[0].source_app.as_deref(), Some("code.exe"));
    }

    #[test]
    fn content_round_trips_for_every_kind() {
        let mut s = store();
        let contents = [
            ClipContent::Text { plain: "p".into(), html: Some("<b>p</b>".into()), rtf: Some("{\\rtf1 p}".into()) },
            ClipContent::Files(vec![PathBuf::from(r"C:\a b\rapor.pdf"), PathBuf::from(r"D:\x.png")]),
            ClipContent::Image { bmp: vec![1, 2, 3, 4] },
        ];
        for c in contents {
            let item = ClipItem { hash: c.content_hash(), content: c.clone(), source_app: None, captured_at: at(5), origin: Default::default() };
            let id = s.record(&item).unwrap().id();
            assert_eq!(s.content(id).unwrap(), Some(c));
        }
        assert_eq!(s.content(9_999).unwrap(), None);
        assert_eq!(s.row(9_999).unwrap(), None);
    }

    #[test]
    fn recent_respects_limit_and_order() {
        let mut s = store();
        for i in 0..5 {
            s.record(&text_item(&format!("t{i}"), at(i * 10))).unwrap();
        }
        let rows = s.recent(3).unwrap();
        let previews: Vec<_> = rows.iter().map(|r| r.preview.as_str()).collect();
        assert_eq!(previews, ["t4", "t3", "t2"]);
    }

    #[test]
    fn purge_removes_only_old_unpinned_items() {
        let mut s = store();
        let now = at(0) + 200 * DAY;
        let old = s.record(&text_item("eski", now - 91 * DAY)).unwrap().id();
        let pinned = s.record(&text_item("sabit", now - 120 * DAY)).unwrap().id();
        let fresh = s.record(&text_item("yeni", now - 89 * DAY)).unwrap().id();
        assert!(s.set_pinned(pinned, true).unwrap());

        assert_eq!(s.purge_expired(now).unwrap(), 1);
        assert_eq!(s.content(old).unwrap(), None);
        assert!(s.content(pinned).unwrap().is_some());
        assert!(s.content(fresh).unwrap().is_some());
    }

    #[test]
    fn bump_resets_the_retention_clock() {
        let mut s = store();
        let now = at(0) + 200 * DAY;
        s.record(&text_item("tekrar", now - 100 * DAY)).unwrap();
        s.record(&text_item("tekrar", now - DAY)).unwrap();
        assert_eq!(s.purge_expired(now).unwrap(), 0);
    }

    #[test]
    fn delete_and_pin_report_missing_rows() {
        let mut s = store();
        let id = s.record(&text_item("x", at(1))).unwrap().id();
        assert!(s.delete(id).unwrap());
        assert!(!s.delete(id).unwrap());
        assert!(!s.set_pinned(id, true).unwrap());
    }

    #[test]
    fn file_on_disk_is_encrypted_and_needs_the_key() {
        let dir = std::env::temp_dir().join(format!("tuckler-store-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("history.db");
        let _ = std::fs::remove_file(&path);

        {
            let mut s = Store::open(&path, &KEY).unwrap();
            s.record(&text_item("gizli-metin-12345", at(1))).unwrap();
        }

        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.starts_with(b"SQLite format 3"), "header must not be plaintext");
        assert!(!raw.windows(17).any(|w| w == b"gizli-metin-12345"), "content must not be plaintext");

        assert!(matches!(Store::open(&path, &[8; 32]), Err(StoreError::WrongKeyOrNotADatabase)));

        let s = Store::open(&path, &KEY).unwrap();
        assert_eq!(s.recent(1).unwrap()[0].preview, "gizli-metin-12345");

        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn ids(rows: &[Row]) -> Vec<&str> {
        rows.iter().map(|r| r.preview.as_str()).collect()
    }

    #[test]
    fn slices_split_items_by_kind_and_link_rule() {
        let mut s = store();
        for (i, t) in ["https://example.com/a", "  www.tuckler.app ", "bkz https://x.com", "düz metin", "HTTP://UPPER.COM"]
            .iter()
            .enumerate()
        {
            s.record(&text_item(t, at(i as u64))).unwrap();
        }
        let img = ClipContent::Image { bmp: vec![0; 10] };
        s.record(&ClipItem { hash: img.content_hash(), content: img, source_app: None, captured_at: at(10), origin: Default::default() }).unwrap();

        assert_eq!(
            ids(&s.by_slice(Slice::Category(Category::Link), 10).unwrap()),
            ["HTTP://UPPER.COM", "www.tuckler.app", "https://example.com/a"]
        );
        assert_eq!(ids(&s.by_slice(Slice::Text, 10).unwrap()), ["düz metin", "bkz https://x.com"]);
        assert_eq!(s.by_slice(Slice::Image, 10).unwrap().len(), 1);
        assert_eq!(s.by_slice(Slice::Files, 10).unwrap().len(), 0);
        assert_eq!(s.by_slice(Slice::Recent, 10).unwrap().len(), 6);

        let counts: std::collections::HashMap<_, _> = s.slice_counts().unwrap().into_iter().collect();
        assert_eq!(counts[&Slice::Category(Category::Link)], 3);
        assert_eq!(counts[&Slice::Text], 2);
        assert_eq!(counts[&Slice::Pinned], 0);
    }

    #[test]
    fn pinned_slice_lists_only_pinned() {
        let mut s = store();
        let a = s.record(&text_item("a", at(1))).unwrap().id();
        s.record(&text_item("b", at(2))).unwrap();
        s.set_pinned(a, true).unwrap();
        assert_eq!(ids(&s.by_slice(Slice::Pinned, 10).unwrap()), ["a"]);
    }

    #[test]
    fn slice_order_follows_usage_but_recent_stays_first() {
        let s = store();
        assert_eq!(s.slice_order().unwrap(), s.all_slices().unwrap());
        assert!(!s.slice_order().unwrap().contains(&Slice::Project));
        let link = Slice::Category(Category::Link);
        for _ in 0..3 {
            s.note_slice_use(Slice::Files).unwrap();
        }
        s.note_slice_use(link).unwrap();
        s.note_slice_use(Slice::Recent).unwrap();
        // Hepsi boşken yalnızca kullanım sayısı belirler.
        assert_eq!(
            s.slice_order().unwrap()[..6],
            [Slice::Recent, Slice::Topics, Slice::Files, link, Slice::Pinned, Slice::Text]
        );
    }

    #[test]
    fn topics_stay_on_the_first_page() {
        let mut s = store();
        for _ in 0..5 {
            s.note_slice_use(Slice::Files).unwrap();
        }
        s.record(&text_item("info@tuckler.app", at(1))).unwrap();
        let order = s.slice_order().unwrap();
        // Boş ve hiç kullanılmamış olsa da Son kopyalananların hemen ardından gelir.
        assert_eq!(order[..2], [Slice::Recent, Slice::Topics]);
        assert_eq!(order.iter().filter(|x| **x == Slice::Topics).count(), 1);
    }

    #[test]
    fn empty_slices_go_last_even_if_used_before() {
        let mut s = store();
        s.note_slice_use(Slice::Files).unwrap();
        s.record(&text_item("info@tuckler.app", at(1))).unwrap();
        s.record(&text_item("selam", at(2))).unwrap();
        let order = s.slice_order().unwrap();
        // Recent ve Topics sabit; dolu olanlar Text, Email. Kullanılmış ama boş Files onlardan sonra.
        assert_eq!(
            order[..5],
            [Slice::Recent, Slice::Topics, Slice::Text, Slice::Category(Category::Email), Slice::Files]
        );
        assert_eq!(order.len(), Slice::ALL.len() - 1);
    }

    #[test]
    fn search_matches_text_case_insensitively_and_escapes_wildcards() {
        let mut s = store();
        s.record(&text_item("Toplantı Notları", at(1))).unwrap();
        s.record(&text_item("indirim %50", at(2))).unwrap();
        s.record(&text_item("indirim 500", at(3))).unwrap();
        assert_eq!(ids(&s.search("notlar", None, 10).unwrap()), ["Toplantı Notları"]);
        assert_eq!(ids(&s.search("%5", None, 10).unwrap()), ["indirim %50"]);
        assert!(s.search("   ", None, 10).unwrap().is_empty());
    }

    #[test]
    fn search_tolerates_typos_after_exact_matches() {
        let mut s = store();
        s.record(&text_item("https://github.com/tauri-apps", at(1))).unwrap();
        s.record(&text_item("gihtub sözlüğü", at(2))).unwrap();
        s.record(&text_item("toplantı notları", at(3))).unwrap();
        // Aynen geçen önce, yazım hatasıyla eşleşen sonra.
        assert_eq!(ids(&s.search("gihtub", None, 10).unwrap()), ["gihtub sözlüğü", "https://github.com/tauri-apps"]);
        assert_eq!(ids(&s.search("githb", None, 10).unwrap()), ["https://github.com/tauri-apps"]);
        assert_eq!(ids(&s.search("toplanti notlari", None, 10).unwrap()), ["toplantı notları"]);
        assert!(s.search("gitlab", None, 10).unwrap().is_empty());
        // Sınır, aynen geçenler dolunca bulanık aramayı keser.
        assert_eq!(s.search("gihtub", None, 1).unwrap().len(), 1);
        // Ayar kapalıyken yalnızca aynen geçenler.
        assert!(s.search_with("githb", None, 10, false).unwrap().is_empty());
    }

    #[test]
    fn text_items_get_a_category() {
        let mut s = store();
        let a = s.record(&text_item("info@tuckler.app", at(1))).unwrap().id();
        let b = s.record(&text_item("selam", at(2))).unwrap().id();
        assert_eq!(s.row(a).unwrap().unwrap().category, Some(Category::Email));
        assert_eq!(s.row(b).unwrap().unwrap().category, None);
    }

    #[test]
    fn images_are_split_into_screenshots_and_photos() {
        fn image(w: i32, h: i32, app: &str, when: SystemTime) -> ClipItem {
            let mut bmp = vec![0u8; 54];
            bmp[..2].copy_from_slice(b"BM");
            bmp[18..22].copy_from_slice(&w.to_le_bytes());
            bmp[22..26].copy_from_slice(&h.to_le_bytes());
            let content = ClipContent::Image { bmp };
            ClipItem { hash: content.content_hash(), content, source_app: Some(app.into()), captured_at: when, origin: Default::default() }
        }
        let mut s = store();
        let shot = s.record(&image(300, 200, "SnippingTool.exe", at(1))).unwrap().id();
        // 3 x 7 piksel hiçbir ekranın boyutu değildir.
        let photo = s.record(&image(3, 7, "chrome.exe", at(2))).unwrap().id();
        assert_eq!(s.row(shot).unwrap().unwrap().category, Some(Category::Screenshot));
        assert_eq!(s.row(photo).unwrap().unwrap().category, Some(Category::Photo));
        assert_eq!(s.by_slice(Slice::Category(Category::Screenshot), 10).unwrap().len(), 1);
        assert_eq!(s.by_slice(Slice::Image, 10).unwrap().len(), 2);
        // Kategorili resimler "Text" diliminde görünmez.
        assert!(s.by_slice(Slice::Text, 10).unwrap().is_empty());
    }

    /// Kendi aracımızın görüntüsü alındığı uygulamayla (chrome.exe) etiketlenir ama
    /// boyutu ekrana uymasa da ekran görüntüsü kalır.
    #[test]
    fn own_screenshot_keeps_its_app_and_category() {
        let mut bmp = vec![0u8; 54];
        bmp[..2].copy_from_slice(b"BM");
        bmp[18..22].copy_from_slice(&3i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&7i32.to_le_bytes());
        let content = ClipContent::Image { bmp };
        let origin = crate::watcher::Origin { screenshot: true, ..Default::default() };
        let item = ClipItem { hash: content.content_hash(), content, source_app: Some("chrome.exe".into()), captured_at: at(1), origin };
        let mut s = store();
        let id = s.record(&item).unwrap().id();
        let row = s.row(id).unwrap().unwrap();
        assert_eq!(row.category, Some(Category::Screenshot));
        assert_eq!(row.source_app.as_deref(), Some("chrome.exe"));
    }

    #[test]
    fn upgrading_from_v2_classifies_existing_text() {
        let s = store();
        // v2 durumunu taklit et: sütunu kaldır, sürümü geri al.
        s.conn
            .execute_batch(
                "DROP TABLE item_notes; DROP TABLE item_images; DROP TABLE item_keys; DROP TABLE item_vectors; DROP INDEX items_context_at; ALTER TABLE items DROP COLUMN context; ALTER TABLE items DROP COLUMN context_at_ms; DROP TABLE snippets; ALTER TABLE items DROP COLUMN vault_id; DROP TABLE vault; DROP TABLE item_links; ALTER TABLE items DROP COLUMN sensitive; DROP TABLE image_text; DROP TABLE thumbnails; DROP TABLE item_user_categories; DROP TABLE user_categories;
                 DROP TABLE project_apps; DROP TABLE item_projects; DROP TABLE projects; DROP TABLE settings;
                 ALTER TABLE items DROP COLUMN category;
                 INSERT INTO items (hash, kind, plain, size_bytes, created_at_ms, last_used_at_ms)
                 VALUES (x'01', 'text', 'https://tuckler.app', 19, 1, 1);
                 PRAGMA user_version = 2;",
            )
            .unwrap();
        s.migrate(2).unwrap();
        let rows = s.by_slice(Slice::Category(Category::Link), 10).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].category, Some(Category::Link));
    }

    #[test]
    fn upgrading_from_v18_moves_ip_addresses_out_of_numbers() {
        let s = store();
        s.conn
            .execute_batch(
                "INSERT INTO items (hash, kind, plain, size_bytes, created_at_ms, last_used_at_ms, category)
                 VALUES (x'01', 'text', '192.168.1.1', 11, 1, 1, 'number'),
                        (x'02', 'text', '2001:db8::1', 11, 2, 2, NULL),
                        (x'03', 'text', '3.14', 4, 3, 3, 'number'),
                        (x'04', 'text', '10.0.0.1 notu', 13, 4, 4, NULL);
                 PRAGMA user_version = 18;",
            )
            .unwrap();
        s.migrate(18).unwrap();
        let ip = s.by_slice(Slice::Category(Category::Ip), 10).unwrap();
        assert_eq!(ids(&ip), ["2001:db8::1", "192.168.1.1"]);
        assert_eq!(ids(&s.by_slice(Slice::Category(Category::Number), 10).unwrap()), ["3.14"]);
        let version: i32 = s.conn.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(version, 19);
    }

    #[test]
    fn search_can_stay_inside_a_slice() {
        let mut s = store();
        s.record(&text_item("https://tuckler.app/docs", at(1))).unwrap();
        s.record(&text_item("tuckler notları", at(2))).unwrap();
        let link = Slice::Category(Category::Link);
        assert_eq!(s.search("tuckler", None, 10).unwrap().len(), 2);
        assert_eq!(ids(&s.search("tuckler", Some(link), 10).unwrap()), ["https://tuckler.app/docs"]);
        assert_eq!(ids(&s.search("tuckler", Some(Slice::Text), 10).unwrap()), ["tuckler notları"]);
    }

    #[test]
    fn slice_ids_round_trip() {
        for s in Slice::ALL {
            assert_eq!(Slice::from_id(&s.id()), Some(s));
        }
        assert_eq!(Slice::from_id("nope"), None);
    }

    #[test]
    fn previews_are_short_and_kind_aware() {
        assert_eq!(preview("text", Some("  hi  "), None, 0), "hi");
        assert_eq!(preview("image", None, None, 2048), "Image (2 KB)");
        assert_eq!(preview("files", None, Some("C:\\a\\x.txt\nC:\\b\\y.txt"), 0), "x.txt, y.txt");
        let long = "ğ".repeat(300);
        assert_eq!(preview("text", Some(&long), None, 0).chars().count(), PREVIEW_CHARS + 1);
    }
}
