<p align="center">
  <img src="pumice.png" width="96" height="96" alt="">
</p>

<h1 align="center">Pumice</h1>

<p align="center"><strong>Run AI on your own Windows PC, from first chat to full control.</strong></p>

<p align="center">Install an engine in one click, see which models fit your graphics card and start chatting.<br>
When you want more, the tuning, tools and raw numbers are one click away.</p>

<p align="center">
  <a href="https://github.com/clynchy-cloud/Pumice/releases/latest"><img src="docs/media/download.svg" width="270" height="56" alt="Download for Windows"></a>
</p>

<p align="center">Windows x64 · about 4 MB app, plus an engine and a model · free and open source (AGPL-3.0)<br>
<a href="#quick-start">Quick start</a> · <a href="#what-your-pc-can-run">Hardware</a> · <a href="#engines">Engines</a> · <a href="docs/installation.md">Install guide</a> · <a href="docs/installation.md#troubleshooting">Troubleshooting</a></p>

![A tour of the Pumice window: finding a model that fits the GPU, loading Qwen4 35B, streaming code, previewing an animated aurora, answering from documents with citations, approving a file edit, choosing an engine, changing themes and freeing VRAM.](docs/media/tour.webp)

<p align="center"><sub>Recorded from the running app with Qwen4 35B on a 12 GB RTX 4070 Ti and 32 GB of DDR4 RAM. <a href="docs/benchmarks.md">How it was recorded and measured</a></sub></p>

## Why Pumice

**If you're new to local AI**

- Install an engine with one click. Pumice picks one that suits your graphics card.
- See an estimated speed, such as **~50 tok/s**, on each model before you download it, plus **Part in RAM** when it will not fit on your graphics card alone.
- Hover over settings for plain-English explanations.

**If you already run local models**

- Connect to llama.cpp, LM Studio, Ollama or any OpenAI-compatible server.
- Set context size, KV cache precision (Q8, Q5 or Q4), GPU layers and MoE offload for each llama.cpp model. Pumice remembers them.
- Give the model files, commands and MCP tools. Changes wait for your approval unless you choose **Full access**.
- Preview HTML pages in a sandbox with no network access. Three.js and its common add-ons are built in, so 3D pages that import `three` run offline.
- Read tok/s, time to first token, context use, VRAM and RAM as you chat.

**For everyone**

- Chats stay on your PC. There is no account, and Pumice itself sends no telemetry. Windows' WebView2 runtime may still contact Microsoft.
- **Free GPU** unloads the model in one click, so you get your VRAM back for games or rendering.
- A 4 MB app that stays out of the way: your RAM and VRAM go to the model, not the app. The engine and model are separate downloads, from a few hundred MB to many GB.

## Quick start

1. **Get Pumice.** Download the installer or portable ZIP from [Releases](https://github.com/clynchy-cloud/Pumice/releases/latest). The app is unsigned, so Windows SmartScreen may say "Windows protected your PC". [Check your download](docs/installation.md#verify-your-download), then choose **More info**, then **Run anyway**.
2. **Install an engine.** Open Pumice and install the one it recommends. Already running a server? Choose **Settings › Engine › Detect local servers**.
3. **Pick a model and chat.** Open **Select model › Discover models**, choose **Suggested**, then download the file marked **Recommended**. Select it, wait for it to load and say hello.

Models are large, often 5 GB or more, so the first download takes a while. Upgrading from an early build? [Move your chats first](docs/installation.md#moving-an-earlier-workspace).

## What your PC can run

Find your graphics card's memory (VRAM), then look for a model around this size. Not sure what you have? Task Manager shows it under **Performance › GPU** as dedicated GPU memory.

| Graphics card memory | For example | Largest model to start with | Download |
| --- | --- | --- | ---: |
| None, 16 GB RAM | Integrated graphics | 4B | about 2.5 GB |
| 8 GB | RTX 4060, RTX 3070 | 9B | about 5.5 GB |
| 12 GB | RTX 4070, RTX 3060 12 GB, RX 7700 XT | 14B | about 8.5 GB |
| 16 GB | RTX 4080, RTX 5070 Ti, RX 7800 XT | 24B | about 14.5 GB |
| 24 GB | RTX 4090, RTX 3090, RX 7900 XTX | 32B | about 19.5 GB |

**B** means billions of parameters. A bigger model is usually smarter, but slower. The sizes are for `Q4_K_M` files, a common 4-bit version that keeps most of the quality.

These are starting points. Leave room for context, the engine's own memory and other apps using the graphics card. Long conversations may need a smaller model.

**Can 12 GB run a 35B model?** Yes, with 32 GB of RAM and a mixture-of-experts (MoE) model of about 21 GB. An MoE model uses only part of itself for each token (a word or part of one), so it can stay usable even when some of it sits in normal RAM. How fast depends a lot on the engine. On an RTX 4070 Ti with 32 GB of DDR4, Qwen4 35B ran at [164–195 tokens per second on Basalt-Ada and a median of 171.5 on Strata run on its own](docs/benchmarks.md). Both keep the active parts on the graphics card. A plain llama.cpp setup that puts whole layers in RAM will be much slower. The other rows are estimates.

Discover reads your card's memory and marks what fits. If it says **Fit unknown**, use the table.

### Have an AMD or Intel card? We need your help

Pumice has only been tested on an NVIDIA card, because that's the only one we have. On AMD and Intel, it should run models through llama.cpp's Vulkan build and work out what fits from the memory size Windows reports. Nobody has confirmed either yet.

If you try it, please [tell us how it went](https://github.com/clynchy-cloud/Pumice/issues/new?template=amd-intel.md). "It just worked" is useful too.

## What a local model can build

Qwen4 35B wrote these two pages on a 12 GB RTX 4070 Ti and 32 GB of DDR4 RAM. Each came from one long prompt, with skills turned on in Pumice, such as caveman, ponytail and other coding helpers. Each page uses the copy of Three.js that comes with Pumice, so it runs in the preview with no internet.

**Event Horizon**: a black hole that bends light around itself, with real readouts for its size, time dilation and orbit. About 6 minutes at 143 tok/s with XHigh thinking.

![Scrolling from the long prompt to the code, then opening the black hole and orbiting it](docs/media/blackhole.webp)

**Abyssal Bloom**: bioluminescent jellyfish with pulsing bells and trailing tentacles in deep water. About 7 minutes at 125 tok/s with XHigh thinking.

![Scrolling from the prompt to the code, then opening the jellyfish scene and orbiting it](docs/media/abyss.webp)

## See it working

| Find a model that fits | Approve every file change |
| :---: | :---: |
| [![Discover lists models with a speed estimate for this PC and marks the recommended file](docs/media/discover.webp)](docs/media/discover.webp) | [![Pumice shows the exact edit to style.css and waits for Deny or Approve](docs/media/approve.webp)](docs/media/approve.webp) |
| **Ask your own documents** | **Switch engines** |
| [![A citation opens the source passage from camera-settings.md](docs/media/citation.webp)](docs/media/citation.webp) | [![Engine settings recommend llama.cpp for an RTX 4070 Ti and list its CUDA, Vulkan and CPU downloads](docs/media/engines.webp)](docs/media/engines.webp) |

There's more in [Using Pumice](docs/guide.md): chat branches, Quick Chat, the file agent, skills and plugins.

## Engines

An engine is the program that runs the model. You can install the first four from inside Pumice in one click, and Pumice starts Strata's own installer for you.

It can also connect to LM Studio and Ollama. Any other engine needs an OpenAI-compatible API, which many local engines offer. You can chat through it, but you load and tune models in that engine's own app. Without that API, it won't connect.

| Engine | Good for | Tested with Pumice |
| --- | --- | --- |
| [llama.cpp](https://github.com/ggml-org/llama.cpp) | Most PCs and GGUF models | **Yes**, on NVIDIA |
| [Basalt-Ada](https://github.com/KurrynDev13/Basalt-Ada) | RTX 40-series | **Yes** |
| [Basalt](https://github.com/jesdga95/basalt) | RTX 50-series | Install only |
| [Basalt-Ampere](https://github.com/dunkman/Basalt-Ampere) | RTX 30-series | Install only |
| [Strata](https://github.com/Niko1221/Strata) | Existing Strata users | Simulated server |
| LM Studio, Ollama | Servers you already run | Simulated server |
| Other OpenAI-compatible servers | Custom setups | Simulated server |

The Basalt engines use their own `.basalt` model files, not GGUF. [Full test results and limits](docs/engines.md) · [Tell us what works for you](https://github.com/clynchy-cloud/Pumice/issues/new?template=compatibility.md)

## Privacy

**Your chats and documents stay in a [folder on your PC](docs/installation.md#data-and-upgrades).** Pumice has no account, telemetry or cloud service of its own.

It contacts GitHub to list and install engines and add-ons, and Hugging Face when you search for models. Some engines also link to NVIDIA or Microsoft downloads. Web tools and automatic update checks are off until you enable them. v0.1.0 has no update feed yet, so check GitHub Releases for new versions. If you connect to a server on another machine, that server receives what you send it.

**The agent starts off.** Writing files, deleting files, running commands and using MCP tools each ask first, unless you choose **Full access** and set that tool to **Always allow**. Approved commands run with your Windows permissions and can reach outside the chosen folder, so read them before you approve. [Security details](SECURITY.md)

<details>
<summary><strong>Download sizes and memory use</strong></summary>

| Windows x64 · v0.1.0 | Size |
| --- | ---: |
| Installer | 4.10 MB |
| Portable ZIP | 3.79 MB |
| `pumice.exe` alone | 7.76 MB |

With the window open and no model loaded, Pumice used about 119 MB of RAM. That includes the WebView2 processes that draw the window. Engines and models use their own memory, and the WebView2 runtime is not part of the download. [How these were measured](docs/benchmarks.md)

</details>

<details>
<summary><strong>Known limits in v0.1.0</strong></summary>

- Windows builds are unsigned, so SmartScreen may warn you.
- Live VRAM use shows "—" for llama.cpp on AMD and Intel cards.
- MCP support is early. Each call starts the server again.
- If Pumice crashes, the engine keeps running. Reopen Pumice and select **Free GPU**.

[Release notes](docs/releases/v0.1.0.md)

</details>

## Build from source

You need Windows x64, Node.js 24, stable Rust (MSVC), Visual Studio C++ x64 build tools, a Windows SDK and WebView2.

```powershell
git clone https://github.com/clynchy-cloud/Pumice.git
cd Pumice
npm.cmd ci
npm.cmd test
.\build.cmd test
.\build.cmd installer
.\scripts\package.ps1
```

[How it works, build options and signed releases](docs/development.md) · [Contributing](CONTRIBUTING.md)

## Acknowledgements

Pumice depends on the people behind [llama.cpp](https://github.com/ggml-org/llama.cpp), the Basalt engines, [Strata](https://github.com/Niko1221/Strata) and [Tauri](https://tauri.app).

It was built with help from three AI assistants: ChatGPT, Gemini and Claude.

Copyright (C) 2026 Pumice contributors. Pumice is free software under the [GNU Affero General Public License v3.0](LICENSE): you can use, change and share it, but if you distribute it or a changed version, or run a changed version for others over a network, you must share its source code under the same license. See [third-party notices](THIRD_PARTY_NOTICES.md), the [changelog](CHANGELOG.md), or [report an issue](https://github.com/clynchy-cloud/Pumice/issues).
