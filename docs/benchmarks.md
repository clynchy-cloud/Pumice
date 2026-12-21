# Measurements

Everything on this page was measured on one PC. Your speed depends on the model, its quantization, context length and hardware.

| Part | Test PC |
| --- | --- |
| Operating system | Windows 10 x64 |
| Graphics card | NVIDIA GeForce RTX 4070 Ti, 12 GB |
| Processor | AMD Ryzen 7 5800X |
| RAM | 32 GB DDR4-3200 |

The NVIDIA driver version wasn't recorded for these runs.

## Generation speed

Model: Qwen4 35B (`qwen4-abliterated`), a mixture-of-experts model, on Basalt-Ada. Both tests used this prompt: *Build a vivid animated aurora over a mountain lake. One short HTML file using canvas.* Each figure is the average Pumice reports for one whole reply.

| Thinking | Recorded runs | Range | Shown in the tour |
| --- | ---: | ---: | ---: |
| Off | 10 | 164–195 tok/s | 192 tok/s |
| XHigh | 5 | 137–147 tok/s | 143 tok/s |

The model was warmed up first. The tour shows hand-picked runs. The XHigh aurora is the best looking of the five, and the others varied a lot.

Setup, so you can compare your own runs:

- Engine: Basalt-Ada v0.8.0-ada.2 (Windows CUDA 13 package), installed by Pumice.
- Model: Qwen4-35B-A3B-abliterated, NVFP4 Basalt build: `Qwen4-35B-A3B-abliterated-NVFP4.basalt`, 34.4 GB, from [SC117/Qwen4-35B-A3B-abliterated-Basalt](https://huggingface.co/SC117/Qwen4-35B-A3B-abliterated-Basalt). SHA-256 `75c5399dafda59944137ffc470882b0e9fb006957697ee32deadefb84ed36edf`.
- `basalt_config.json`: `drafter` `dflash2` with `spec` 8 (speculative decoding), `resident-experts` true, `kv` `int8`, `max-context` 131072, `vram-reserve-mib` 1664, `ram-reserve-mib` 2048.
- To reproduce: load the model in Pumice, send the prompt above with Max output at its default, and read tok/s under the chat after the reply finishes. Average several replies, since speculative decoding makes speed vary with the text.

## Other engines

Same PC. These were measured with each engine on its own, not with every model on every engine.

| Engine | Model | Speed | How it was measured |
| --- | --- | ---: | --- |
| llama.cpp b13368, CUDA | Qwen3.5 0.8B, Q4_0 (0.50 GB) | 471 tok/s | Whole model on the graphics card |
| llama.cpp b13368, CUDA | Ornith 1.5 9B heretic, a dense model, Q6_K (7.36 GB) | 53.5 tok/s | Whole model on the graphics card |
| llama.cpp b13368, CUDA | Same 9B, 24 / 12 / 0 of its layers on the card | 17.1 / 8.74 / 5.78 tok/s | The rest ran on a Ryzen 7 5800X and DDR4-3200 |
| llama.cpp, CUDA, through Pumice | Qwen3 0.6B, Q8_0 (0.64 GB) | 312–340 tok/s | AI-assisted release-candidate testing |
| Basalt-Ada v0.8.0-ada.2, through Pumice | Qwen4 35B-A3B abliterated, NVFP4 (34.4 GB) | 164–195 tok/s | 10 replies with thinking off. [Details above](#generation-speed) |
| Strata | Qwen4 35B-A3B, IQ3_XXS (15.05 GB) | 171.5 tok/s median, middle half 160–182 | Strata on its own, not through Pumice: 985 replies of 150+ tokens from Strata's logs, at many context lengths |

**Why speed drops when a model doesn't fit.** To write each token, the engine reads through almost the whole model. Graphics card memory is very fast, so a model that fits entirely on the card is quick. Normal RAM is much slower, so the more of the model that has to sit in RAM, the slower every token gets. The 9B model shows this: 53.5 tok/s with all of it on the card, 5.78 with none of it. Mixture-of-experts models are the exception: they read only a small part of themselves per token, which is why the 35B models above are so fast.

```mermaid
xychart-beta
    title "Ornith 1.5 9B Q6_K on llama.cpp CUDA"
    x-axis "Layers on the graphics card" ["All", "24", "12", "0"]
    y-axis "Tokens per second" 0 --> 60
    bar [53.5, 17.1, 8.74, 5.78]
```

**Don't use this table to compare engines.** Each row uses a different model file, and a smaller file is faster on any engine. A fair comparison runs the same file on each engine.

## Speed estimates

These are not measurements. They're what Pumice shows in **Discover** before you download a model.

Pumice estimates how many tokens per second your PC can generate before you download a model. It uses your graphics card, RAM speed, model size and how much of the model fits in VRAM. For mixture-of-experts models, it also accounts for how much of the model is active at once. These estimates are based on real measurements from one PC, so actual speeds may vary.

The estimates aim to be within 10–15 tok/s for llama.cpp, Basalt and Strata on NVIDIA cards. They have only been checked against this one PC, and very small models miss that target: Pumice estimates about 410 tok/s for Qwen3 0.6B Q8_0, which measured 312–340. Under about 1 GB, fixed costs per token matter more than the formula allows. Basalt and Strata are each calibrated on one model, and Strata's figure comes from Strata running on its own: Pumice's Strata connection is still tested only against a simulated server. llama.cpp mixture-of-experts estimates have not been measured. AMD and Intel cards show no estimate, because Pumice can't read their memory bandwidth.

## Long prompts

The [two pages](../README.md#what-a-local-model-can-build) in the README used the same model, engine and PC, with Agent off, Max output set to 120,000 tokens, and skills turned on in Pumice, such as caveman, ponytail and other coding helpers. Thinking counts toward that limit. The prompts ask for an ES module that imports `three`, which Pumice serves to the preview from its own copy.

| Prompt | Thinking | Time | Speed |
| --- | --- | ---: | ---: |
| Event Horizon, a black hole: [prompt](prompts/event-horizon.txt), [page](prompts/event-horizon.html) | XHigh | 365 s | 143 tok/s |
| Abyssal Bloom, a jellyfish: [prompt](prompts/abyssal-bloom.txt), [page](prompts/abyssal-bloom.html) | XHigh | 424 s | 125 tok/s |

The jellyfish took several attempts. Long generations can need a retry.

The black hole and jellyfish recordings play at normal speed and start from the saved reply, so they don't show it being written. Cursors were added afterwards.

## The README tour

The tour was recorded from the running app. Every answer, speed and VRAM reading in it is real. The edit changed these things:

- Sections played at 1.2x or faster show their speed in the corner.
- Parts of the code generation are cut, and some frames are held so you can read them.
- The cursor, zooms and captions were added afterwards.
- The documents and website are samples.

## Package sizes

Decimal MB, for v0.1.0. They exclude the WebView2 runtime, engines and models. Chats, indexes and browser cache grow separately.

| File | Size |
| --- | ---: |
| Installer | 4.10 MB |
| Portable ZIP | 3.79 MB |
| Extracted portable folder | 8.44 MB |
| `pumice.exe` alone | 7.76 MB |

## Idle memory

**About 119 MB** with the window open, no chats and no model loaded. This is the private working set (the figure Task Manager shows) of Pumice and its six WebView2 processes combined. Each launch is the median of five samples, one second apart, starting ten seconds after launch. Two launches of the v0.1.0 portable build measured 122 MB and 115 MB. Active chats, previews and loaded models use more.
