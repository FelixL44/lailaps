# indexer-pur

Blitzschneller, 100 % lokaler, multimodaler Datei- und Foto-Indexer für **macOS (Apple Silicon)** und **Windows** mit minimalistischer Spotlight-Oberfläche.

- **Kein Chat, kein Cloud-Abfluss, kein Feature-Bloat:** Natürliche Sprache rein (*„Meine Studienbescheinigung von der Uni in Mexiko“*, *„Fotos vom Hund im Schnee 2021“*) → passende Datei oder passendes Foto auf Platz 1 in **< 120 ms**.
- **Forschungs- & Portfolio-Fokus (Ziel Januar 2027 · Bewerbungen Juni 2027):** Sauberes Retrieval-Engineering mit messbarer Leitfrage, strikten Baselines, reproduzierbarer Ablationsstudie und technischem Writeup.

Siehe [PLAN.md](./PLAN.md) für Leitfrage, Evaluationsdesign, Cross-Platform-Architektur, Ablationsplan und Meilensteine.

## App auf dem Mac

```bash
make app
```

Installiert `Indexer Pur.app` nach `/Applications`. `⌥Leertaste` öffnet die Suche, alles Weitere liegt im Lupen-Symbol in der Menüleiste.

## Benchmark reproduzieren

Voraussetzungen (macOS): Rust (stable), Xcode Command Line Tools, `cmake`, [`uv`](https://docs.astral.sh/uv/), rund 10 GB Platz. Den Klon nicht in einen versteckten Ordner oder nach `/tmp` legen, sonst indexiert Spotlight das Testkorpus nicht.

```bash
make eval-public
```

Der Befehl baut das Programm, lädt die Modelle des Produkts (1,1 GB, SHA-256-geprüft), erzeugt das synthetische Korpus und schreibt die Ablationstabelle nach `eval/public/reports/dev_ablation_table.md`. Die Stufen `S1`, `S6` und `S7` brauchen weitere Modelle (5,6 GB) und werden sonst übersprungen: vorher `make build && ./target/release/indexer-pur setup --ceiling` ausführen. Methodik: [eval/PROTOCOL.md](./eval/PROTOCOL.md), Ergebnisse: [docs/writeup.md](./docs/writeup.md) (Entwurf, nur `dev`).

## Such-UI (`ui/`)

Statisches HTML/JS ohne Build-Schritt, später das Frontend der Tauri-App (FEL-231). Die UI spricht nur IPC-v2-Nachrichten (`crates/indexer-ipc`); außerhalb von Tauri antwortet `ui/mock.js` mit Beispieldaten.

- Ansehen: `python3 -m http.server 8765 -d ui` → http://localhost:8765
- Vertrag prüfen: `cargo test -p indexer-ipc fixture_matches_contract` und `node ui/contract.test.mjs` (beide gegen `ui/fixtures/ipc-v2.json`)
