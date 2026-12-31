# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

Primary: everyday, non-technical people on their own Mac or Windows PC, for example a family computer with a large unsorted photo collection. They remember a file or photo but not its name or folder, and want to open it without having to learn the tool.

Secondary: keyboard-centred users and technical readers who come from the README or the writeup. Shortcuts serve them, but nobody should need them.

## Product Purpose

Lailaps finds the file or photo a person remembers, not the file name they forgot. They press a shortcut, type what they remember in plain language, and open the right file from a short ranked list. Success means the right file is first, or at least in the top five, and the window needs no explanation.

## Positioning

One search over documents and photos by text, meaning, image content, date and place, running entirely on the person's own computer. The output is a ranked list of real files, never a chat or a generated answer.

## Operating Context

- A small Tauri desktop window: frameless, 720 px wide, in the upper third of the screen, as tall as its content, light or dark with the system. It is not a website; its web view is the interface.
- Opened from any program with a global shortcut (Alt/Option + Space), hidden when it loses focus. Folder choice, re-indexing, models and shortcuts live in the menu bar or tray menu.
- Files can be opened, shown in Finder/Explorer, previewed, pinned, or dragged into other programs.
- `ui/` also runs in a browser with synthetic sample data: `python3 -m http.server 8765 -d ui`.

## Capabilities and Constraints

- 100 % local at runtime. The interface makes no network requests: no external fonts, CDNs or telemetry, and the content security policy stays strict.
- No chat, no generated answers, no document management.
- Results carry a preview and the reason they were found (a project rule in `AGENTS.md`). How the reasons are presented is open to change.
- Folder scope (`/` at the start of the field) is a hard filter. Date and type hints are soft and can be switched off.
- Pins and history never change the ranking.
- Search budget: p95 under 120 ms.
- The data contract is IPC v2 (`crates/lailaps-ipc`, `ui/fixtures/ipc-v2.json`). `ui/app.js` reaches the daemon only through `ui/backend.js`.
- Interface language: English is to become the main language (decided 2026-12-31). The current labels are still German. Searches work in German, English, Spanish and Portuguese.
- Undecided: whether German stays available as a second interface language.
- Current state, not a commitment: the interface is plain HTML, CSS and JavaScript without a build step.

## Brand Commitments

- Name: Lailaps, after the hound in Greek myth that always caught what it hunted.
- The pixel-art dog (`docs/lailaps.gif`, app and tray icons in `crates/lailaps-app/icons/`) and the "Lailaps." wordmark (`docs/logo.png`) stay.
- The Spotlight-style window stays: one floating search field with a ranked list and no main window. It uses no Apple logo, name or icons.

## Evidence on Hand

- Benchmark results, with their development-set caveat, in `README.md` and `docs/writeup.md`.
- Synthetic sample data in `ui/mock.js` and `ui/fixtures/ipc-v2.json`.
- There is no public download yet, and no testimonials, user numbers or press. Do not invent any.
- Real file names, paths, searches and results from `eval/personal/` are private and must never appear in designs, examples or screenshots.

## Product Principles

1. Understandable without explanation; shortcuts are a bonus.
2. One job: find a known file and open it.
3. Say honestly why something was found and what the search understood.
4. Nothing leaves the computer.
5. One interface for macOS and Windows.

## Accessibility & Inclusion

Keep what exists: full keyboard use, labelled controls, listbox roles with the selection announced from the search field, visible focus, reduced motion, and light and dark mode. It has not been tested with a real screen reader. No formal standard has been set.
