# Contributing

Follow the [build instructions](README.md#build-from-source). Keep changes focused. Preserve the Ember theme defaults and avoid background work when the window is hidden.

Use disposable data directories and synthetic prompts. Never commit local configuration, chats, indexes, weights, binaries or credentials. Provide tests for storage changes, adapter response shapes and error paths. Run `npm.cmd test` and `.\build.cmd test` before submitting. Windows lifecycle fixtures run on a free loopback port, so an engine on 8080 can stay open. Live and migration tests are opt-in. Never run them against another user's service or original data. For individual ignored tests use an isolated test process and set only the applicable environment variable.

| Test | Required input |
| --- | --- |
| copy_migration | PUMICE_MIGRATION_FIXTURE points to a disposable folder containing a copy of workspace.json |
| attach_live | PUMICE_TEST_CONNECTIONS points to the disposable connections.json matching the active local engine |
| live_attachment_budget | PUMICE_TEST_PNG contains a base64-encoded test PNG. Requires a dedicated idle Basalt vision server on port 8080. |
| live_llama_vulkan, live_llama_cuda, live_basalt, live_basalt_ada, live_basalt_ampere, live_strata_release | Internet access. They download up to 660 MB from GitHub into a temporary folder. The CUDA test needs an NVIDIA card. |

For UI changes include a screenshot with synthetic content. For engine changes distinguish fixtures from live runs and list exact runtime versions. For dependency changes update lockfiles, licensing and notices. Every contribution must be accepted under the contributor agreement below.

## Contributor agreement

Pumice is licensed under the GNU Affero General Public License v3.0. By opening a pull request or otherwise submitting a contribution, you agree to the following:

1. You keep the copyright in your contribution.
2. You grant the Pumice maintainer (GitHub user clynchy-cloud) and anyone the maintainer authorizes a perpetual, worldwide, non-exclusive, royalty-free, irrevocable license to use, copy, modify, distribute, sublicense and relicense your contribution, under the AGPL or under any other license, including commercial ones.
3. You grant the same people a license to any of your patents that your contribution would otherwise infringe, on the same terms.
4. You wrote the contribution yourself, or you have the right to submit it under these terms. If your employer has rights to your work, you have their permission.
5. Your contribution is provided as is, without warranty.

This lets the maintainer change Pumice's license later or offer it under separate terms. Your contribution also stays available to everyone under the AGPL.

Tick the agreement box in the pull request template to confirm. Pull requests without it aren't merged.

## Release checks

Match package, lockfile, Cargo and Tauri versions. Write notes under docs/releases. Build from a clean Windows checkout. Test extraction and installation on a disposable account, verify checksums and inspect files for personal paths. The Windows workflow builds on pushes and pull requests. A matching version tag creates a draft for manual review. Tags with a prerelease suffix mark the draft as a prerelease. Restrict signing secrets to the release build step.
