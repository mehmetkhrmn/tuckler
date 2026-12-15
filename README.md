# Tuckler

An offline, privacy-first clipboard manager for Windows 11.

Tuckler keeps what you copy in an encrypted local database and brings it back with one shortcut. It has no account, no cloud and no telemetry, and it makes no network requests.

Built with Rust, Tauri 2 and Svelte 5.

![Tuckler's main window with the clipboard history](docs/screenshots/main.png)

## Getting started

The first time Tuckler opens, a hands-on tour runs in the corner of the main window. It takes a few minutes. Each step moves on by itself once you have done it, and any step can be skipped. You can take the tour again from Settings › General › Tutorial.

1. **Copy something.** Select the sample text and press Ctrl+C. Tuckler keeps everything you copy, in any app.
2. **Paste it with the quick menu.** Click in the practice box, press and release Ctrl+Alt, and pick the copy you just made.
3. **Find it again.** Type a few letters into the search box. Small typos are fine, and filters such as `app:chrome`, `type:image` or `today` narrow the list.
4. **Take a closer look.** Click the copy and press Space to preview it. A and D move to the previous and next copy.
5. **Copy it differently.** Right-click a copy and open Copy as: upper case, one line, Base64, camelCase and more. Your history keeps the original.
6. **Keep it.** Press ● to pin the copy. Pinned copies stay at the top and survive clearing the history.
7. **Snippets: text you use again and again.** An address, a reply, a signature. Right-click a copy, choose Organize › Save as snippet…, and give it a short name. Type that name in the quick menu to paste it. Snippets can fill in today's date or the clipboard for you.
8. **Projects: keep work apart.** While a project is active, everything you copy goes into it, and apps can send their copies to a project on their own. Add one in the Projects tab and switch from the menu at the top left of Copies.
9. **Private by default.** Passwords and keys are not saved unless you choose to. Ctrl+Alt+Z pauses recording, and Ctrl+S in the quick menu takes a screenshot whose parts you can hide before it is copied.

Everything stays on this computer, encrypted.

## Features

### History and the quick menu

- **Clipboard history:** text, files and images, with the source app. Duplicates are merged, and a disk quota removes the oldest unpinned items first.
- **Quick menu:** opened with a global shortcut (Ctrl+Alt by default, or your own combination), as a ring or a list.
  - Search history, then paste into the window you came from. Search forgives typos and missing letters.
  - Narrow a search with filters such as `app:chrome`, `type:image`, `today` or `last 7 days` (Turkish words work too).
  - Run app shortcuts from the same search box (type `calc` and press Enter, or `>` to list them). The defaults can be renamed, turned off or removed, and you can add your own.
<p align="center"><img src="docs/screenshots/menu.png" width="360" alt="The quick menu as a ring"></p>

- **Paste by number:** Ctrl+Alt+1…9 pastes one of your nine most recent copies without opening the menu.
- **Paste queue:** select several copies and paste them one after another with each Ctrl+V.
- **Plain text where you want it:** paste without formatting everywhere, or only into the apps you list.

### Working with a copy

- **Preview:** Space opens the full text or image; A/D or the arrow keys move to the previous or next copy. In the list and in the preview, Enter or C copies the selected copy.
- **Edit and notes:** change a copy's text, or add a short note that is also searchable.
- **Copy as:** upper or lower case, a single line, JSON and more, plus developer transforms: Base64, URL encoding, camelCase / snake_case / kebab-case, SHA-256, HTML to Markdown and the result of a calculation. Colours, dates and numbers can be copied in other formats.
- **Images:** save as PNG or JPG, copy at a smaller size, or drag a copy out into another app. Copied images paste into browsers as well (Google image search, Lens).
- **QR codes:** show a text copy as a QR code to scan with a phone, save it or copy it as an image, and read the QR code inside a copied image.
- **Clean links:** tracking parts such as `utm_source` and `fbclid` are dropped when a link is copied or pasted.
- **Related copies:** copies made in the same tab, pasted and copied again, or sharing a number, email or IBAN are linked, so one leads to the others.

<p align="center"><img src="docs/screenshots/qr.png" width="560" alt="A copy shown as a QR code in the preview"></p>

### Organising

- **Smart categories:** links, emails, colours, code, addresses, numbers and more are detected automatically. You can add your own categories with rules, and Tuckler suggests them from examples.
- **Topics:** a small on-device model (about 10 MB, 10–20 µs per short copy) labels plain text by what it is about: work, shopping, money, travel, health, education, tech, food, news, personal messages, or an AI prompt.
  - When it is unsure, the toast asks; your answer teaches the model, and what it learns stays in the encrypted database.
  - Besides letter patterns, it uses word-meaning vectors (cut down from Model2Vec's potion-multilingual-128M), so "migraine" and "baş ağrısı" land near each other.
  - It picks the right topic for about 95% of sentences in the MASSIVE test set, and for about 85% of new hand-written sentences unlike its training text. When it saves a label, that label is almost always right; when it is unsure, it asks or stays quiet.
- **Projects:** each with its own colour, emoji and apps whose copies go to it automatically. Everything you copy while a project is active is tagged with it, and you can switch projects from the toast.
- **Snippets:** frequently used text under a short name, with variables such as the date, the clipboard, your user name, a random ID and where the caret should land.
  - Type the name in the menu to paste it.
  - `{date}`, `{time}` and `{clipboard}` are filled in when it is pasted.
- **Image text:** text in copied images is read with Windows OCR and becomes searchable.

### Screenshots

- **Screenshot tool:** Ctrl+S in the menu captures the screen under the cursor (or opens the Windows Snipping Tool if you prefer it).
  - Select a region, hide parts by pixelating, blacking out or blurring them, and draw with a pen, arrows, boxes and text.
  - Keys: 1–6 pick a tool, X the eraser, S select, Z undo, C redo, Enter to finish.
  - The uncensored original stays in memory only; it is never written to disk, history or the clipboard.

### Privacy and safety

- **Secrets:**
  - Passwords and API keys copied by hand are detected and not saved unless you choose to. Sensitive items you keep expire on their own.
  - Content that password managers mark as private, and copies from apps you exclude, are ignored.
  - Incognito mode (Ctrl+Alt+Z, or from the tray menu) pauses recording.
  - Tuckler's windows are hidden from screen capture and screen sharing.
- **Vault:** secrets sealed with Windows DPAPI.
  - Opened only after Windows Hello or a Tuckler PIN.
  - Values are pasted directly and never sent to the interface.
- **Encryption at rest:** the history database uses SQLCipher. Its key is kept in Windows Credential Manager.
  - A recovery key is shown at first start. If Windows is reinstalled, it opens the history again.
- **Encrypted backups:** export the whole history to a separate encrypted file and restore it later with the recovery key.
- **Careful with deletes:** clearing unpinned copies, deleting several at once or restoring a backup asks first in a window that says what will happen.

### Looks and languages

- **Eleven looks:** Glass, Black, Neo-brutalism, Clay, Terminal, Aurora, Paper, Anime, Arcade, Blocks and Classic. Several have a choice of colour. Glass turns solid when Windows transparency effects are off.
![The eleven looks side by side](docs/screenshots/looks.png)

- **Animation styles:** each look has its own kinds of movement (for example Mist for Glass, Typewriter for Terminal, Page flip for Paper), or none. Nothing moves when Windows animation effects are off.
- **10 interface languages:** English, Turkish, German, Spanish, French, Portuguese, Russian, Chinese, Japanese and Arabic.
- **Tray menu:** open Copies, Snippets, Projects or Settings directly, turn incognito mode on or off, or quit.

## Performance

Every copy goes through secret detection and categorisation before it is saved. The target is well under 1 ms per copy.

| Copied text | Secret detection | Categorisation | Total |
|---|---:|---:|---:|
| Word | 0.9 µs | 1.6 µs | 2.2 µs |
| Link | 3.7 µs | 1.6 µs | 5.1 µs |
| Email address | 0.8 µs | 0.3 µs | 1.6 µs |
| IBAN | 1.7 µs | 1.0 µs | 1.4 µs |
| JSON | 1.0 µs | 0.7 µs | 1.8 µs |
| Code | 0.6 µs | 0.02 µs | 0.9 µs |
| API key | 3.6 µs | 1.0 µs | 4.3 µs |
| 4 KB paragraph | 26 µs | 18 µs | 34 µs |

Even a 4 KB paragraph takes 0.034 ms, about 30 times below the 1 ms target. Each cell is a separate measurement (median), so a total can come out slightly lower than its parts.

Measured with `cargo bench --bench per_copy` (criterion) on a release build.

## Building from source

Requirements:

- Windows 10 or 11
- [Rust](https://rustup.rs/) (stable, edition 2024)
- [Node.js](https://nodejs.org/) 22
- [Strawberry Perl](https://strawberryperl.com/), used to build the vendored OpenSSL that SQLCipher needs
  - The expected path is `C:/Strawberry/perl/bin/perl.exe`.
  - Set `OPENSSL_SRC_PERL` if yours is elsewhere.
- The [WebView2 runtime](https://developer.microsoft.com/microsoft-edge/webview2/), which ships with Windows 11

```powershell
npm ci
npm run tauri dev      # run in development
npm run tauri build    # build the installer
```

The first build compiles OpenSSL and takes several minutes.

### Checks

```powershell
npm run check                          # Svelte and TypeScript
cd src-tauri
cargo clippy --all-targets
cargo test --lib                       # unit tests
cargo bench --bench per_copy           # speed of the per-copy work
```

Some integration tests change the real clipboard, so they are ignored by default. Run them only when you don't mind losing what is on your clipboard:

```powershell
cargo test --test watcher_windows -- --ignored --test-threads=1
```

## Installing

The installer is not code-signed yet, so Windows SmartScreen may warn "Windows protected your PC". To continue, choose **More info**, then **Run anyway**.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

Third-party data and models used by the topic model are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

Tuckler is free software under the GNU General Public License v3.0 only ([LICENSE](LICENSE)), with the additional terms in [LICENSE-ADDITIONAL-TERMS.md](LICENSE-ADDITIONAL-TERMS.md): credit Tuckler in changed versions, do not present them as the original, and do not use the Tuckler name or logo.
