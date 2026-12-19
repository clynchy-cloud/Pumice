# Engine compatibility

These results come from one Windows x64 machine. Live checks of Basalt-Ada and llama.cpp were run on builds leading up to 0.1.0. Every other engine is experimental: a simulated server confirms only the listed request and response shapes.

| Engine | Connection and controls | Evidence |
| --- | --- | --- |
| Basalt-Ada | Managed .basalt weights and basalt_config.json or HTTP. Session ID, token count, Answer Now, trim and unload | Live text, PNG plus text, 131072 configured context, retained process, restart and shutdown. Live Answer Now, compaction, trim and 13,201-token prefill. |
| Basalt upstream and Ampere | Shared Basalt contract | Separate binaries unverified |
| Strata (experimental) | Launcher, data folder and launch/install profiles. Context, GPU memory and speculative telemetry when reported. No `/v1/trim`, no `/v1/answer_now`, and token counts are estimates. | Simulated launcher, chat, retention and shutdown. Real profiles unverified. |
| llama.cpp | Managed llama-server and GGUF directory, or HTTP. Properties and tokenization depend on server build | Live CUDA llama-server text, retention, reattachment and shutdown. Vision unverified. |
| LM Studio (experimental) | HTTP, usually port 1234. Native model catalog, load and instance unload | Simulated HTTP discovery, load, streamed chat and unload. Native server unverified. |
| Ollama (experimental) | HTTP, usually port 11434. Tags, model info and keep-alive controls | Simulated HTTP discovery, load, streamed chat and unload. Native server unverified. |
| OpenAI-compatible (experimental) | Model list and streamed chat completions. Server owns model lifecycle. | Simulated HTTP discovery, reasoning and final text. Unsloth, vLLM, KoboldCpp and TabbyAPI individually unverified. |

## Memory readings

Pumice reads used and total GPU memory from `/v1/status` when Basalt or Strata reports them. Otherwise it uses NVML, which covers NVIDIA GPUs only. llama.cpp on an AMD or Intel GPU shows "—". Basalt also reports KV cache capacity, shown in the VRAM tooltip. No engine reading of current KV use is available. Strata can report AMD memory, but this has not been tested on AMD hardware.

## Operating limits

Managed launchers share 127.0.0.1:8080. Select one at a time. Closing the window with a model loaded asks whether to unload it or keep Pumice in the system tray. **Quit (Keep Model Warm)** in the tray menu leaves the model resident across restart. If Pumice crashes, the engine also keeps running, because Pumice does not close it on a crash. **Free GPU** requests release and graceful shutdown of managed processes. For a verified externally launched server, unloading may leave the listener open. Stop it with its own controls before switching. If identity cannot be verified, the client refuses process control.

Endpoint mode accepts loopback HTTP or HTTPS (including remote HTTPS endpoints). Use a server root or OpenAI API base such as http://127.0.0.1:8080/v1. Supply credentials separately. Configure the actual loaded context when automatic detection is unavailable. A model's advertised maximum can exceed the active server limit.

Output budgets reserve prompt space, image allowance and template overhead. Estimated counts vary by tokenizer and vision encoder. A configured 128K window does not guarantee enough RAM or VRAM. A live 13,201-token prefill matched the pre-send count. A full 128K prefill remains unverified.
