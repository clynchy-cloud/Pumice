# Windows installation

Use Windows x64 with the Microsoft Edge WebView2 Evergreen Runtime installed. Download the runtime from Microsoft if missing. The installer skips runtime installation. No GPU is required to open the client.

1. Download the ZIP or per-user setup executable and SHA256SUMS.txt from the same release. Run `Get-FileHash -Algorithm SHA256 .\filename` and compare the entire hash with the matching entry. Checksums detect file changes. They do not authenticate the publisher.
2. For portable use, extract the entire ZIP to a writable directory and start pumice.exe. Keep portable.txt in place. For installation, run setup and open Pumice. Builds are unsigned, so SmartScreen shows "Windows protected your PC" on first launch. Once you trust the source and the hash matches, click **More info**, then **Run anyway**.
3. If no engine is found on first launch, a welcome window opens. Click **Install** for the recommended engine, then pick or download a model. Nothing downloads until you click. Close the window to explore offline.
4. To use your own engine or server instead, click **I already have an engine / Configure manually**. Select an existing endpoint, or set local paths under **Advanced paths**. Click **Save connection** and reopen Pumice. **Settings → Engine** has the same options later.

## Moving an earlier workspace

Pumice uses a new application identifier. It does not overwrite or automatically import an earlier installation.

1. Quit both apps and back up the entire old data folder. Earlier builds used `%LOCALAPPDATA%\BasaltUI\data`, `%LOCALAPPDATA%\Basalt\data` or a portable `data` folder. Check for `index.json` or `workspace.json` before copying.
2. Before first launch, copy the complete folder to `%LOCALAPPDATA%\Pumice\data` or place the copy beside `pumice.exe` as `data`. Do not merge two populated profiles. Keep the original untouched.
3. Launch Pumice and verify chats, attachments, knowledge projects and connection paths. Re-enter API keys in Settings and Knowledge as needed. Windows credentials and WebView preferences use separate app identities. Older backup files remain available through Restore.

## Data and upgrades

Installed data defaults to `%LOCALAPPDATA%\Pumice\data`. An existing data folder or portable.txt beside the executable switches storage to that adjacent data folder. OS credentials and browser state may remain on the machine.

Quit before copying data. Back up the entire data directory separately, including blobs, chats, indexes, settings and knowledge. For portable upgrades, extract to a fresh folder and copy your backed-up data into it before launch. Legacy workspace.json migrates on opening. Keep the original backup until chats and attachments are verified. To roll back, close the app, set aside the new folder and restore the complete pre-upgrade copy with the matching version.

If port 8080 is occupied, identify the server before switching. Close unrelated servers through their own UI. For a missing DLL, install the engine's required runtime or start Pumice with its trusted runtime directory on PATH. Check data\engine.log locally. It may contain private information.

## Updating and removing the installed app

Quit Pumice before updating or uninstalling. The per-user setup program checks for the running executable and can close it. Use the same installation directory when upgrading. The app's data folder is separate from the installation directory.

Uninstalling leaves the workspace in %LOCALAPPDATA%\Pumice\data. The NSIS option to delete app data targets the framework's local.pumice.desktop folders. It does not erase the workspace, external backups or Windows credentials. Clear saved API keys from connection settings before uninstalling if needed. Keep your data backup until you have verified the new installation.
