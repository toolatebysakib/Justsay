# Contributing to Justsay

Thank you for contributing to **Justsay** (`by Sakib`)! Contributions, bug reports, UI polish, and feature ideas are welcome.

## Project Structure

- `crates/core/` — Shared Rust core (`config`, `keys`, `vault`, `live` client, `hydrogen` auto-learn vocabulary).
- `apps/desktop/` — Tauri 2 + React + TypeScript desktop app (Windows).
  - `src/` — Studio UI & minimal Liquid Glass floating HUD pill overlay.
  - `src-tauri/` — Rust backend, Win32 global hotkeys, direct text injection, audio capture, real app icons, and embedded sound cues.
- `apps/website/` — Website at `justsay.sakibulhasan.bd` (Cloudflare Pages). `public/` holds the page; `functions/` finds the newest GitHub release for the download links.

## Development Setup

### Prerequisites
- Rust (stable)
- Node.js 20+ & `pnpm`
- Tauri v2 system prerequisites for your OS (WebView2 on Windows, WebKitGTK on Linux, etc.)

### Local Checks
```bash
# Type-check & build desktop frontend
pnpm --dir apps/desktop install
pnpm --dir apps/desktop run typecheck
pnpm --dir apps/desktop run build

# Run Rust workspace tests
cargo test --workspace
```

### Run Desktop App in Dev Mode
```bash
pnpm --dir apps/desktop tauri dev
```

## Security & Secrets Policy

- **Never commit API keys, tokens, or local config files** (`keys.json`, `config.json`, `.env*`).
- API keys are entered inside the app UI and stored locally on the user's machine.
- Do not include personal Audio Vault recordings or build outputs (`target/`, `outputs/`, `*.exe`, `*.apk`).

## Pull Request Workflow

1. Fork the repository and create a feature branch from `main`.
2. Keep changes focused and minimal; follow existing Rust and TypeScript conventions.
3. Run `typecheck`, `build`, and `cargo test --workspace` before opening a PR.
4. Clearly describe the problem, your fix, and any UI screenshots if applicable.

## Contact

- **Developer:** Sakibul Hasan Sakib
- **Email:** realsakibulhasan@gmail.com
- **Website:** https://developer.sakibulhasan.bd
- **LinkedIn:** https://www.linkedin.com/in/sakibulhasanbd
