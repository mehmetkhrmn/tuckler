# Modern Look Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give Tucklet's three windows (menu, toast, main window) a Modern look with short animations, and keep today's look as Classic, chosen under Settings → General.

**Architecture:** One codebase, two looks. A new `look` setting is sent with the existing `settings-changed` event. A shared frontend module sets `data-look` and the Windows accent colour on `<html>` in every window. Today's CSS stays as Classic. Modern styles are added under `:global([data-look="modern"]) …` selectors in the same components. Motion uses shared CSS tokens, and those tokens drop to 0 under `prefers-reduced-motion`.

**Tech Stack:** Rust + Tauri 2, Svelte 5 runes, SvelteKit adapter-static, windows crate 0.101 (WinRT `UI.ViewManagement` for the accent colour).

**Spec:** Claude Docs design doc → section "Visual design (Modern look)" (https://claude.ai/artifact/DJaNSxvh45e4miQofHHUYH).

## Global Constraints

- Default look: **Modern**. Classic = today's styles, unchanged pixel for pixel.
- No animation longer than **250 ms**. The menu stays usable while any animation plays: keys and clicks are never blocked or delayed.
- All motion is off when Windows "Animation effects" is off (`prefers-reduced-motion: reduce`).
- The accent follows the Windows accent colour in **both** looks. The fallback when it cannot be read is today's `#0a64d8` (light) / `#4c9aff` (dark).
- The ring's layout (slices, pages, centre) and what every control does do not change.
- Every new UI string is translated into all 9 locale files (the English text is the key).
- Do not run `cargo fmt`. Commit only the files you changed, and only after the user approves.
- Checks: `cargo test --lib`, `cargo clippy --all-targets` (no new warnings), `npm run check` (0 errors).

## Review Focus

- Switching the look while the menu or a toast is open: the window restyles at once, without a reload, and its state (open slice, search text) stays. → Task 1 manual check.
- Pasting from the menu: the close fade must not delay the paste. The paste path hides the window at once; only Esc and an outside click fade. → Task 3 manual check.
- Fast key use on the ring (number keys, arrows, Enter within 100 ms of opening) works during the open animation. → Task 3 manual check.
- Windows "Animation effects" off: no motion anywhere, and the end states still render correctly (nothing stays at opacity 0). → Tasks 2–5 manual check.
- Windows accent colour changed while Tucklet runs: it is picked up the next time a Tucklet window gets focus. No restart needed. → Task 1 test plus manual check.

---

### Task 1: Look setting and accent colour

**Files:**
- Modify: `src-tauri/src/settings.rs` (setting `look`, `Change::Look`, test)
- Create: `src-tauri/src/accent.rs` (Windows accent colour)
- Modify: `src-tauri/src/lib.rs` (`pub mod accent;`, `SettingsInfo.accent`)
- Modify: `src-tauri/Cargo.toml` (windows feature `UI_ViewManagement`)
- Create: `src/lib/look.svelte.ts`
- Modify: `src/routes/+layout.svelte` (call `initLook`)
- Modify: `src/routes/+page.svelte` (Settings → General → Look control)
- Modify: `src/lib/locales/*.ts` (9 files)

**Interfaces:**
- Produces (Rust): `pub enum Look { Modern, Classic }`, serialised `"modern"`/`"classic"`, `Default = Modern`, with `as_str`/`parse` like `MenuView`. `Settings.look: Look`, `Change::Look(Look)`, stored under the key `"look"`.
- Produces (Rust): `accent::accent_color() -> Option<String>` returns `"#rrggbb"` (Windows only; `None` elsewhere or on error). `accent::hex(r: u8, g: u8, b: u8) -> String`.
- Produces (Rust): `SettingsInfo.accent: Option<String>` (camelCase `accent`), filled by `settings_info` on every call.
- Produces (TS): `initLook(): Promise<() => void>` in `src/lib/look.svelte.ts`. It reads `get_settings` once, sets `document.documentElement.dataset.look` and the CSS custom property `--accent-os` (only when `accent` is non-null), listens to `settings-changed` for `{ look?, accent? }`, and reads `get_settings` again on every window `focus` event, so a changed Windows accent colour is picked up when a window is next shown.

- [ ] **Step 1: Write failing tests**

In `settings.rs` tests: extend `defaults_apply_until_changed` with `look: Look::Modern` in the expected struct; then `apply(&s, Change::Look(Look::Classic))` and assert `load(&s).unwrap().look == Look::Classic`. Add a test `look_parses_only_known_values`: `Look::parse("classic") == Some(Look::Classic)`, `Look::parse("fancy") == None`.
In `accent.rs`: test `hex_formats_lowercase_two_digits`: `hex(0, 100, 255) == "#0064ff"`.

- [ ] **Step 2: Run and see them fail**

Run: `cd src-tauri && cargo test --lib -- look accent`
Expected: compile errors (`Look`, `hex` not defined).

- [ ] **Step 3: Implement**

`accent_color` uses `windows::UI::ViewManagement::UISettings::new()?.GetColorValue(UIColorType::Accent)?` and returns `hex(c.R, c.G, c.B)`. Add `"UI_ViewManagement"` to the windows features. Add `accent: accent::accent_color()` in `settings_info`.

- [ ] **Step 4: Frontend**

- `look.svelte.ts` follows the pattern of `i18n.svelte.ts` (`initI18n`). Call it in `+layout.svelte` next to `initI18n`.
- Each window's root CSS uses `--accent: var(--accent-os, <today's fallback>)` (main window) and `--hover: var(--accent-os, #0a64d8)` (menu). The menu's existing project colour override `style:--hover={accent}` keeps priority.
- Add a "Look" row (`<div class="setting">` with a `segmented` radiogroup, like "Menu view") in the General section: Modern / Classic, `change("look", …)`.

New strings: "Look", "Modern", "Classic".

- [ ] **Step 5: Verify**

Run: `cargo test --lib`, `cargo clippy --all-targets`, `npm run check`.
Expected: all pass, no new clippy warnings.
Manual: switch Modern ↔ Classic with the menu open in list view. `<html data-look>` changes in all three windows, and the search text stays.

- [ ] **Step 6: Commit** (after user approval): `Add a Look setting (Modern/Classic) and follow the Windows accent colour`

### Task 2: Shared motion tokens

**Files:**
- Create: `src/lib/look.css`
- Modify: `src/routes/+layout.svelte` (import it)

**Interfaces:**
- Produces (CSS, on `:root`): `--ease-out: cubic-bezier(0.2, 0, 0, 1)`, `--ease-in: cubic-bezier(0.4, 0, 1, 1)`, `--t-fast: 120ms`, `--t-med: 160ms`, `--t-slow: 220ms`, `--radius: 10px`, `--radius-sm: 6px`, `--shadow: 0 8px 24px rgb(0 0 0 / 14%)`.
- Under `@media (prefers-reduced-motion: reduce)`, every `--t-*` is `0ms`. Under `[data-look="classic"]`, every `--t-*` is also `0ms`, so Classic never animates.

- [ ] **Step 1:** Write `look.css` with exactly these tokens and the two overrides, and import it in `+layout.svelte`.
- [ ] **Step 2: Verify:** `npm run check` → 0 errors. In the dev window's devtools, `getComputedStyle(document.documentElement).getPropertyValue('--t-med')` is `160ms`, and `0ms` with Classic.
- [ ] **Step 3: Commit** with Task 3 (no behaviour on its own).

### Task 3: Menu ring — open, highlight, close

**Files:**
- Modify: `src/routes/menu/+page.svelte`

**Interfaces:**
- Consumes: Task 2 tokens; `data-look` from Task 1.
- Produces: `let opening = $state(0)`, a counter incremented in the `menu-opened` listener and used as a `{#key opening}` around the ring `<svg>`, so the CSS open animation replays on every open.

- [ ] **Step 1: Open animation (Modern only).** The `<svg>` animates `scale(0.92) → 1` and `opacity 0 → 1` over `--t-med` with `--ease-out`, from the centre (`transform-origin: 210px 210px`). Each `.slice` animates `opacity 0 → 1` over `--t-med` with `animation-delay: min(calc(var(--i) * 12ms), 90ms)`, where `style:--i={i}` is set on the `<g>`, so the whole open stays within 160 + 90 = 250 ms. Pointer events and key handling stay enabled throughout. Animations use `animation-fill-mode: both`, so the end state is reached even at 0 ms.
- [ ] **Step 2: Selected slice moves outward.** Add a pure helper `outward(i: number, n: number, px: number): { x: number; y: number }`: the unit vector of the slice's mid-angle (same angle maths as `sector`/`labelPos`) times `px`. Set `style:--dx`/`--dy` from `outward(i, visible.length, 6)` on each slice `<g>`. Modern `.slice.selected { transform: translate(var(--dx), var(--dy)); transition: transform var(--t-fast) var(--ease-out) }`.
- [ ] **Step 3: Close fade, only for Esc and outside click.** Add `async function closeAnimated()`. When `data-look` is modern and reduced motion is off, it sets `closing = true` (Modern CSS: `opacity → 0` over `--t-fast`), waits `120 ms`, then calls the existing `close()`. Call it from the Esc key, the centre circle and `onFocusChanged(false)`. Every paste and open-window path keeps calling `close()` directly. Reset `closing = false` in the `menu-opened` listener.
- [ ] **Step 4: Verify.** `npm run check` → 0 errors. Manual, in Modern:
  - the open animation plays each time;
  - pressing `3` right after opening opens slice 3;
  - Enter on a copy pastes with no visible delay;
  - Esc fades out;
  - Classic looks and behaves exactly as before;
  - with Windows animation effects off, nothing moves.
- [ ] **Step 5: Commit** (after approval): `Modern look: menu ring open, highlight and close animations`

### Task 4: Menu list and toast

**Files:**
- Modify: `src/routes/menu/+page.svelte` (list and search view)
- Modify: `src/routes/toast/+page.svelte`

**Interfaces:**
- Consumes: Task 2 tokens.

- [ ] **Step 1: List rows slide in.** On every list render after `menu-opened` or a slice change, each row animates `translateY(-4px) → 0` and `opacity 0 → 1` over `--t-fast`. The row delay is `min(index × 10ms, 80ms)`. It does not replay on every search keystroke: key it on the opened slice, not on `items`.
- [ ] **Step 2: Gliding highlight.** One absolutely positioned `.glide` element inside the list `<ul>` takes the active row's `offsetTop` and `offsetHeight` (read after `tick()` when `cursor` changes) and transitions `transform`/`height` over `--t-fast`. The rows' own active background becomes transparent in Modern only. Classic keeps the per-row background.
- [ ] **Step 3: Toast.** The Modern `.toast` gets `translateY(8px) → 0` plus a fade-in over `--t-med`, and keeps today's fade-out timing. The password warning (`.toast.skipped:not(.notice)`) adds one `shake` (±3px, 3 swings, total 240 ms) after the slide-in. Classic is unchanged. Respect the existing reduced-motion rules in the file.
- [ ] **Step 4: Verify.** `npm run check` → 0 errors. Manual: arrow keys glide the highlight; typing in search does not replay the row animation; the saved toast slides up; the password warning shakes once.
- [ ] **Step 5: Commit** (after approval): `Modern look: list rows, gliding highlight and toast motion`

### Task 5: Main window

**Files:**
- Modify: `src/routes/+page.svelte`

- [ ] **Step 1: Tab bar.**
  - Modern `nav`: a segmented pill bar.
  - The current tab has a sliding indicator, one `.tab-ind` element positioned from the active button's `offsetLeft`/`offsetWidth` and transitioning over `--t-med`.
- [ ] **Step 2: Tab content cross-fade.** Wrap the tab body in `{#key tab}` with a Modern-only CSS animation: `opacity 0 → 1`, `translateY(4px) → 0`, `--t-med`.
- [ ] **Step 3: Cards and grouping.**
  - In Modern, each settings `<section>` becomes a card: `--card` background, `--radius`, `--shadow`, 16px padding, 12px gap between sections.
  - `.setting` rows inside a card get a 1px divider between them.
  - Copies list rows get `--radius-sm` and an 8px gap.
  - The `.ask` dialogs and the recovery dialog fade and scale in from 0.96 over `--t-med`.
- [ ] **Step 4: Verify.** `npm run check` → 0 errors. Manual:
  - every tab still works;
  - Modern ↔ Classic switches instantly;
  - Classic is identical to before;
  - light and dark themes both look right;
  - Arabic (RTL) keeps the tab indicator under the right tab.
- [ ] **Step 5: Commit** (after approval): `Modern look: main window tabs, cards and dialogs`

### Task 6: Frosted backgrounds (spike, keep only if it looks right)

**Files:**
- Modify: `src-tauri/src/lib.rs` (apply or clear window effects when the look changes and at start)

- [ ] **Step 1: Spike.**
  - In Modern, call `window.set_effects(tauri::utils::config::WindowEffectsConfig { effects: vec![tauri::window::Effect::Acrylic], ..Default::default() })` on the menu window. In Classic, call `set_effects(None)`.
  - The menu window is a 420×420 square, so plain Acrylic would show a frosted square around the round ring. Try clipping it with `SetWindowRgn(CreateEllipticRgn(10, 10, 411, 411))` in ring view, and clear the region (`SetWindowRgn(hwnd, None, true)`) in list view.
  - For the main window, try `Effect::Mica`. It needs the page background made transparent in Modern.
- [ ] **Step 2: Decide with the user.**
  - Show them both looks in the app.
  - If the ring edge is jagged, the region breaks clicks, or Mica makes the main window text hard to read, drop that part.
  - Instead, give the Modern ring a 94% opaque surface with `--shadow`.
  - Record the decision in the design doc.
- [ ] **Step 3: Verify and commit** what was kept (after approval).

### Task 7: Docs

- [ ] README "Features": one line on Modern/Classic looks. The design doc Progress row: what shipped, with commits.
- [ ] Commit with the last code task.
