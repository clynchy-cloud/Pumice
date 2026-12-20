<p align="center">
  <img src="pumice.png" width="96" height="96" alt="">
</p>

<h1 align="center">Pumice</h1>

<p align="center"><strong>Lightweight local LLM desktop.</strong><br>
Windows x64 · v0.1.0 · MIT</p>

<p align="center">
  <a href="https://github.com/clynchy-cloud/pumice/releases"><strong>Windows downloads</strong></a> ·
  <a href="docs/installation.md">Install</a> ·
  <a href="docs/engines.md">Engine compatibility</a> ·
  <a href="docs/installation.md#troubleshooting">Troubleshooting</a>
</p>

Run a language model on your PC, search your documents and edit project files with approval. Bring a running server or install an inference engine and download a model from Pumice.

![A tour of the Pumice window: finding a model that fits the GPU, loading Qwen4 35B, streaming code, previewing an animated aurora, answering from documents with citations, approving a file edit, tuning settings, changing themes and freeing VRAM.](https://github.com/clynchy-cloud/pumice/raw/media/tour.webp)

**Recorded from the running app.** Every answer, speed and VRAM reading comes from Qwen4 35B on Basalt-Ada with a 12 GB RTX 4070 Ti and 32 GB of DDR4 RAM. The first aurora ran at 192 tok/s with thinking off. Ten recorded runs of that prompt averaged between 164 and 195 tok/s. The second aurora used XHigh thinking and ran at 143 tok/s. It is the best looking of five recorded XHigh runs, and the others varied a lot. Sections played at 1.2x or faster show their speed in the corner. Parts of the code generation are cut, and some frames are held so you can read them. The cursor, zooms and captions were added in editing. The documents and website are samples.

## First conversation

1. **Choose a package** from [Releases](https://github.com/clynchy-cloud/pumice/releases). Verify the download against `SHA256SUMS.txt` before opening it. Windows builds are unsigned. [Installation and SmartScreen guidance](docs/installation.md#verify-your-download).
2. **Choose an engine.** For your first GGUF model, install the recommended llama.cpp build in the welcome window. Already running a server? Open **Settings › Engine** and select **Detect local servers**.
3. **Load a model.** Open **Select model › Discover models** to download a GGUF, or **Rescan** to find files already on disk. Select the model, wait for it to load and send a message.

Moving from an earlier build? [Copy your workspace before first launch](docs/installation.md#moving-an-earlier-workspace).

## Inside Pumice

| [HTML preview](docs/media/preview.png) | [Generation settings](docs/media/generation.png) |
| --- | --- |
| [![Qwen 4 code and the rendered Mars poster side by side](docs/media/preview.png)](docs/media/preview.png) | [![Sampling controls docked beside the active chat](docs/media/generation.png)](docs/media/generation.png) |

Captured on Windows with Qwen 4 (`qwen4-abliterated`), sample data and task-specific system prompts. Speed varies by model and hardware. The footer shows system-wide RAM and VRAM usage.

## Work with your files

Choose a project folder and turn **Agent on**. For a first task, enable the read-only lock in **Tools & MCP › Perms**. Ask about a file and expand **Output** on the tool card to see what the model read.

![Qwen 4 reads colors.css under the read-only lock and returns four color names and suggested uses](docs/media/agent.png)

| Task | Where to start |
| --- | --- |
| Try two answers to the same question | Select **Branch** under a message. Search chats with **Ctrl+K** or start a new one with **Ctrl+N**. |
| Keep a long conversation useful | Pin turns that must survive compaction. Review and edit the summary after compacting. |
| Ask questions about a project | In **Memory & KB**, index documents or code, attach the project to a chat and open citations to inspect sources. |
| Change a file | With the read-only lock off, review each proposed write. Check the tool card and the verified file paths. |
| Tune inference | Open **Settings › Generation** for sampling. For managed GGUF models, **Settings › Engine › Advanced llama.cpp tuning** saves overrides per model. |
| Release GPU memory | Select **Free GPU**. Keeping the app in the tray leaves the model loaded. |

## Downloads and memory

| Windows x64 · v0.1.0 | Size | What you get |
| --- | ---: | --- |
| Portable ZIP | 3.40 MB | Extract to a writable folder. Keep `portable.txt` beside the app. |
| Per-user installer | 3.78 MB | Install for your Windows account. |
| Extracted portable folder | 7.27 MB | Executable, portable marker, licenses and installation guide. |
| `pumice.exe` alone | 6.61 MB | Included in both packages. |

Measured locally in decimal MB. The packages exclude the WebView2 runtime, engines and model weights. Chats, indexes and browser cache grow separately.

**Idle memory measured 125 MB** in one Windows 10 x64 test with the window visible and six sample chats. This is the median private working set of Pumice and six WebView2 processes combined. Five samples, one second apart, started ten seconds after launch. The server was simulated. Active chats, previews and inference can use substantially more memory.

## Engine compatibility

| Engine | How to connect | Test coverage |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp) | Local GGUF or HTTP | Live CUDA chat and process lifecycle |
| [Basalt-Ada](https://github.com/KurrynDev13/Basalt-Ada) | Local pack or HTTP | Live text, images, Answer Now, compaction and tools |
| [Basalt](https://github.com/jesdga95/basalt) · [Basalt-Ampere](https://github.com/dunkman/Basalt-Ampere) | Local pack or HTTP | Installer checks only. Inference unverified. |
| [Strata](https://github.com/Niko1221/Strata) | Launch profile or HTTP | Simulated chat and lifecycle |
| LM Studio · Ollama | Local HTTP server | Simulated discovery, chat and unload |
| OpenAI-compatible servers | Custom API base URL | Simulated streaming. Individual servers unverified. |

**Settings › Engine** offers downloads from the five linked upstream projects. Pumice checks the published SHA-256 before unpacking or launching installers. [Hardware guide and test matrix](docs/engines.md) · [Report compatibility](.github/ISSUE_TEMPLATE/compatibility.md)

## Privacy and tool access

Chats and project indexes live in your [local data folder](docs/installation.md#data-and-upgrades). Pumice probes local servers during setup. Engine discovery, model downloads and enabled web tools contact external services. Remote endpoints receive the context you send, which can include attachments, retrieved documents and tool results.

**Agent starts off.** Use **Tools & MCP › Perms** to restrict tools or turn on the read-only lock. Commands, Python and MCP servers run with your Windows permissions and can access files outside the workspace. Review the arguments before approving. [Security and privacy](SECURITY.md)

<details>
<summary>Windows dependency notices</summary>

[RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) and [0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) concern maintenance of zbus-related dependencies on D-Bus platforms. These crates are absent from the locked Windows x64 MSVC dependency tree.

</details>

## How it works

The TypeScript interface runs in WebView2. Tauri routes requests through Rust adapters for model discovery, streaming and process control. Pumice stores chat metadata, conversations and attachments separately. Project retrieval runs on the CPU by default. For local GGUF models, loading uses the configured llama.cpp binary, a managed installation or a copy on PATH. If none is available, Pumice offers to install it.

<details>
<summary>Skills, plugins and optional embeddings</summary>

### Install a skill or plugin from GitHub

In **Skills & plugins**, paste a public HTTPS link to a named .md skill or .json plugin and select **Install**. GitHub blob links are converted to raw file links. Direct raw GitHub and raw Gist file links also work. Use the full filename, including the extension. The downloader ignores query strings and fragments, refuses redirects and limits files to 256 KiB.

Check the raw source URL, metadata and complete text before confirming. Confirmation enables the reviewed copy immediately. A matching extension ID replaces the existing item. Enabled instructions can influence subsequent chat and tool requests. Cancel to discard the download. Local file installation remains available.

### Optional hybrid search

Open **Memory & KB → Projects & KB → Dense embeddings**. Enter an OpenAI-compatible base URL such as `http://127.0.0.1:11434/v1` or `http://127.0.0.1:1234/v1`, plus the exact embedding model served there. Use **Test embedding endpoint** to send a fixed test string without saving. Enable hybrid search and save. Select **Re-index project** for existing documents.

This setting applies to all projects. When enabled, the endpoint receives indexed text and search queries, including prompts used for project retrieval. API keys are stored separately from chat credentials in Windows Credential Manager. No embedding weights or GPU runtime are included. Use a CPU-only endpoint to avoid extra VRAM usage on the server.

Rust requests up to 16 chunks at a time with a 10-second timeout per request. Search combines the top 60 lexical/hash and dense cosine matches using reciprocal rank fusion (k = 60). Citation percentages reflect the stronger matching similarity, not a probability. If a request fails or vectors are incomplete or incompatible, search uses CPU results. Re-index after changing the endpoint, model or dimension, or after an offline import. Re-indexing uses stored text and leaves the previous index intact if an embedding batch fails. Disabling the feature stops new embedding requests and keeps stored vectors.

</details>

<details>
<summary>Windows updates and release signing</summary>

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
| Variable | `PUMICE_UPDATER_REPOSITORY` | `clynchy-cloud/pumice`. Must match `GITHUB_REPOSITORY` exactly |
| Variable | `TAURI_SIGNING_PUBLIC_KEY` | Full contents of `$HOME\.tauri\pumice.key.pub` |
| Secret | `TAURI_SIGNING_PRIVATE_KEY` | Full contents of `$HOME\.tauri\pumice.key` |
| Secret | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Key password |

Protect `v*` tags. A matching version tag runs `.github/workflows/release.yml` using `docs/releases/<tag>.md`. Without the repository or either key, the draft contains an unsigned installer, portable ZIP and checksums. Signed builds also include the installer signature and `latest.json` for Windows x64.

Install the first configured build manually. Review the draft and publish a stable release as **Latest** in a public repository. The app reads `https://github.com/clynchy-cloud/pumice/releases/latest/download/latest.json` without credentials. Drafts, prereleases (including beta tags) and private releases cannot supply this public stable feed.

See the [Tauri updater guide](https://v2.tauri.app/plugin/updater/) and [GitHub release links](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases).

</details>

## Build from source

Use Windows x64, Node.js 24, stable Rust MSVC, Visual Studio C++ x64 build tools, a Windows SDK and WebView2. Run in PowerShell.

```powershell
git clone https://github.com/clynchy-cloud/pumice.git
cd pumice
npm.cmd ci
npm.cmd test
.\build.cmd test
.\build.cmd installer
.\scripts\package.ps1
```

Use `.\build.cmd dev` for development or `.\build.cmd` for the executable alone. Installer builds may download Tauri's NSIS tooling. Packages appear under `artifacts/v<version>/`. See [contributing](CONTRIBUTING.md).

Original work is available under [MIT](LICENSE). See [third-party notices](THIRD_PARTY_NOTICES.md).

[Release notes](docs/releases/v0.1.0.md) · [Changelog](CHANGELOG.md) · [Report an issue](https://github.com/clynchy-cloud/pumice/issues)
