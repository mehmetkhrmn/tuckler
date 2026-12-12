# Topic Model Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Label text copies that match no rule with what they are about (Prompt + ten topics), ask the user when unsure, and learn from the user's labels on the device.

**Architecture:** A pure-Rust feature hasher and one-vs-rest logistic regression (`topic.rs`) shared by an offline trainer (`examples/train_topics.rs`) and the app. A Python script generates the training texts outside the repo. Labels live in a new `item_topics` table; user corrections update a sparse weight delta stored in the database.

**Tech Stack:** Rust (Tauri 2), SQLCipher via rusqlite, Svelte 5, Python 3 (data generation only, standard library).

**Spec:** Claude Docs design doc (https://claude.ai/artifact/DJaNSxvh45e4miQofHHUYH), section "Step 2: Topic model" and "Training data" (rev 1366).

## Global Constraints

- Labels, in this order: `prompt`, `work`, `shopping`, `finance`, `travel`, `health`, `education`, `tech`, `food`, `news`, `personal`.
- Features: lower-case, collapse whitespace runs to one space, take the first 2000 chars, pad with one space each side; char n-grams n = 1..4; FNV-1a 32-bit over the gram's UTF-8 bytes, `% 32768`; binary presence, L2 normalised.
- Model file: magic `TKT1`, u32 dims, u32 label count, per label: u8 name length + name bytes, f32 scale, f32 bias, `dims` × i8. Little endian. Under 1 MB.
- Save a label when p ≥ 0.5 (at most two, highest first); ask when the best p is in [0.2, 0.5); nothing below 0.2.
- Only `kind = 'text'` items with no rule category and not vault/sensitive are labelled.
- Nothing leaves the device; raw training data stays in `C:\Users\kahra\Documents\Tucklet\train-data`.
- Do not run `cargo fmt`. Do not commit or push without the user's word. Stay on `main`.
- Clippy warning count stays at the baseline (7).

## Review Focus

- Empty, whitespace-only or 1-character text: no panic, no label.
- Very long text (1 MB): prediction still under 1 ms because of the 2000-char cap.
- Non-Latin text (Arabic, Chinese): features hash bytes safely, no panic.
- A user label for an item that was deleted meanwhile: no error surfaced, nothing stored.
- Schema upgrade from v14 with existing history: backfill labels once, never again.

---

### Task 1: Features and model (`src-tauri/src/topic.rs`)

**Files:** Create `src-tauri/src/topic.rs`; modify `src-tauri/src/lib.rs` (`mod topic;`).

**Interfaces — Produces:**
- `pub const LABELS: [&str; 11]`, `pub const DIMS: usize = 32_768`
- `pub fn features(text: &str) -> Vec<(u32, f32)>` (sorted unique indices, L2-normalised values)
- `pub struct Model { weights: Vec<f32> /* labels × DIMS */, bias: Vec<f32> }`
- `Model::from_bytes(&[u8]) -> Option<Model>`, `Model::to_bytes(&self) -> Vec<u8>` (int8 + scale format)
- `Model::probabilities(&self, feats: &[(u32, f32)]) -> Vec<f32>` (one per label)
- `Model::learn(&mut self, feats: &[(u32, f32)], label: usize, positive: bool, rate: f32)` (one SGD step on log loss)
- `pub fn decide(probs: &[f32]) -> Decision` where `Decision { saved: Vec<(usize, f32)>, ask: Vec<usize> }`

- [ ] Tests: `features_are_normalised_and_stable` (same text → same vector; norm 1; "" → empty), `long_and_unicode_text_is_safe`, `model_round_trips_through_bytes` (probabilities within 0.02), `learning_moves_probability`, `decide_follows_thresholds` (0.7 → saved; 0.3 → ask top-2; 0.1 → nothing; never more than two saved).
- [ ] Run `cargo test --lib topic` — fail, implement, pass.

### Task 2: Training data generator (`tools/train/gen_topics.py`)

**Files:** Create `tools/train/gen_topics.py`, `tools/train/README.md`.

- [ ] Standard library only. `python tools/train/gen_topics.py <train-data dir>` writes `<dir>/topics.jsonl`, one `{"text": ..., "labels": [...]}` per line, fixed seed 7.
- [ ] Each topic: Turkish and English templates with slot fillers, about 3000 samples, varied forms (message, note, email line, list item, question).
- [ ] Prompt: every row of `prompts/prompts.csv` (`prompt` column, cut to 600 chars) plus about 1000 Turkish prompts from templates; topic-bearing prompts also get their topic label.
- [ ] Tech: also 3–25 line pieces of Tucklet's own `*.rs` and `*.ts` files.
- [ ] Negatives: about 1500 texts with no label (single words, names, random notes).

### Task 3: Trainer (`src-tauri/examples/train_topics.rs`) and the embedded model

**Files:** Create `src-tauri/examples/train_topics.rs`, `src-tauri/assets/topics.bin`; modify `topic.rs` (`pub fn embedded() -> Model` via `include_bytes!`).

- [ ] `cargo run --release --example train_topics -- <topics.jsonl> assets/topics.bin`: shuffle (seed 7), 80/20 split, AdaGrad with L2, 8 epochs, class-balanced weights; prints per-label precision/recall and top-1 accuracy on the 20%.
- [ ] Expected: top-1 accuracy ≥ 0.90; file < 1 MB.
- [ ] Test `embedded_model_knows_obvious_texts` (a few TR/EN sentences per label get that label as top-1).
- [ ] Bench: add a `topic` case to `benches/per_copy.rs`; prediction < 1 ms.

### Task 4: Storage (`item_topics`, model delta)

**Files:** Create `src-tauri/src/storage/topics.rs`; modify `storage.rs` (schema v15, `Slice::Topic(u8)` with id `topic-<label>`, row topics in `Row`).

**Interfaces — Produces:**
- `migrate_v15`: `item_topics(item_id, topic, score, source 'model'|'user', PRIMARY KEY(item_id, topic))` with `ON DELETE CASCADE`; `topic_model(id INTEGER PRIMARY KEY CHECK(id = 1), delta BLOB NOT NULL)`.
- `Store::set_model_topics(id, &[(usize, f32)])` (replaces model rows, keeps user rows), `Store::set_user_topic(id, Option<usize>)` (clears all rows, adds the user one), `Store::topics(id) -> Vec<(usize, f32, bool)>`, `Store::text_for_topics(after_id, limit) -> Vec<(i64, String)>` (eligible unlabelled items), `Store::model_delta() / save_model_delta(&[u8])`.
- [ ] Tests: labels replace and cascade on delete; user label wins over model labels; slice `topic-work` lists the items; upgrade from v14 keeps data.

### Task 5: Wiring in the app

**Files:** Modify `src-tauri/src/lib.rs`.

- [ ] `TopicState(Mutex<topic::Model>)`: embedded model plus the stored delta at startup.
- [ ] After `store.record` of a new text item: predict, `set_model_topics`, put the ask list (label ids + names) into `ToastInfo.topic_ask`.
- [ ] Commands: `set_item_topic(id, topic: Option<String>)` → store + `learn` (chosen label positive with 5 steps; the other labels negative with 1 step) + save delta; `item_topics(id)`.
- [ ] Startup backfill in a background thread, in batches of 200, once (settings key `topics_backfilled`).

### Task 6: Toast, Copies tab and ring

**Files:** Modify `src/routes/toast/+page.svelte`, `src/routes/+page.svelte`, `src/routes/menu/+page.svelte`, the 9 locale files.

- [ ] Toast: when `topicAsk` is not empty, show the two label buttons; clicking calls `set_item_topic` and shows a short "Labelled" state.
- [ ] Copies tab: topic chips on rows; sidebar "Topics" group with non-empty topics as filters; right click › Topic › each label + "None".
- [ ] Ring: a "Topics" slice when any topic has items; choosing it opens a second ring with the topic slices; Esc / right click goes back.
- [ ] Translations for the 11 label names and new strings.

### Task 7: Docs and notices

- [ ] `THIRD_PARTY_NOTICES`: prompts.chat (CC0 1.0). README: topic labels line and the bench row.
- [ ] Design doc progress note.
