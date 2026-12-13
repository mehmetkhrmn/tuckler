# Screenshot Tool Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ctrl+S in the ring opens Tuckler's own screenshot tool. You select a region, Tuckler censors the sensitive text it finds there, you can add or remove censor boxes and draw with a pen, and the result is copied to the clipboard and saved to the active project.

**Architecture:**
- Capture is done in Rust:
  - A new `snip` module captures the monitor under the cursor with GDI.
  - The original pixels are kept only in memory, in `SnipState`.
  - A new full-screen `snip` window shows the frozen image.
- Editing is done in Svelte:
  - A canvas at `/snip` handles selection, the pen, and the censor preview.
- Saving happens in Rust:
  - On finish, the frontend sends the selection's RGBA pixels and the list of censor boxes.
  - Rust applies the censoring to those pixels; this is the authoritative pass.
  - Rust builds a BMP, writes it to the clipboard with Tuckler's own marker, and records it through the same path the clipboard watcher uses: topics, related links, OCR queue and toast.
- Sensitive-text detection reuses existing code:
  - `ocr.rs` gains word boxes.
  - `snip::sensitive_rects` applies `secret::detect` and `category::classify` to words and word runs.

**Tech Stack:** Tauri 2, windows 0.101 (GDI `BitBlt`/`GetDIBits`, `Media_Ocr`, `Graphics_Imaging`), Svelte 5 canvas, raw IPC bodies (`tauri::ipc::Response`, `tauri::ipc::Request`).

**Spec:** Claude Docs design doc → "Ekran görüntüsü aracı" (approved 14 Dec 2026), including the Ctrl+S-twice addition.

## Global Constraints

- **Offline:** no content leaves the machine.
- **The original is never persisted.** Uncensored pixels never reach the disk, the history, the clipboard or a log. They are dropped when the tool closes or saves.
- **Censoring is irreversible in the saved image.**
  - Pixelate (the default): block side is at least 12 px, or `min(w, h) / 40` if that is larger.
  - Black bar: solid `#000`.
  - Strong blur: pixelate first, then box-blur; it is never a light blur alone.
- **Tuckler's own UI never appears in the capture.** The menu is hidden and a wait of at least 150 ms runs before capturing.
- **Scope:** only the monitor under the cursor is captured. No arrow, text or shape tools.
- **Keys inside the tool:**
  - Esc cancels.
  - Enter finishes.
  - Ctrl+Z undoes the last censor box or pen stroke.
  - Ctrl+S saves right away. With no selection it saves the whole monitor. Auto-censor runs before every save path.
- **Auto-censor:**
  - Detects passwords and keys, card and ID numbers (`secret::detect(_, Sensitivity::Normal, true)`), plus `Category::Email`, `Category::Phone` and `Category::Iban`.
  - It ignores the user's detector setting.
  - If Windows OCR is not available, it is silently off; manual censoring still works.
- **Setting:** `screenshot_tool` is either `"tuckler"` (the default) or `"windows"`. With `"windows"`, Ctrl+S keeps today's `ms-screenclip:` behaviour.
- **UI strings:** every new string is translated in all 9 locale files.
- **Rules:**
  - Do not run `cargo fmt`.
  - Commit only after the user approves.
  - Stay on `main`; the user works on main and does not want branches.
- **Checks:**
  - `cargo test --lib` passes.
  - `cargo clippy --all-targets` shows only the 7 baseline warnings.
  - `npm run check` reports 0 errors and 0 warnings.

## Review Focus

1. **Cancel or crash mid-edit.** Pressing Esc, losing focus, or closing the window must drop `SnipState.original` and leave the clipboard untouched. → Task 2: test `cancel_drops_original`.
2. **Censor boxes at the selection's edges or outside it.** Rects are clipped to the image and cannot index out of bounds. → Task 3: test `censor_clips_to_image`.
3. **A secret split across OCR words** (`0532 123 45 67`, `TR33 0006 1005 …`, `şifre: Xk9#mP2$`). The whole value is covered, not just one word. → Task 4: tests `phone_split_across_words`, `iban_groups`, `labeled_password_value`.
4. **High-DPI monitors (150%).** The capture and the window line up in physical pixels, and the selection maps 1:1 onto image pixels. → Task 2: manual check on a scaled monitor.
5. **Pressing Ctrl+S twice in quick succession** while OCR is still running. Only one save happens, and it is censored. → Task 4: a `saving` flag in the frontend, plus a manual check.

---

### Task 1: Capture and BMP building (`snip.rs`)

**Files:**
- Create: `src-tauri/src/snip.rs`
- Modify: `src-tauri/src/lib.rs` (`pub mod snip;`)

**Interfaces:**
- Produces:
  - `pub struct Shot { pub x: i32, pub y: i32, pub width: u32, pub height: u32, pub rgba: Vec<u8> }`. `x`/`y` are the monitor's physical origin; `rgba` is top-down RGBA8.
  - `pub fn bmp_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>>` builds a 32-bit top-down BMP file. It returns `None` when the length does not match.
  - `#[cfg(windows)] pub fn capture_cursor_monitor() -> windows::core::Result<Shot>`.

- [ ] **Step 1: Write the failing tests** in `snip.rs`:
  - `bmp_from_rgba_has_right_size`: `bmp_from_rgba(3, 2, &[0; 24])` returns bytes where `category::bmp_size` gives `Some((3, 2))` and `len == 54 + 24`.
  - `bmp_from_rgba_swaps_to_bgra`: for one pixel `[10, 20, 30, 255]`, bytes `54..58` are `[30, 20, 10, 255]`.
  - `bmp_from_rgba_rejects_wrong_length`: `bmp_from_rgba(2, 2, &[0; 15])` returns `None`.
- [ ] **Step 2:** Run `cargo test --lib snip` → FAIL (module missing).
- [ ] **Step 3: Implement** `bmp_from_rgba`. Use a negative height for top-down rows, and lay out the header like `ocr.rs`'s test helper. Then implement `capture_cursor_monitor`:
  - `GetCursorPos` → `MonitorFromPoint` → `GetMonitorInfoW` (`rcMonitor`).
  - `GetDC(None)`, then `BitBlt` with `SRCCOPY | CAPTUREBLT` into a compatible bitmap.
  - `GetDIBits` with a negative height → BGRA → swap to RGBA.
  - Add Cargo feature flags only if the build asks for them.
- [ ] **Step 4:** Run `cargo test --lib snip` → PASS.
- [ ] **Step 5:** `cargo clippy --all-targets` shows the 7 baseline warnings only.

### Task 2: Tool window, select, save (step 1 of the spec)

**Files:**
- Modify:
  - `src-tauri/src/snip.rs`: state and commands.
  - `src-tauri/src/lib.rs`: register the commands; add the `on_recorded` helper; use the setting in the menu path.
  - `src-tauri/src/settings.rs`: `screenshot_tool`.
  - `src-tauri/src/category.rs`: add `"tuckler"` to `SCREENSHOT_APPS`.
  - `src-tauri/tauri.conf.json`: `snip` window.
  - `src-tauri/capabilities/default.json`: add `"snip"`.
  - `src/routes/menu/+page.svelte`: Ctrl+S calls `start_snip`.
  - `src/routes/+page.svelte`: a settings row.
  - `src/lib/locales/*.ts`.
- Create: `src/routes/snip/+page.svelte`.

**Interfaces:**
- Consumes: Task 1's `Shot`, `bmp_from_rgba`, `capture_cursor_monitor`.
- Produces (Rust):
  - `pub struct SnipState(pub Mutex<Option<Shot>>)`. Add `fn take(&self) -> Option<Shot>` and `fn clear(&self)`.
  - Command `start_snip(app) -> Result<(), String>`:
    - If the setting is `windows`, it does today's `screen_snip`.
    - Otherwise it hides the menu, sleeps 150 ms, captures, and stores the shot.
    - It sets the `snip` window's physical position and size to the monitor, then shows and focuses it.
    - It emits `snip-ready` with `{ width, height }`.
  - Command `snip_image(state) -> tauri::ipc::Response`: raw RGBA bytes of the original.
  - Command `finish_snip(request: tauri::ipc::Request, app) -> Result<(), String>`:
    - The body is raw RGBA of the selection.
    - The headers are `x-width`, `x-height` and `x-censor`. `x-censor` is JSON `[{ "x", "y", "w", "h", "style": "pixelate"|"black"|"blur" }]`, relative to the selection.
    - Censor is applied as in Task 3, then `bmp_from_rgba` builds the BMP.
    - The BMP is written with `paste::write_clipboard`, which carries the own marker so the watcher skips it.
    - It is recorded via `on_recorded`, with `source_app: Some("tuckler.exe")`, `content_hash()` and the current origin.
    - Then the state is cleared and the window hidden.
  - Command `cancel_snip(app)`: clears the state and hides the window.
  - `fn on_recorded(handle, decision)`: the body of the watcher's `Decision::Record` arm in `lib.rs`, moved into a function. The watcher arm calls it too. Behaviour is unchanged: topics, related links, OCR queue push, toast and `EVENT_RECORDED`.
- Produces (frontend): the `/snip` page.
  - On `snip-ready` it fetches `snip_image` (an `ArrayBuffer`) and puts it into an `ImageData` on a full-window canvas.
  - The whole image is drawn under a 40% black dim. The selected rect is drawn undimmed with a 1px accent outline.
  - Dragging draws the selection.
  - A toolbar appears under the selection, flipped above it if it would leave the screen. It has two buttons: Done and Cancel.
  - Keys: Esc → `cancel_snip`. Enter → finish. Ctrl+S → finish, using the full image if nothing is selected.
  - Finish crops `ImageData` to the selection and sends `invoke("finish_snip", bytes, { headers })`.
  - Window blur (losing focus) → `cancel_snip`.
- Window config:
  - `"label": "snip"`, `"url": "/snip"`.
  - `decorations: false`, `alwaysOnTop: true`, `skipTaskbar: true`, `visible: false`, `resizable: false`, `shadow: false`, `transparent: false`.
- Setting:
  - `Settings.screenshot_tool: ScreenshotTool { Tuckler, Windows }`, with serde lowercase.
  - `Change::ScreenshotTool(ScreenshotTool)`; the store key is `"screenshot_tool"`.
  - Settings row under General: "Screenshot tool" → "Tuckler" / "Windows Snipping Tool".

- [ ] **Step 1: Write the failing tests:**
  - `settings.rs`: `screenshot_tool` defaults to `Tuckler`, and after `apply(Change::ScreenshotTool(Windows))` it loads as `Windows`.
  - `category.rs`: `classify_image(bmp_of(10, 10), Some("C:\\x\\tuckler.exe"), &[])` returns `Some(Category::Screenshot)`.
  - `snip.rs`: `cancel_drops_original`. After `SnipState` holds a shot and `clear()` runs, `take()` returns `None`.
- [ ] **Step 2:** Run `cargo test --lib` → the 3 new tests FAIL.
- [ ] **Step 3: Implement** the setting, the category change, `SnipState`, the commands, the `on_recorded` extraction, the window config and capability, the menu change, the `/snip` page, the settings row and the locale strings.
  - Remove the `screen_snip` command name from the menu. Keep its body as the Windows branch of `start_snip`.
- [ ] **Step 4:** Run `cargo test --lib` → PASS. Run clippy → baseline only. Run `npm run check` → 0/0.
- [ ] **Step 5: Manual check** (ask the user to run `npm run tauri dev`):
  - Ctrl+S in the ring shows the frozen screen, with no menu visible in it.
  - Dragging, then Enter: the image appears in Copies as "Screenshot" under the active project, and pasting it into Paint works.
  - Esc leaves the clipboard unchanged.
  - Ctrl+S with no selection saves the whole monitor.
  - On a 150% monitor, the saved size equals the selection in physical pixels.

### Task 3: Manual censor, pen, undo (step 2 of the spec)

**Files:**
- Modify: `src-tauri/src/snip.rs`, `src/routes/snip/+page.svelte`, `src/lib/locales/*.ts`.

**Interfaces:**
- Produces (Rust):
  - `#[derive(Deserialize)] pub struct Censor { pub x: i32, pub y: i32, pub w: i32, pub h: i32, pub style: CensorStyle }`.
  - `pub enum CensorStyle { Pixelate, Black, Blur }`, with serde lowercase.
  - `pub fn block_size(width: u32, height: u32) -> u32`, which returns `max(12, min(width, height) / 40)`.
  - `pub fn apply_censor(width: u32, height: u32, rgba: &mut [u8], boxes: &[Censor])`. It clips each box to the image.
    - Pixelate: each block gets its average colour.
    - Black: opaque black.
    - Blur: pixelate, then a 3-pass box blur with radius = block size, inside the box only.
  - `finish_snip` calls `apply_censor` before `bmp_from_rgba`.
- Produces (frontend), toolbar additions:
  - Censor tool: drag a box.
  - Pen tool: 3 widths (2, 4, 8 px) and 5 colours (`#ff3b30`, `#ffcc00`, `#34c759`, `#0a84ff`, `#ffffff`).
  - A censor style selector (pixelate, black, blur), applied to new boxes.
  - Undo (Ctrl+Z).
  - Pen strokes are painted into the selection's pixels before sending.
  - Censor boxes are previewed by drawing that area downscaled, then upscaled with smoothing off. They are always applied in Rust on top of pen strokes.

- [ ] **Step 1: Write the failing tests** in `snip.rs`:
  - `block_size_floor`: `block_size(100, 100) == 12` and `block_size(2000, 1200) == 30`.
  - `pixelate_averages_block`: a 12×12 image, left half `[0, 0, 0, 255]` and right half `[200, 100, 50, 255]`; one 12×12 pixelate box makes every pixel `[100, 50, 25, 255]`.
  - `black_box_is_black`: every pixel in the box is `[0, 0, 0, 255]`, and pixels outside it are unchanged.
  - `censor_clips_to_image`: the box `{ x: -5, y: 8, w: 50, h: 50 }` on a 10×10 image does not panic and changes only rows 8–9.
  - `blur_differs_from_source`: after Blur, a checkerboard box has no pixel equal to its original value.
- [ ] **Step 2:** Run `cargo test --lib snip` → FAIL.
- [ ] **Step 3: Implement** `block_size`, `apply_censor`, the `finish_snip` wiring, the toolbar tools, undo, the preview and the locale strings ("Censor", "Pen", "Pixelate", "Black bar", "Blur", "Undo", "Done", "Cancel"). Reuse existing keys where they exist.
- [ ] **Step 4:** Run `cargo test --lib`, clippy and `npm run check` → all pass.
- [ ] **Step 5: Manual check.** Censor a word, draw over it, undo the stroke, then save. In Paint, the word is unreadable and no original pixels remain under the box.

### Task 4: Automatic censor with OCR (step 3 of the spec)

**Files:**
- Modify: `src-tauri/src/ocr.rs`, `src-tauri/src/snip.rs`, `src-tauri/src/lib.rs`, `src/routes/snip/+page.svelte`, `src/lib/locales/*.ts`.

**Interfaces:**
- Produces (Rust):
  - `pub struct OcrWord { pub text: String, pub x: i32, pub y: i32, pub w: i32, pub h: i32 }` and `pub struct OcrLine { pub words: Vec<OcrWord> }`, in `ocr.rs`.
  - `ocr::win::Engine::read_words_rgba(&self, width: u32, height: u32, rgba: &[u8]) -> windows::core::Result<Vec<OcrLine>>`:
    - The input is converted to `SoftwareBitmap` Bgra8 via `CreateCopyFromBuffer`.
    - Lines come from `result.Lines()`, words from `line.Words()`, and each word's rect from `BoundingRect()`.
    - If the image is larger than `MaxImageDimension`, it is scaled down first and the rects are scaled back up.
  - `pub fn sensitive_rects(lines: &[OcrLine]) -> Vec<(i32, i32, i32, i32)>`, in `snip.rs`, pure. For each line:
    1. Every run of 1 to 6 consecutive words is joined with `" "` and with `""`. It is a hit if `secret::detect(run, Sensitivity::Normal, true)` is `Some` or `category::classify(run, |_| false)` is `Email`, `Phone` or `Iban`. Runs are tried from longest to shortest, and a hit covers the union of its words' rects.
    2. If the whole line is detected (a labelled secret) but no run hit, the words after the first word ending in `:` or `=` are covered. If there is no such word, the whole line is covered.
    3. Each rect is padded by 25% of its height.
  - Command `snip_detect(x, y, w, h, state) -> Vec<Censor>`:
    - It runs OCR on that region of the in-memory original, inside `spawn_blocking`.
    - It returns the rects as `style: Pixelate`, relative to the region.
    - It returns an empty list if OCR is not available.
- Produces (frontend):
  - After a selection is made, and before every save path, the frontend calls `snip_detect`.
  - Auto boxes are drawn with a dashed outline; clicking one toggles it.
  - An Auto-censor toggle sits in the toolbar and is on by default.
  - While detection runs, the Done button shows a small spinner.
  - A `saving` flag ignores repeated Enter or Ctrl+S.
  - Ctrl+S with no selection runs detection on the full image, then saves.

- [ ] **Step 1: Write the failing tests** in `snip.rs`, with hand-built `OcrLine` values (words 10 px apart, 20 px tall):
  - `email_word`: `["mail:", "a.b@example.com"]` → one rect covering the second word, padded.
  - `phone_split_across_words`: `["Tel", "0532", "123", "45", "67"]` → one rect from word 2 to word 5.
  - `iban_groups`: `["TR33", "0006", "1005", "1978", "6457", "8413", "26"]` → covers all 7 words. This line has 7 words, more than the 6-word run limit, so the whole-line labelled-secret rule (2) or an IBAN check on the full line must catch it. Make it pass by also checking the full line against `Category::Iban`.
  - `labeled_password_value`: `["şifre:", "Xk9#mP2$vL7q"]` → covers word 2 only.
  - `plain_text_untouched`: `["Merhaba", "dünya", "bugün", "hava", "güzel"]` → no rects.
  - `card_number_groups`: `["4111", "1111", "1111", "1111"]` → covers all 4 words.
- [ ] **Step 2:** Run `cargo test --lib snip` → FAIL.
- [ ] **Step 3: Implement** `OcrWord`/`OcrLine`, `read_words_rgba`, `sensitive_rects`, `snip_detect`, the frontend wiring and the locale strings ("Auto-censor").
- [ ] **Step 4:** Run `cargo test --lib`, clippy and `npm run check` → pass. Add an OCR integration test next to the existing `ocr.rs` tests: render `"a.b@example.com"` with the existing `text_bmp` helper, convert it to RGBA, run `read_words_rgba` + `sensitive_rects` → at least one rect. Skip the test if the engine is unavailable, as the existing test does.
- [ ] **Step 5: Manual check.**
  - A screen showing an email, a phone number and `şifre: …` gets all three pixelated automatically.
  - Clicking one box reveals it.
  - Pressing Ctrl+S twice quickly saves one censored image.
- [ ] **Step 6:** Update the Claude Docs design doc: mark the "Ekran görüntüsü aracı" section as built and note any deviations. Then ask the user before committing.
