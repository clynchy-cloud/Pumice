# Measurements

Everything here was measured on one PC: Windows 10 x64, a 12 GB RTX 4070 Ti and 32 GB of DDR4 RAM. Your speed depends on the model, its quantization, context length and hardware.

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
| llama.cpp b13368, CUDA | 9B dense, Q6_K (7.35 GB) | 53.5 tok/s | Whole model on the graphics card |
| llama.cpp b13368, CUDA | Same 9B, 24 / 12 / 0 of its layers on the card | 17.1 / 8.74 / 5.78 tok/s | The rest ran on a Ryzen 7 5800X and DDR4-3200 |
| llama.cpp, CUDA, through Pumice | Qwen3 0.6B, Q8_0 (0.64 GB) | 312–340 tok/s | AI-assisted release-candidate testing |
| Strata | Qwen4 35B-A3B, IQ3_XXS (15.05 GB) | 171.5 tok/s median, middle half 160–182 | Strata on its own, not through Pumice: 985 replies of 150+ tokens from Strata's logs, at many context lengths |

For a model that fits on the card, llama.cpp speed tracks file size: the card reads the whole model once per generated token. Once layers spill into RAM, RAM speed sets the pace, which is why the 9B drops from 53.5 to 5.78 tok/s.

## Speed estimates

Pumice shows an estimated speed for each model in Discover and the model picker. It is calibrated on the measurements above: the card reads weights at about 82% of its rated memory bandwidth, each generated token adds about 0.9 ms, and RAM delivers about 82% of its rated speed. Pumice reads your card's bandwidth from the NVIDIA driver and your RAM's rated speed from the PC's firmware tables. Mixture-of-experts models count only the share named in the file, such as 3 of 35 billion for `35B-A3B`.

The estimates aim to be within 10–15 tok/s for llama.cpp, Basalt and Strata on NVIDIA cards. They have only been checked against this one PC, and very small models miss that target: Pumice estimates about 410 tok/s for Qwen3 0.6B Q8_0, which measured 312–340. Under about 1 GB, fixed costs per token matter more than the formula allows. Basalt and Strata are each calibrated on one model, and Strata's figure comes from Strata running on its own: Pumice's Strata connection is still tested only against a simulated server. and llama.cpp mixture-of-experts estimates have not been measured. AMD and Intel cards show no estimate, because Pumice can't read their memory bandwidth.

## Long prompts

The [two pages](../README.md#what-a-local-model-can-build) in the README used the same model, engine and PC, with Agent off, Max output set to 120,000 tokens, and skills turned on in Pumice, such as caveman, ponytail and other coding helpers. Thinking counts toward that limit. The prompts ask for an ES module that imports `three`, which Pumice serves to the preview from its own copy.

| Prompt | Thinking | Attempt | Time | Speed | Result |
| --- | --- | ---: | ---: | ---: | --- |
| Event Horizon (black hole) | XHigh | 1 | 365 s | 143 tok/s | Works, **shown**. Sits right of center, disk partly cropped |
| Abyssal Bloom (jellyfish) | XHigh | 1 | 302 s | 146 tok/s | Works, but washed out and grainy. Earlier prompt with brighter lighting |
| Abyssal Bloom (jellyfish) | XHigh | 2 | 368 s | 132 tok/s | Crashed on start: a variable used before it was declared |
| Abyssal Bloom (jellyfish) | XHigh | 3 | 94 s | 137 tok/s | Empty reply: the model stopped while still thinking |
| Abyssal Bloom (jellyfish) | XHigh | 4 | 424 s | 125 tok/s | Works, **shown** |
| Rainfall (city) | High | 1 | 488 s | 135 tok/s | Works. Pale gold rather than neon, takes about 10 s to start |
| Lantern Night (lake) | High | 1 | 116 s | 134 tok/s | Empty reply: the model stopped while still thinking |
| Lantern Night (lake) | High | 2 | 581 s | 134 tok/s | Runs, but blown out to almost pure white |

Before Three.js was built in, 3 of 15 long runs of similar pages in raw WebGL worked without edits. Many failed on shader compile errors or broken render passes, which is why these prompts use Three.js.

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
| Installer | 4.09 MB |
| Portable ZIP | 3.71 MB |
| Extracted portable folder | 8.40 MB |
| `pumice.exe` alone | 7.74 MB |

## Idle memory

**About 119 MB** with the window open, no chats and no model loaded. This is the private working set (the figure Task Manager shows) of Pumice and its six WebView2 processes combined. Each launch is the median of five samples, one second apart, starting ten seconds after launch. Two launches of the v0.1.0 portable build measured 122 MB and 115 MB. Active chats, previews and loaded models use more.
