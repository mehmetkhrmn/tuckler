# Tucklet

An offline, privacy-first clipboard manager for Windows 11.

Tucklet keeps what you copy in an encrypted local database and brings it back with one shortcut. It has no account, no cloud and no telemetry, and it makes no network requests.

Built with Rust, Tauri 2 and Svelte 5.

## Features

- **Clipboard history:** text, files and images, with the source app. Duplicates are merged, and a disk quota removes the oldest unpinned items first.
- **Quick menu:** opened with a global shortcut (Ctrl+Alt by default, or your own combination).
  - Search history, then paste into the window you came from. Search forgives typos and missing letters.
  - Run app shortcuts from the same search box (type `calc` and press Enter).
- **Smart categories:** links, emails, colours, code, addresses, numbers and more are detected automatically. You can add your own categories with rules, and Tucklet suggests them from examples.
- **Topics:** a small on-device model (about 10 MB, 10–20 µs per short copy) labels plain text by what it is about: work, shopping, money, travel, health, education, tech, food, news, personal messages, or an AI prompt.
  - When it is unsure, the toast asks; your answer teaches the model, and what it learns stays in the encrypted database.
  - Besides letter patterns, it uses word-meaning vectors (cut down from Model2Vec's potion-multilingual-128M), so "migraine" and "baş ağrısı" land near each other.
  - It picks the right topic for about 95% of sentences in the MASSIVE test set, and for about 85% of new hand-written sentences unlike its training text. When it saves a label, that label is almost always right; when it is unsure, it asks or stays quiet.
- **Projects:** tag everything you copy while a project is active, and switch projects from the toast.
- **Snippets:** frequently used text under a short name, with variables such as the date, the clipboard, your user name, a random ID and where the caret should land.
  - Type the name in the menu to paste it.
  - `{date}`, `{time}` and `{clipboard}` are filled in when it is pasted.
- **Image text:** text in copied images is read with Windows OCR and becomes searchable.
- **Privacy:**
  - Passwords and API keys copied by hand are detected and not saved unless you choose to. Sensitive items you keep expire on their own.
  - Content that password managers mark as private, and copies from apps you exclude, are ignored.
  - Incognito mode (Ctrl+Alt+Z) pauses recording.
  - Tucklet's windows are hidden from screen capture and screen sharing.
- **Vault:** secrets sealed with Windows DPAPI.
  - Opened only after Windows Hello or a Tucklet PIN.
  - Values are pasted directly and never sent to the interface.
- **Encryption at rest:** the history database uses SQLCipher. Its key is kept in Windows Credential Manager.
  - A recovery key is shown at first start. If Windows is reinstalled, it opens the history again.
- **Nine looks:** Glass, Black, Neo-brutalism, Clay, Terminal, Aurora, Paper, Anime and Classic. Glass turns solid when Windows transparency effects are off.
- **Animation styles:** each look has its own kinds of movement (for example Mist for Glass, Typewriter for Terminal, Page flip for Paper), or none. Nothing moves when Windows animation effects are off.
- **Projects:** each with its own colour, emoji and apps whose copies go to it automatically.
- **10 interface languages:** English, Turkish, German, Spanish, French, Portuguese, Russian, Chinese, Japanese and Arabic.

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
