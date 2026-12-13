//! Kopya başına işin hızı (hedef: toplam 1 ms'nin altı).
//! Çalıştırma: `cargo bench --bench per_copy`

use criterion::{criterion_group, criterion_main, Criterion};
use std::hint::black_box;
use tuckler_lib::category;
use tuckler_lib::secret::{self, Sensitivity};
use tuckler_lib::topic;

/// Tipik kopyalar: kısa kelime, adres, e-posta, IBAN, JSON, kod, uzun paragraf ve bir API anahtarı.
fn samples() -> Vec<(&'static str, String)> {
    vec![
        ("word", "merhaba".into()),
        ("link", "https://github.com/tauri-apps/tauri/releases/tag/v2.0.0".into()),
        ("email", "ayse.yilmaz@example.com".into()),
        ("iban", "TR33 0006 1005 1978 6457 8413 26".into()),
        ("json", r#"{"id": 42, "name": "Tuckler", "tags": ["clipboard", "privacy"], "ok": true}"#.into()),
        ("code", "fn main() {\n    let x = vec![1, 2, 3];\n    println!(\"{:?}\", x.iter().sum::<i32>());\n}\n".into()),
        ("api_key", "sk_live_51HcQ2xKZ8vY3nTqR7mW9pLdE4fGhJ6kA".into()),
        ("paragraph_4kb", "Lorem ipsum dolor sit amet, consectetur adipiscing elit. ".repeat(70)),
    ]
}

fn per_copy(c: &mut Criterion) {
    let samples = samples();
    let mut group = c.benchmark_group("per_copy");
    for (name, text) in &samples {
        group.bench_function(format!("secret_detect/{name}"), |b| {
            b.iter(|| secret::detect(black_box(text), Sensitivity::Normal, true))
        });
        group.bench_function(format!("classify/{name}"), |b| {
            b.iter(|| category::classify(black_box(text), |_| false))
        });
        // Kural kategorisi olmayan metinde konu modeli de çalışır (özellik çıkarma dahil).
        group.bench_function(format!("topic/{name}"), |b| {
            b.iter(|| topic::decide(&topic::predict(black_box(text))))
        });
        // Bir kopyada ikisi de çalışır.
        group.bench_function(format!("total/{name}"), |b| {
            b.iter(|| {
                let s = secret::detect(black_box(text), Sensitivity::Normal, true);
                let c = category::classify(black_box(text), |_| false);
                (s, c)
            })
        });
    }
    group.finish();
}

criterion_group!(benches, per_copy);
criterion_main!(benches);
