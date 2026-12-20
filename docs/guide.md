# Using Pumice

New here? Start with the [quick start](../README.md#quick-start). This page covers everyday tasks, then add-ons.

## Common tasks

| Task | Where to start |
| --- | --- |
| Try two answers to the same question | Select **Branch** under a message. Search chats with **Ctrl+K** or start a new one with **Ctrl+N**. |
| Ask something without leaving another app | Press **Ctrl+Alt+C** for Quick Chat, a small window that stays on top. |
| Keep a long conversation useful | Pin turns that must survive compaction. Review and edit the summary after compacting. |
| Ask questions about a project | In **Memory & KB**, index documents or code, attach the project to a chat and open citations to inspect sources. |
| Change a file | With the read-only lock off, review each proposed write. Check the tool card and the verified file paths. |
| Tune inference | Open **Settings › Generation** for sampling. For managed GGUF models, **Settings › Engine › Advanced llama.cpp tuning** saves overrides per model. |
| Release GPU memory | Select **Free GPU**. Keeping the app in the tray leaves the model loaded. |

![Sampling controls docked beside the active chat](media/generation.png)

## Let the agent work on files

Choose a project folder and turn **Agent on**. For a first task, enable the read-only lock in **Tools & MCP › Perms**. Ask about a file and expand **Output** on the tool card to see what the model read.

![Qwen4 reads colors.css under the read-only lock and returns five color names and suggested uses](media/agent.png)

## Install a skill or plugin from GitHub

In **Skills & plugins**, paste a public HTTPS link to a named .md skill or .json plugin and select **Install**. GitHub blob links are converted to raw file links. Direct raw GitHub and raw Gist file links also work. Use the full filename, including the extension. The downloader ignores query strings and fragments, refuses redirects and limits files to 256 KiB.

Check the raw source URL, metadata and complete text before confirming. Confirmation enables the reviewed copy immediately. A matching extension ID replaces the existing item. Enabled instructions can influence subsequent chat and tool requests. Cancel to discard the download. Local file installation remains available.

## Optional hybrid search

Open **Memory & KB → Projects & KB → Dense embeddings**. Enter an OpenAI-compatible base URL such as `http://127.0.0.1:11434/v1` or `http://127.0.0.1:1234/v1`, plus the exact embedding model served there. Use **Test embedding endpoint** to send a fixed test string without saving. Enable hybrid search and save. Select **Re-index project** for existing documents.

This setting applies to all projects. When enabled, the endpoint receives indexed text and search queries, including prompts used for project retrieval. API keys are stored separately from chat credentials in Windows Credential Manager. No embedding weights or GPU runtime are included. Use a CPU-only endpoint to avoid extra VRAM usage on the server.

Rust requests up to 16 chunks at a time with a 10-second timeout per request. Search combines the top 60 lexical/hash and dense cosine matches using reciprocal rank fusion (k = 60). Citation percentages reflect the stronger matching similarity, not a probability. If a request fails or vectors are incomplete or incompatible, search uses CPU results. Re-index after changing the endpoint, model or dimension, or after an offline import. Re-indexing uses stored text and leaves the previous index intact if an embedding batch fails. Disabling the feature stops new embedding requests and keeps stored vectors.
