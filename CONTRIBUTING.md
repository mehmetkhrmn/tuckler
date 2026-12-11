# Contributing to Tucklet

Thanks for your interest. Bug reports, ideas and pull requests are welcome.

## Reporting a bug or asking for a feature

Open an issue with the matching form. For a bug, include:

- your Windows version
- the Tucklet version
- the steps that cause it

Never paste real clipboard content, passwords or keys into an issue.

## Setting up

Follow [Building from source](README.md#building-from-source) in the README.

## Making a change

1. Open an issue first for anything larger than a small fix, so we can agree on the approach.
2. Keep each pull request to one change.
3. Before you push, run:
   ```powershell
   npm run check
   cd src-tauri
   cargo clippy --all-targets
   cargo test --lib
   ```
   CI runs the same checks on Windows.
4. Add or update unit tests for logic you change. Logic that does not need Windows lives in plain functions so it can be tested; the Windows calls stay in thin wrappers.

## Ground rules

- **Privacy first:**
  - No network requests, telemetry or third-party services.
  - Clipboard content never leaves the machine and is never written in plain text outside the encrypted database.
- **Interface text:** the English text is the translation key.
  - When you add text, add it to every file in `src/lib/locales/`.
  - If you cannot translate it, use the English text and say so in the pull request.
- **Database changes:** a schema change is a new migration that raises `SCHEMA_VERSION`. Never edit an existing migration.
- **Speed:** saving a copy must stay well under 1 ms. If you change secret detection or categorisation, run `cargo bench --bench per_copy` before and after.
