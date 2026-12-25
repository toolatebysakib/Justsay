# Justsay `by Sakib`

Real-time multilingual voice dictation for **Windows** — inspired by Wispr Flow, powered by **Gemini Live** (`Gemini Transcribe Live`) with your own Google AI Studio API keys. No subscription required.

- **Website & Downloads:** [justsay.sakibulhasan.bd](https://justsay.sakibulhasan.bd)
- **Feedback & Bug Reports:** [Open an Issue](https://github.com/toolatebysakib/Justsay/issues)

## Highlights

- **Real-Time Dictation:** The live text from Gemini Live is a preview. When you stop, `gemini-transcribe-1` reads the whole recording again and writes the final text. By default you get your words **as spoken**; **Tidy up** lets Google remove fillers and fix grammar.
- **Translation:** Works from the finished transcript. Gemma 4 comes first and four other models follow if it is over its limit or retired. You can choose another model in Settings.
- **When something goes wrong:** The pill says so while you speak if the microphone delivers no sound, and names the time a used-up key limit ends. **Retry Last Recording** in the tray menu transcribes it again and copies the text.
- **Microphone Test:** Settings shows how loud you are and whether the microphone works. Nothing from the test is saved or sent.
- **New Versions:** The app asks GitHub twice a day and shows a notice. It never installs anything by itself, and you can turn this off.
- **Compare:** In the Audio Vault, run any recording through the 2.4.0 method and the current one, side by side.
- **Global Hotkeys:**
  - **Push-to-Talk:** Hold `Right Alt`, speak, release to paste into the active text box (or copy to clipboard).
  - **Hands-Free Toggle:** Press `Right Ctrl + Right Alt` to start, press again to stop.
  - **Translate:** Hold `Left Alt`, speak, release to paste the translation. `Alt+Tab` and other Alt shortcuts keep working. If you drag or scroll with Alt in a video editor, turn Translate off in Settings.
  - **Cancel:** Press `Esc` while dictating. The recording is discarded.
- **Minimal Floating HUD Pill (No Outer Glow):**
  - A small piece of glass at the top center of your screen that bends the desktop behind it and adapts to light and dark backgrounds.
  - Strictly click-only on the pill surface (never blocks surrounding screen clicks or hovers away).
  - Click the pill directly to toggle hands-free dictation, with 12 switchable minimal styles.
- **5-Slot API Key Pool:** Add 1 to 5 Google AI Studio keys with automatic health checks and seamless fallback rotation. Keys stay locally on your device.
- **Audio Vault with Real App Icons:** Saves your recordings locally so you can replay, copy, or re-transcribe anytime if a connection drops — showing the actual Windows app icon where text was pasted.
- **Dictionary & Auto-Learn Vocabulary:** Collapsible Custom Vocabulary & Snippets manager, plus optional automatic English-word learning for multilingual (e.g., Bangla-English) dictation.
- **Crisp Sound Cues:** Subtle bubbly start/end UI cues (`Pack A — Minimal Bubbly`, sourced via Epidemic Sound and embedded as standard 48kHz 16-bit PCM WAVs).
- **Optional Developer Mode:** Experimental **Live Text-Box Typing** mode in Settings.
- **Always in System Tray:** Lightweight background app with Launch at Startup support.

## Quick Start

### Using the Windows Release
1. Download the installer (or the portable `.exe`) from [justsay.sakibulhasan.bd](https://justsay.sakibulhasan.bd/#download) or from [Releases](https://github.com/toolatebysakib/Justsay/releases/latest). The files are not signed, so Windows may warn about an unknown publisher.
2. Open **Justsay**, go to **API Key Pool**, and paste your Google AI Studio API key(s).
3. Hold `Right Alt` and speak — or press `Right Ctrl + Right Alt` for hands-free mode.

> **Note:** Upgrading from earlier Kotha builds automatically preserves your saved API keys, Audio Vault, and Custom Vocabulary.

### Building from Source

```bash
# Prerequisites: Rust stable, Node.js 20+, pnpm
pnpm --dir apps/desktop install
pnpm --dir apps/desktop run typecheck
pnpm --dir apps/desktop run build

# Run tests
cargo test --workspace

# Run in development mode
pnpm --dir apps/desktop tauri dev

# Try a build beside the installed app, with its own settings, keys and recordings
JUSTSAY_DATA_DIR=/path/to/empty/folder ./target/release/kotha-desktop

# Build production installer (Windows)
pnpm --dir apps/desktop tauri build --bundles nsis
```

### Cross-Compiling Windows Installer from Linux
```bash
pnpm --dir apps/desktop tauri build --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis
```

## Privacy

- Your voice is streamed to Google's Gemini API under your own API key while you dictate. Google's terms for that key apply. There is no Justsay server in between.
- Translate sends the transcript to Gemini as well. **Auto-Learn English Words** is off by default; when on, it sends recent transcripts to Gemini.
- Google may use what you send with a free key to improve its products. Final transcription asks Google not to store the request.
- The update check asks GitHub for the newest release. It sends nothing about you or your PC beyond what every web request contains.
- To draw the glass, the pill copies the pixels directly behind it. They stay in memory and are never saved or sent. While this is on, the pill does not appear in screenshots or recordings. You can turn it off in Settings.
- Recordings and transcripts are stored on your PC, for 30 days unless you change this in Settings. They are not encrypted.
- On Windows, API keys are encrypted for your Windows account (DPAPI). Version 2.4.0 stored them as plain text in `keys.json`; they are encrypted the first time a newer version starts. After that, version 2.4.0 can no longer read them.

## Architecture

| Path | Description |
| --- | --- |
| `crates/kotha-core/` | Shared Rust engine: config, key pool, Audio Vault, Gemini Live client, auto-learn vocabulary |
| `apps/desktop/src/` | React + TypeScript Studio UI & floating Liquid Glass pill overlay |
| `apps/desktop/src-tauri/` | Tauri 2 host, Win32 global hotkeys, direct text injection, real app icon extractor, embedded SFX |
| `apps/website/` | Minimal landing page deployed at [justsay.sakibulhasan.bd](https://justsay.sakibulhasan.bd) |

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request. Never commit API keys, `.env` files, or local vault recordings.

## Credits & Developer

**Justsay** is designed and built by **Sakibul Hasan Sakib**.

- **Email:** [realsakibulhasan@gmail.com](mailto:realsakibulhasan@gmail.com)
- **Website / Other Tools:** [developer.sakibulhasan.bd](https://developer.sakibulhasan.bd)
- **LinkedIn:** [linkedin.com/in/sakibulhasanbd](https://www.linkedin.com/in/sakibulhasanbd)
- **GitHub:** [github.com/toolatebysakib/Justsay](https://github.com/toolatebysakib/Justsay)

Start/end sound cues (*Minimal Bubbly*) sourced via **Epidemic Sound**.

## License

Released under the [MIT License](LICENSE). Copyright (c) 2026 Sakibul Hasan Sakib.
