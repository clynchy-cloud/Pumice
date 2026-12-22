# Using Pumice

New here? Start with the [quick start](../README.md#quick-start) to install an engine and download a model. This page explains everything you can do after that.

- [Chat basics](#chat-basics)
- [Thinking levels](#thinking-levels)
- [Generation settings](#generation-settings)
- [The meters under the chat](#the-meters-under-the-chat)
- [Long conversations](#long-conversations)
- [HTML preview](#html-preview)
- [Let the agent work on files](#let-the-agent-work-on-files)
- [Approval modes and permissions](#approval-modes-and-permissions)
- [Projects and citations](#projects-and-citations)
- [Skills and plugins](#skills-and-plugins)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Backups and recovery](#backups-and-recovery)
- [Free up your graphics card](#free-up-your-graphics-card)

## Chat basics

Type in the box at the bottom and press **Enter** to send. **Shift+Enter** starts a new line. Press **Esc** to stop a reply early.

Each message has these actions underneath:

| Action | What it does |
| --- | --- |
| **Copy** | Copies the message text. |
| **Edit** | On your own messages. Change the text and send it again. The old version is kept. |
| **Regenerate** | On replies. Asks the model to answer the same message again. The earlier answer is kept. |
| **Pin** | Keeps the message word for word when the chat is compacted. See [Long conversations](#long-conversations). |
| **Branch** | Goes back to this point and opens the branch map. Your next message starts a new path, and the old one stays. |
| **Delete** | Removes the message. Deleting one of your messages also removes the reply to it. |

Edits and regenerations never overwrite anything. Use the arrows on a message to flip between its versions, or open the branch map to see every path in the chat.

A **temporary chat** (the ghost button, or **Ctrl+Shift+N**) isn't saved. Use it for quick questions you don't need to keep.

**Quick Chat** opens a small window that stays on top of other apps. Press **Ctrl+Alt+C** from anywhere. You can change or turn off the shortcut in **Settings › System**.

To quote part of a reply, highlight it and press **Quote**.

## Voice typing

Press the microphone, speak, then press it again. The first time, Pumice offers to download a voice model (about 425 MB, 64-bit Windows) that runs on your PC. If you choose **Cancel**, it uses Windows speech recognition. You can also point **Settings › System › Voice input command** at your own program.

## Thinking levels

Some models can think before they answer. Choose how long with the brain button next to the message box.

| Level | Use it for |
| --- | --- |
| **Off** | Everyday chat, quick questions, rewriting text. Replies start straight away. |
| **Low** | Questions that need a little reasoning, such as short code fixes. |
| **Medium** | A middle ground: explanations, small features, checking your work. |
| **High** | Harder problems: debugging, maths, planning a larger piece of code. |
| **XHigh** | The hardest problems. The model thinks as long as it needs. |

Longer thinking often gives better answers to hard problems, but it takes more time and uses more of the chat's memory. Some engines and models treat every level the same, and models without a thinking mode ignore it.

## Generation settings

Open **Settings › Generation**. Pumice keeps separate settings for thinking on and thinking off, because models often recommend different values for each.

![Sampling controls docked beside the active chat](media/generation.png)

| Setting | What it does | Where to start |
| --- | --- | --- |
| **Max output** | The longest a single reply can be, in tokens. A token is about ¾ of a word. Thinking counts too. | Raise it if long answers get cut off. |
| **Temperature** | Lower gives focused, predictable answers; higher gives more varied ones. | 0.2–0.5 for facts and code, 0.8–1.2 for creative writing. |
| **Top P** | Only considers the most likely words whose combined odds add up to this number. | 0.95 |
| **Top K** | Only considers this many of the most likely next words. | 20–40 |
| **Presence penalty** | Discourages repeating the same things. | 0, or 1.5 if your model's page recommends it. |
| **Min P, Repeat penalty, Seed, Stop sequences** | Optional extras. Blank uses the engine's default. | Leave them blank unless your model's page says otherwise. |

If a model's page on Hugging Face lists recommended settings, use those. **Reset** puts Max output and sampling back to the defaults and keeps your system prompt.

How much text the model can remember at once is called its **context**. For models that Pumice runs itself, set it per model in **Settings › Engine › Model settings**. The default for GGUF models is 16,384 tokens. A bigger context uses more graphics memory.

## The meters under the chat

The bar under the message box shows how the model is doing.

![The HTML preview beside a chat, with the meters under the message box](media/preview.png)

| Meter | Meaning |
| --- | --- |
| **tok/s** | Tokens per second: how fast the model writes. 10 or more feels comfortable to read. |
| **TTFT** | Time to first token: how long you waited before the reply started. Long chats take longer, because the model reads them first. |
| **1,006 / 128K** | How much of the model's context this chat uses, out of the most it can hold. |
| **VRAM** | Graphics card memory in use. If it's nearly full, the model may spill into RAM and slow down. |
| **RAM** | Normal memory in use by every app on this PC. |

Some engines also show how often their guesses about the next words were right. Higher means faster replies.

## Long conversations

When a chat nearly fills the model's context, Pumice summarizes older messages to make room. This is called compacting. It's on by default; you can turn it off in **Settings › Context**. You can also compact by hand with **Compact** in the meter bar.

- **Pin** messages that must survive word for word, such as instructions or code you want to keep.
- After compacting, you can review and edit the summary.
- The full chat is archived before compacting, unless it's a temporary chat.

## HTML preview

Ask for a web page, game or animation as one HTML file. For example:

> Build an animated aurora over a mountain lake. One short HTML file using canvas.

When the reply has an HTML code block, select **Preview** on it. The page runs in a panel beside the chat. Use the refresh button to run it again.

The preview is sandboxed. Scripts run, but the page can't reach the internet, your files or the rest of Pumice. If something doesn't work, describe what you see in the chat and ask the model to fix it.

## Let the agent work on files

The agent can read, search and change files in one folder you choose.

1. Select **Choose workspace** under the message box and pick a project folder.
2. Turn **Agent** on.
3. For a first try, turn on the **Read-only lock** in **Tools & MCP › Perms**.
4. Ask about a file, for example "What colors does colors.css define?"

Each tool the agent uses shows up as a card in the chat. Expand **Output** to see exactly what it read.

![Qwen4 reads colors.css under the read-only lock and returns five color names and suggested uses](media/agent.png)

When you're ready for changes, turn the lock off. Pumice shows each proposed edit and waits for you to approve it. It saves a snapshot before every write or delete, so you can go back.

## Approval modes and permissions

The shield button next to **Agent** sets when Pumice asks before running a tool.

| Mode | What runs without asking | Risk |
| --- | --- | --- |
| **Ask** | Nothing. Every tool call waits for you. | Lowest. Slow for long tasks. |
| **Auto** (default) | Tools that only look: listing, reading and searching files in your workspace. File changes, commands, Python, MCP and web tools still ask. | Low. The agent can read your workspace without asking. |
| **Full access** | Every tool set to **Always allow**, including file changes, commands, Python and MCP. | High. The agent can change or delete files and run programs before you see them. Use it only in a folder you have backed up. |

Each tool also has its own setting in **Tools & MCP › Perms**: **Always allow**, **Ask first** or **Disabled**. **Ask first** always asks, whatever the mode. **Disabled** hides the tool from the model.

The **Read-only lock** blocks file writes, deletes, commands, Python and any MCP tool that can change things, whatever the other settings say.

Things to know:

- **Commands and Python** run with your Windows permissions. They can reach files outside the workspace and the internet. Read them before you approve.
- **Web search and Web fetch** are off until you turn them on. Your search words and the sites you fetch leave this PC.
- **MCP servers** are programs you add yourself. Only add ones you trust.

## Projects and citations

A project lets the model answer questions from your own documents and show where each answer came from.

1. Open **Memory & KB › Projects & KB** and select **+** to create a project, for example "Camera notes".
2. Select **Ingest files** and pick some documents, or **Ingest path / folder** for a whole folder or codebase. PDF, Markdown, text and most code files work.
3. Turn on **Use project KB & RAG in active chat**.
4. Ask a question, for example "What shutter speed do my notes recommend for waterfalls?"
5. The reply lists its sources underneath. Select one to read the exact passage it came from.

![A citation opens the source passage from camera-settings.md](media/citation.webp)

Search runs on your processor and nothing leaves your PC. The search box in the panel lets you test what a question finds before you ask the model.

**Memory**, the other tab, holds facts the model should always know, such as your hardware or how you like answers. Each chat can use all your memories, selected ones or none.

<details>
<summary><strong>Advanced: hybrid search with an embedding server</strong></summary>

You can add dense embeddings from a local server for better search. Open **Memory & KB › Projects & KB › Dense embeddings**. Enter an OpenAI-compatible base URL such as `http://127.0.0.1:11434/v1` or `http://127.0.0.1:1234/v1`, plus the exact embedding model served there. Use **Test embedding endpoint** to send a fixed test string without saving. Enable hybrid search and save. Select **Re-index project** for existing documents.

This setting applies to all projects. When enabled, the endpoint receives indexed text and search queries, including prompts used for project retrieval. API keys are stored separately from chat credentials in Windows Credential Manager. No embedding weights or GPU runtime are included. Use a CPU-only endpoint to avoid extra VRAM usage on the server.

Pumice requests up to 16 chunks at a time with a 10-second timeout per request. Search combines the top 60 lexical/hash and dense cosine matches using reciprocal rank fusion (k = 60). Citation percentages reflect the stronger matching similarity, not a probability. If a request fails or vectors are incomplete or incompatible, search uses CPU results. Re-index after changing the endpoint, model or dimension, or after an offline import. Re-indexing uses stored text and leaves the previous index intact if an embedding batch fails. Disabling the feature stops new embedding requests and keeps stored vectors.

</details>

## Skills and plugins

Both add instructions to your messages, so the model behaves a certain way without you repeating yourself.

| | Skill | Plugin |
| --- | --- | --- |
| File | Markdown (`.md`) | JSON (`.json`) |
| Adds | Instructions | Instructions and reusable prompt templates |
| Example | "Answer in British English and keep replies under 200 words." | A code-review plugin with a "Review this diff" prompt you pick from your prompt list |

Install them in **Skills & plugins**, from a file on your PC or from a link. Turn each one on or off, or choose which ones a chat uses.

Everything you turn on is sent with every message and uses up context. The box at the top of **Skills & plugins** shows how much, split into skills, plugins, agent tools and MCP tools. Try to keep the total under a quarter of the model's context.

### Install from GitHub

Paste a public HTTPS link to a `.md` skill or `.json` plugin and select **Install**. GitHub blob links are converted to raw file links. Direct raw GitHub and raw Gist file links also work. Use the full filename, including the extension. Files are limited to 256 KiB, and redirects are refused.

Before installing, Pumice shows the source address and the complete text. Read it: a skill can tell the model to do anything, including using tools. Confirming turns on the copy you reviewed. An item with the same ID replaces the existing one.

## Keyboard shortcuts

| Keys | Action |
| --- | --- |
| **Enter** | Send |
| **Shift+Enter** | New line |
| **Esc** | Stop the reply, or close the open panel |
| **Ctrl+N** | New chat |
| **Ctrl+Shift+N** | New temporary chat |
| **Ctrl+K** | Search chats |
| **Ctrl+F** | Find in the open chat |
| **Ctrl+Alt+C** | Quick Chat from any app. Change it in **Settings › System**. |
| **Ctrl+S** | Save the open file in the code workspace |

## Backups and recovery

Pumice backs up your chats and settings while it's open. Set it up in **Settings › Backups**.

- **Destination:** where backups go. A folder on another drive protects you if this one fails.
- **Schedule** and **Copies to keep:** daily suits most people. Pumice skips a backup if nothing changed, and never deletes backups you made by hand.
- **Back up workspace** saves a copy straight away.
- **Export .md** saves the open chat as readable text. **Export .json** saves it for other programs.
- **Restore a backup…** lists your backups. Pumice saves a copy of your current chats before restoring one, so you can undo it.

Moving to a new PC or upgrading from an early build? See [moving an earlier workspace](installation.md#moving-an-earlier-workspace).

## Free up your graphics card

A loaded model holds onto graphics memory, even while Pumice sits in the tray. Before playing a game or using another heavy app, select **Free GPU** at the top. Loading the model again takes a moment.

**Settings › System › When closing with a model loaded** decides what the X button does: **Ask every time**, **Hide to tray (keep model loaded)** or **Unload model & quit**.
