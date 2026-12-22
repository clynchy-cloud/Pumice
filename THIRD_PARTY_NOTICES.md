# Third-party notices

The GNU Affero General Public License v3.0 in LICENSE covers original Pumice work. Third-party components retain their own terms. Pumice is an independent client. Engine and model names identify compatibility only.

## Application artwork

The project uses the supplied Pumice stone mark (pumice.png), squircle icons and installer artwork (src-tauri/icons), and inline controls and contours (src/art.ts). The Windows ICO includes dedicated small frames. Preserve the original ICO when regenerating other icon sizes. No third-party icon pack is required.

## Fonts

Binaries include Inter, Space Grotesk, Outfit, Bricolage Grotesque, Newsreader and JetBrains Mono under the SIL Open Font License 1.1. Their notices are in the license inventory.

## Software components

See [the license inventory](src-tauri/THIRD_PARTY_LICENSES.txt) in the source tree, or THIRD_PARTY_LICENSES.txt beside the executable. Keep it with binary distributions. The inventory includes the Windows Rust dependency tree, frontend runtime packages, WebView2 loader notices and installer notices. It also includes some build-time components and alternative license options.

Unmodified Mozilla Public License components include cssparser, cssparser-macros, dtoa-short, option-ext and selectors. Obtain corresponding source from the version-specific crates.io download links in the inventory. See [MPL 2.0](https://www.mozilla.org/en-US/MPL/2.0/). The distribution uses the system [WebView2 runtime](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution).

The preview includes a minified copy of [three.js](https://threejs.org) 0.187.0 and some of its add-ons, under the MIT License. Its license text is in the inventory.

Pumice can download llama.cpp, Basalt, Basalt-Ada, Basalt-Ampere and Strata from their official GitHub releases when you ask it to. Each is under the MIT License and belongs to its authors. License files in those downloads stay in the engine folder, and Pumice links to each license on GitHub.

Pumice can also download a voice model when you ask it to: the [whisper.cpp](https://github.com/ggml-org/whisper.cpp) runner (MIT License) and NVIDIA's [Parakeet TDT 0.6B v3](https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3) model, converted by [ggml-org](https://huggingface.co/ggml-org/parakeet-GGUF) (CC BY 4.0).

No weights, inference engines, GPU runtime packages or development kits are distributed. Obtain these separately under their respective terms. Recheck the inventory when dependencies or installer tools change.
