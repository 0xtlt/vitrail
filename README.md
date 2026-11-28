# Vitrail

[![GitHub release](https://img.shields.io/github/v/release/0xtlt/vitrail?style=flat-square)](https://github.com/0xtlt/vitrail/releases) [![homebrew](https://img.shields.io/badge/brew-0xtlt/tap/vitrail-FBB040?style=flat-square&logo=homebrew&logoColor=white)](https://github.com/0xtlt/homebrew-tap)

Lightweight macOS window layout manager. Define layouts visually or in TOML, switch with global hotkeys.

No tiling tree, no automatic rearrangement — just precise window positioning with percentages.

Vitrail 3 is a native macOS app written in Rust with the [Prism SDK](https://prismsdk.dev), for macOS 14 and later.

## Features

- **Guided setup tour** — the first launch walks you through Accessibility access and a starter layout (no config file needed up front)
- **Layout studio** — drag and resize window tiles on a canvas of your real displays, with a live spacing preview
- **Floating HUD** — a glass capsule confirms every layout switch, shows layout previews or app icons, and reports problems
- **TOML config** — every layout is plain text at `~/.config/vitrail/config.toml`
- **Global hotkeys** — switch layouts with `alt+1`, `alt+2`, etc.
- **Auto variants** — one hotkey can apply different window layouts for exact display setups
- **Menu bar icon** — apply layouts, open the studio, edit or reload the config, rerun the setup tour, or quit
- **Window matching** — match by app name + optional title filter (supports Chrome profiles)
- **Spacing** — configurable gaps between windows (% or px)
- **Hide others** — automatically hide apps not in the active layout
- **Multi-screen** — assign windows to specific screens
- **Launch at login** — toggle from the menu bar or the General settings

## Install

### Homebrew (recommended)

```bash
brew tap 0xtlt/tap
brew install vitrail
```

### Download DMG

Grab the latest DMG from [Releases](https://github.com/0xtlt/vitrail/releases) — signed and notarized.

### From source

Needs Rust (the version pinned in `mise.toml`) and Xcode's command line tools.

```bash
git clone https://github.com/0xtlt/vitrail.git
cd vitrail
mise run build                  # or: bash scripts/bundle.sh [arm64|x86_64]
cp -R dist/Vitrail.app /Applications/
```

`mise run build` produces `dist/Vitrail.app` and `dist/Vitrail-<arch>.dmg`. For just the binary, run `cargo build --release` (output: `target/release/vitrail`).

## Setup

On first launch, Vitrail opens a short setup tour: it asks for Accessibility access, then writes a starter layout to `~/.config/vitrail/config.toml` from the apps you pick. A missing config never stops the app; you can rerun the tour any time with **Run Setup Tour…** in the menu bar.

Build layouts in the studio (**Open Vitrail…** in the menu bar), or edit the file directly (**Edit Config File…**):

```toml
spacing = "1%"
hide_others = true

[[layout]]
name = "dev"
hotkey = "alt+1"

  [[layout.variant]]
  name = "MacBook"
  display_setup = "name=Built-in Retina Display;kind=builtin;primary=1;scale=2;frame=0,0,1512,982"

    [[layout.variant.window]]
    app = "Terminal"
    x = 0
    y = 0
    width = 40
    height = 100

    [[layout.variant.window]]
    app = "Google Chrome"
    x = 40
    y = 0
    width = 60
    height = 100

  [[layout.variant]]
  name = "Desk"
  display_setup = "name=Studio Display XDR;kind=external;primary=1;scale=2;frame=-3008,0,3008,1692|name=Built-in Retina Display;kind=builtin;primary=0;scale=2;frame=0,0,1512,982"

    [[layout.variant.window]]
    app = "Terminal"
    screen = 1
    x = 0
    y = 0
    width = 50
    height = 100

    [[layout.variant.window]]
    app = "Google Chrome"
    screen = 2
    x = 0
    y = 0
    width = 100
    height = 100

[[layout]]
name = "work"
hotkey = "alt+2"

  [[layout.variant]]
  name = "MacBook"
  display_setup = "name=Built-in Retina Display;kind=builtin;primary=1;scale=2;frame=0,0,1512,982"

    [[layout.variant.window]]
    app = "Slack"
    x = 0
    y = 0
    width = 40
    height = 100

    [[layout.variant.window]]
    app = "Google Chrome"
    title = "Work"
    x = 40
    y = 0
    width = 60
    height = 100
```

Older flat configs using `[[layout.window]]` still load. The configurator assigns them to the current display setup in memory and writes the variant schema on save.

## Config reference

### Global settings

| Key | Default | Description |
|-----|---------|-------------|
| `spacing` | `"1%"` | Gap between windows. `"1%"`, `"10px"`, or `"10"` |
| `hide_others` | `true` | Hide apps not in the active layout |

### HUD

The optional `[hud]` table controls the floating feedback capsule. Every key is optional; a config without `[hud]` uses the defaults.

```toml
[hud]
enabled = true        # show the capsule when a layout is applied
style = "layouts"     # "layouts" (names + tile previews) or "icons" (app icons)
position = "bottom"   # "bottom" or "top" of the screen
sounds = false        # play a short sound on apply, save and warnings
```

| Key | Default | Description |
|-----|---------|-------------|
| `enabled` | `true` | Show the HUD after applying a layout. Warnings and errors always show |
| `style` | `"layouts"` | `"layouts"` shows layout names with tile previews, `"icons"` shows app icons |
| `position` | `"bottom"` | Where the capsule appears: `"bottom"` or `"top"` |
| `sounds` | `false` | Sound feedback for apply, save, warnings and errors |

### Layout

| Key | Description |
|-----|-------------|
| `name` | Hotkey group name (shown in menu bar) |
| `hotkey` | Global shortcut. Modifiers: `alt`, `cmd`, `ctrl`, `shift`. Example: `"alt+1"`, `"ctrl+shift+a"` |

### Variant

| Key | Description |
|-----|-------------|
| `name` | Display setup variant name, for example `"MacBook"` or `"Desk"`. Defaults to the setup's short name (`"All displays"` for `"*"`) |
| `display_setup` | Exact display setup signature generated by the configurator, or `"*"` (also `"any"`) for an **All displays** arrangement |

#### All displays

A variant with `display_setup = "*"` applies on any display setup that has no variant of its own: at the desk, on the go, or with the lid open and nothing plugged in. A variant captured for the exact connected setup always wins over it, so a layout can keep a tuned desk arrangement plus an "All displays" fallback.

```toml
[[layout]]
name = "code"
hotkey = "alt+3"

  [[layout.variant]]
  name = "Desk"
  display_setup = "name=Studio Display;kind=external;..."   # generated

  [[layout.variant]]
  name = "All displays"
  display_setup = "*"

    [[layout.variant.window]]
    app = "Xcode"
    x = 0
    y = 0
    width = 100
    height = 100
```

In the Layouts studio, the **All displays** toggle in the setup strip converts the selected arrangement in one click (click again to bind it back to the connected displays), and **+ Current Setup** adds a dedicated override for the connected displays next to the fallback. Screens that do not exist on the connected setup fall back to the main screen.

### Window

| Key | Required | Description |
|-----|----------|-------------|
| `app` | yes | App name (as shown in Activity Monitor) |
| `title` | no | Window title filter (substring match). Useful for Chrome profiles |
| `screen` | no | Screen index inside the variant display setup. Default: `1` |
| `x` | yes | X position as % of screen (0-100) |
| `y` | yes | Y position as % of screen (0-100) |
| `width` | yes | Width as % of screen (0-100) |
| `height` | yes | Height as % of screen (0-100) |

<!-- legacy-config-reference -->
<!--
Legacy flat layout example:

[[layout]]
name = "dev"
hotkey = "alt+1"

  [[layout.window]]
  app = "Terminal"
  x = 0
  y = 0
  width = 40
  height = 100

  [[layout.window]]
  app = "Google Chrome"
  x = 40
  y = 0
  width = 60
  height = 100

-->

## Usage

```bash
# Run with the default config (~/.config/vitrail/config.toml)
open -a Vitrail

# Run with a custom config (the binary inside the bundle)
/Applications/Vitrail.app/Contents/MacOS/Vitrail /path/to/config.toml

# Or through the environment
VITRAIL_CONFIG=/path/to/config.toml /Applications/Vitrail.app/Contents/MacOS/Vitrail
```

A path given on the command line wins over `VITRAIL_CONFIG`. If the file doesn't exist yet, Vitrail starts anyway and the setup tour creates it.

## Permissions

Vitrail needs **Accessibility** permission to move and resize windows.

The setup tour asks for it and opens **System Settings > Privacy & Security > Accessibility** for you; Vitrail notices as soon as access is granted.

## Requirements

- macOS 14 (Sonoma) or later, Apple silicon or Intel

## Development

| Command | What it does |
|---------|--------------|
| `mise run dev` | Run from source (`cargo run`); append a config path to try one |
| `mise run test` | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --all-targets` |
| `mise run build` | Release `.app` bundle and `.dmg` in `dist/` |
| `mise run clean` | Remove `target/`, `dist/` and `.prism-data/` |

## License

MIT
