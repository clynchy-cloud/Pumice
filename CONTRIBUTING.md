# Contributing

Follow the [build instructions](README.md#build-from-source). Keep changes focused. Preserve the Ember Pro defaults and avoid background work when the window is hidden.

Use disposable data directories and synthetic prompts. Never commit local configuration, chats, indexes, weights, binaries or credentials. Provide tests for storage changes, adapter response shapes and error paths. Run `npm.cmd test` and `.\build.cmd test` before submitting. Windows lifecycle fixtures run on a free loopback port, so an engine on 8080 can stay open. Live and migration tests are opt-in. Never run them against another user's service or original data. For individual ignored tests use an isolated test process and set only the applicable environment variable.

| Test | Required input |
| --- | --- |
| copy_migration | PUMICE_MIGRATION_FIXTURE points to a disposable folder containing a copy of workspace.json |
| attach_live | PUMICE_TEST_CONNECTIONS points to the disposable connections.json matching the active local engine |
| live_attachment_budget | PUMICE_TEST_PNG contains a base64-encoded test PNG. Requires a dedicated idle Basalt vision server on port 8080. |
| live_llama_vulkan, live_llama_cuda, live_basalt, live_basalt_ada, live_basalt_ampere, live_strata_release | Internet access. They download up to 660 MB from GitHub into a temporary folder. The CUDA test needs an NVIDIA card. |

For UI changes include a screenshot with synthetic content. For engine changes distinguish fixtures from live runs and list exact runtime versions. For dependency changes update lockfiles, licensing and notices. Contributions must be yours to submit under the repository license.

## Release checks

Match package, lockfile, Cargo and Tauri versions. Write notes under docs/releases. Build from a clean Windows checkout. Test extraction and installation on a disposable account, verify checksums and inspect files for personal paths. The Windows workflow builds on pushes and pull requests. A matching version tag creates a draft for manual review. Tags with a prerelease suffix mark the draft as a prerelease. Restrict signing secrets to the release build step.
