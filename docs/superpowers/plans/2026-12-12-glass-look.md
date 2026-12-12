# Glass Look Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the Modern look with a Glass look: Windows blur (Acrylic/Mica) behind every window and glass-style surfaces, keeping Modern's animations. The setting becomes Glass (default) / Classic.

**Architecture:** This builds on the uncommitted Modern-look work (plan `2026-12-12-modern-look.md`).
- `Look::Modern` becomes `Look::Glass`. The stored value `"modern"` still reads as Glass, and every `[data-look="modern"]` selector becomes `[data-look="glass"]`.
- Rust turns window effects on and off when the look changes:
  - menu and toast use Acrylic;
  - the main window uses Mica;
  - in ring view, the menu window is clipped to a circle.
- The frontend paints translucent tints, light rims and shadows.
- When Windows transparency effects are off, the surfaces are solid.

**Tech Stack:** Tauri 2.13 (`WebviewWindow::set_effects`, `WindowEffect::{Acrylic, Mica}`), windows 0.101 (`UISettings::AdvancedEffectsEnabled`, `SetWindowRgn`, `CreateEllipticRgn`), Svelte 5.

**Spec:** Claude Docs design doc → "Visual design (Modern look)" → "Glass look (replaces Modern)".

## Global Constraints

- The Glass and Classic looks:
  - Glass is the default.
  - Classic keeps today's styles, with no window effects and no clip region.
  - Modern's animations and timings stay as they are (≤ 250 ms, off under reduced motion).
- Transparency:
  - When Windows transparency effects are off: no window effects, solid surfaces, text contrast as in Classic.
  - Text on glass stays readable on any wallpaper: the tint behind text is at least 70% opaque.
- Behaviour:
  - Every control does what it did before.
  - The ring layout does not change.
- Process:
  - Every new UI string is translated into all 9 locale files.
  - Do not run `cargo fmt`.
  - Commit only after the user approves.
- Checks: `cargo test --lib`, `cargo clippy --all-targets` (no new warnings), `npm run check` (0 errors).

## Review Focus

- Switching Glass → Classic while the menu or a toast is open: the effect and the clip are removed at once, and no frosted square stays behind. → Task 2 manual check.
- Menu list view in Glass: the clip region is removed, so the list is not cut to a circle. → Task 2 manual check.
- Display scale above 100% (125%, 150%): the circular clip matches the ring and does not cut it. → Task 2 manual check.
- Transparency effects turned off in Windows while Tucklet runs: the change is picked up the next time a window gets focus. → Task 1 test plus manual check.
- Main window in Classic after the window becomes transparent at creation: the background is solid, as before, with no see-through gaps. → Task 3 manual check.

---

### Task 1: Rename Modern to Glass; read the transparency setting

**Files:**
- Modify: `src-tauri/src/settings.rs`
- Modify: `src-tauri/src/accent.rs`
- Modify: `src-tauri/src/lib.rs` (`LookInfo`)
- Modify: `src/lib/look.svelte.ts`, `src/lib/look.css`
- Modify: every `[data-look="modern"]` selector in `src/routes/**`
- Modify: `src/routes/+page.svelte` (setting buttons)
- Modify: 9 locale files

**Interfaces:**
- Produces (Rust):
  - `Look::{Glass, Classic}`, serialised as `"glass"` / `"classic"`.
  - `Look::parse("modern") == Some(Look::Glass)`.
  - `accent::transparency_enabled() -> bool`: `UISettings::AdvancedEffectsEnabled`, `true` when it cannot be read.
  - `LookInfo { look, accent, transparency: bool }`.
- Produces (TS): `<html data-look="glass|classic" data-transparency="on|off">`.

- [ ] **Step 1:** Update the tests in `settings.rs`:
  - `look_parses_only_known_values` asserts `parse("glass") == Some(Glass)`, `parse("modern") == Some(Glass)`, `parse("fancy") == None`;
  - the defaults test expects `Look::Glass`.
- [ ] **Step 2:** Run `cargo test --lib look`. Expected: a compile error (`Glass` is not defined).
- [ ] **Step 3:** Implement the rename and `transparency_enabled`. In the frontend:
  - replace every `"modern"` look literal and selector with `"glass"`;
  - the setting button reads "Glass";
  - add the new string "Glass" in 9 languages (tr "Cam", de "Glas", es "Cristal", fr "Verre", pt "Vidro", ru "Стекло", zh "玻璃", ja "ガラス", ar "زجاجي");
  - drop the "Modern" string if nothing else uses it.
- [ ] **Step 4:** Run `cargo test --lib`, `npm run check`. Expected: all pass, and `grep -rn 'data-look="modern"' src` finds nothing.

### Task 2: Window effects and the round menu

**Files:**
- Modify: `src-tauri/src/lib.rs`
- Create: `src-tauri/src/glass.rs`
- Modify: `src/routes/menu/+page.svelte`

**Interfaces:**
- Produces (Rust):
  - `glass::apply(app: &AppHandle, look: Look, transparency: bool)`:
    - When `look == Glass && transparency`: menu and toast get `set_effects(WindowEffectsConfig { effects: vec![WindowEffect::Acrylic], ..Default::default() })` and main gets `WindowEffect::Mica`.
    - Otherwise every window gets `set_effects(None)` and the menu's clip region is cleared.
  - Called in `setup` and after `change_setting(Change::Look(_))`.
- Produces (Rust): `glass::ring_region(width: u32, scale: f64) -> (i32, i32, i32, i32)`. It returns the ellipse bounds for `CreateEllipticRgn` in physical pixels: the ring's outer circle (C=210, OUTER=200 logical) plus 1 px.
- Produces (command): `menu_round(round: bool)`.
  - The menu page calls it when `view` changes: true in ring view and only in Glass.
  - On true: `SetWindowRgn(hwnd, CreateEllipticRgn(ring_region(...)), true)` (the region is owned by the window afterwards).
  - On false: `SetWindowRgn(hwnd, None, true)`.

- [ ] **Step 1:** Write the test `ring_region_scales_with_dpi`: `ring_region(420, 1.0) == (9, 9, 412, 412)` and `ring_region(525, 1.25) == (11, 11, 515, 515)`.
- [ ] **Step 2:** Run it. Expected: a compile error.
- [ ] **Step 3:** Implement `glass.rs`, the command and the calls. Register `menu_round`.
- [ ] **Step 4:** Run `cargo test --lib`, clippy, `npm run check`.
- [ ] **Step 5: Manual (with the user).**
  - In Glass, the desktop behind the ring is frosted and the edge is round. Judge how jagged the edge looks.
  - The list view is a full rectangle.
  - Switching to Classic removes the frost and the clip.
  - **Decision:** if the edge looks bad, the ring uses the fallback (Task 4 Step 2), no Acrylic on the menu, and `menu_round` stays unused. Record the decision in the design doc.

### Task 3: Main window transparent at creation

**Files:**
- Modify: `src-tauri/tauri.conf.json` (`main`: `"transparent": true`)
- Modify: `src/routes/+page.svelte` (root background)

- [ ] **Step 1:**
  - Classic and transparency-off keep today's solid `:root` background.
  - In Glass, `:root` background becomes `transparent`, so Mica shows through.
  - In Glass, the page uses a tint `color-mix(in srgb, <today's bg> 55%, transparent)` on `main`'s full-height wrapper, so a window without Mica (e.g. Windows 10) still reads.
- [ ] **Step 2:** Run `npm run check`. Manual: Classic looks as before, Glass shows Mica, and resizing leaves no see-through gaps.

### Task 4: Glass surfaces

**Files:**
- Modify: `src/lib/look.css` (glass tokens)
- Modify: `src/routes/menu/+page.svelte`, `src/routes/toast/+page.svelte`, `src/routes/+page.svelte`

**Interfaces:**
- Produces (CSS, Glass only):
  - `--glass-tint` (light `rgb(255 255 255 / 72%)`, dark `rgb(32 32 36 / 72%)`);
  - `--glass-rim: inset 0 1px 0 rgb(255 255 255 / 55%)` (dark 18%);
  - `--glass-line: rgb(255 255 255 / 35%)` (dark 10%);
  - `--glass-shadow: 0 8px 28px rgb(0 0 0 / 18%)`.
- Under `[data-transparency="off"]`, `--glass-tint` is the solid surface colour.

- [ ] **Step 1: Menu.**
  - Slice `path` fill `--glass-tint` with a `--glass-line` stroke. The selected slice fills with the accent at 85%.
  - The centre is a glass disc with the rim.
  - The list view panel gets `--glass-tint`, the rim, a 14px radius and `--glass-shadow`.
- [ ] **Step 2: Ring fallback (used only if Task 2 decides it).**
  - The ring's outer circle gets a 94%-opaque `--glass-tint` disc and `--glass-shadow`.
  - No Acrylic on the menu.
- [ ] **Step 3: Toast.** `--glass-tint`, the rim, a pill radius (20px) and `--glass-shadow`.
- [ ] **Step 4: Main window.**
  - Section cards get `--glass-tint`, the rim and a 12px radius.
  - The tab bar becomes a floating glass pill (`--glass-tint` + `--glass-shadow`), and the indicator stays the accent.
  - Dialogs (`.ask`) become glass with the rim.
- [ ] **Step 5:** Run `npm run check`. Manual on a light and a dark wallpaper, in light and dark mode, with transparency on and off.

### Task 5: Docs

- [ ] README "Two looks" line: Glass (frosted, Windows blur) / Classic.
- [ ] Design doc Progress row: what shipped and the ring-edge decision.
