//! Geliştirme aracı: kendi pano geçmişindeki metinleri konu modeli için elle etiketle.
//!
//! Uygulamanın şifreli geçmişini salt okunur açar (anahtar Credential Manager'dan),
//! konu alabilecek metinleri (kural kategorisi, gizli ya da kasada olmayan) en yeniden
//! eskiye tek tek gösterir. Cevaplar bir JSONL dosyasına yazılır; dosya repo dışında
//! durur ve hiçbir yere gönderilmez. Önceden etiketlenenler atlanır, yani araç kaldığı
//! yerden sürer.
//!
//! Çalıştırma (repo kökünden):
//!   cargo run --release --manifest-path src-tauri/Cargo.toml --example label_topics [çıktı.jsonl]
//! Varsayılan çıktı: %USERPROFILE%\Documents\Tuckler\train-data\my_labels.jsonl

use std::collections::HashSet;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;

use rusqlite::{Connection, OpenFlags};
use tuckler_lib::topic::{self, LABELS};

/// Konuların Türkçe karşılığı (yalnızca ekranda).
const NAMES_TR: [&str; 11] = [
    "istem", "iş", "alışveriş", "finans", "seyahat", "sağlık", "eğitim", "teknoloji", "yemek", "haber", "kişisel",
];

/// Ekranda gösterilen en fazla karakter.
const SHOW_CHARS: usize = 500;

struct Row {
    text: String,
    labels: Vec<String>,
}

fn main() {
    if let Err(e) = run() {
        eprintln!("hata: {e}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let out = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default())
            .join(r"Documents\Tuckler\train-data\my_labels.jsonl")
    });
    let db = PathBuf::from(std::env::var("LOCALAPPDATA")?).join(r"app.tuckler\history.db");

    let key = tuckler_lib::keystore::read(tuckler_lib::keystore::DEFAULT_TARGET)?
        .ok_or("veritabanı anahtarı Credential Manager'da yok")?;
    let conn = Connection::open_with_flags(&db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    conn.execute_batch(&format!("PRAGMA key = \"x'{hex}'\"; PRAGMA busy_timeout = 5000;"))?;

    // Uygulamanın konu verdiği metinler (storage/topics.rs ELIGIBLE_SQL ile aynı koşul)
    // ve varsa kullanıcının daha önce uygulamada seçtiği konu.
    let mut stmt = conn.prepare(
        "SELECT plain, (SELECT group_concat(topic, ' ') FROM item_topics
                        WHERE item_id = items.id AND source = 'user')
         FROM items
         WHERE kind = 'text' AND category IS NULL AND sensitive = 0 AND vault_id IS NULL
           AND plain IS NOT NULL
         ORDER BY created_at_ms DESC",
    )?;
    let items: Vec<(String, Option<String>)> =
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?;

    let mut rows = load(&out)?;
    let mut seen: HashSet<String> = rows.iter().map(|r| r.text.clone()).collect();
    let todo: Vec<(String, Option<String>)> = items
        .into_iter()
        .filter(|(t, _)| t.trim().chars().count() >= 3)
        .filter(|(t, _)| seen.insert(t.clone()))
        .collect();

    println!("{} metin etiketlenecek, {} zaten etiketli → {}", todo.len(), rows.len(), out.display());
    help();

    let stdin = io::stdin();
    let mut lines = stdin.lock().lines();
    // Bu oturumda yazılanların sırası, geri alma için.
    let mut done: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < todo.len() {
        let (text, user) = &todo[i];
        let probs = topic::predict(text);
        let guess = guess_of(&probs, user.as_deref());
        show(i, todo.len(), text, &probs, user.as_deref(), &guess);

        print!("> ");
        io::stdout().flush()?;
        let Some(line) = lines.next() else { break };
        let line = line?;
        match parse(line.trim(), &guess) {
            Answer::Labels(labels) => {
                rows.push(Row { text: text.clone(), labels });
                done.push(i);
                save(&out, &rows)?;
                i += 1;
            }
            Answer::Skip => i += 1,
            Answer::Undo => match done.pop() {
                Some(prev) => {
                    rows.pop();
                    save(&out, &rows)?;
                    i = prev;
                }
                None => println!("geri alınacak bir şey yok"),
            },
            Answer::Quit => break,
            Answer::Help => help(),
            Answer::Invalid => println!("anlaşılmadı; ? yardım"),
        }
    }
    println!("{} etiket kaydedildi → {}", rows.len(), out.display());
    Ok(())
}

fn help() {
    println!();
    for (n, (label, tr)) in LABELS.iter().zip(NAMES_TR).enumerate() {
        print!("{:>2} {label} ({tr})   ", n + 1);
        if n % 4 == 3 {
            println!();
        }
    }
    println!();
    println!(" 0 konusuz · birden çok konu: \"2 4\" · Enter: önerilen · s atla · g geri al · q çık · ? yardım");
}

/// Enter'a basılınca kabul edilecek öneri: uygulamada senin seçtiğin konu, yoksa modelin
/// emin olduğu konular. Hiçbiri yoksa öneri yok (`None`).
fn guess_of(probs: &[f32], user: Option<&str>) -> Option<Vec<String>> {
    if let Some(u) = user {
        return Some(u.split_whitespace().map(str::to_owned).collect());
    }
    let saved = topic::decide(probs).saved;
    (!saved.is_empty()).then(|| saved.iter().map(|(t, _)| LABELS[*t].to_owned()).collect())
}

fn show(i: usize, total: usize, text: &str, probs: &[f32], user: Option<&str>, guess: &Option<Vec<String>>) {
    let flat: String = text.trim().replace("\r\n", "\n").replace('\n', " ⏎ ");
    let mut shown: String = flat.chars().take(SHOW_CHARS).collect();
    if flat.chars().count() > SHOW_CHARS {
        shown.push_str(" …");
    }
    let mut top: Vec<(usize, f32)> = probs.iter().copied().enumerate().collect();
    top.sort_by(|a, b| b.1.total_cmp(&a.1));
    let model: Vec<String> =
        top.iter().take(3).map(|(t, p)| format!("{} {} %{:.0}", t + 1, LABELS[*t], p * 100.0)).collect();

    println!();
    println!("── {}/{} ───────────────────────────", i + 1, total);
    println!("{shown}");
    println!("   model: {}", model.join(" · "));
    if let Some(u) = user {
        println!("   uygulamada seçtiğin: {u}");
    }
    match guess {
        Some(g) if g.is_empty() => println!("   Enter = konusuz"),
        Some(g) => println!("   Enter = {}", g.join(" ")),
        None => {}
    }
}

enum Answer {
    Labels(Vec<String>),
    Skip,
    Undo,
    Quit,
    Help,
    Invalid,
}

fn parse(input: &str, guess: &Option<Vec<String>>) -> Answer {
    match input {
        "" => return guess.clone().map_or(Answer::Invalid, Answer::Labels),
        "s" | "S" => return Answer::Skip,
        "g" | "G" => return Answer::Undo,
        "q" | "Q" => return Answer::Quit,
        "?" | "h" => return Answer::Help,
        "0" => return Answer::Labels(Vec::new()),
        _ => {}
    }
    let mut labels = Vec::new();
    for part in input.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()) {
        match part.parse::<usize>() {
            Ok(n @ 1..=11) => {
                let name = LABELS[n - 1].to_owned();
                if !labels.contains(&name) {
                    labels.push(name);
                }
            }
            _ => return Answer::Invalid,
        }
    }
    Answer::Labels(labels)
}

fn load(path: &PathBuf) -> io::Result<Vec<Row>> {
    let Ok(file) = std::fs::File::open(path) else { return Ok(Vec::new()) };
    let mut rows = Vec::new();
    for line in io::BufReader::new(file).lines() {
        let line = line?;
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        let (Some(text), Some(labels)) = (v["text"].as_str(), v["labels"].as_array()) else { continue };
        let labels = labels.iter().filter_map(|l| l.as_str().map(str::to_owned)).collect();
        rows.push(Row { text: text.to_owned(), labels });
    }
    Ok(rows)
}

/// Dosyayı baştan yazar (geri alma için); önce geçici dosyaya, sonra yerine taşır.
fn save(path: &PathBuf, rows: &[Row]) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("jsonl.tmp");
    let mut f = io::BufWriter::new(std::fs::File::create(&tmp)?);
    for r in rows {
        writeln!(f, "{}", serde_json::json!({ "text": r.text, "labels": r.labels }))?;
    }
    f.into_inner().map_err(io::Error::other)?.sync_all()?;
    std::fs::rename(&tmp, path)
}
