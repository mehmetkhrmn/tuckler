//! Sözcük parçası gömmeleri: metnin anlamını 64 sayılık bir vektöre çevirir.
//!
//! Tablo potion-multilingual-128M'den (Model2Vec, MIT) budanıp küçültülmüştür;
//! tools/train/build_embed.py üretir. Metin, modelin Unigram sözlüğüyle
//! (XLM-R) Viterbi algoritması kullanılarak en olası parçalara bölünür; parçaların
//! vektörlerinin ortalaması alınır ve L2 ile normalleştirilir. Böylece "migraine" ile
//! "baş ağrısı" gibi hiç ortak harfi olmayan sözcükler benzer vektörlere düşer.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::OnceLock;

use unicode_normalization::UnicodeNormalization;

/// Vektör boyutu.
pub const DIM: usize = 64;

const MAGIC: &[u8; 4] = b"TKE1";
/// Uygulama en fazla bu kadar harfe bakar (topic.rs ile aynı sınır).
const MAX_CHARS: usize = 2000;
/// Sözlükte olmayan bir harf bu cezayla atlanır; Viterbi her zaman bir yol bulur.
const UNKNOWN: f32 = -30.0;
/// Tokenizer'ın kendi alanına ayırdığı ASCII noktalama işaretleri.
const PUNCT: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";

/// Kısa parça metinleri için hızlı (kriptografik olmayan) hash; Viterbi metin başına
/// binlerce arama yapar ve SipHash burada sürenin çoğunu alıyordu.
#[derive(Default)]
struct Fx(u64);

impl Hasher for Fx {
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut b = [0u8; 8];
            b[..chunk.len()].copy_from_slice(chunk);
            self.0 = (self.0.rotate_left(5) ^ u64::from_le_bytes(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

struct Table {
    ids: HashMap<Box<str>, u32, BuildHasherDefault<Fx>>,
    scores: Vec<f32>,
    scales: Vec<f32>,
    vectors: Vec<i8>,
    max_piece: usize,
}

fn parse(bytes: &[u8]) -> Option<Table> {
    let mut r = bytes;
    let mut take = |n: usize| -> Option<&[u8]> {
        if r.len() < n {
            return None;
        }
        let (a, b) = r.split_at(n);
        r = b;
        Some(a)
    };
    let u32_at = |b: &[u8]| u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let f32_at = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    if take(4)? != MAGIC {
        return None;
    }
    let n = u32_at(take(4)?) as usize;
    if u32_at(take(4)?) as usize != DIM {
        return None;
    }
    let mut t = Table {
        ids: HashMap::with_capacity_and_hasher(n, BuildHasherDefault::default()),
        scores: Vec::with_capacity(n),
        scales: Vec::with_capacity(n),
        vectors: Vec::with_capacity(n * DIM),
        max_piece: 1,
    };
    for id in 0..n {
        let len = take(1)?[0] as usize;
        let piece = std::str::from_utf8(take(len)?).ok()?;
        t.max_piece = t.max_piece.max(piece.chars().count());
        t.ids.insert(piece.into(), id as u32);
        t.scores.push(f32_at(take(4)?));
        t.scales.push(f32_at(take(4)?));
        t.vectors.extend(take(DIM)?.iter().map(|b| *b as i8));
    }
    Some(t)
}

/// Gömülü tablo; ilk kullanımda bir kez açılır. Bozuksa gömme kullanılmaz.
fn table() -> Option<&'static Table> {
    static TABLE: OnceLock<Option<Table>> = OnceLock::new();
    TABLE.get_or_init(|| parse(include_bytes!("../assets/embed.bin"))).as_ref()
}

/// Tokenizer'ın normalleştirmesi: NFKC, noktalama ayrı sözcük, boşluklar tek.
fn words(text: &str) -> Vec<String> {
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars().take(MAX_CHARS).nfkc() {
        if PUNCT.contains(c) {
            out.push(' ');
            out.push(c);
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().map(|w| format!("\u{2581}{w}")).collect()
}

/// Bir sözcüğün en olası (toplam log olasılığı en yüksek) parçalara bölünüşü.
/// Sözlükte olmayan harfler sonuçta yer almaz.
fn viterbi(t: &Table, word: &str, out: &mut Vec<u32>) {
    let offsets: Vec<usize> = word.char_indices().map(|(i, _)| i).chain(std::iter::once(word.len())).collect();
    let n = offsets.len() - 1;
    // (puan, başlangıç, parça kimliği; u32::MAX = bilinmeyen harf)
    let mut best: Vec<(f32, usize, u32)> = vec![(f32::NEG_INFINITY, 0, u32::MAX); n + 1];
    best[0].0 = 0.0;
    for end in 1..=n {
        for start in end.saturating_sub(t.max_piece)..end {
            let base = best[start].0;
            if base == f32::NEG_INFINITY {
                continue;
            }
            let (score, id) = match t.ids.get(&word[offsets[start]..offsets[end]]) {
                Some(id) => (base + t.scores[*id as usize], *id),
                None if end - start == 1 => (base + UNKNOWN, u32::MAX),
                None => continue,
            };
            if score > best[end].0 {
                best[end] = (score, start, id);
            }
        }
    }
    let first = out.len();
    let mut end = n;
    while end > 0 {
        let (_, start, id) = best[end];
        if id != u32::MAX {
            out.push(id);
        }
        end = start;
    }
    out[first..].reverse();
}

/// Metnin parça kimlikleri (deneme ve testler için).
pub fn tokenize(text: &str) -> Vec<u32> {
    let Some(t) = table() else { return Vec::new() };
    let mut ids = Vec::new();
    for w in words(text) {
        viterbi(t, &w, &mut ids);
    }
    ids
}

/// Metnin birim uzunluklu anlam vektörü; tanınan parça yoksa `None`.
pub fn embed(text: &str) -> Option<[f32; DIM]> {
    let t = table()?;
    let ids = tokenize(text);
    let mut v = [0.0f32; DIM];
    for id in &ids {
        let id = *id as usize;
        let scale = t.scales[id];
        for (x, q) in v.iter_mut().zip(&t.vectors[id * DIM..(id + 1) * DIM]) {
            *x += f32::from(*q) * scale;
        }
    }
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm.is_nan() || norm <= 0.0 {
        return None;
    }
    for x in &mut v {
        *x /= norm;
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(id: u32) -> String {
        let t = table().unwrap();
        t.ids.iter().find(|(_, v)| **v == id).map(|(k, _)| k.to_string()).unwrap()
    }

    fn cos(a: &str, b: &str) -> f32 {
        let (a, b) = (embed(a).unwrap(), embed(b).unwrap());
        a.iter().zip(&b).map(|(x, y)| x * y).sum()
    }

    #[test]
    fn table_loads() {
        let t = table().expect("embed.bin açılamadı");
        assert!(t.ids.len() > 100_000);
        assert_eq!(t.vectors.len(), t.ids.len() * DIM);
    }

    #[test]
    fn splits_into_likely_pieces() {
        let pieces: Vec<String> = tokenize("Hello, world!").into_iter().map(piece).collect();
        assert_eq!(pieces, ["▁Hello", "▁", ",", "▁world", "▁!"]);
        let pieces: Vec<String> = tokenize("başvuru").into_iter().map(piece).collect();
        assert_eq!(pieces, ["▁başvuru"]);
    }

    #[test]
    fn meaning_crosses_languages() {
        assert!(cos("doctor", "doktor") > cos("doctor", "pizza"));
        assert!(cos("flight ticket", "uçak bileti") > cos("flight ticket", "kahvaltı"));
    }

    #[test]
    fn odd_input_is_safe() {
        assert!(embed("").is_none());
        assert!(embed("   \n").is_none());
        for t in ["你好世界", "🙂🙂🙂", "İSTANBUL", "ＡＢＣ", &"x".repeat(1_000_000)] {
            if let Some(v) = embed(t) {
                assert!(v.iter().all(|x| x.is_finite()));
            }
        }
    }
}
