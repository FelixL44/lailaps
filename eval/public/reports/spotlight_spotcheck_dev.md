# Manual Interactive OS-UI Spot-Check (30 Queries · split `dev`)

Ergänzung zu `B1` (`mdfind` / Windows Search Index) gemäß `PLAN.md` §2:
Teste jede Query unverändert in der interaktiven **macOS Spotlight-UI (`⌘+Space`)** bzw. **Windows-Suche** und trage ein, auf welchem Rang (`1`, `2–5`, `>5 / miss`) die gesuchte `grade=2`-Datei erscheint.

| # | Query-ID | Slice | Lang | Query | Spotlight UI Rang | Windows Search Rang | Notiz |
| ---: | :--- | :--- | :--- | :--- | :---: | :---: | :--- |
| 1 | `pub_xl_01` | `cross_lingual` | `de` | Studienbescheinigung von der Universität in Mexiko | [ ] | [ ] | |
| 2 | `pub_xl_02` | `cross_lingual` | `de` | Mietvertrag für unsere WG-Wohnung in Lissabon | [ ] | [ ] | |
| 3 | `pub_xl_03` | `cross_lingual` | `de` | Notaufnahme Rechnung wegen Lebensmittelvergiftung im Spanienurlaub | [ ] | [ ] | |
| 4 | `pub_xl_04` | `cross_lingual` | `en` | severance agreement and garden leave terms from Munich internship | [ ] | [ ] | |
| 5 | `pub_xl_05` | `cross_lingual` | `de` | Kautionsrückzahlung und Übergabeprotokoll vom Auszug in Porto | [ ] | [ ] | |
| 6 | `pub_op_01` | `opaque_name` | `de` | Bescheinigung vom Finanzamt über meine Steueridentifikationsnummer | [ ] | [ ] | |
| 7 | `pub_op_02` | `opaque_name` | `de` | Garantiebeleg und Seriennummer meiner Siebträger-Espressomaschine | [ ] | [ ] | |
| 8 | `pub_op_03` | `opaque_name` | `de` | Vergleichstabelle der Krankenversicherungen für Selbstständige | [ ] | [ ] | |
| 9 | `pub_op_04` | `opaque_name` | `en` | architecture notes on avoiding cloud file hydration during background indexing | [ ] | [ ] | |
| 10 | `pub_op_05` | `opaque_name` | `de` | Nebenkostenabrechnung mit Guthaben für Heizung und Warmwasser | [ ] | [ ] | |
| 11 | `pub_sc_01` | `scans_and_doc_photos` | `de` | Eingescannter internationaler Impfpass mit Tetanus-Auffrischung | [ ] | [ ] | |
| 12 | `pub_sc_02` | `scans_and_doc_photos` | `de` | Abfotografierter Handwerkerbeleg für die Reparatur der Waschmaschine | [ ] | [ ] | |
| 13 | `pub_sc_03` | `scans_and_doc_photos` | `de` | Gescannte Geburtsurkunde vom Standesamt für den Reisepassantrag | [ ] | [ ] | |
| 14 | `pub_sc_04` | `scans_and_doc_photos` | `en` | photo of Wi-Fi router sticker showing default gateway IP and WPA3 setup PIN | [ ] | [ ] | |
| 15 | `pub_sc_05` | `scans_and_doc_photos` | `de` | Gescannter Mietkautionsbürgschaftsschein der Bank | [ ] | [ ] | |
| 16 | `pub_pv_01` | `photos_visual` | `de` | Foto vom braunen Hund im tiefen Schnee vor Tannenbäumen | [ ] | [ ] | |
| 17 | `pub_pv_02` | `photos_visual` | `de` | Sonnenuntergang am Sandstrand mit Palme am Meer | [ ] | [ ] | |
| 18 | `pub_pv_03` | `photos_visual` | `de` | Geburtstagskuchen mit brennenden Kerzen draußen im grünen Garten | [ ] | [ ] | |
| 19 | `pub_pv_04` | `photos_visual` | `en` | photo of snow-capped mountain peaks above green alpine valley | [ ] | [ ] | |
| 20 | `pub_pv_05` | `photos_visual` | `de` | Rotes Auto geparkt an einer grauen Asphaltstraße | [ ] | [ ] | |
| 21 | `pub_tg_01` | `temporal_and_geo` | `de` | Strandfoto aus Cancún Mexiko vom Sommer 2019 | [ ] | [ ] | |
| 22 | `pub_tg_02` | `temporal_and_geo` | `de` | Einkommensteuerbescheid für das Veranlagungsjahr 2019 | [ ] | [ ] | |
| 23 | `pub_tg_03` | `temporal_and_geo` | `de` | Bergwanderung Foto aus Innsbruck Österreich im Winter 2021 | [ ] | [ ] | |
| 24 | `pub_tg_04` | `temporal_and_geo` | `de` | Jahresrückblick und Umsatztabelle aus dem Geschäftsjahr 2018 | [ ] | [ ] | |
| 25 | `pub_tg_05` | `temporal_and_geo` | `de` | Segelboot Foto vor Lissabon Portugal aus dem Herbst 2023 | [ ] | [ ] | |
| 26 | `pub_en_01` | `exact_nav` | `de` | Steuerbescheid_2024.pdf | [ ] | [ ] | |
| 27 | `pub_en_02` | `exact_nav` | `en` | package.json | [ ] | [ ] | |
| 28 | `pub_en_03` | `exact_nav` | `en` | Cargo.toml | [ ] | [ ] | |
| 29 | `pub_en_04` | `exact_nav` | `en` | fn calibrate_cross_modal_logits | [ ] | [ ] | |
| 30 | `pub_en_05` | `exact_nav` | `de` | Lebenslauf_Felix_2026.pdf | [ ] | [ ] | |

## Auswertung (nach manuellem Durchlauf ausfüllen)
- **Spotlight UI Recall@1:** `__/30` · **Recall@5:** `__/30`
- **Windows Search UI Recall@1:** `__/30` · **Recall@5:** `__/30`
