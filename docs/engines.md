# Engine compatibility

These results describe one Windows x64 beta validation environment. A passing fixture verifies the listed request and response shapes only.

| Engine | Connection and controls | Evidence |
| --- | --- | --- |
| Basalt-Ada | Managed .basalt weights and basalt_config.json or HTTP. Session ID, token count, Answer Now, trim and unload | Live text, PNG plus text, 131072 configured context, retained process, restart and shutdown. Live Answer Now, compaction, trim and 13,201-token prefill. |
| Basalt upstream and Ampere | Shared Basalt contract | Separate binaries unverified |
| Strata | Launcher, data folder and launch/install profiles. Context and speculative telemetry when reported | Simulated launcher, chat, retention and shutdown. Real profiles unverified. |
| llama.cpp | Managed llama-server and GGUF directory, or HTTP. Properties and tokenization depend on server build | Live CUDA llama-server text, retention, reattachment and shutdown. Vision unverified. |
| LM Studio | HTTP, usually port 1234. Native model catalog, load and instance unload | Simulated HTTP discovery, load, streamed chat and unload. Native server unverified. |
| Ollama | HTTP, usually port 11434. Tags, model info and keep-alive controls | Simulated HTTP discovery, load, streamed chat and unload. Native server unverified. |
| OpenAI-compatible | Model list and streamed chat completions. Server owns model lifecycle. | Simulated HTTP discovery, reasoning and final text. Unsloth, vLLM, KoboldCpp and TabbyAPI individually unverified. |

## Operating limits

Managed launchers share 127.0.0.1:8080. Select one at a time. **Keep running** leaves the model resident across restart. If Pumice crashes, the engine also keeps running, because Pumice does not close it on a crash. **Unload** requests release and graceful shutdown of managed processes. For a verified externally launched server, unloading may leave the listener open. Stop it with its own controls before switching. If identity cannot be verified, the client refuses process control.

Endpoint mode accepts loopback HTTP or HTTPS (including remote HTTPS endpoints). Use a server root or OpenAI API base such as http://127.0.0.1:8080/v1. Supply credentials separately. Configure the actual loaded context when automatic detection is unavailable. A model's advertised maximum can exceed the active server limit.

Output budgets reserve prompt space, image allowance and template overhead. Estimated counts vary by tokenizer and vision encoder. A configured 128K window does not guarantee enough RAM or VRAM. A live 13,201-token prefill matched the pre-send count. A full 128K prefill remains unverified.
