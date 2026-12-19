<p align="center"><img src="pumice.png" width="128" height="128" alt=""></p>

# Pumice

**Lightweight local LLM desktop.**

Version 0.1.0 is the first public release. It starts with a fresh profile. See [moving an earlier workspace](docs/installation.md#moving-an-earlier-workspace) before first launch.

A Windows x64 desktop client for local language models. Connect an existing HTTP server or launch a supported engine from disk. The application opens without an engine. Inference requires a separate runtime and model.

| Download or file | Size |
| --- | --- |
| Portable ZIP | ~3.2 MB |
| Per-user installer | ~3.6 MB |
| `pumice.exe`, native Windows x64 | ~6.3 MB |

Sizes exclude WebView2, engines and models.

[Installation](docs/installation.md) · [Engine compatibility](docs/engines.md) · [Release notes](docs/releases/v0.1.0.md) · [Security](SECURITY.md)

## Engines

| Engine | Status in 0.1.0 |
| --- | --- |
| Basalt and Basalt-Ada | Live-tested with Basalt-Ada |
| llama.cpp | Live-tested with a CUDA build of `llama-server` |
| Strata | Experimental. Cache trimming, Answer Now and exact token counts are unavailable. |
| LM Studio, Ollama | Experimental |
| Other OpenAI-compatible servers | Experimental |

Experimental engines pass tests against simulated servers but have not been checked against the real ones. Please [report what works](.github/ISSUE_TEMPLATE/compatibility.md). See [engine compatibility](docs/engines.md) for the evidence behind each row.

## Windows support and download checks

Windows x64 is the first supported platform. The portable ZIP contains `pumice.exe`, notices, installation instructions and a portable marker. Neither download includes the separately installed WebView2 runtime, inference engines or model weights. Other targets remain unverified.

Pumice is an unsigned indie build. On first launch, Windows SmartScreen shows "Windows protected your PC". Check the hash as described below, then click **More info** and **Run anyway**.

Download SHA256SUMS.txt alongside your package. Run `Get-FileHash -Algorithm SHA256 .\filename` in PowerShell, replacing the filename with your download. Compare all 64 digits with its entry. Stop on a mismatch. A matching hash checks file integrity only. Verify the download source before running it.

RustSec lists [RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) and [0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) as informational maintenance notices for standalone zbus-related crates. Linux and FreeBSD pull them in through D-Bus dependencies. All three are absent from the locked Windows x64 MSVC dependency tree and do not affect this build.

## First conversation

1. Install WebView2 and extract the portable release or use the per-user installer.
2. On first launch, **Settings → Engine** opens. Select a local service, or set your engine and model paths under **Advanced paths**. Click **Save connection**, then reopen Pumice.
3. Open the model menu at the top left and click a model to load it. To get one, click **Discover models** there. Check the reported context before sending a large prompt.
4. Type a message or attach text and images. Vision depends on both the server and the selected model.

The Ember Pro interface keeps settings and project panels collapsible. Use Ctrl+N for a new chat, Ctrl+K for search and Esc to dismiss the current panel or stop generation where applicable.

## How it works

- Vite and TypeScript render conversation branches, Markdown, code previews, reasoning streams and optional tools in the system WebView2 runtime.
- Tauri commands route requests through Rust. Adapters translate discovery, sampling and lifecycle calls. Windows jobs track managed processes. External servers retain ownership of their processes.
- Closing the window while a model is loaded asks whether to unload it and quit, or keep Pumice in the system tray. **Settings → System** can make either choice automatic. The tray icon has an orange dot. Hover for the model and GPU memory, click to reopen, or right-click to unload or quit. With no model loaded, closing the window quits. **Quit (Keep Model Warm)** leaves the engine loaded, and Pumice reattaches on the next launch. The engine also keeps running if Pumice crashes. Nothing stops it automatically, so reopen Pumice and click **Free GPU** to release the memory.
- Discover searches Hugging Face for GGUF models. A model split into several files is one entry, with its full size checked against your GPU memory and RAM. The estimate adds 15% (at least 1.5 GiB) for the engine and conversation, and leaves a quarter of your RAM for Windows. Downloads resume, and each file is checked against the SHA-256 that the repository lists.
- The local store separates chat metadata, conversation files and content-addressed attachments. Project search defaults to 256-dimensional CPU feature hashing and lexical matches. It uses no VRAM. An external `/embeddings` endpoint is optional, and its results are merged by reciprocal rank fusion. Retrieved text consumes prompt space.
- GPU memory comes from the engine's `/v1/status` when reported, otherwise from NVML on NVIDIA GPUs. KV capacity appears when the engine reports it. It is a maximum, not current use. With llama.cpp on an AMD GPU, VRAM shows "—".
- MCP support is early. Pumice runs local stdio servers and starts a new process for every call, so servers cannot keep state between calls. Refresh each server's tool list manually in every session.
- The client preserves Basalt session IDs and stable prompt prefixes where possible. Edits, changing instructions, retrieval and compaction can invalidate cache reuse. The server controls cache hits.

Chats, indexes and backups contain readable personal data. Remote endpoints receive submitted context. Review [security guidance](SECURITY.md) before connecting tools or private folders.

## Install a skill or plugin from GitHub

In **Skills & plugins**, paste a public HTTPS link to a named .md skill or .json plugin and select **Install**. GitHub blob links are converted to raw file links. Direct raw GitHub and raw Gist file links also work. Use the full filename, including the extension. The downloader ignores query strings and fragments, refuses redirects and limits files to 256 KiB.

Check the raw source URL, metadata and complete text before confirming. Confirmation enables the reviewed copy immediately. A matching extension ID replaces the existing item. Enabled instructions can influence subsequent chat and tool requests. Cancel to discard the download. Local file installation remains available.

## Optional hybrid search

Open **Memory & KB → Projects & KB → Dense embeddings**. Enter an OpenAI-compatible base URL such as `http://127.0.0.1:11434/v1` or `http://127.0.0.1:1234/v1`, plus the exact embedding model served there. Use **Test embedding endpoint** to send a fixed test string without saving. Enable hybrid search and save. Select **Re-index project** for existing documents.

This setting applies to all projects. When enabled, the endpoint receives indexed text and search queries, including prompts used for project retrieval. API keys are stored separately from chat credentials in Windows Credential Manager. No embedding weights or GPU runtime are included. Use a CPU-only endpoint to avoid extra VRAM usage on the server.

Rust requests up to 16 chunks at a time with a 10-second timeout per request. Search combines the top 60 lexical/hash and dense cosine matches using reciprocal rank fusion (k = 60). Citation percentages reflect the stronger matching similarity, not a probability. If a request fails or vectors are incomplete or incompatible, search uses CPU results. Re-index after changing the endpoint, model or dimension, or after an offline import. Re-indexing uses stored text and leaves the previous index intact if an embedding batch fails. Disabling the feature stops new embedding requests and keeps stored vectors.

## Optional Windows updates

Automatic checks start off. In Settings, **Check now** checks once. **Check for updates** checks immediately when enabled, then at startup up to once per day. Builds without a configured feed stay offline for both actions.

Review the version and notes before installing. Installed copies can download, verify, install and restart in one click. Finish generation and save temporary work first. The app keeps the engine running. For portable copies, download the new ZIP manually and preserve your data directory.

### Configure signed releases

Generate a key once from the repository root in PowerShell. Choose a strong password.

~~~powershell
npm.cmd ci
New-Item -ItemType Directory -Force "$HOME\.tauri" | Out-Null
npm.cmd run tauri -- signer generate -w "$HOME\.tauri\pumice.key"
~~~

Back up the private key and password securely. Never commit them or overwrite the key. Existing clients need updates signed with the same key. Tauri update signatures are separate from Windows Authenticode and do not remove SmartScreen warnings.

Under **Settings → Secrets and variables → Actions**, set these repository values. Paste file contents, not paths.

| Type | Name | Value |
| --- | --- | --- |
| Variable | `PUMICE_UPDATER_REPOSITORY` | Exact `owner/pumice-desktop` matching `GITHUB_REPOSITORY` |
| Variable | `TAURI_SIGNING_PUBLIC_KEY` | Full contents of `$HOME\.tauri\pumice.key.pub` |
| Secret | `TAURI_SIGNING_PRIVATE_KEY` | Full contents of `$HOME\.tauri\pumice.key` |
| Secret | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Key password |

Protect `v*` tags. A matching version tag runs `.github/workflows/release.yml` using `docs/releases/<tag>.md`. Without the repository or either key, the draft contains an unsigned installer, portable ZIP and checksums. Signed builds also include the installer signature and `latest.json` for Windows x64.

Install the first configured build manually. Review the draft and publish a stable release as **Latest** in a public repository. The app reads `https://github.com/OWNER/pumice-desktop/releases/latest/download/latest.json` without credentials. Drafts, prereleases (including beta tags) and private releases cannot supply this public stable feed.

See the [Tauri updater guide](https://v2.tauri.app/plugin/updater/) and [GitHub release links](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases).

## Build from source

Use Windows x64, Node.js 24, stable Rust MSVC, Visual Studio C++ x64 build tools, a Windows SDK and WebView2. Run in PowerShell from a clean checkout.

```powershell
npm.cmd ci
npm.cmd test
.\build.cmd test
.\build.cmd installer
.\scripts\package.ps1
```

Use `.\build.cmd dev` for development or `.\build.cmd` for the executable alone. Installer builds may download Tauri's NSIS tooling. Packages appear under `artifacts/v<version>/`. See [contributing](CONTRIBUTING.md).

Original work is available under [MIT](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md).
