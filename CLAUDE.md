# Working on Pumice

Pumice is a Windows desktop app for private, local AI. It serves everyday PC users first and keeps full control for people who tune engines, sampling, context, tools and quantizations.

Build and test commands are in [README.md](README.md#build-from-source) and [CONTRIBUTING.md](CONTRIBUTING.md).

## Design philosophy: simple by default, powerful when needed

Apply these rules to every feature, screen and line of copy. Never simplify by removing a capability. Organize it instead.

### 1. Show the everyday 20% first
- Main surfaces stay calm and cover common tasks in one click: chat, pick a recommended model, see GPU use, free VRAM.
- Every advanced control stays one click away in a labeled drawer, an **Advanced** section or a Settings tab. This includes sampling, raw file and quant choice, custom endpoints, MCP and tool permissions, shortcuts and diagnostics.
- Advanced panels offer **Reset to defaults**, so trying things is safe.

### 2. Plain English first, exact numbers available
- Keep raw byte counts, shard filenames and HTTP status codes off the main view.
- Give every technical control a short tooltip that says what it does and what a sensible value is. Use the shared tooltip in `src/help.ts`.
- Keep exact metrics visible for people who want them: tok/s, TTFT, VRAM, RAM and quant tags.

### 3. Guide beginners without locking in experts
- Mark one **Recommended** choice.
- Treat a split GGUF as one download. Put helper files (mmproj, MTP, imatrix) in an expandable section.
- Experts can still pick any exact quant or helper file.

### 4. No dead ends
- Prefer one direct action over "select, then launch".
- Support the keyboard: arrows, Enter, Esc and Ctrl+K.
- When setup is missing, put the button that fixes it where the user hit the wall.

### 5. Honest hardware feedback and safe defaults
- Show GPU use, downloads, model switches and fit estimates before a large download starts.
- Confirm anything destructive: deleting models, overwriting files, compacting branched chats, or leaving VRAM in use on close.
- Pair a repeated confirmation with "Remember my choice" or a setting.
- An error says what happened and what to click next. Technical details go in a collapsed section.

### 6. Stay fast, native and light
- Never bundle heavy runtimes or model weights in the executable.
- Large add-ons, such as engines or voice packs, are optional downloads the user starts with a click.

## Before calling a change done
- Can a first-time user finish the task without opening Settings?
- Can an expert still reach every control they had before?
- Does each new control have a tooltip, a keyboard path and a test?
