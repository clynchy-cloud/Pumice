# Development and releases

To build Pumice, follow [Build from source](../README.md#build-from-source). See [contributing](../CONTRIBUTING.md) for tests and pull requests.

## How it works

The TypeScript interface runs in WebView2. Tauri routes requests through Rust adapters for model discovery, streaming and process control. Pumice stores chat metadata, conversations and attachments separately. Project retrieval runs on the CPU by default. For local GGUF models, loading uses the configured llama.cpp binary, a managed installation or a copy on PATH. If none is available, Pumice offers to install it.

## Build commands

| Command | Result |
| --- | --- |
| `.\build.cmd dev` | Runs the app in development mode |
| `.\build.cmd` | Builds `pumice.exe` alone |
| `.\build.cmd installer` | Builds the installer. May download Tauri's NSIS tooling. |
| `.\scripts\package.ps1` | Puts both packages and `SHA256SUMS.txt` in `artifacts/v<version>/` |

## Optional Windows updates

Automatic checks start off. In Settings, **Check now** checks once. **Check for updates** checks immediately when enabled, then at startup up to once per day. Builds without a configured feed stay offline for both actions.

Review the version and notes before installing. Installed copies can download, verify, install and restart in one click. Finish generation and save temporary work first. The app keeps the engine running. For portable copies, download the new ZIP manually and preserve your data directory.

## Configure signed releases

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
| Variable | `PUMICE_UPDATER_REPOSITORY` | `clynchy-cloud/Pumice`. Letter case does not matter |
| Variable | `TAURI_SIGNING_PUBLIC_KEY` | Full contents of `$HOME\.tauri\pumice.key.pub` |
| Secret | `TAURI_SIGNING_PRIVATE_KEY` | Full contents of `$HOME\.tauri\pumice.key` |
| Secret | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Key password |

Protect `v*` tags. A matching version tag runs `.github/workflows/release.yml` using `docs/releases/<tag>.md`. Without the repository or either key, the draft contains an unsigned installer, portable ZIP and checksums. Signed builds also include the installer signature and `latest.json` for Windows x64.

Install the first configured build manually. Review the draft and publish a stable release as **Latest** in a public repository. The app reads `https://github.com/clynchy-cloud/Pumice/releases/latest/download/latest.json` without credentials. Drafts, prereleases (including beta tags) and private releases cannot supply this public stable feed.

See the [Tauri updater guide](https://v2.tauri.app/plugin/updater/) and [GitHub release links](https://docs.github.com/en/repositories/releasing-projects-on-github/linking-to-releases).

## Release checks

Match package, lockfile, Cargo and Tauri versions. Write notes under docs/releases. Build from a clean Windows checkout. Test extraction and installation on a disposable account, verify checksums and inspect files for personal paths. The Windows workflow builds on pushes and pull requests. A matching version tag creates a draft for manual review. Tags with a prerelease suffix mark the draft as a prerelease. Restrict signing secrets to the release build step.

## Dependency notices

[RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) and [0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) concern maintenance of zbus-related dependencies on D-Bus platforms. These crates are absent from the locked Windows x64 MSVC dependency tree.
