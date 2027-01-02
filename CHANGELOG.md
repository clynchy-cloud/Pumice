# Changelog

## 0.1.9

- **Shorter thinking during tool calls:** Basalt and llama.cpp now receive per-step thinking budgets when the model uses tools. Follow-up steps get tighter budgets across a turn so the model finishes faster instead of re-planning from scratch after every tool call (**XHigh** stays uncapped).
- **Less looping on Qwen thinking models:** Leaving **Presence penalty** at `0` no longer overrides the engine's own default, and Qwen models with thinking on now use a sensible anti-loop penalty automatically unless you set a custom value or turn temperature to `0`.
- **Stuck-thought recovery:** On Basalt, Pumice watches for repeated phrases or calculation loops during long thoughts and nudges the model to stop thinking and write its answer instead of spinning.
- **Interrupting a reply:** Steering a reply while the model is still thinking now includes a short snippet of its thought and tells it nothing was shown to you yet, so it stops guessing what it already said. Interrupting mid-answer marks the partial reply as interrupted.
- **Tool-loop continuity:** The model keeps its earlier thinking across active tool steps and is told to build on previous tool results instead of re-working them.
- Fixed: raw `<think>` tags no longer leak into the visible answer on follow-up tool steps.
- The download sizes in the README and benchmarks are now for v0.1.9.

## 0.1.8

- Fixed: asking the agent to change nothing could count as asking for a change. Pumice then dropped the reply and told the model to write files.
- **Thought box:** each tool call is now one line (click it for the arguments and output), the list follows the newest call unless you scroll up, and thinking and tool calls fit on screen together.
- **Other agents in chat:** a dropdown next to the effort setting picks who answers: Pumice, Hermes Agent (if installed) or OpenCode (once connected). The other agent uses its own tools, and what it does shows under **Thought**. It does not follow Pumice's permission setting: it can run commands and write files without asking. Hermes refuses commands it rates as dangerous. OpenCode works in your workspace folder. You can add other command-line agents with a `chat` line in `agents.json`.
- **Connect agents:** under **Settings > Engine > Agents**, one click points Hermes Agent or OpenCode at the model you have loaded. You see what will change first, a backup is saved, and **Disconnect** puts it back. You can add other apps yourself in `agents.json` in Pumice's data folder.
- Fixed: during long replies with tools, the model lost its own thinking after every tool call, so the final answer could contradict what it had already worked out. Pumice now gives it back. When the context is nearly full, only the thinking from the last few steps is kept.
- **Big files:** the agent can now read and search text files of any size (the limit was 512 KB). Long files come in parts, and it can jump straight to a line it found by searching. Searching a folder skips files over 200 MB unless you name the file. Before, it only saw about the first 12,000 characters of a file and wasn't told the rest was missing. Editing still has the 512 KB limit.
- Fixed: **Free GPU** no longer fails with "409 Conflict" when the engine is still busy with a reply you stopped. An engine Pumice started is closed anyway.
- Fixed: the effort label no longer shows through the engine error box.
- The download sizes in the README and benchmarks are now for v0.1.8.

## 0.1.7

- **Between messages:** when you send a follow-up, the model can now see what its tools did earlier in the chat (shortened), not just what it said.
- The effort menu only offers the levels your engine lists for the model. For example, Medium is left out for Qwen4.
- Tool calls now sit inside the **Thought** box and fold away with it. The box's title shows how many ran and whether any failed.
- A **Whole PC** button in the workspace panel lets the AI's file tools reach every drive, and tells it to check the PC itself instead of asking you. Your tool permissions still apply, and it is off again after a restart.
- **Within one long reply:** if the context fills up while it is still using tools, it now takes notes on the older results, keeping names, numbers and links, instead of cutting them off.
- Fixed: the chat no longer jumps to the top when a reply finishes.
- The download sizes in the README and benchmarks are now for v0.1.7.

## 0.1.6

- The first time you press the microphone, Pumice offers to download a more accurate voice model (about 425 MB). Your voice stays on your PC. If you say no, dictation uses Windows speech recognition as before.
- Highlight text in a chat and press **Quote** to add it to your message.
- The download sizes in the README and benchmarks are now for v0.1.5.
- Turning on an MCP server now loads its tools, turns the agent on and allows at least 50 tool uses. You no longer need to press **Discover tools** first, and a server with no tools loaded says so.
- With **Full access**, Pumice also loads the tools of enabled servers at startup.
- "Agent steps" is now called **Max tool uses**, and no longer stops at 16; set it as high as a task needs. The panel suggests a number based on your context size. In long runs, older tool results are shortened when the context is nearly full.
- The tool permissions panel uses plainer wording and has an **Enable all** button, which asks before setting every tool to **Always allow**.

## 0.1.5

- Web links in replies are now clickable. They open in your browser, and hovering shows the full address.
- The engine guide no longer suggests you can change only one model setting at a time.
- The install guide now correctly says the installer adds WebView2 when it's missing, that installed chats live in `%LOCALAPPDATA%\Pumice\data`, and that **Delete the application data** removes them. It also explains automatic updates.
- "Unsigned" now reads "not code-signed" wherever it refers to SmartScreen, since updates are signed.

## 0.1.4

See [release notes](docs/releases/v0.1.4.md).

- **Settings › Engine › Model settings** now covers every engine Pumice can install, not just llama.cpp. For Basalt, Basalt-Ada, Basalt-Ampere and Strata models you can set context size, KV cache type, speculative drafting and how much VRAM and RAM to keep free. Pumice applies them to a copy when it starts the model, so the engine's own config files stay unchanged.
- Every number setting, for llama.cpp too, now has a **Recommended** button, a row of common presets such as 8K–128K for context, and a **Custom** box for any other value. You no longer have to know what number to type.
- Automatic updates. **Settings › System › Check now** finds a new release on GitHub and installs it when you click. **Check for updates** checks at startup, at most once a day. Pumice installs only updates signed with the project's key. Versions before 0.1.4 can't update themselves.

## 0.1.3

See [release notes](docs/releases/v0.1.3.md).

- Uninstalling with **Delete the application data** ticked now deletes your chats, settings, engines and models. Before, they were left on your PC. If you leave it unticked, everything is kept. Uninstalling v0.1.2 or older still leaves them behind.
- The VRAM meter now works on AMD and Intel cards with llama.cpp. Before, it showed "—".
- If Pumice crashes, the engine it started now closes too and frees your GPU. Before, it kept running until you reopened Pumice and selected **Free GPU**. A model you chose to keep running when quitting still stays running.

## 0.1.2

See [release notes](docs/releases/v0.1.2.md).

- Added a ROCm build of llama.cpp for AMD Radeon cards in **Settings → Engine**. It is often faster than Vulkan on RX 7000 and 9000 cards but supports fewer cards. Vulkan stays the default, and only PCs with an AMD card see the option. If the engine cannot find your card after installing, switch back to Vulkan. Not yet tested on AMD hardware.
- The Vulkan build's description now fits your card. AMD and Intel PCs no longer see a comparison with CUDA.
- README: the model size table now lists dense models separately from MoE and n-gram memory models, and explains how each uses VRAM and RAM.
- README: rewrote the "Why Pumice" section in plainer language.

## 0.1.1

See [release notes](docs/releases/v0.1.1.md).

- MCP servers keep running between tool calls instead of starting again for each one. A server stops when its settings change, a call fails or Pumice closes.
- Discovered MCP tool lists are remembered across restarts until the server's command changes.
- The installer now installs the WebView2 runtime if it is missing.
- Added a Medium thinking level between Low and High. With llama.cpp it allows up to 4,096 thinking tokens.

## 0.1.0

First public release for Windows x64. See [release notes](docs/releases/v0.1.0.md).

- Pumice is now licensed under the GNU Affero General Public License v3.0 (AGPL-3.0-only). Earlier pre-release source published under MIT keeps that license.

- Added a welcome window for PCs without an engine. It shows your graphics card, installs a recommended engine and leads to your first model.
- Added one-click install, update and uninstall for llama.cpp, Basalt, Basalt-Ada and Basalt-Ampere in **Settings → Engine**. Strata is installed through its own installer. Files come from each project's GitHub Releases and are checked against the published SHA-256.
- Engine paths set by the installer take effect without a restart.
- Loading a GGUF model checks your configured llama.cpp path, then the managed install, then PATH. If none works, Pumice offers to install llama.cpp and load the model.
- Model labels hide local paths and the GGUF extension. Managed llama.cpp starts with one slot and defaults to 16,384 context tokens unless configured otherwise. Reasoning **Off** disables thinking per request on supported models.
- Unload and quit finish after engine shutdown even when other apps use GPU memory. Model switches still wait for the port and VRAM.
- Engine messages name settings as they appear on screen.
- Added Discover, which searches Hugging Face for GGUF models and downloads them with resume. Split models are one entry and download together. Each entry shows its total size, an estimate of whether it fits your GPU, and a recommended file. Projectors, draft models and other helper files are listed separately.
- Added Discover filters for suggested models, mixture-of-experts (MoE) models and models with n-gram memory. **Suggested** lists chat models that should run well on your graphics card and RAM.
- The HTML preview includes three.js 0.187.0 and common add-ons such as OrbitControls and bloom. Pages that import `three`, `three/addons/` or a three.js CDN link run without a network.
- Replies show formatting, code boxes and syntax colors while they are being written.
- Each Discover result shows how well the model should run on this PC, its size at about 4 bits per weight and whether it is an MoE or n-gram memory model.
- Discover saves to `models\gguf` in the data folder by default. You can change the folder there without a restart. Downloads continue after its window closes.
- The model menu now filters by name, works from the keyboard and loads a model in one click. If a switch fails before the old model is unloaded, that model stays selected.
- Added uninstall for local model files, with a confirmation that lists every file to be deleted.
- Closing the window with a model loaded now asks whether to unload and quit or stay in the system tray. The choice can be remembered, and changed in **Settings → System**. The tray icon shows the model and GPU memory, and its menu can unload or quit.
- Added plain-English help for settings, Tools & MCP, quantization labels and the main window, shown on hover or keyboard focus.
- Moved settings into tabs and added bundled fonts, presence penalty and a switch for the cold KV notice.
- Added **Reset to defaults** for sampling and Max output in **Settings → Generation**.
- **Max output** no longer stops at 32,768 tokens. A reply can now use all the context that is left.
- **Full access** now runs tools set to **Always allow** without asking, including file edits, commands and MCP tools. Before, these still asked every time.
- Discover estimates what fits on AMD and Intel cards from the memory size Windows reports.
- Added the Discover, uninstall and backup folder commands to the permission list. Without it, Tauri rejects them.
- GPU memory now comes from Basalt or Strata when they report it, with the NVIDIA driver as fallback.
- Added notices for missing engine status fields, failed cache trims and failed project searches.
- Compacting a chat with branches now asks first, and the archive keeps every branch.
- Fixed status polls and new messages stalling while an engine loads, unloads or switches.
- Fixed relative paths in the Basalt configuration that Pumice generates.
- Deleted chats now remove their files from the data folder. Before, only the chat list forgot them.
- With Agent off, skills that need tools are left out of the prompt, so the model no longer looks for tools it does not have.
- Added a RAM usage bar next to the VRAM bar.
- Added Q5_1, Q5 and Q4_1 KV cache precision for llama.cpp models.
- Reduced `pumice.exe` from 14.1 MB to 7.74 MB, including the bundled three.js.
- Set the default Quick Chat shortcut to Ctrl+Alt+C.

## 0.1.0-beta.1

Internal beta candidate, not published.

- Added managed and HTTP engine adapters with capability-dependent controls.
- Split conversation storage into an index, chat files and shared attachment blobs. Added migration checks and recovery backups.
- Preserved the Ember Pro interface, conversation branches, project retrieval and opt-in tools.
- Capped PDF decompression, pending stream events and tool output. Python and MCP child processes now end with their call, and terminal commands stop theirs on timeout. Python output is UTF-8. MCP servers no longer inherit your full environment, so set any required variables under env in data\tools\mcp.json.
- Added portable packaging, a per-user installer and Windows CI.

See [release notes](docs/releases/v0.1.0-beta.1.md) for tests and limitations.
