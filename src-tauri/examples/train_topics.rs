//! Konu modelini eğitir.
//!
//! cargo run --release --example train_topics -- <topics.jsonl> assets/topics.bin [eval.jsonl]
//!
//! Girdi tools/train/gen_topics.py çıktısıdır. Uygulamanın kendi `features`
//! işlevi kullanılır; %20'lik ayrılmış kısım üzerinde ölçüm yazdırılır. Ayrılmış kısım
//! aynı şablonlardan geldiği için iyimserdir; asıl ölçü elle yazılmış değerlendirme
//! setidir (tools/train/eval_topics.jsonl).

use std::collections::HashSet;
use tuckler_lib::topic::{self, Model, DIMS, LABELS};

fn env_or<T: std::str::FromStr>(k: &str, d: T) -> T {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}
const EPOCHS: usize = 6;
const RATE: f32 = 0.3;
const L2: f32 = 3e-4;
const SEED: u64 = 7;

struct Sample {
    text: String,
    feats: Vec<(u32, f32)>,
    labels: Vec<usize>,
}

/// Küçük, tohumlu bir sözde rastgele üreteç (xorshift); karıştırma tekrarlanabilir olsun.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (input, output) = (&args[1], &args[2]);
    let mut samples = load(input);
    let mut rng = Rng(SEED);
    rng.shuffle(&mut samples);
    let split = samples.len() * 4 / 5;
    let (train, test) = samples.split_at(split);
    println!("eğitim {} / test {}", train.len(), test.len());

    let n = LABELS.len();
    let mut w = vec![0.0f32; n * DIMS];
    let mut b = vec![0.0f32; n];
    let mut gw = vec![1e-8f32; n * DIMS];
    let mut gb = vec![1e-8f32; n];
    let mut order: Vec<usize> = (0..train.len()).collect();
    let (epochs, rate, l2) = (env_or("EPOCHS", EPOCHS), env_or("RATE", RATE), env_or("L2", L2));
    for epoch in 0..epochs {
        rng.shuffle(&mut order);
        let mut loss = 0.0f64;
        for &k in &order {
            let s = &train[k];
            if s.feats.is_empty() {
                continue;
            }
            for l in 0..n {
                let base = l * DIMS;
                let z = b[l] + s.feats.iter().map(|(i, v)| w[base + *i as usize] * v).sum::<f32>();
                let p = 1.0 / (1.0 + (-z).exp());
                let y = if s.labels.contains(&l) { 1.0 } else { 0.0 };
                loss -= f64::from(if y > 0.5 { p.max(1e-7).ln() } else { (1.0 - p).max(1e-7).ln() });
                let g = p - y;
                for (i, v) in &s.feats {
                    let k = base + *i as usize;
                    let gi = g * v + l2 * w[k];
                    gw[k] += gi * gi;
                    w[k] -= rate * gi / gw[k].sqrt();
                }
                gb[l] += g * g;
                b[l] -= rate * g / gb[l].sqrt();
            }
        }
        println!("tur {} kayıp {:.4}", epoch + 1, loss / train.len() as f64);
    }

    let model = Model::from_weights(w, b);
    let bytes = model.to_bytes();
    // Ölçüm, uygulamanın kullanacağı int8 modelle yapılır.
    let model = Model::from_bytes(&bytes).unwrap();
    println!("— ayrılmış %20");
    evaluate(&model, test);
    for path in &args[3..] {
        println!("— {path}");
        evaluate(&model, &load(path));
    }
    std::fs::write(output, &bytes).expect("çıktı yazılamadı");
    println!("{} bayt → {output}", bytes.len());
}

/// JSONL dosyasını okur; aynı metin bir kez alınır.
fn load(path: &str) -> Vec<Sample> {
    let text = std::fs::read_to_string(path).expect("girdi okunamadı");
    let mut seen = HashSet::new();
    let mut samples = Vec::new();
    for line in text.lines() {
        let v: serde_json::Value = serde_json::from_str(line).expect("bozuk satır");
        let t = v["text"].as_str().unwrap_or_default();
        if !seen.insert(t.to_owned()) {
            continue;
        }
        let labels = v["labels"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|l| topic::label_index(l.as_str()?))
            .collect();
        samples.push(Sample { text: t.to_string(), feats: topic::features(t), labels });
    }
    samples
}

fn evaluate(model: &Model, test: &[Sample]) {
    let n = LABELS.len();
    let (mut tp, mut fp, mut fneg) = (vec![0; n], vec![0; n], vec![0; n]);
    let (mut top1, mut labelled, mut quiet, mut unlabelled) = (0, 0, 0, 0);
    let start = std::time::Instant::now();
    for s in test {
        let p = model.probabilities(&s.feats);
        for l in 0..n {
            match (p[l] >= topic::SAVE_AT, s.labels.contains(&l)) {
                (true, true) => tp[l] += 1,
                (true, false) => fp[l] += 1,
                (false, true) => fneg[l] += 1,
                _ => {}
            }
        }
        let best = (0..n).max_by(|a, b| p[*a].total_cmp(&p[*b])).unwrap();
        if s.labels.is_empty() {
            unlabelled += 1;
            if p[best] < topic::SAVE_AT {
                quiet += 1;
            }
        } else {
            labelled += 1;
            if s.labels.contains(&best) {
                top1 += 1;
            } else if std::env::var_os("SHOW_MISSES").is_some() {
                let text: String = s.text.chars().take(70).collect();
                println!("  ✗ {} → {} ({:.2}): {text}", topic::LABELS[s.labels[0]], topic::LABELS[best], p[best]);
            }
        }
    }
    let per = start.elapsed().as_secs_f64() * 1e6 / test.len() as f64;
    for l in 0..n {
        let prec = tp[l] as f64 / (tp[l] + fp[l]).max(1) as f64;
        let rec = tp[l] as f64 / (tp[l] + fneg[l]).max(1) as f64;
        println!("{:<10} kesinlik {:.3}  duyarlılık {:.3}", LABELS[l], prec, rec);
    }
    println!("ilk tahmin doğruluğu {:.3} ({top1}/{labelled})", top1 as f64 / labelled.max(1) as f64);
    println!("etiketsizde sessiz kalma {:.3} ({quiet}/{unlabelled})", quiet as f64 / unlabelled.max(1) as f64);
    println!("tahmin başına {per:.1} µs (özellikler hariç)");
}
