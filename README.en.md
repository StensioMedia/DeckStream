# DeckStream

[Svenska](README.md)

DeckStream controls an Elgato Stream Deck XL directly over USB on Windows. Its 32 keys can display Claude Code sessions and server status, run commands, send shortcuts and respond to permission requests. The local web editor lets you configure keys and layouts.

This source tree builds DeckStream 0.3.0. Run `deckstream.exe --version` to check an installed copy.

## Start on Windows

1. Download `DeckStream-Windows-x64.zip` from the [latest release](https://github.com/StensioMedia/DeckStream/releases/latest) and extract it to a permanent folder.
2. Connect your Stream Deck XL and close Elgato’s app if it is using the deck.
3. Double-click **Starta DeckStream.cmd** to start the application and open the editor. Open it again from the system tray.

Settings, icons and logs normally live in `%APPDATA%\DeckStream`. If a sibling `DeckStream-data` folder already contains a configuration, the launcher reuses it. Pass `--data-dir PATH` to choose another folder. Transfer `config.json`, `layout.json` and `icons/` when moving to a new PC. Enter your secrets again through Settings. Windows Credential Manager stores them for the current Windows user.

Starting with version 0.3.0, public Windows releases are signed and timestamped with publisher **Stensiö Media Enterprise AB**.

To try the editor and keys without hardware, quit any running instance and start a virtual deck:

```powershell
.\deckstream.exe --virtual --open --data-dir .\DeckStream-test
```

Virtual mode simulates external actions, disables server polling and keeps test secrets in memory. Add `--live-io` to enable real external operations. The editor normally listens on loopback port 47600.

## Integrations

Install Claude Code hooks from Settings. Targeting agent commands requires psmux and a known pane. Monitor your servers over HTTP or SSH using your own endpoints and Windows OpenSSH aliases. See the [server guide](docs/server-setup.md) before installing the Debian helper.

DeckStream also acts as an MCP server and client. A local agent can read status and control layouts over stdio. Configure external stdio or Streamable HTTP servers under **Inställningar → MCP** to connect keys to their tools with optional confirmation and named secrets. See the [MCP guide](docs/mcp.md).

## Build and test

On 64-bit Windows, install stable Rust with rustfmt and Clippy, MSVC build tools, PowerShell 7 and Python 3.11 or later with ReportLab. Run `pwsh -NoProfile -File tools/package.ps1` to create the Windows archive in `dist/`. The full quality checks also require cargo-deny, Bash and ShellCheck. Run them with `pwsh -NoProfile -File tools/check.ps1`.

The [user manual](docs/manual.md), [PDF](manual.pdf), [configuration reference](docs/schema.md) and [release guide](docs/release.md) are in Swedish. DeckStream is an independent project distributed under the [MIT license](LICENSE). Dependencies and fonts carry their own licenses. DeckStream is unaffiliated with Elgato and Anthropic.
