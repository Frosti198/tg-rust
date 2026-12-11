# tg-rust (`tg-gui`)

Ultra-lightweight, native Wayland/X11 **Material You (Material 3 Expressive)** Telegram desktop client written in **100% pure Rust** — no Qt, no GTK, no Electron, no TDLib, no SQLite/C dependencies.

## Highlights

- **Tiny footprint:** `~24.8 MiB` `Private_Dirty` (`~82 MiB` `PSS` with Mesa OpenGL) vs `~677 MiB` for official Telegram Desktop (~8× less RAM).
- **Single `7.1 MB` binary:** links only against `libc`, `libm`, and `libgcc_s`.
- **Pure-Rust MTProto 2.0:** powered by [`grammers-client 0.12`](https://crates.io/crates/grammers-client) with an atomic `0600` JSON session store (`~/.local/share/tg-gui/session.json`).
- **Material You / Mochy Expressive UI:**
  - 5-tier Material 3 tonal surface hierarchy (`surface` → `surface_container_highest`, `primary_container`, `secondary_container`, `tertiary_container`).
  - 5 live Material You seed palettes (*Sky Blue*, *Lavender*, *Sage*, *Terracotta*, *Rose*) + Dark/Light mode toggle (`Ctrl+L`).
  - Subtle GPU ambient mesh gradient behind the chat canvas dynamically tinted to the active chat.
  - Floating pill header & composer with soft shadows, asymmetric grouped message bubbles (`18px / 4px`), date dividers, vector icons (zero emojis), inline photo previews + full-screen Lightbox, and `180ms` morphing animations (`0%` idle CPU).
- **Full offline interactive Demo mode (`tg-gui --demo`):** preview chats, inline photos, Lightbox, reply/edit/delete, and live simulated replies without logging in.

## Quick Start

### 1. Build & Install
```bash
git clone git@github.com:Frosti198/tg-rust.git
cd tg-rust
./install.sh
```

### 2. Try Demo Mode (No Login Required)
```bash
tg-gui --demo
```

### 3. Sign In with Your Telegram Account
Obtain `api_id` and `api_hash` from [my.telegram.org](https://my.telegram.org), then create `~/.config/tg-gui/config.toml`:
```toml
api_id = 12345678
api_hash = "your_api_hash_here"
```
*(Alternatively, set `TELEGRAM_API_ID` and `TELEGRAM_API_HASH` environment variables.)*

Then launch:
```bash
tg-gui
```
Authentication (phone number → Telegram code → optional 2FA password) runs directly inside the GUI window.

## Keyboard Shortcuts
- `Ctrl+K` — focus chat search
- `Ctrl+L` — toggle Dark / Light Material You theme
- `Enter` — send message (`Shift+Enter` for newline)
- `Esc` — close Lightbox / cancel Reply or Edit / clear search
- Right-click any message — Reply, Edit, Copy, Open media, Delete

## License
MIT
