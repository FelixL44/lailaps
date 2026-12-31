<p align="center">
  <img src="docs/lailaps.gif" alt="Lailaps, a pixel-art puppy wagging its tail" height="150" align="middle">
  &nbsp;&nbsp;&nbsp;
  <img src="docs/logo.png" alt="Lailaps." height="84" align="middle">
</p>

<p align="center">
  <b>Find the file you remember, not the file name you forgot.</b>
</p>

<p align="center">
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-2F6FD6" alt="License: MIT"></a>
  <img src="https://img.shields.io/badge/100%20%25-local-2F6FD6" alt="100 % local">
  <img src="https://img.shields.io/badge/built%20with-Rust-2F6FD6" alt="Built with Rust">
  <img src="https://img.shields.io/badge/macOS%2013.4%2B%20%C2%B7%20Windows%20in%20testing-1e1e1e" alt="macOS 13.4 or later, Windows in testing">
</p>

<p align="center">
  <a href="#install"><b>Install</b></a> ·
  <a href="#results">Results</a> ·
  <a href="#privacy">Privacy</a> ·
  <a href="#development">Development</a> ·
  <a href="docs/writeup.md">Technical writeup</a>
</p>

Lailaps searches your documents and photos in plain language, entirely on your own computer. Press a shortcut, type what
you remember and open the right file from a short, ranked list. Every result shows why it was found. There is no chat and
no generated answer.

You remember "the enrolment certificate from the university in Mexico". The file is called `constancia_udg_2024.pdf` and
is written in Spanish. You remember "the dog in the snow, 2019". The photo is called `IMG_4021.HEIC`. Lailaps is built for
exactly this gap. It is named after the hound in Greek myth that always caught what it hunted.

<p align="center">
  <img src="docs/demo.gif" width="800" alt="Two searches in Lailaps. “Studienbescheinigung mexiko” puts the Spanish certificate constancia_udg_2024.pdf first, “Strandfoto mexiko” puts a beach picture from Cancún first.">
  <br><sub>A German search finds a Spanish certificate, then a beach picture by content and place. All files are synthetic.</sub>
</p>

## What you can type

| You type | It finds |
| :--- | :--- |
| `dog in the snow 2019` | a photo, by what it shows and when it was taken |
| `Studienbescheinigung Mexiko` | a certificate in Spanish, from a German search |
| `rent contract deposit` | the scan whose text was read by OCR |
| `the Excel with my expenses` | spreadsheets first |
| `Kucehn Rezept` | the cake recipe, despite the typo |
| `/Photos` + <kbd>Tab</kbd>, `dog on the beach` | only what is in that folder |

Tested with searches in German, English, Spanish and Portuguese.

## What it reads

- **Documents:** PDF (scans too), Word, PowerPoint, Excel, Markdown, HTML, CSV, text, notebooks and source code
- **Photos:** JPEG, PNG, HEIC, WebP, TIFF, BMP, by content, place, date and the text in them
- **Everything else:** by file name and folder

**Not yet:** what is said or shown in audio and video, and an English interface (searching works in English, the buttons are German).

## Results

How often the right file comes first, in 30 searches over 3,000 synthetic files:

| System | Right file first | In the top five |
| :--- | ---: | ---: |
| Spotlight, with filler words removed | 6 of 30 | 6 of 30 |
| Full-text search with OCR | 11 of 30 | 12 of 30 |
| Text, meaning and photos, simply merged by rank | 13 of 30 | 26 of 30 |
| **Lailaps** | **22 of 30** | **30 of 30** |

Real files are harder: in my own documents and photos, the right file was first for 42 of 100 searches and in the top five for 71 (Spotlight: 21 and 30).

95 % of searches took less than 40 ms (on battery up to 92 ms), with a memory footprint of about 1.2 GB (MacBook Pro M5, 16 GB, 7,885 real files).

> [!NOTE]
> These are development numbers: the same searches were used to tune the system. The final numbers will come from a
> separate set of searches that has not been touched yet.

The [technical writeup](docs/writeup.md) covers the method, the ablation study and what did **not** help. A reranker, for
example, made searches slower and results no better.

## Install

**[Download for Mac](https://github.com/FelixL44/lailaps/releases/latest)** (21 MB, Apple silicon, macOS 13.4 or later, signed and notarized)

1. Open the disk image, drag Lailaps to Applications and open it.
2. Lailaps asks before it downloads its models (1.1 GB, once), then lets you choose the folders to search.

Then press <kbd>⌥</kbd> <kbd>Space</kbd>. Everything else is in the menu bar, under the dog.

A Windows version exists and is being tested.

### Build it yourself

You need Rust, the Xcode Command Line Tools and `cmake`:

```bash
make setup   # builds the program and downloads the models, once
make app     # installs "Lailaps.app" into /Applications
```

## Privacy

| What | How it is handled |
| :--- | :--- |
| **Network** | Searching and indexing make no internet connection. The models (1.1 GB) are downloaded once, during setup, and checked by hash. |
| **Index** | Encrypted. The key stays in your system's key store. |
| **Your files** | Only read, never changed. |
| **Secrets** | Files that look like keys or passwords are skipped. |
| **Cloud files** | Files that exist only in iCloud or OneDrive are never downloaded. |

## How it works

```
your files ─► text, OCR, photo date and place ─► keyword index
                                              ─► text vectors   (Qwen3-Embedding 0.6B)
              photos                          ─► image vectors  (SigLIP 2)

your words ─► all three at once ─► each score becomes a probability ─► one ranked list
                                   + date, place and file type you mentioned
```

Merging the three lists is the hard part, because their scores cannot be compared. Turning each score into a probability first put the right file first in 8 more of the 30 searches than merging by rank (21 instead of 13).

The core is written in Rust and runs on [llama.cpp](https://github.com/ggml-org/llama.cpp), [ONNX Runtime](https://onnxruntime.ai) and [Tantivy](https://github.com/quickwit-oss/tantivy). The window is a small [Tauri](https://tauri.app) app.

## Development

### Reproduce the benchmark

You need the tools listed under [Install](#install), [`uv`](https://docs.astral.sh/uv/) and about 10 GB of space. Do not clone into a hidden folder or `/tmp`, or Spotlight will not index the test files.

```bash
make eval-public
```

This generates the synthetic files, runs every stage and writes `eval/public/reports/dev_ablation_table.md`. Some stages need another 5.6 GB of models and are skipped without them: `./target/release/lailaps setup --ceiling`. Method: [eval/PROTOCOL.md](eval/PROTOCOL.md).

### Work on the interface

The interface in `ui/` is plain HTML and JavaScript. Outside the app it answers with sample data:

```bash
python3 -m http.server 8765 -d ui     # http://localhost:8765
cargo test -p lailaps-ipc fixture_matches_contract && node ui/contract.test.mjs && node ui/window.test.mjs
```

### Contribute

The most useful report is a search that did **not** find your file. Please open an
[issue](https://github.com/FelixL44/lailaps/issues) and describe the search, without private file names.

## License

[MIT](LICENSE). The place names come from [GeoNames](https://www.geonames.org) under
[CC BY 4.0](assets/geonames/ATTRIBUTION.md). The models are downloaded separately and keep their own licenses.
