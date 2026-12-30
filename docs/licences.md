# Dependency licences

Record of every direct dependency and bundled asset of calliope-gui. Licence identifiers
come from the package metadata (`cargo metadata` for crates, `src/calliope-gui/node_modules/<pkg>/package.json`
for npm packages, the font package's `LICENSE`), not from memory. Versions are the ones locked
in `Cargo.lock` / installed from `package-lock.json` when this file was written; the range is
what the manifest asks for.

`src/calliope-gui/tests/frontend.rs` (`licence_record_lists_every_direct_dependency`) fails when a direct
dependency in `Cargo.toml` or `package.json` has no row here. Add the row (with the licence
read from the package metadata) whenever you add a dependency.

**Flagged (not permissive): only `@coderline/alphatab` (MPL-2.0) among the direct dependencies and bundled assets
below.** Every other entry is MIT, Apache-2.0, ISC or OFL-1.1; no GPL, LGPL or unknown licences. MPL-2.0 is also
Calliope's own licence and that of some transitive crates (below). alphaTab is used unmodified; its source is at its
npm address, <https://www.npmjs.com/package/@coderline/alphatab>. Its licence header asks that the alphaTab logo stays
visible in drawn scores (removing, hiding, covering or cropping it needs the maintainers' permission:
<https://alphatab.net/docs/attribution>). Its sound fonts are not bundled. Where a crate is dual-licensed
("MIT OR Apache-2.0") either may be chosen. Transitive dependencies are not listed here; among them, Tauri pulls in five
MPL-2.0 crates (`cssparser`, `cssparser-macros`, `dtoa-short`, `selectors` via `tauri-utils`,
and `option-ext` via `dirs`). MPL-2.0 is file-level copyleft: it covers only those crates'
own files. It is the same licence as Calliope's own now; Calliope still uses those crates
unmodified from crates.io.

Calliope itself (all crates and the npm project) is licensed under MPL-2.0: see
`LICENSE` at the repository root and `license` in `Cargo.toml` and `package.json`.

**Third-party notices.** Every `vite build` (so every `npm run build:app`) generates
`dist/licenses/THIRD-PARTY-NOTICES.txt`, which is embedded in the binary with the rest of
`dist/`. It lists every third-party crate linked into calliope-gui (normal dependencies from
`cargo metadata`, host platform) and every npm package in the frontend bundle (plus the
packages `app.css` imports), followed by each distinct licence text once. Generator:
`src/calliope-gui/third-party-notices.ts`. A package that ships no licence file gets the
standard text of its declared licence from `src/calliope-gui/licence-templates/` (SPDX texts;
the Apache-2.0 text is `licence-templates/Apache-2.0.txt`; `LICENSE` is Calliope's own MPL-2.0 text), and the build fails if no template fits. Checked by
`tests/frontend.rs` (`dist_ships_third_party_notices_for_every_linked_crate`).

The `calliope-stems` server has its own `src/calliope-stems/THIRD-PARTY-NOTICES.txt`, committed
because the server has no frontend build: it is embedded in the binary and printed by
`calliope-stems --licenses`. Regenerate it with `npm run notices:stems` (in `src/calliope-gui`)
after changing the server's dependencies; `src/calliope-stems/tests/notices.rs` fails until
you do.

## Rust crates of calliope-gui (`src/calliope-gui/Cargo.toml`)

| Name | Kind | Range | Locked | Licence | Purpose |
|---|---|---|---|---|---|
| `tauri` | dependency | `2` | 2.12.1 | Apache-2.0 OR MIT | desktop app shell and IPC |
| `tauri-plugin-window-state` | dependency | `2` | 2.5.0 | Apache-2.0 OR MIT | remember window size and position |
| `tauri-plugin-dialog` | dependency | `2` | 2.8.1 | Apache-2.0 OR MIT | native file, folder and save dialogs |
| `serde` | dependency | `1` | 1.0.229 | MIT OR Apache-2.0 | (de)serialisation of settings and track metadata |
| `serde_json` | dependency | `1` | 1.0.151 | MIT OR Apache-2.0 | JSON files and IPC payloads |
| `uuid` | dependency | `1` | 1.27.0 | Apache-2.0 OR MIT | track ids (v7) |
| `url` | dependency | `2` | 2.5.8 | MIT OR Apache-2.0 | URL validation and normalisation for the yt-dlp download |
| `claxon` | dependency | `0.4` | 0.4.3 | Apache-2.0 | FLAC decoding of stems; stem audible-time scan in calliope-lib (app and server) |
| `flacenc` | dependency | `0.5` (no default features) | 0.5.1 | Apache-2.0 | FLAC encoding of backing tracks |
| `ebur128` | dependency | `=0.1.10` | 0.1.10 | MIT | loudness (ITU-R BS.1770-4 / EBU R128) and true peak of backing tracks |
| `cpal` | dependency | `0.18` | 0.18.2 | Apache-2.0 | audio output (ALSA on Linux) |
| `signalsmith-stretch` | dependency | `0.1.3` | 0.1.3 | MIT | time-stretch with the pitch kept (Player speed); Rust binding of the vendored Signalsmith Stretch C++ library |
| `tauri-build` | build-dependency | `2` | 2.7.1 | Apache-2.0 OR MIT | Tauri build script |
| `tempfile` | dev-dependency | `3` | 3.27.0 | MIT OR Apache-2.0 | temporary folders in tests |

`cpal` links the system `libasound` (alsa-lib, LGPL-2.1+). It is a system library, dynamically linked and not bundled with Calliope. `symphonia` (MPL-2.0) was rejected by the owner because of its MPL-2.0 licence, which is why `claxon` is used. With Calliope itself now under MPL-2.0, the owner may reconsider this; the rule stands until then.

`signalsmith-stretch` pulls in the `dasp` crates (MIT OR Apache-2.0) and, at build time only, `bindgen` (BSD-3-Clause), `clang-sys` (Apache-2.0) and `cc`. It is pinned to `=0.1.3` (the realtime no-allocation test relies on that version's behaviour). It needs `clang` (libclang) and a C++ compiler to build.

## Rust crates of other workspace members

`calliope-lib` (`src/calliope-lib/Cargo.toml`, no Tauri/GTK; shared by the GUI and the
`calliope-stems` server). It also uses `serde`, `serde_json` and `tempfile` (dev) from the table above.

| Name | Kind | Range | Locked | Licence | Purpose |
|---|---|---|---|---|---|
| `libc` | dependency (unix) | `0.2` | 0.2.190 | MIT OR Apache-2.0 | `prctl(PR_SET_PDEATHSIG)` and `kill(-pgid)` in the process runner |
| `ureq` | optional dependency (feature `client`, no TLS) | `3` | 3.4.2 | MIT OR Apache-2.0 | blocking HTTP client for the calliope-stems API |

`calliope-stems` (`src/calliope-stems/Cargo.toml`, the edge-AI server; no Tauri/GTK). It also uses
`serde`, `serde_json`, `uuid` (feature `v4` here), `libc` and `tempfile` (dev) from the tables above.

| Name | Kind | Range | Locked | Licence | Purpose |
|---|---|---|---|---|---|
| `tiny_http` | dependency | `0.12` | 0.12.0 | MIT OR Apache-2.0 | small synchronous HTTP server for the calliope-stems API |

`calliope-tabsync` (`src/calliope-tabsync/Cargo.toml`, matching a tab with a recording, linked into calliope-gui;
no Tauri/GTK). It also uses `serde` and `serde_json` (dev) from the tables above.

| Name | Kind | Range | Locked | Licence | Purpose |
|---|---|---|---|---|---|
| `realfft` | dependency | `3.5` | 3.5.1 | MIT | FFT of real input for the audio features |
| `rustfft` | dependency of `realfft` | (from `realfft`) | 6.4.1 | MIT OR Apache-2.0 | the FFT itself |

## npm packages (`src/calliope-gui/package.json`)

| Name | Kind | Range | Installed | Licence | Purpose |
|---|---|---|---|---|---|
| `@coderline/alphatab` | dependency | `^1.10.0` | 1.10.0 | MPL-2.0 | draws tablature |
| `@fontsource-variable/inter` | dependency | `^5.3.0` | 5.3.0 | OFL-1.1 | bundled Inter variable font (see below) |
| `@tauri-apps/api` | dependency | `^2.12.1` | 2.12.1 | Apache-2.0 OR MIT | frontend side of Tauri IPC |
| `@internationalized/date` | devDependency | `^3.12.4` | 3.12.4 | Apache-2.0 | date types used by bits-ui |
| `@lucide/svelte` | devDependency | `^1.52.0` | 1.52.0 | ISC | icon components (see below) |
| `@sveltejs/vite-plugin-svelte` | devDependency | `^7.3.1` | 7.3.1 | MIT | Svelte support in Vite |
| `@tailwindcss/vite` | devDependency | `^4.3.3` | 4.3.3 | MIT | Tailwind Vite plugin |
| `@tauri-apps/cli` | devDependency | `^2.12.1` | 2.12.1 | Apache-2.0 OR MIT | Tauri dev tooling |
| `@testing-library/svelte` | devDependency | `^5.4.2` | 5.4.2 | MIT | component tests |
| `@types/node` | devDependency | `^22.20.5` | 22.20.5 | MIT | Node typings |
| `bits-ui` | devDependency | `^2.19.5` | 2.19.5 | MIT | headless UI primitives under the shadcn-svelte components |
| `clsx` | devDependency | `^2.1.1` | 2.1.1 | MIT | class name helper |
| `jsdom` | devDependency | `^30.1.2` | 30.1.2 | MIT | DOM for unit tests |
| `svelte` | devDependency | `^5.57.1` | 5.57.1 | MIT | UI framework |
| `svelte-check` | devDependency | `^4.7.6` | 4.7.6 | MIT | type and template checks |
| `tailwind-merge` | devDependency | `^3.7.0` | 3.7.0 | MIT | merge Tailwind classes |
| `tailwind-variants` | devDependency | `^3.3.1` | 3.3.1 | MIT | component variants |
| `tailwindcss` | devDependency | `^4.3.3` | 4.3.3 | MIT | styling |
| `tw-animate-css` | devDependency | `^1.4.0` | 1.4.0 | MIT | animation utilities |
| `typescript` | devDependency | `^6.0.3` | 6.0.3 | Apache-2.0 | type checking |
| `vite` | devDependency | `^8.3.2` | 8.3.2 | MIT | bundler and dev server |
| `vitest` | devDependency | `^5.0.3` | 5.0.3 | MIT | unit test runner |

## Bundled assets and copied source

| Asset | Licence | Notes |
|---|---|---|
| Inter variable font, from `@fontsource-variable/inter` 5.3.0 | OFL-1.1 (SIL Open Font License 1.1) | Copyright 2016 The Inter Project Authors (https://github.com/rsms/inter). The font files are bundled into `dist/assets/`, and the licence text is copied verbatim from the font package's `LICENSE` to `dist/licenses/Inter-OFL-1.1.txt` by a small Vite plugin in `vite.config.ts` (`dist/` is embedded in the binary; `tests/frontend.rs` `dist_ships_the_inter_font_licence` checks it). The OFL permits bundling and redistribution with software; the font must not be sold on its own and the licence text travels with it (see the previous sentence). Permissive in practice, but it is a font licence, not MIT/Apache. |
| Bravura music font, from `@coderline/alphatab` 1.10.0 (`dist/font/Bravura.woff2`) | OFL-1.1 (SIL Open Font License 1.1) | Copyright 2015 Steinberg Media Technologies GmbH. Bundled into `dist/assets/`; the package's `dist/font/Bravura-OFL.txt` is copied verbatim to `dist/licenses/Bravura-OFL-1.1.txt` by the same plugin in `vite.config.ts` (`tests/frontend.rs` `dist_ships_the_bravura_font_and_licence_and_no_sound_font` checks it). |
| shadcn-svelte components (copied into `src/calliope-gui/src/ui/lib/components/ui/`: alert-dialog, button, card, dialog, input, label, popover, progress, radio-group, select, separator, switch, tabs, textarea) | MIT | Source generated by the shadcn-svelte CLI from its registry (https://shadcn-svelte.com) and edited locally. The CLI is not a dependency. |
| Lucide icons, imported from `@lucide/svelte/icons/*` | ISC | Compiled into the bundle from the `@lucide/svelte` package (copyright Lucide Icons and Contributors). |
| `Signalsmith Stretch 1.3.1 and signalsmith-linear, C++ sources vendored inside the signalsmith-stretch crate` | MIT | Copyright (c) 2022 Geraint Luff / Signalsmith Audio Ltd and (c) 2025 Signalsmith Audio; compiled into the binary; both licence texts are in THIRD-PARTY-NOTICES.txt |

## External tools (not bundled)

Calliope never links, bundles or redistributes these. It starts them as separate processes (or,
for the edge-AI server, talks to them over HTTP), so their licences do not apply to Calliope's own
code. They are installed by the owner. Licences below come from local package metadata (pacman,
`ffmpeg -version`, the Python `dist-info` of the owner's `~/edge-ai/stems` environment, read
only), not from memory, except where marked.

**Laptop (calliope-gui):**

| Tool | Used for | Licence | Notes |
|---|---|---|---|
| yt-dlp | downloading audio from a URL (Import) | Unlicense (public domain) | Stated by the upstream project; not installed on the build machine, so not checked against local metadata. The standalone PyInstaller builds of yt-dlp bundle GPL-3.0+ components, but Calliope only runs whichever `yt-dlp` the owner installed (`pacman -S yt-dlp`). |
| ffmpeg, ffprobe | metadata, audio extraction from video, FLAC conversion | GPL-3.0-only for the Arch package `ffmpeg` 2:9.0.2 (built with `--enable-gpl --enable-version3`); FFmpeg's own default is LGPL-2.1+ | **Not permissive**, but used only as a separate command-line program; no FFmpeg code or library is in Calliope. Also used for MP3 (libmp3lame, LGPL) and Ogg Vorbis (libvorbis, BSD) encoding for exports, through the user's ffmpeg; nothing bundled. |

**Server (archserver, `calliope-stems`):**

| Component | Licence | Notes |
|---|---|---|
| `audio-separator` 0.47.0 | MIT | `License: MIT` in its package metadata; it bundles the Demucs inference code (copyright Meta). |
| Demucs (inference code inside `audio_separator/separator/uvr_lib_v5/demucs`) | MIT | Upstream https://github.com/facebookresearch/demucs is MIT ("Demucs is released under the MIT license as found in the LICENSE file"). Confirmed by the owner 2026-10-07. |
| PyTorch (`torch` 2.11.0+cu128) | BSD-3-Clause | `License: BSD-3-Clause` in its package metadata (the CUDA wheels also bring NVIDIA libraries under NVIDIA's own licence, which is the owner's install). |
| `htdemucs_6s` model weights (`5c90dfd2-34c22ccb.th`) | MIT | Meta's official checkpoint (`dl.fbaipublicfiles.com/demucs/hybrid_transformer/5c90dfd2-34c22ccb.th`), released with the MIT-licensed Demucs project; the model card of the derived https://huggingface.co/adityalakhani/htdemucs-6s-guitar-ft states "The base `htdemucs_6s` weights (Meta AI) are released under MIT". Confirmed by the owner 2026-10-07. Calliope does not ship the weights. Note: that Hugging Face model is a different checkpoint (a guitar fine-tune, Apache-2.0, trained on MoisesDB under Moises.ai research terms); Calliope does not use it. |

Beat detection (optional, `--beat-tracker`) runs in its own virtualenv `~/edge-ai/beats/.venv`. Rows marked
"per PyPI" were read from the public PyPI JSON and the upstream README on 2026-10-11, not from local metadata;
confirm against the installed `dist-info` (README, "Enabling beat detection", step 7).

| Component | Licence | Notes |
|---|---|---|
| `beat-this` 1.1.0 (Beat This!, CPJKU) | MIT | Per PyPI, 2026-10-11: `License-Expression: MIT`. Upstream README (https://github.com/CPJKU/beat_this): "The code and the published model weights are released under the MIT license". |
| `final0` checkpoint (`final0.ckpt`, about 78 MB) | MIT | Downloaded once by the owner from the authors' cloud space (https://cloud.cp.jku.at/index.php/s/7ik4RrBKTS273gp); checked 2026-10-11 that the file URL answers. Same README sentence as above. Training-data note, also from the README: "some of the training files are fully copyrighted or under limited Creative Commons licenses, and it is up to the user to assess whether this may impact their use case". Accepted by the owner 2026-10-11 for personal use. Calliope does not ship the weights. |
| `torch` 2.11.0 (cu128) and `torchaudio` 2.11.0 | BSD-3-Clause; BSD | Per PyPI, 2026-10-11: torch 2.11.0 `License: BSD-3-Clause`; torchaudio 2.11.0 classifier `License :: OSI Approved :: BSD License`. Same note about NVIDIA libraries in the CUDA wheels as above. |
| `einops` (0.8.2 at check time) | MIT | Per PyPI, 2026-10-11. Dependency of `beat-this`. |
| `rotary-embedding-torch` (0.9.1 at check time) | MIT | Per PyPI, 2026-10-11. Dependency of `beat-this`. |
| `soxr` (python-soxr, 1.1.0 at check time) | LGPL-2.1-or-later | Per PyPI, 2026-10-11 (`License-Expression`). **Not permissive**, but only installed by pip as a separate library in the owner's venv on the server; nothing is linked into or distributed with Calliope. |
| `numpy` (2.5.4 at check time) | BSD-3-Clause (plus 0BSD, MIT, Zlib, CC0-1.0 for bundled parts) | Per PyPI, 2026-10-11. Dependency of `beat-this`. |
| `soundfile` 0.14.0 | BSD-3-Clause | Per PyPI, 2026-10-11 (`License: BSD 3-Clause License`). The wheel bundles `libsndfile` (LGPL-2.1+), a separate library in the owner's venv. |

These are separate processes on the owner's server and are never distributed with Calliope. The pinned versions
are `torch==2.11.0`, `torchaudio==2.11.0`, `beat-this==1.1.0` and `soundfile` (unpinned in the README; 0.14.0 at check time); the others come
in as dependencies of `beat-this`.

The server's Rust code (`calliope-stems`) only runs `audio-separator` and the beat tracker through the adapter scripts
`src/calliope-stems/separators/audio-separator.sh` and `src/calliope-stems/trackers/beat-this.sh`; it contains no model or Python code.

## Test-only tools

Used by the test suites on the developer machine, never shipped: `python3` (PSF-2.0, runs the fake
`src/calliope-gui/tests/support/bin/yt-dlp`), `bash` (the stub separator, the stub beat tracker and the real adapters, whose syntax is checked), `ffmpeg`/`ffprobe`
(see above; the fixtures in `src/calliope-gui/tests/fixtures/import/` were generated with them and are
synthetic tones, so they carry no third-party rights), and for the GUI tests `xdotool`, `i3-msg`,
`unshare` and `ip`.
