<p align="center"><img src="pumice.png" width="128" height="128" alt=""></p>

# Pumice

**Lightweight local LLM desktop.**

This beta uses a fresh profile. See [moving an earlier workspace](docs/installation.md#moving-an-earlier-workspace) before first launch.

A Windows x64 desktop client for local language models. Connect an existing HTTP server or launch a supported engine from disk. The application opens without an engine. Inference requires a separate runtime and model.

[Installation](docs/installation.md) · [Engine compatibility](docs/engines.md) · [Beta notes](docs/releases/v0.1.0-beta.1.md) · [Security](SECURITY.md)

## Windows support and download checks

Windows x64 is the first supported platform. The portable ZIP contains `pumice.exe`, notices, installation instructions and a portable marker. Neither download includes the separately installed WebView2 runtime, inference engines or model weights. Other targets remain unverified. Beta builds are unsigned, so SmartScreen may warn about an unknown publisher. Download SHA256SUMS.txt alongside your package. Run `Get-FileHash -Algorithm SHA256 .\filename` in PowerShell, replacing the filename with your download. Compare all 64 digits with its entry. Stop on a mismatch. A matching hash checks file integrity only. Verify the download source before running it.

RustSec lists [RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) and [0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) as informational maintenance notices for standalone zbus-related crates. Linux and FreeBSD pull them in through D-Bus dependencies. All three are absent from the locked Windows x64 MSVC dependency tree and do not affect this build.

## First conversation

1. Install WebView2 and extract the portable release or use the per-user installer.
2. Open **Choose your engine**. Select a local service, or configure your executable and models. Save and restart.
3. Choose a model and click **Launch**. Check the reported context before sending a large prompt.
4. Type a message or attach text and images. Vision depends on both the server and the selected model.

The Ember Pro interface keeps settings and project panels collapsible. Use Ctrl+N for a new chat, Ctrl+K for search and Esc to dismiss the current panel or stop generation where applicable.

## How it works

- Vite and TypeScript render conversation branches, Markdown, code previews, reasoning streams and optional tools in the system WebView2 runtime.
- Tauri commands route requests through Rust. Adapters translate discovery, sampling and lifecycle calls. Windows jobs track managed processes. External servers retain ownership of their processes.
- The local store separates chat metadata, conversation files and content-addressed attachments. Project search defaults to 256-dimensional CPU feature hashing and lexical matches. Retrieved text consumes prompt space.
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
