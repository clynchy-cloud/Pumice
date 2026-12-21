# Engine compatibility

These results come from one Windows x64 machine. Live checks of Basalt-Ada and llama.cpp were run on builds leading up to 0.1.0. Every other engine is experimental: a simulated server confirms only the listed request and response shapes.

| Engine | Connection and controls | Evidence |
| --- | --- | --- |
| Basalt-Ada | Managed .basalt weights and basalt_config.json or HTTP. Session ID, token count, Answer Now, trim and unload | Live text, PNG plus text, approved edits and file creation with disk readback, 131072 configured context, retained process, restart and shutdown. Live Answer Now, compaction, trim and 13,201-token prefill. |
| Basalt upstream and Ampere | Shared Basalt contract | Separate binaries unverified |
| Strata (experimental) | Launcher, data folder and launch/install profiles. Context, GPU memory and speculative telemetry when reported. No `/v1/trim`, no `/v1/answer_now`, and token counts are estimates. | Simulated launcher, chat, retention and shutdown. Real profiles unverified. |
| llama.cpp | Managed llama-server and GGUF directory, or HTTP. Properties and tokenization depend on server build | Live CUDA llama-server text, retention, reattachment and shutdown. Release-candidate tests also covered one-click CUDA install with cancel and retry, Stop, approved and denied agent file writes, and the error for a corrupt model file. Vision unverified. |
| LM Studio (experimental) | HTTP, usually port 1234. Native model catalog, load and instance unload | Simulated HTTP discovery, load, streamed chat and unload. Native server unverified. |
| Ollama (experimental) | HTTP, usually port 11434. Tags, model info and keep-alive controls | Simulated HTTP discovery, load, streamed chat and unload. Native server unverified. |
| OpenAI-compatible (experimental) | Model list and streamed chat completions. Server owns model lifecycle. | Simulated HTTP discovery, reasoning and final text. Unsloth, vLLM, KoboldCpp and TabbyAPI individually unverified. |

## One-click install

| Engine | Offered build | Checked on an RTX 40-series PC |
| --- | --- | --- |
| llama.cpp | CUDA, Vulkan, ROCm (AMD cards only) or CPU for Windows x64. The CUDA build also downloads the matching `cudart` package. | CUDA and Vulkan downloaded, verified, unpacked and started. ROCm not tested |
| Basalt-Ada | Windows CUDA 13 package | Downloaded, verified and unpacked. `basalt doctor` ran. |
| Basalt-Ampere | Windows CUDA 13 package | v0.7.2-ampere.1 downloaded, verified and unpacked, and the checklist named the missing parts. The engine was not started, because it needs the CUDA 13 math library. |
| Basalt | Windows CUDA 13 package | Downloaded, verified and unpacked. `basalt doctor` correctly refused the card. |
| Strata | Official setup program | Release found and its checksum matched. The setup program was not run. |

For llama.cpp, Pumice recommends the CUDA build on RTX 20-series and newer NVIDIA cards when the driver supports it, and Vulkan on older NVIDIA cards, AMD cards and Intel Arc. AMD cards can also pick the ROCm build, which is often faster on RX 7000 and 9000 cards but supports fewer cards. Other PCs, including integrated Intel graphics, get the CPU build. Pumice also suggests a second engine: Basalt for RTX 50-series cards, Basalt-Ada for RTX 40-series, Basalt-Ampere for RTX 30-series and RTX A-series, and Strata for RTX 20-series, AMD and Intel Arc cards.

Basalt-Ampere v0.7.2-ampere.1 has no `basalt doctor`, so Pumice checks the card, driver, cuBLAS files and Python packages itself. Without cuBLAS Windows cannot start that build, so Pumice installs it after the SHA-256 check and skips the start check until cuBLAS is found. Choose packs without hardware FP8 (`hc_fp8` or `mxfp8`), which need an RTX 40- or 50-series card.

llama.cpp keeps its Windows files in a build release that the latest release points to. Pumice follows that pointer, so the engine list shows the main version number.

An install is unpacked into a temporary folder and replaces the old version only after the engine starts, apart from the Basalt-Ampere case above. Cancelling or failing leaves the old version in place. **Uninstall** deletes the managed copy. Remove Strata through Windows Settings, because its own installer manages it.

## Model settings

In **Settings › Engine › Model settings**, choose a model and change as many settings as you like. Then select **Save connection**, and unload and reload the model to apply them. Each setting starts on **Recommended**, which leaves the choice to the engine. Pick a preset or type any value in **Custom**. Use **Reset model settings** to put everything back on Recommended. Every engine Pumice can install has settings here.

### llama.cpp

 Pumice launches managed llama.cpp with one slot and a default context of 16,384 tokens unless configured otherwise.

| Setting | What to try |
| --- | --- |
| MTP draft tokens | Leave blank unless the model includes multi-token prediction weights. Start with 3 on supported builds. Separate draft files are unsupported here. |
| MoE expert placement | Move experts from the first few layers to RAM, or move all experts to the CPU. This trades speed for VRAM on mixture-of-experts models. |
| KV cache precision | Q8, Q5_1, Q5, Q4_1 and Q4, from largest to smallest. Try Q8 first. All enable Flash Attention. Reset to engine defaults if the backend rejects the combination. |
| GPU layers and CPU threads | Leave blank for automatic selection. Set GPU layers to 0 for CPU inference. |

The installed server accepted the tuning flags in a command-line check. Model-specific speedups and compatibility remain unverified. For other launch flags, start your own server and connect over HTTP.

### Basalt, Basalt-Ada, Basalt-Ampere and Strata

These engines keep their settings in their own files: `basalt_config.json` in the Basalt model folder, and a launch profile per model for Strata. Pumice never edits those files. When it starts a model with custom settings, it writes a copy with your settings applied (`selected-basalt.json` or `selected-strata.json` in the data folder) and starts the engine from that copy.

| Setting | Basalt | Strata | What it does |
| --- | --- | --- | --- |
| Context tokens | `max-context` | `--max-context` | The longest conversation the model can hold. |
| KV cache | `kv` | `--kv` | `int8`, `nvfp4`, `k8v4`, `k8v5`, `fp16` or `fp8`. Each model accepts only some of these. If loading fails, check the engine log. Basalt names the types the model accepts. |
| Draft tokens per step | `spec` | `--spec` | How many drafted tokens are checked at once. 0 or 1 turns drafting off. |
| Drafter | `drafter` | none | `mtp`, `dflash2` or `dmtp`, for packs that include them. |
| VRAM to keep free | `vram-reserve-mib` | `--vram-reserve-mib` | Graphics memory left unused, in MiB. |
| RAM to keep free | `ram-reserve-mib` (MiB) | `--ram-keep-gib` (GiB) | System memory left for the rest of the PC. |

Basalt-Ada's `basalt config check` accepted a config with every setting applied, and Strata's `serve --plan` showed a changed context size and KV cache type in its launch, with every other flag unchanged. Neither engine has been started with custom settings from Pumice yet, and Basalt-Ampere and upstream Basalt were not checked.

## Memory readings

Pumice reads used and total GPU memory from `/v1/status` when Basalt or Strata reports them. Otherwise it uses NVML on NVIDIA GPUs. On AMD and Intel GPUs it uses the dedicated GPU memory counter Windows keeps, the one Task Manager shows, and takes the card's total size from Windows. On a PC with more than one large GPU, that counter follows the busiest card. Basalt also reports KV cache capacity, shown in the VRAM tooltip. No engine reading of current KV use is available. Strata can report AMD memory, but this has not been tested on AMD hardware.

## Operating limits

Managed launchers share 127.0.0.1:8080. Select one at a time. Closing the window with a model loaded asks whether to unload it or keep Pumice in the system tray. **Quit (Keep Model Warm)** in the tray menu leaves the model resident across restart. If Pumice crashes, Windows closes the engine Pumice started. An engine kept warm on purpose keeps running. **Free GPU** requests release and graceful shutdown of managed processes. For a verified externally launched server, unloading may leave the listener open. Stop it with its own controls before switching. If identity cannot be verified, the client refuses process control.

Endpoint mode accepts loopback HTTP or HTTPS (including remote HTTPS endpoints). Use a server root or OpenAI API base such as http://127.0.0.1:8080/v1. Supply credentials separately. Configure the actual loaded context when automatic detection is unavailable. A model's advertised maximum can exceed the active server limit.

Output budgets reserve prompt space, image allowance and template overhead. Estimated counts vary by tokenizer and vision encoder. A configured 128K window does not guarantee enough RAM or VRAM. A live 13,201-token prefill matched the pre-send count. A full 128K prefill remains unverified.
