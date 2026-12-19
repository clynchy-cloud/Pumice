# Changelog

## 0.1.0

First public release for Windows x64. See [release notes](docs/releases/v0.1.0.md).

- Added a welcome window for PCs without an engine. It shows your graphics card, installs a recommended engine and leads to your first model.
- Added one-click install, update and uninstall for llama.cpp, Basalt, Basalt-Ada and Basalt-Ampere in **Settings → Engine**. Strata is installed through its own installer. Files come from each project's GitHub Releases and are checked against the published SHA-256.
- Engine paths set by the installer take effect without a restart.
- Loading a GGUF model finds llama.cpp by itself: your own path first, then the copy Pumice installed, then one on PATH. If there is none, a window installs it and then loads the model.
- Engine messages name settings as they appear on screen.
- Added Discover, which searches Hugging Face for GGUF models and downloads them with resume. Split models are one entry and download together. Each entry shows its total size, an estimate of whether it fits your GPU, and a recommended file. Projectors, draft models and other helper files are listed separately.
- Discover saves to `models\gguf` in the data folder by default. You can change the folder there without a restart. Downloads continue after its window closes.
- The model menu now filters by name, works from the keyboard and loads a model in one click. If a switch fails before the old model is unloaded, that model stays selected.
- Added uninstall for local model files, with a confirmation that lists every file to be deleted.
- Closing the window with a model loaded now asks whether to unload and quit or stay in the system tray. The choice can be remembered, and changed in **Settings → System**. The tray icon shows the model and GPU memory, and its menu can unload or quit.
- Added plain-English help for settings, Tools & MCP, quantization labels and the main window, shown on hover or keyboard focus.
- Moved settings into tabs and added bundled fonts, presence penalty and a switch for the cold KV notice.
- Added **Reset to defaults** for sampling and Max output in **Settings → Generation**.
- Added the Discover, uninstall and backup folder commands to the permission list. Without it, Tauri rejects them.
- GPU memory now comes from Basalt or Strata when they report it, with the NVIDIA driver as fallback.
- Added notices for missing engine status fields, failed cache trims and failed project searches.
- Compacting a chat with branches now asks first, and the archive keeps every branch.
- Fixed status polls and new messages stalling while an engine loads, unloads or switches.
- Fixed relative paths in the Basalt configuration that Pumice generates.
- Reduced `pumice.exe` from 14.1 MB to 6.5 MB.
- Changed the default shortcut for new workspaces to Ctrl+Alt+P.

## 0.1.0-beta.1

Internal beta candidate, not published.

- Added managed and HTTP engine adapters with capability-dependent controls.
- Split conversation storage into an index, chat files and shared attachment blobs. Added migration checks and recovery backups.
- Preserved the Ember Pro interface, conversation branches, project retrieval and opt-in tools.
- Capped PDF decompression, pending stream events and tool output. Python and MCP child processes now end with their call, and terminal commands stop theirs on timeout. Python output is UTF-8. MCP servers no longer inherit your full environment, so set any required variables under env in data\tools\mcp.json.
- Added portable packaging, a per-user installer and Windows CI.

See [release notes](docs/releases/v0.1.0-beta.1.md) for tests and limitations.
