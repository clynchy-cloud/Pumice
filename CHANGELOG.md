# Changelog

## 0.1.0

First public release for Windows x64. See [release notes](docs/releases/v0.1.0.md).

- Added Discover, which searches Hugging Face for GGUF files and downloads them with resume.
- Added uninstall for local model files, with a confirmation that lists every file to be deleted.
- Closing the window with a model loaded now keeps Pumice in the system tray. Its icon shows the model and GPU memory, and its menu can unload or quit.
- Added plain-English help for every setting, shown on hover or keyboard focus.
- Moved settings into tabs and added bundled fonts, presence penalty and a switch for the cold KV notice.
- Added the Discover, uninstall and backup folder commands to the permission list. Without it, Tauri rejects them.
- GPU memory now comes from Basalt or Strata when they report it, with the NVIDIA driver as fallback.
- Added notices for missing engine status fields, failed cache trims and failed project searches.
- Compacting a chat with branches now asks first, and the archive keeps every branch.
- Fixed status polls and new messages stalling while an engine loads, unloads or switches.
- Fixed relative paths in the Basalt configuration that Pumice generates.
- Reduced `pumice.exe` from 14.1 MB to 6.2 MB.
- Changed the default shortcut for new workspaces to Ctrl+Alt+P.

## 0.1.0-beta.1

Internal beta candidate, not published.

- Added managed and HTTP engine adapters with capability-dependent controls.
- Split conversation storage into an index, chat files and shared attachment blobs. Added migration checks and recovery backups.
- Preserved the Ember Pro interface, conversation branches, project retrieval and opt-in tools.
- Capped PDF decompression, pending stream events and tool output. Python and MCP child processes now end with their call, and terminal commands stop theirs on timeout. Python output is UTF-8. MCP servers no longer inherit your full environment, so set any required variables under env in data\tools\mcp.json.
- Added portable packaging, a per-user installer and Windows CI.

See [release notes](docs/releases/v0.1.0-beta.1.md) for tests and limitations.
