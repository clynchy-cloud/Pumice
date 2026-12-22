# Install Pumice on Windows

Pumice runs on **Windows x64**. You can open the app without a GPU, engine or model. For chat, you need a local inference engine and weights, or a running server.

## Choose a package

Download one package and `SHA256SUMS.txt` from the same [Pumice release](https://github.com/clynchy-cloud/Pumice/releases).

| Choose | File for v0.1.5 | Where chats go |
| --- | --- | --- |
| Installer for your Windows account | `Pumice-v0.1.5-windows-x64-setup.exe` | `%LOCALAPPDATA%\Pumice\data` by default |
| Portable copy for a writable folder | `Pumice-v0.1.5-windows-x64-portable.zip` | `data` beside `pumice.exe` |

Both need the [Microsoft Edge WebView2 Evergreen Runtime](https://developer.microsoft.com/en-us/microsoft-edge/webview2/), which Windows 10 and 11 usually have. The installer installs it if it's missing. The portable copy can't, so if it won't start, install the runtime from Microsoft.

## Verify your download

Open PowerShell in the download folder. Run the line for your package, then compare the full hash with the entry for that exact filename in `SHA256SUMS.txt`.

```powershell
Get-FileHash -Algorithm SHA256 .\Pumice-v0.1.5-windows-x64-setup.exe
Get-FileHash -Algorithm SHA256 .\Pumice-v0.1.5-windows-x64-portable.zip
```

**Stop if the entry is missing or any digit differs.** Download the file and checksum list again from the official repository. A matching [SHA-256 hash](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/get-filehash) checks file integrity. It cannot prove the publisher's identity.

Windows builds aren't code-signed yet. If SmartScreen shows “Windows protected your PC”, check the source and hash first. Only if you trust the download and your device policy allows it, choose **More info › Run anyway**.

## Start the app

If you have an older workspace, follow [the migration steps](#moving-an-earlier-workspace) before opening Pumice.

- **Installer** — Run setup and open Pumice from the Start menu.
- **Portable** — Extract the whole ZIP into a writable folder. Leave `portable.txt` beside `pumice.exe` and run the executable from that folder.

## Start a conversation

**Starting from scratch** — In the welcome window, install the recommended llama.cpp build. Select **Browse Models (Discover)**, search for a GGUF model and choose a file that fits your hardware. The fit label is an estimate. Start small and leave room for context. When the download finishes, select the model in the top-left menu and send a short message.

**Already have files** — Select **I already have an engine / Configure manually**. In **Settings › Engine**, select **Local binaries** and open **Advanced paths**. Set the relevant engine and model locations. Save and reopen the app. **Select model › Rescan** looks for other local files and remembers discoveries without moving them.

**Already running a server** — Open **Settings › Engine › Detect local servers**. Select your server or enter the base URL manually. Use the server root or a base ending in `/v1`. Enter credentials in the API key field. Save the connection, reopen Pumice and select a model.

## Moving an earlier workspace

Pumice uses a new application identifier. It does not overwrite or automatically import an earlier installation.

1. Quit both apps and back up the entire old data folder. Earlier builds used `%LOCALAPPDATA%\BasaltUI\data`, `%LOCALAPPDATA%\Basalt\data` or a portable `data` folder. Check for `index.json` or `workspace.json` before copying.
2. Before first launch, copy the complete folder to `%LOCALAPPDATA%\Pumice\data` or place the copy beside `pumice.exe` as `data`. Do not merge two populated profiles. Keep the original untouched.
3. Launch Pumice and verify chats, attachments, knowledge projects and connection paths. Re-enter API keys in Settings and Knowledge as needed. Windows credentials and WebView preferences use separate app identities. Older backup files remain available through Restore.

## Data and upgrades

Installed data defaults to `%LOCALAPPDATA%\Pumice\data`. For any other location, an existing data folder or portable.txt beside the executable switches storage to that adjacent data folder. OS credentials and browser state may remain on the machine.

Quit before copying data. Back up the entire data directory separately, including blobs, chats, indexes, settings and knowledge. For portable upgrades, extract to a fresh folder and copy your backed-up data into it before launch. Legacy workspace.json migrates on opening. Keep the original backup until chats and attachments are verified. To roll back, close the app, set aside the new folder and restore the complete pre-upgrade copy with the matching version.

## Updating and removing the installed app

Quit Pumice before updating or uninstalling. The setup program checks for a running Pumice and can close it.

**Updating.** From v0.1.4, open **Settings › System** and select **Check now**, or turn on **Check for updates** to check at startup, at most once a day. When an update is found, Pumice installs it after you click, and only if it carries the project's signature. You can also run a newer installer over the old one. Either way, your chats and settings stay.

**Uninstalling.** The uninstaller asks whether to **Delete the application data**.

- Ticked: it deletes `%LOCALAPPDATA%\Pumice`, including your chats, settings, engines and models stored there. Uninstallers from v0.1.2 and earlier leave this folder behind, so delete it yourself if you want it gone.
- Not ticked: everything stays, ready for a reinstall.

Either way, it doesn't remove backups stored elsewhere or API keys saved in Windows Credential Manager. To remove a saved key, clear it in the connection settings before uninstalling.

## Managing models

**Rescan** looks in common Windows model folders, Downloads and local caches. **Delete model** removes the files listed in the confirmation from their original location, even if another app uses them. Verify the paths before confirming.

Managed engines share port 8080. Closing Pumice with a model loaded lets you unload and quit or keep the app in the tray. The tray menu also offers **Quit (Keep Model Warm)**. After a warm exit, reopen Pumice and select **Free GPU** to release the model. A crash closes the engine on its own.

## Troubleshooting

| Symptom | What to check |
| --- | --- |
| Blank window or startup failure | Check WebView2. For portable copies, extract all files before launching and confirm the directory is writable. |
| No models listed | Use **Rescan** after adding or moving files. Check **Advanced paths** and ensure every shard of a split model is present. |
| A model fails to load | Select **Reset model settings** in **Settings › Engine › Model settings**, reduce context or try a smaller quantization. For a missing DLL, check the engine's runtime requirements and the local `data\engine.log`. |
| Port 8080 is busy | Identify the server. Connect to it if intended, or close it through its own controls before switching engines. |
| A reply says “saved” but the file is unchanged | Choose the correct workspace and enable **Agent**. Check **Tools & MCP › Perms**, the read-only lock and each approval. Look for a successful write card and **Verified on disk**. A text reply alone does not change a file. |
| GPU memory stays in use | Check the tray. Reopen Pumice and select **Free GPU**. External servers may need to be stopped separately. |
| A portable upgrade shows an empty history | Quit, check the adjacent `data` folder and restore your complete backup. Avoid merging two populated profiles. |

**Before reporting a problem**, reproduce it with a sample chat. Remove personal paths, prompts, keys and file contents from logs and screenshots.
