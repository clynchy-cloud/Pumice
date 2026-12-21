# Contributing

Thanks for helping with Pumice. You don't need to write code to make a difference. Some of the most useful contributions are:

- **Hardware reports.** Tell us how Pumice runs on your graphics card, especially AMD and Intel. Use the [compatibility template](https://github.com/clynchy-cloud/Pumice/issues/new?template=compatibility.md).
- **Bug reports** with the steps to reproduce them.
- **Documentation fixes:** anything unclear, wrong or missing.
- **Code:** bug fixes, small improvements and engine support.

For anything bigger than a small fix, open an issue first so we can agree on the approach before you spend time on it.

## Make a pull request

1. Fork the repository on GitHub and clone your fork.
2. Create a branch: `git checkout -b fix-short-description`.
3. Make your change. Keep it focused on one thing.
4. Test it (see below).
5. Push the branch and open a pull request. Fill in the template, including the contributor agreement box.

### Documentation changes

You don't need to build Pumice or run the tests. Check that your links work and the page reads well in GitHub's preview.

### Code changes

Follow the [build instructions](README.md#build-from-source), then run:

```powershell
npm.cmd test
.\build.cmd test
```

- For UI changes, include a screenshot with made-up content.
- Never commit local configuration, chats, indexes, model files, binaries or credentials.
- Add tests for storage changes, engine response shapes and error paths.
- Keep the Ember theme defaults, and avoid background work while the window is hidden.
- For dependency changes, update the lockfiles, licensing and [third-party notices](THIRD_PARTY_NOTICES.md).

## Advanced: engine and live tests

Engine work needs more care, because it runs other programs and downloads files. Distinguish fixtures from live runs in your pull request, and list exact engine versions.

Use disposable data directories and made-up prompts. Windows lifecycle fixtures run on a free loopback port, so an engine on 8080 can stay open. Live and migration tests are opt-in. Never run them against another user's service or original data. For individual ignored tests, use an isolated test process and set only the matching environment variable.

| Test | Required input |
| --- | --- |
| copy_migration | PUMICE_MIGRATION_FIXTURE points to a disposable folder containing a copy of workspace.json |
| attach_live | PUMICE_TEST_CONNECTIONS points to the disposable connections.json matching the active local engine |
| live_attachment_budget | PUMICE_TEST_PNG contains a base64-encoded test PNG. Requires a dedicated idle Basalt vision server on port 8080. |
| live_llama_vulkan, live_llama_cuda, live_basalt, live_basalt_ada, live_basalt_ampere, live_strata_release | Internet access. They download up to 660 MB from GitHub into a temporary folder. The CUDA test needs an NVIDIA card. |

Maintainers: release steps are in [docs/development.md](docs/development.md#release-checks).

## Contributor agreement

Pumice is licensed under the GNU Affero General Public License v3.0. By opening a pull request or otherwise submitting a contribution, you agree to the following:

1. You keep the copyright in your contribution.
2. You grant the Pumice maintainer (GitHub user clynchy-cloud) and anyone the maintainer authorizes a perpetual, worldwide, non-exclusive, royalty-free, irrevocable license to use, copy, modify, distribute, sublicense and relicense your contribution, under the AGPL or under any other license, including commercial ones.
3. You grant the same people a license to any of your patents that your contribution would otherwise infringe, on the same terms.
4. You wrote the contribution yourself, or you have the right to submit it under these terms. If your employer has rights to your work, you have their permission.
5. Your contribution is provided as is, without warranty.

Tick the agreement box in the pull request template to confirm. Pull requests without it aren't merged.

### Why this agreement exists

Without it, every contributor would own a piece of Pumice, and changing its license would need permission from every one of them. The agreement keeps that possible. It could be needed to:

- move to a newer version of the AGPL, or to a license that suits Pumice better later on
- offer a separate license to a company that can't use AGPL code, so Pumice can be funded without closing its source

It doesn't take anything away from you or from other users. Your contribution stays available to everyone under the AGPL, and you can still use your own work however you like.
