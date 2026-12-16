Make and play bullet-hell games written in Lua. Download the zip for your system, unzip it and double-click `danmaku` (macOS) or `danmaku.exe` (Windows). Nothing else needs to be installed.

A menu opens in a terminal: make a new game folder, run a game, check a game for mistakes or try the Starfall demo. Two games are included: **Easy Mode** and **The Thirteenth Bell**.

| Download | For |
|---|---|
| `danmaku-…-windows-x64.zip` | Windows 10 and 11, 64-bit |
| `danmaku-…-macos-universal.zip` | macOS 11 or later, Apple silicon and Intel |

**macOS:** the app is not notarized, so the first launch may be blocked. Open **System Settings → Privacy & Security** and choose **Open Anyway**, or run `xattr -dr com.apple.quarantine .` in the unzipped folder.

**Making games:** start with `docs/lua/README.md` in the zip. Turning a game into its own app (`danmaku build`) needs Rust and the engine's source code, so it is not part of this download.

A GPU with Metal (macOS), or DirectX 12 or Vulkan (Windows) support is required.
