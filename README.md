<p align="center"><img src="crates/indexer-app/icons/icon.png" width="96" alt=""></p>

<h1 align="center">Indexer Pur</h1>

<p align="center"><b>Find the file you remember, not the file name you forgot.</b><br>
Search your documents and photos in plain language. Everything runs on your own computer.</p>

<p align="center"><img src="docs/screenshot.png" width="780" alt="Search window: the query “Hund im Schnee” (dog in the snow) shows matching photos from 2019, with a large preview, the place and the reason for the match."></p>
<p align="center"><sub>The search window with sample files.</sub></p>

You remember "the enrolment certificate from the university in Mexico". The file is called `constancia_udg_2024.pdf` and is written in Spanish. You remember "the dog in the snow, 2019". The photo is called `IMG_4021.HEIC`.

Press a shortcut, type what you remember, press Enter. No chat, no answers made up by a model, just the right file at the top of a short list.

## What you can type

| You type | It finds |
| :--- | :--- |
| `dog in the snow 2019` | a photo, by what it shows and when it was taken |
| `Studienbescheinigung Mexiko` | a certificate in Spanish, from a German search |
| `rent contract deposit` | the scan whose text was read by OCR |
| `the Excel with my expenses` | spreadsheets first |
| `Kucehn Rezept` | the cake recipe, despite the typo |
| `/Photos` + <kbd>Tab</kbd>, `dog on the beach` | only what is in that folder |

It is tested with German, English, Spanish and Portuguese searches.

## Why this one

- **Private by design.** Searching and indexing make no internet connection. The models (1.1 GB) are downloaded once, during setup, and checked by hash. The index is encrypted, its key stays in your system's key store.
- **Careful with your files.** It only reads them. Files that look like keys or passwords are skipped, and files that exist only in iCloud or OneDrive are never downloaded.
- **Fast on a normal laptop.** 95 % of searches take less than 70 ms, with a memory footprint of about 1.1 GB (MacBook Pro M5, 16 GB, 1,800 real files).
- **Tells you why.** Every result shows what matched: the text, the picture, the file name, the date or the place.
- **Measured, not guessed.** Each part of the ranking had to prove itself in an ablation study you can rerun with one command.

## Does it work?

How often the right file is the **first** result, 30 searches over 3,000 synthetic files:

| System | Right file first | In the top five |
| :--- | ---: | ---: |
| Spotlight, with filler words removed | 6 of 30 | 6 of 30 |
| Full-text search with OCR | 11 of 30 | 12 of 30 |
| Text, meaning and photos, simply merged by rank | 14 of 30 | 25 of 30 |
| **Indexer Pur** | **22 of 30** | **29 of 30** |

Real files are harder: in my own documents and photos, the right file was first for 16 of 37 searches and in the top five for 26.

These are development numbers, the same searches were used to tune the system. The final numbers come from a separate set of searches that has not been touched yet. The [writeup](docs/writeup.md) has the details, including what did **not** help: a reranker made results slower and no better.

## How it works

```
your files ─► text, OCR, photo date and place ─► keyword index
                                              ─► text vectors   (Qwen3-Embedding 0.6B)
              photos                          ─► image vectors  (SigLIP 2)

your words ─► all three at once ─► each score becomes a probability ─► one ranked list
                                   + date, place and file type you mentioned
```

Merging the three lists is the hard part, because their scores cannot be compared. Turning each score into a probability first put the right file first in 7 more of the 30 searches than merging by rank (21 instead of 14).

The core is written in Rust and runs on [llama.cpp](https://github.com/ggml-org/llama.cpp), [ONNX Runtime](https://onnxruntime.ai) and [Tantivy](https://github.com/quickwit-oss/tantivy). The window is a small [Tauri](https://tauri.app) app.

## Install

<!-- LAUNCH: replace this section with the signed download from felixlick.me / Releases. -->

There is no public download yet. To build the Mac app (Apple silicon, macOS 13 or later) you need Rust, the Xcode Command Line Tools and `cmake`:

```bash
make setup   # builds the program and downloads the models, once
make app     # installs "Indexer Pur.app" into /Applications
```

Then press <kbd>⌥</kbd> <kbd>Space</kbd>. Everything else is in the menu bar, under the magnifier.

A Windows version exists and is being tested.

## What it reads

- **Documents:** PDF (scans too), Word, PowerPoint, Excel, Markdown, HTML, CSV, text, notebooks and source code
- **Photos:** JPEG, PNG, HEIC, WebP, TIFF, BMP, by content, place, date and the text in them
- **Everything else:** by file name and folder

**Not yet:** what is said or shown in audio and video, and an English interface (searching works in English, the buttons are German).

## Reproduce the benchmark

You need the tools above, [`uv`](https://docs.astral.sh/uv/) and about 10 GB of space. Do not clone into a hidden folder or `/tmp`, or Spotlight will not index the test files.

```bash
make eval-public
```

This generates the synthetic files, runs every stage and writes `eval/public/reports/dev_ablation_table.md`. Some stages need another 5.6 GB of models and are skipped without them: `./target/release/indexer-pur setup --ceiling`. Method: [eval/PROTOCOL.md](eval/PROTOCOL.md).

## Work on the interface

The interface in `ui/` is plain HTML and JavaScript. Outside the app it answers with sample data:

```bash
python3 -m http.server 8765 -d ui     # http://localhost:8765
cargo test -p indexer-ipc fixture_matches_contract && node ui/contract.test.mjs
```

---

If this finds a file you had given up on, a ⭐ helps other people find the project. If it does **not** find your file, please open an issue and describe the search (without private file names). Those cases are the most useful ones.

<!-- LAUNCH: add a LICENSE file and name it here. -->
