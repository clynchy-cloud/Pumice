# Measurements

Everything here was measured on one PC: Windows 10 x64, a 12 GB RTX 4070 Ti and 32 GB of DDR4 RAM. Your speed depends on the model, its quantization, context length and hardware.

## Generation speed

Model: Qwen4 35B (`qwen4-abliterated`), a mixture-of-experts model, on Basalt-Ada. Both tests used this prompt: *Build a vivid animated aurora over a mountain lake. One short HTML file using canvas.* Each figure is the average Pumice reports for one whole reply.

| Thinking | Recorded runs | Range | Shown in the tour |
| --- | ---: | ---: | ---: |
| Off | 10 | 164–195 tok/s | 192 tok/s |
| XHigh | 5 | 137–147 tok/s | 143 tok/s |

The model was warmed up first. The tour shows hand-picked runs. The XHigh aurora is the best looking of the five, and the others varied a lot. Other engines were not benchmarked.

## Long prompts

The [three pages](../README.md#what-a-local-model-can-build) in the README used the same model, engine and PC, with Agent off, Max output set to 120,000 tokens, and skills turned on in Pumice, such as ponytail and caveman. Thinking counts toward that limit. The prompts ask for an ES module that imports `three`, which Pumice serves to the preview from its own copy. Each prompt is in [docs/prompts](prompts/).

| Prompt | Thinking | Attempt | Time | Speed | Result |
| --- | --- | ---: | ---: | ---: | --- |
| Event Horizon (black hole) | XHigh | 1 | 365 s | 143 tok/s | Works, **shown**. Sits right of center, disk partly cropped |
| Abyssal Bloom (jellyfish) | XHigh | 1 | 302 s | 146 tok/s | Works, but washed out and grainy. Earlier prompt with brighter lighting |
| Abyssal Bloom (jellyfish) | XHigh | 2 | 368 s | 132 tok/s | Crashed on start: a variable used before it was declared |
| Abyssal Bloom (jellyfish) | XHigh | 3 | 94 s | 137 tok/s | Empty reply: the model stopped while still thinking |
| Abyssal Bloom (jellyfish) | XHigh | 4 | 424 s | 125 tok/s | Works, **shown** |
| Rainfall (city) | High | 1 | 488 s | 135 tok/s | Works, **shown**. Pale gold rather than neon, takes about 10 s to start |
| Lantern Night (lake) | High | 1 | 116 s | 134 tok/s | Empty reply: the model stopped while still thinking |
| Lantern Night (lake) | High | 2 | 581 s | 134 tok/s | Runs, but blown out to almost pure white |

Before Three.js was built in, 3 of 15 long runs of similar pages in raw WebGL worked without edits. Many failed on shader compile errors or broken render passes, which is why these prompts use Three.js.

The black hole and jellyfish recordings play at normal speed and start from the saved reply, so they don't show it being written. The city recording starts with the page already open, because it takes about 10 seconds to build its scene. Cursors were added afterwards.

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

**About 119 MB** with the window open, no chats and no model loaded. This is the private memory of Pumice and its six WebView2 processes combined. It is the median of five samples, one second apart, starting ten seconds after launch. A second launch measured 118 MB. Active chats, previews and loaded models use more.
