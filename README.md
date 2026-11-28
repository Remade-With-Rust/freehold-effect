[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![release](https://img.shields.io/github/v/tag/Remade-With-Rust/freehold-effect)](https://github.com/Remade-With-Rust/freehold-effect/tags)
[![pure Rust](https://img.shields.io/badge/pure-Rust-b7410e.svg)](#release-status)
[![remade with rust](https://img.shields.io/badge/remade--with--rust-portfolio-orange.svg)](https://github.com/remade-with-rust)

### In The Wild
> [MATA Network](https://mata.network) ships Freehold Effect as part of its default creative toolkit, providing sovereign resources in a distributed cloud.

Freehold tools run locally and keep files on the user's machine: no account and no upload. Freehold Effect runs as a desktop app, and an agent can drive it over its CLI and its MCP server.

MATA builds Freehold into its tooling. **Download:** Windows and Apple silicon Mac builds, with SHA-256 checksums, are on [mata.network/freehold/#effect](https://mata.network/freehold/#effect) and on this repo's [Releases](https://github.com/Remade-With-Rust/freehold-effect/releases) page.

# Freehold Effect

## Motion graphics, compositing and titles.

Freehold Effect is a compositor for motion graphics and titles: layers, keyframes, effects, and After Effects project import. It is written in pure Rust. It saves `.free-effect` and renders PNG, TIFF, TGA and EXR sequences, WebM and Lottie.

## On Remade With Rust crates

Round -7 moved Effect's JPEG, AAC and rasteriser crates and took Freehold Film's media crates from Film's latest tag. **The losses, the fallbacks kept and the move we held back are in the table too.**

| component | replaced | gated on | result | trade-off |
|---|---|---|---|---|
| `rusty_jpeg` 0.4.14 | rusty_jpeg 0.4.7; zune-jpeg in the PDF reader | Material's and Grid's damaged-JPEG sets; encoder on 625 pictures | footage keeps 0.4.7's routes; damaged DCT images in PDFs now recover with rusty_jpeg | **zune-jpeg kept as the last resort:** rusty_jpeg 0.4.14 refuses 168 damaged files zune-jpeg showed (cut right after a scan header, RES or JPGn markers in the data). Encoder: 0.05-0.15 dB lower PSNR on 32-40 px pictures at q50 and q75; mean over 625 pictures +0.0003 to +0.0054 dB |
| `rusty_aac` 2.3.0 | rusty_aac 2.1.1 | Effect's movie-export encoder glue; decoder against FFmpeg | encode SNR +0.4 to +13.6 dB on every input; decoder against FFmpeg unchanged | — |
| `rusty_raster` 0.1.7 | rusty_raster 0.1.3 (tiny-skia left in -6) | `raster_gate`: 2,000 fill and stroke hashes | 2,000/2,000 identical; time ratio 0.97 / 1.00 | — |
| `rff` 0.9.1, through Freehold Film's crates | rff 0.6.3 | Freehold Film's own gates | Effect builds Film's media crates from the tagged Freehold Film release `freehold-film-v0.20.1-6` | — |

**Held back: `rusty_exr` 0.2.2.** It is correct: the Render Queue writer and frame export are byte-identical to exr 1.74.2, and the reader gives exr's planes bit for bit on 1,371 files. It is slower on some of Effect's paths: encode up to 1.40× exr's time (one core, uncompressed float), decode up to 2.24× (all cores, uncompressed float). EXR stays on exr until that changes.

## Release status

- **Alpha:** expect rough edges and keep copies of important files. Release builds are not code-signed yet, so Windows SmartScreen and macOS Gatekeeper warn on first launch.
- **Permissive licence:** MIT OR Apache-2.0.
- **Pure Rust:** the app, its CLI and every house crate in the table are written in Rust.
- **Signed releases:** every release is a signed `freehold-effect-*` tag. This one is `freehold-effect-v0.24.1-7`.
- **Built and tested:** `build-freehold -Test` on the tag's commit: 6,660 passed, 3 failed, 51 ignored. The 3 failures are the previous release's three, each with a recorded verdict; two of them also fail on the previous release on the build machine.
- **Binary scan:** `scan-binary` found no third-party brand names or links in either program.
- **Supply chain:** `cargo audit` on round -6: 763 crates, 0 vulnerabilities, 4 allowed warnings. `cargo deny` advisories, bans, licences and sources: ok.
- **Gated before it moved:** before each crate move, the old build and the new one ran side by side on the same files. Anything the new crate lost is in the table above, with the fallback that was kept or the reason none was.

## Drive it from an agent

Every Freehold CLI has the same shape:

```sh
freehold-effect-cli commands [FILTER]            # every command, its id and its parameters
freehold-effect-cli describe <command-id>        # one command's full parameter schema
freehold-effect-cli run --in title.free-effect --cmd '<command-id>={...}'
freehold-effect-cli script steps.jsonl --in title.free-effect --save title.free-effect
freehold-effect-cli mcp                          # MCP server on stdio, headless
```

Commands are the API: the menu items are thin wrappers over the same command ids. Read `commands` first rather than guessing ids. A headless session's work is lost when the process exits unless you save.

**MCP.** `freehold-effect-cli mcp` serves Effect's commands on stdio, headless by default. With `--bridge` it is a client of the running app's control port, so a person watches the comp change. Earlier builds had no token on the control channel; Freehold Effect requires one. `mcp --autosave` keeps a headless session's work if the process exits. The server is named `freehold-effect`. Check `freehold-effect-cli mcp --help` for file-access roots.

## Build from a tag

Build from the latest `freehold-*` tag. Its `Cargo.toml` takes the craft-libs crates from folders beside it (the `[patch."https://github.com/storytold/craft-libs"]` section, and `[patch.crates-io]` for vendored crates): `../craft-libs-6e03f65`, `../craft-libs-b72cb4d`, `../craft-libs-ca1b5e2` and `../craft-libs-e11f9d9` (tags `freehold-craft-libs-<rev>-1`). Each is a tag of [freehold-craft-libs](https://github.com/Remade-With-Rust/freehold-craft-libs); check them out beside the tool before you build.

```sh
git clone https://github.com/Remade-With-Rust/freehold-effect
git -C freehold-effect checkout freehold-effect-v0.24.1-7
git clone https://github.com/Remade-With-Rust/freehold-craft-libs craft-libs-6e03f65
git -C craft-libs-6e03f65 checkout freehold-craft-libs-6e03f65-1
git clone https://github.com/Remade-With-Rust/freehold-craft-libs craft-libs-b72cb4d
git -C craft-libs-b72cb4d checkout freehold-craft-libs-b72cb4d-1
git clone https://github.com/Remade-With-Rust/freehold-craft-libs craft-libs-ca1b5e2
git -C craft-libs-ca1b5e2 checkout freehold-craft-libs-ca1b5e2-1
git clone https://github.com/Remade-With-Rust/freehold-craft-libs craft-libs-e11f9d9
git -C craft-libs-e11f9d9 checkout freehold-craft-libs-e11f9d9-1
cd freehold-effect
cargo build --release --locked
```

Cargo also fetches Freehold Film's crates from [freehold-film](https://github.com/Remade-With-Rust/freehold-film) at the commit of `freehold-film-v0.20.1-6` (`51464e0b`), named in the `[patch."https://github.com/storytold/filmcraft"]` section.

LICENSE-MIT, LICENSE-APACHE and NOTICE are on the tag.

## The Remade With Rust ecosystem

<!-- ORG BOILERPLATE — keep identical across repos -->

**Remade With Rust** is an initiative by **[Mata Network](https://www.mata.network/)**
to rebuild essential C and C++ tools in Rust — for the memory safety, the
predictable performance, and the freedom of a permissive license. Each project
keeps the wire protocols and file formats people already use, in Rust code
you can depend on.

We build the core in the open, test it against real files, and open-source it
so the community can extend it. No copyleft. No surprises. Just the tools we rely on, made faster and
safer.

| Project | What it is |
|---|---|
| 🎬 **[remade_ffmpeg_rs](https://github.com/Remade-With-Rust/remade_ffmpeg_rs)** | **Our FFmpeg alternative.** Drop-in `ffmpeg` and `ffprobe` binaries — demux → decode → filter → encode → mux, rebuilt as composable Rust crates with **zero GPL/LGPL**. Apache-2.0. `rusty_h264` is its H.264 codec. |
| 🧠 **[FFAI](https://github.com/Remade-With-Rust/FFAI)** | **Our sister project: media *for* AI.** "The AI media toolkit, remade with rust." Embedded ASR + TTS (**Mercury**), OCR (**Carmenta**) and vision-language captioning (**Argus**) behind an ffmpeg-style, swap-by-name architecture — no Python, no CUDA. MIT OR Apache-2.0. |
| 🌐 **[Mata Network](https://www.mata.network/)** | **The home page.** *"Stop sacrificing your privacy for convenience."* Sovereign, self-hostable privacy infrastructure — wallet & identity, password manager, contact manager, and a browser extension that stops information leaking as you browse. Remade With Rust is its open-source arm. |

→ All projects: **[github.com/Remade-With-Rust](https://github.com/Remade-With-Rust)**

<!-- /ORG BOILERPLATE -->

## License

MIT OR Apache-2.0, at your option ([LICENSE-MIT](https://github.com/Remade-With-Rust/freehold-effect/blob/freehold-effect-v0.24.1-7/LICENSE-MIT), [LICENSE-APACHE](https://github.com/Remade-With-Rust/freehold-effect/blob/freehold-effect-v0.24.1-7/LICENSE-APACHE)).

Copyright notices for all code in this app, including code it builds on, are kept unchanged in the licence files and [NOTICE](https://github.com/Remade-With-Rust/freehold-effect/blob/freehold-effect-v0.24.1-7/NOTICE) on every release tag. Other projects' names and logos were removed from this build.

Third-party material bundled with the program is listed in [NOTICE](NOTICE), with the per-item list in ATTRIBUTION.md. The licence files are on the tag.

## About Mata Network

Freehold Effect is part of the [remade-with-rust](https://github.com/remade-with-rust)
portfolio from [Mata Network](https://www.mata.network/): the default creative
toolkit for MATA's sovereign, distributed cloud.
