//! Konu modeli: kural kategorisine girmeyen metnin neyle ilgili olduğunu bulur.
//!
//! Metin harf 1–4'lülerine bölünür, her parça FNV-1a ile 2^15 boyuta karılır
//! (hashing trick) ve vektör L2 ile normalleştirilir. İlk `embed::DIM` yuvaya metnin
//! anlam vektörü (embed.rs) `EMBED_WEIGHT` ile çarpılarak konur; harf parçaları
//! görmediği eş anlamlıları ve öbür dildeki karşılıkları böyle yakalar. Her etiket için ayrı bir
//! lojistik regresyon (one-vs-rest) olasılık verir. Eğitim de aynı `features`
//! işlevini kullanır (examples/train_topics.rs); böylece eğitim ile tahmin
//! birbirinden kopamaz.
//!
//! Kullanıcının verdiği etiketler modeli cihazda günceller; yalnızca değişen
//! ağırlıklar (`delta`) saklanır.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Etiketlerin sabit sırası; model dosyası ve veritabanı bu kimlikleri kullanır.
pub const LABELS: [&str; 11] = [
    "prompt", "work", "shopping", "finance", "travel", "health", "education", "tech", "food", "news", "personal",
];

/// Özellik uzayının boyutu.
pub const DIMS: usize = 1 << 15;

/// En fazla bu kadar harfe bakılır; çok uzun kopyada tahmin yine 1 ms altında kalır.
const MAX_CHARS: usize = 2000;

/// Bu olasılığın üstündeki etiketler kaydedilir.
pub const SAVE_AT: f32 = 0.5;
/// En iyi etiket bu aralıktaysa ([ASK_AT, SAVE_AT)) kullanıcıya sorulur.
pub const ASK_AT: f32 = 0.2;

const MAGIC: &[u8; 4] = b"TKT2";
/// Kullanıcı düzeltmelerinin biçimi; model özellikleri değişince eski düzeltmeler geçersiz olur.
const DELTA_MAGIC: &[u8; 4] = b"TKD2";

/// Anlam vektörünün harf parçalarına göre ağırlığı (kör setlerde en iyi sonuç).
const EMBED_WEIGHT: f32 = 3.0;
/// Harf parçaları bu yuvadan sonra başlar; öncesi anlam vektörünündür.
const HASHED_FROM: u32 = crate::embed::DIM as u32;

fn slot(bytes: &[u8]) -> u32 {
    HASHED_FROM + fnv1a(bytes) % (DIMS as u32 - HASHED_FROM)
}

pub fn label_index(name: &str) -> Option<usize> {
    LABELS.iter().position(|l| *l == name)
}

fn fnv1a(bytes: &[u8]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in bytes {
        h ^= u32::from(*b);
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Bütün sözcükler harf parçalarından bu kadar ağır sayılır; konu çoğu zaman tek bir sözcükte durur.
const WORD_WEIGHT: f32 = 3.0;

/// Metnin özellik vektörü: sıralı, tekrarsız indeksler. Önce anlam vektörü
/// (normu `EMBED_WEIGHT`), ardından harf 1–4'lüleri ve (ağırlıklı) bütün sözcükler (normu 1).
pub fn features(text: &str) -> Vec<(u32, f32)> {
    let mut feats = hashed(text);
    if feats.is_empty() {
        return feats;
    }
    let lower: String = text.chars().take(MAX_CHARS).flat_map(char::to_lowercase).collect();
    if let Some(v) = crate::embed::embed(&lower) {
        let dense = v.iter().enumerate().filter(|(_, x)| **x != 0.0).map(|(i, x)| (i as u32, x * EMBED_WEIGHT));
        feats.splice(0..0, dense);
    }
    feats
}

fn hashed(text: &str) -> Vec<(u32, f32)> {
    let mut chars: Vec<char> = vec![' '];
    let mut space = true;
    for c in text.chars().flat_map(char::to_lowercase) {
        if chars.len() > MAX_CHARS {
            break;
        }
        if c.is_whitespace() {
            if !space {
                chars.push(' ');
            }
            space = true;
        } else {
            chars.push(c);
            space = false;
        }
    }
    if !space {
        chars.push(' ');
    }
    if chars.len() <= 1 {
        return Vec::new();
    }

    let mut idx: Vec<u32> = Vec::with_capacity(chars.len() * 4);
    let mut buf = String::with_capacity(16);
    for n in 1..=4 {
        for w in chars.windows(n) {
            // Yalnızca boşluktan oluşan parça bilgi taşımaz.
            if w.iter().all(|c| *c == ' ') {
                continue;
            }
            buf.clear();
            buf.extend(w);
            idx.push(slot(buf.as_bytes()));
        }
    }
    idx.sort_unstable();
    idx.dedup();
    if idx.is_empty() {
        return Vec::new();
    }
    let mut feats: Vec<(u32, f32)> = idx.into_iter().map(|i| (i, 1.0)).collect();

    let text: String = chars.iter().collect();
    let mut words: Vec<u32> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 2)
        .map(|w| {
            buf.clear();
            buf.push_str("w:");
            buf.push_str(w);
            slot(buf.as_bytes())
        })
        .collect();
    words.sort_unstable();
    words.dedup();
    for w in words {
        match feats.binary_search_by_key(&w, |f| f.0) {
            Ok(i) => feats[i].1 += WORD_WEIGHT,
            Err(i) => feats.insert(i, (w, WORD_WEIGHT)),
        }
    }
    let norm = feats.iter().map(|(_, v)| v * v).sum::<f32>().sqrt();
    for f in &mut feats {
        f.1 /= norm;
    }
    feats
}

fn sigmoid(z: f32) -> f32 {
    1.0 / (1.0 + (-z).exp())
}

/// Etiket başına doğrusal model; `delta` kullanıcı etiketlerinden gelen düzeltmelerdir.
#[derive(Clone, Debug)]
pub struct Model {
    weights: Vec<f32>,
    bias: Vec<f32>,
    delta: HashMap<u32, f32>,
    bias_delta: Vec<f32>,
}

impl Model {
    pub fn zeros() -> Self {
        Self::from_weights(vec![0.0; LABELS.len() * DIMS], vec![0.0; LABELS.len()])
    }

    /// `weights` etiket etiket sıralıdır: `weights[label * DIMS + i]`.
    pub fn from_weights(weights: Vec<f32>, bias: Vec<f32>) -> Self {
        assert_eq!(weights.len(), LABELS.len() * DIMS);
        assert_eq!(bias.len(), LABELS.len());
        Self { weights, bias, delta: HashMap::new(), bias_delta: vec![0.0; LABELS.len()] }
    }

    fn score(&self, feats: &[(u32, f32)], label: usize) -> f32 {
        let base = label * DIMS;
        let mut z = self.bias[label] + self.bias_delta[label];
        for (i, v) in feats {
            let k = base + *i as usize;
            z += (self.weights[k] + self.delta.get(&(k as u32)).copied().unwrap_or(0.0)) * v;
        }
        z
    }

    /// Her etiket için 0–1 arası olasılık, `LABELS` sırasıyla.
    pub fn probabilities(&self, feats: &[(u32, f32)]) -> Vec<f32> {
        if feats.is_empty() {
            return vec![0.0; LABELS.len()];
        }
        (0..LABELS.len()).map(|l| sigmoid(self.score(feats, l))).collect()
    }

    /// Log kaybı üzerinde tek bir SGD adımı; değişiklik `delta`ya yazılır.
    pub fn learn(&mut self, feats: &[(u32, f32)], label: usize, positive: bool, rate: f32) {
        if feats.is_empty() || label >= LABELS.len() {
            return;
        }
        let p = sigmoid(self.score(feats, label));
        let g = p - if positive { 1.0 } else { 0.0 };
        let base = label * DIMS;
        for (i, v) in feats {
            *self.delta.entry((base + *i as usize) as u32).or_insert(0.0) -= rate * g * v;
        }
        self.bias_delta[label] -= rate * g;
    }

    /// Kullanıcı düzeltmelerinin ikili hali: sürüm, etiket sayısı kadar f32 bias, ardından (u32 anahtar, f32) çiftleri.
    pub fn delta_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + LABELS.len() * 4 + self.delta.len() * 8);
        out.extend_from_slice(DELTA_MAGIC);
        for b in &self.bias_delta {
            out.extend_from_slice(&b.to_le_bytes());
        }
        let mut keys: Vec<_> = self.delta.iter().collect();
        keys.sort_by_key(|(k, _)| **k);
        for (k, v) in keys {
            out.extend_from_slice(&k.to_le_bytes());
            out.extend_from_slice(&v.to_le_bytes());
        }
        out
    }

    /// Saklanan düzeltmeleri yükler; bozuk ya da eski biçimdeki veri yok sayılır.
    pub fn load_delta(&mut self, bytes: &[u8]) {
        let Some(bytes) = bytes.strip_prefix(DELTA_MAGIC) else { return };
        let head = LABELS.len() * 4;
        if bytes.len() < head || !(bytes.len() - head).is_multiple_of(8) {
            return;
        }
        let f = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        self.bias_delta = bytes[..head].chunks(4).map(f).collect();
        self.delta = bytes[head..]
            .chunks(8)
            .map(|c| (u32::from_le_bytes([c[0], c[1], c[2], c[3]]), f(&c[4..])))
            .filter(|(k, _)| (*k as usize) < LABELS.len() * DIMS)
            .collect();
    }

    /// Model dosyası: int8 ağırlıklar, etiket başına bir ölçek.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(16 + LABELS.len() * (DIMS + 24));
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(DIMS as u32).to_le_bytes());
        out.extend_from_slice(&(LABELS.len() as u32).to_le_bytes());
        for (l, name) in LABELS.iter().enumerate() {
            let w = &self.weights[l * DIMS..(l + 1) * DIMS];
            let max = w.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let scale = if max > 0.0 { max / 127.0 } else { 1.0 };
            out.push(name.len() as u8);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&scale.to_le_bytes());
            out.extend_from_slice(&self.bias[l].to_le_bytes());
            out.extend(w.iter().map(|x| (x / scale).round().clamp(-127.0, 127.0) as i8 as u8));
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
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
        if take(4)? != MAGIC || u32_at(take(4)?) as usize != DIMS || u32_at(take(4)?) as usize != LABELS.len() {
            return None;
        }
        let mut weights = Vec::with_capacity(LABELS.len() * DIMS);
        let mut bias = Vec::with_capacity(LABELS.len());
        for name in LABELS {
            let len = take(1)?[0] as usize;
            if take(len)? != name.as_bytes() {
                return None;
            }
            let scale = f32_at(take(4)?);
            bias.push(f32_at(take(4)?));
            weights.extend(take(DIMS)?.iter().map(|b| f32::from(*b as i8) * scale));
        }
        Some(Self::from_weights(weights, bias))
    }
}

/// Uygulamaya gömülü, eğitilmiş model.
pub fn embedded() -> Model {
    Model::from_bytes(include_bytes!("../assets/topics.bin")).unwrap_or_else(Model::zeros)
}

/// Uygulamanın tek modeli: gömülü model ve kullanıcı düzeltmeleri.
pub fn shared() -> &'static Mutex<Model> {
    static MODEL: OnceLock<Mutex<Model>> = OnceLock::new();
    MODEL.get_or_init(|| Mutex::new(embedded()))
}

/// Paylaşılan modelle metnin olasılıkları.
pub fn predict(text: &str) -> Vec<f32> {
    let feats = features(text);
    shared().lock().map(|m| m.probabilities(&feats)).unwrap_or_else(|_| vec![0.0; LABELS.len()])
}

/// Kullanıcının seçimini modele öğretir ve kaydedilecek düzeltmeleri döndürür.
/// `chosen` yoksa ("konu yok"), en az sorulacak kadar güçlü bütün etiketler bastırılır.
pub fn teach(text: &str, chosen: Option<usize>) -> Option<Vec<u8>> {
    let feats = features(text);
    let mut m = shared().lock().ok()?;
    for _ in 0..5 {
        let p = m.probabilities(&feats);
        if let Some(c) = chosen {
            m.learn(&feats, c, true, 0.5);
        }
        for (l, pl) in p.iter().enumerate() {
            if Some(l) != chosen && *pl >= ASK_AT {
                m.learn(&feats, l, false, 0.5);
            }
        }
    }
    Some(m.delta_bytes())
}

/// Olasılıklardan karar: kaydedilecek etiketler (en fazla iki) ya da sorulacak iki aday.
#[derive(Debug, Default, PartialEq)]
pub struct Decision {
    pub saved: Vec<(usize, f32)>,
    pub ask: Vec<usize>,
}

pub fn decide(probs: &[f32]) -> Decision {
    let mut order: Vec<usize> = (0..probs.len()).filter(|i| probs[*i].is_finite()).collect();
    order.sort_by(|a, b| probs[*b].total_cmp(&probs[*a]));
    let saved: Vec<(usize, f32)> =
        order.iter().filter(|i| probs[**i] >= SAVE_AT).take(2).map(|i| (*i, probs[*i])).collect();
    let ask = match order.first() {
        Some(best) if saved.is_empty() && probs[*best] >= ASK_AT => order.iter().take(2).copied().collect(),
        _ => Vec::new(),
    };
    Decision { saved, ask }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Harf parçası kısmının normu (anlam vektörü yuvaları hariç).
    fn norm(f: &[(u32, f32)]) -> f32 {
        f.iter().filter(|(i, _)| *i >= HASHED_FROM).map(|(_, v)| v * v).sum::<f32>().sqrt()
    }

    #[test]
    fn features_are_normalised_and_stable() {
        let a = features("Yarın saat 10'da toplantı var");
        assert_eq!(a, features("yarın   SAAT 10'da\ntoplantı var"));
        assert!((norm(&a) - 1.0).abs() < 1e-4);
        let dense: f32 = a.iter().filter(|(i, _)| *i < HASHED_FROM).map(|(_, v)| v * v).sum::<f32>().sqrt();
        assert!((dense - EMBED_WEIGHT).abs() < 1e-3, "anlam vektörü eksik: {dense}");
        assert!(a.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(features("").is_empty());
        assert!(features("  \n\t ").is_empty());
        assert!(!features("a").is_empty());
    }

    #[test]
    fn long_and_unicode_text_is_safe() {
        let long = "x".repeat(1_000_000);
        let f = features(&long);
        assert!(!f.is_empty() && f.len() < 20 + crate::embed::DIM);
        for t in ["مرحبا بالعالم", "你好世界", "🙂🙂🙂", "İSTANBUL"] {
            let f = features(t);
            assert!(!f.is_empty());
            assert!(f.iter().all(|(i, _)| (*i as usize) < DIMS));
        }
    }

    #[test]
    fn model_round_trips_through_bytes() {
        let mut w = vec![0.0; LABELS.len() * DIMS];
        for (k, x) in w.iter_mut().enumerate() {
            *x = ((k * 7919) % 2001) as f32 / 1000.0 - 1.0;
        }
        let m = Model::from_weights(w, (0..LABELS.len()).map(|l| l as f32 / 10.0 - 0.5).collect());
        let bytes = m.to_bytes();
        assert!(bytes.len() < 1_000_000);
        let back = Model::from_bytes(&bytes).unwrap();
        let f = features("kargo ne zaman gelir");
        for (a, b) in m.probabilities(&f).iter().zip(back.probabilities(&f)) {
            assert!((a - b).abs() < 0.02, "{a} {b}");
        }
        assert!(Model::from_bytes(&bytes[..100]).is_none());
        assert!(Model::from_bytes(b"nope").is_none());
    }

    #[test]
    fn learning_moves_probability_and_survives_saving() {
        let mut m = Model::zeros();
        let f = features("doktor randevusu perşembe");
        let food = label_index("food").unwrap();
        let health = label_index("health").unwrap();
        let before = m.probabilities(&f)[health];
        for _ in 0..5 {
            m.learn(&f, health, true, 0.5);
            m.learn(&f, food, false, 0.5);
        }
        let p = m.probabilities(&f);
        assert!(p[health] > before + 0.2);
        assert!(p[food] < 0.5);

        let mut again = Model::zeros();
        again.load_delta(&m.delta_bytes());
        assert_eq!(again.probabilities(&f), p);
        again.load_delta(&[1, 2, 3]);
        assert_eq!(again.probabilities(&f), p);
    }

    #[test]
    fn embedded_model_knows_obvious_texts() {
        let m = embedded();
        for (text, label) in [
            ("Yarın saat 10'da ekip toplantısı var, sunumu hazırla", "work"),
            ("Siparişim kargoya verildi, takip numarası geldi", "shopping"),
            ("Kredi kartı ekstresi ve son ödeme tarihi", "finance"),
            ("Uçuşumuz rötar yaptı, otele geç gireceğiz", "travel"),
            ("Doktor randevusu ve reçeteli ilaç", "health"),
            ("Fizik sınavına çalışıyorum, ödev de var", "education"),
            ("The build fails with a compile error in main.rs", "tech"),
            ("Recipe: bake the cake for 30 minutes", "food"),
            ("Breaking news: parliament passed the new law", "news"),
            ("Miss you mom, happy birthday ❤️", "personal"),
            ("Act as a translator and rewrite the following text in formal English", "prompt"),
        ] {
            let p = m.probabilities(&features(text));
            let best = (0..LABELS.len()).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap();
            assert_eq!(LABELS[best], label, "{text}: {p:?}");
        }
    }

    #[test]
    fn decide_follows_thresholds() {
        let mut p = vec![0.01; LABELS.len()];
        p[3] = 0.7;
        assert_eq!(decide(&p), Decision { saved: vec![(3, 0.7)], ask: vec![] });
        p[5] = 0.9;
        p[6] = 0.8;
        assert_eq!(decide(&p).saved.iter().map(|s| s.0).collect::<Vec<_>>(), vec![5, 6]);

        let mut p = vec![0.01; LABELS.len()];
        p[2] = 0.3;
        p[8] = 0.25;
        assert_eq!(decide(&p), Decision { saved: vec![], ask: vec![2, 8] });

        let mut p = vec![0.01; LABELS.len()];
        p[1] = 0.1;
        assert_eq!(decide(&p), Decision::default());
        assert_eq!(decide(&[f32::NAN; 11]), Decision::default());
    }
}
