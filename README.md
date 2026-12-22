# indexer-pur

Blitzschneller, 100 % lokaler, multimodaler Datei- und Foto-Indexer für **macOS (Apple Silicon)** und **Windows** mit minimalistischer Spotlight-Oberfläche.

- **Kein Chat, kein Cloud-Abfluss, kein Feature-Bloat:** Natürliche Sprache rein (*„Meine Studienbescheinigung von der Uni in Mexiko“*, *„Fotos vom Hund im Schnee 2021“*) → passende Datei oder passendes Foto auf Platz 1 in **< 120 ms**.
- **Forschungs- & Portfolio-Fokus (Ziel Januar 2027 · Bewerbungen Juni 2027):** Sauberes Retrieval-Engineering mit messbarer Leitfrage, strikten Baselines, reproduzierbarer Ablationsstudie und technischem Writeup.

Siehe [PLAN.md](./PLAN.md) für Leitfrage, Evaluationsdesign, Cross-Platform-Architektur, Ablationsplan und Meilensteine.

## Such-UI (`ui/`)

Statisches HTML/JS ohne Build-Schritt, später das Frontend der Tauri-App (FEL-231). Die UI spricht nur IPC-v2-Nachrichten (`crates/indexer-ipc`); außerhalb von Tauri antwortet `ui/mock.js` mit Beispieldaten.

- Ansehen: `python3 -m http.server 8765 -d ui` → http://localhost:8765
- Vertrag prüfen: `cargo test -p indexer-ipc fixture_matches_contract` und `node ui/contract.test.mjs` (beide gegen `ui/fixtures/ipc-v2.json`)
