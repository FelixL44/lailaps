# Masterplan: `indexer-pur` (Sprint: Ende Dez 2026 – Januar 2027 · Bewerbungen: Juni 2027)

## 0. Kontext, Ziel & geschärfte Leitfrage

- **Ziel:** Ein blitzschneller, 100 % lokaler Datei- und Foto-Indexer mit minimalistischer Spotlight-Oberfläche für **macOS (MacBook Pro M5, 16 GB)** und **Windows (inkl. großer, unsortierter Familien-Fotosammlungen)** – gebaut als tiefes Search-/Retrieval-Engineering-Projekt mit rigoroser Evaluation, Ablationsstudie und technischem Writeup (Zielrichtung: Retrieval-Teams wie Exa).
- **Bewusster Nicht-Scope:** Kein Chat, keine LLM-Textzusammenfassung im Suchpfad, kein Dokumenten-Verwaltungs-UI, keine Cloud-Sync-Features.

### Leitfrage (Pareto-Formulierung)
> **„Multimodales Known-Item Personal Retrieval unter striktem Hardware-Budget: Welche mehrstufige, plattformübergreifende Retrieval-Architektur maximiert `Recall@1` und `MRR` bei vagen, mehrsprachigen Episoden-Anfragen (DE/EN/ES/PT) über ~50.000 persönliche Dokumente, Scans und unsortierte Fotos – unter den Nebenbedingungen `< 120 ms` p95 Query-Latenz, `≤ 1,3 GB` warmem RAM-Footprint und `0 %` Regression auf exakten Dateinamen-/Keyword-Suchen gegenüber Betriebssystem-Suche und BM25?“**

---

## 1. Eval zuerst: Realistisches, leckfreies Eval-Set

### 1.1 Privater Benchmark (`eval/personal/`, gitignored: ~200–240 Queries, strikter Split `60 dev / 180 test`)
Referenzierung über `content_blake3` (damit Verschieben/Umbenennen die Ground Truth nicht bricht) und **Graded Relevance** (`2` = exakt gesuchte Datei/Version/Foto, `1` = ältere Version oder anderes Foto derselben Szene/Serie, `0` = falsch).

**Drei Erhebungsquellen gegen Lexical-Leakage-Bias:**
1. **Memory-First & Search-Diary (~80 Queries):** Reale Suchbedürfnisse aus dem Gedächtnis notieren, *bevor* im Dateisystem nachgesehen wird (*„Studienbescheinigung Uni Mexiko“*, *„Mietvertrag Guadalajara“*, *„Impfpass Scan“*) + laufendes Such-Tagebuch im Januar.
2. **Stratifiziertes 5-Sekunden-Flashcard-Sampling (~80 Queries):** Zufällige Stichprobe aus schweren Dateien/Fotos; Dokument/Foto wird maximal 5 Sekunden angezeigt, ausgeblendet, dann freie Suchformulierung aus der Erinnerungsperspektive.
3. **Foto- & Navigational-Slices (~60–80 Queries):**
   - Unsortierte Fotos (*„Hund im Schnee“*, *„Strand Sonnenuntergang Mexiko“*, *„Reisepass abfotografiert auf Holztisch“*, *„Geburtstagskuchen im Garten 2019“*).
   - Kurze exakte Alltags-Queries (*„Steuer 2024“*, *„package.json“*, *„Lebenslauf pdf“*) als Anti-Regressions-Test.

**Pflicht-Slices für die Auswertung:**
- `cross_lingual` (z. B. DE-Anfrage → ES/PT/EN-Dokument)
- `opaque_name` (`scan_0034.pdf`, `IMG_4921.HEIC`, `DSC_0482.JPG`, `WhatsApp Image…`)
- `scans_and_doc_photos` (PDF-Scans ohne Textlayer, abfotografierte Briefe/Belege/Ausweise)
- `photos_visual` (reine Alltags-/Familienfotos ohne relevanten Text)
- `temporal_and_geo` (*„letzten Sommer“*, *„2019“*, *„aus Mexiko / Italien“*)
- `exact_nav` (bekannte Dateinamen, Code-Symbole, exakte Fachwörter)

### 1.2 Öffentlicher Reproduzierbarkeits-Benchmark (`eval/public/`, im Repo)
Ein Generator-Skript (`make_messy_corpus.py`) erzeugt ~3.000 realistisch „unordentliche“ Dateien + CC0/synthetische Testbilder und gescannte Dokumente in DE/EN/ES/PT (inkl. `scan_0034.pdf`, abgefälschten `mtime`-Zeitstempeln, EXIF-GPS-Daten und 120 öffentlichen Queries), sodass jeder Leser des Writeups per `make eval-public` die komplette Ablationstabelle selbst reproduzieren kann.

### 1.3 Metriken
- **Qualität:** `Recall@1` (Hauptmetrik), `Recall@5`, `MRR@10`, `NDCG@5` (wichtig bei Foto-Serien und Dokument-Versionen), gesamt und je Slice.
- **Geschwindigkeit:** `p50`, `p95`, `p99` End-to-End Query-Latenz (getrennt für **Warm** vs. **Cold-Wake**).
- **Systemkosten:** Physischer RAM (`phys_footprint` auf macOS / Private Working Set auf Windows), Peak-Indexier-RAM, Indexgröße auf Platte (MB absolut & KB/Datei), Indexier-Durchsatz (Dokumente/min & Fotos/min auf M5 vs. Windows-PC) sowie Update-Latenz nach `save`.

---

## 2. Baselines (macOS & Windows)

1. **`B0` – OS-Suche Raw:** `mdfind "<query>"` auf macOS (bzw. Windows Search Index `SystemIndex` via OLEDB/WinRT auf Windows) mit unveränderter natürlichsprachiger Eingabe.
2. **`B1` – OS-Suche Fair:** Stoppwort-bereinigte Query (DE/EN/ES/PT) + `OR`-Fallback + Recency-Tie-Breaking; ergänzt um einen dokumentierten manuellen Spot-Check (30 Queries) in der interaktiven macOS-Spotlight-UI / Windows-Suche.
3. **`B2` – Dateiname + Ordnerpfad + EXIF-Metadaten BM25 (0 Byte Content/Pixel-ML):** Zeigt den exakten Bodenwert reiner Metadaten-Suche (Everything-Äquivalent + Ordnerkontext + EXIF-Datum/Ort).
4. **`B3` – Volltext Multi-Field BM25F (inkl. OCR, ohne Vektoren):** Isoliert den Gewinn von gutem Parsing/OCR gegenüber dem echten Mehrwert neuronaler Repräsentationen.

---

## 3. Cross-Platform-Architektur & Trade-offs (macOS + Windows ohne Doppelbau)

**Kernentscheidung für macOS + Windows:** Statt Apple-exklusivem MLX nutzen wir **plattformübergreifende C++/Rust-nahe Runtimes (`ONNX Runtime` + `llama.cpp` GGUF)**. Damit sind **> 90 % der Codebasis identisch** auf dem M5-MacBook (Metal / CoreML / ANE) und auf Windows (DirectML / Vulkan / CUDA / AVX2-CPU) – komplett ohne externe Ollama-Installation für Endnutzer.

### 3.1 Vier dünne OS-Adapter (alles andere ist 100 % geteilt)
| Schicht | macOS Adapter | Windows Adapter |
| :--- | :--- | :--- |
| **Dateisystem-Events** | `FSEvents` mit persistenter `FSEventStreamEventId` (`sinceWhen`) | `ReadDirectoryChangesW` / NTFS USN-Journal + schneller `mtime+size`-Abgleich |
| **Cloud-Stub-Schutz** | `SF_DATALESS` Flag (keine iCloud-Downloads triggern!) | `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` / `OFFLINE` (keine OneDrive-Downloads triggern!) |
| **Native Schnell-OCR** | Apple `Vision` (`VNRecognizeTextRequest`, auto DE/EN/ES/PT auf ANE) | `Windows.Media.Ocr` (WinRT) + `RapidOCR` (`onnxruntime`) als sprachstabiler Fallback |
| **Provenienz & Keystore** | `kMDItemWhereFroms` xattr; macOS Keychain | NTFS `Zone.Identifier` (`HostUrl` / `ReferrerUrl`); Windows Credential Manager / DPAPI |

### 3.2 Zweigleisige Ingestion: Dokumente & Fotos
1. **Dokumente & Text (Stufe 1 Fast-Path + Stufe 2 OCR):**
   - *Fast-Path (< 5 ms):* Text/Code/Markdown/HTML direkt; `.docx/.pptx/.xlsx` über direktes XML-Streaming; digitale PDFs mit Textlayer über `pypdfium2`.
   - *OCR-Eskalation:* Nur PDF-Seiten mit `< 50` extrahierten Zeichen (oder kaputter Kodierung) sowie Bilder gehen durch die OS-OCR.
2. **Fotos & Bilder (`DSC_0482.JPG`, `IMG_4921.HEIC`, `.png`, `.webp`):**
   - **Warum kein generatives 3B-VLM für 10.000 Familienfotos?** Auf einem normalen Windows-PC ohne High-End-GPU dauert VLM-Captioning ~5 s/Foto (= 14+ Stunden für 10.000 Fotos).
   - **Lösung: `SigLIP 2` (`google/siglip2-base-patch16-224` in FP16/INT8 via `onnxruntime`) + EXIF-Geo + Schnell-OCR:**
     - `SigLIP 2` ist nativ **mehrsprachig** (Gemma-256k-Vokabular: deutsche Suchanfragen wie *„Oma im Garten mit Hund“* matchen direkt auf den Bildvektor!), braucht nur **~150–250 MB RAM**, schafft **10.000 Fotos in ~8–15 Minuten** und kostet pro Foto nur **1,5 KB** im Index (768d fp16 → 20.000 Fotos = **30 MB**!).
     - **Offline EXIF-Reverse-Geocoding:** Aus EXIF-GPS (`GPSLatitude`/`GPSLongitude`) wird über eine mitgelieferte, 3 MB kleine Offline-Städtetabelle (`GeoNames cities15000` + K-D-Tree, `< 0,1 ms`, 0 Netzwerk!) automatisch Ort, Region und Land in DE/EN aufgelöst (z. B. `Guadalajara, Jalisco, Mexiko`) + `DateTimeOriginal` als echtes Aufnahmedatum gespeichert.
     - **Dual-Indexierung für Dokument-Fotos:** Findet die Schnell-OCR im Bild `≥ 10` Wörter (abfotografierter Brief, Kassenzettel, Ausweis, Screenshot, Straßenschild), landet das Bild *zusätzlich* im Text-/Reranker-Index!

### 3.3 Dokument-Repräsentation, Embeddings, Hybrid & Reranking
- **Split-Context Chunks (Invarianz bei Verschieben/Umbenennen):**
  - Kurze Dokumente (≤ 800 Tokens, > 70 % privater Dateien) bleiben 1 Chunk; lange Dokumente werden in ~500-Token-Chunks geteilt.
  - Jedem Chunk wird ein deterministischer, inhaltsinvarianter **Document Identity Header** (`[Sprache | Erkanntes Inhaltsdatum | Seite-1-Titelzeilen]`) vorangestellt (gecacht per `BLAKE3(file_bytes)`).
  - *Extrinsische* Metadaten (`Dateiname`, `Ordnerpfad`, `Download-Domain`, `EXIF-Ort`) liegen im BM25F-/SQLite-Index und fließen dynamisch in Fusion und Reranker ein → **Ordner umbenennen dauert < 5 ms ohne Re-Embedding**.
- **Text-Embedding:** `Qwen3-Embedding-0.6B` (GGUF Q8_0 / FP16 via `llama.cpp`, Instruction-aware, Matryoshka 512d vs. 1024d) im direkten Ablationsvergleich gegen `BAAI/bge-m3`.
- **Hybrid-Suche:** Multi-Field BM25F (`Tantivy`: `filename^3.0`, `folder_path^1.5`, `geo_provenance^2.0`, `header^2.0`, `body^1.0`, mehrsprachige Stoppwortfilterung DE/EN/ES/PT + ASCII-Folding) + Vektorsuche (`USearch` fp16/int8) + File-Level-Aggregation (`top1 + 0.15 * top2` mit Längendämpfung).
- **Cross-Modal Fusion & Reranking:**
  - Parallel bei jeder Query (< 20 ms): Query-Vektor für `Qwen3-Embedding` (Text) + Query-Vektor für `SigLIP 2 Text-Tower` (Fotos) + BM25F.
  - Text-Kandidaten (Top-20 Dateien) werden von **`Qwen3-Reranker-0.6B`** (GGUF Q8_0, ~600 MB) nachgerankt.
  - Kalibrierte Late-Fusion zwischen Text-Reranker-Logits und `SigLIP 2`-Foto-Scores (gelernt auf dem `dev`-Split), damit bei *„Foto vom Hund im Schnee“* Fotos oben stehen und bei *„Studienbescheinigung Mexiko“* das PDF (oder das abfotografierte Dokument!).
- **Zeit- & Typ-Filter aus der Anfrage:** Deterministischer Parser (< 1 ms, kein LLM) für Zeitangaben (*„letzten Sommer“*, *„2019“*) und Modalität (*„Foto/Bild“*, *„PDF“*, *„Folie“*, *„Tabelle“*) als **weicher Prior** (kein harter `mtime`-Filter!).
- **Lokale LLM-Query-Umschreibung:** Im Live-Standardpfad **aus** (spart 2,5 GB RAM und ~500 ms); wird in Ablationsstufe `S7` als Offline-Ceiling bzw. optionaler „Deep-Search“-Fallback evaluiert.

### 3.4 Minimale UI (macOS & Windows)
- **Tauri v2** (~8 MB Binary, natives `WKWebView` auf macOS / `WebView2` auf Windows): Globaler Hotkey öffnet ein minimalistisches Suchfeld; Top-Treffer mit Datei-Icon bzw. sofortigem Foto-Thumbnail, Grund-Badge (z. B. `S. 1 · Spanisch · Aug 2024`), `Space` für Schnellvorschau (natives macOS QuickLook / leichtgewichtige Bild-&-PDF-Vorschau auf Windows), `Enter` zum Öffnen, `⌘/Ctrl+Enter` zum Anzeigen im Finder/Explorer.

---

## 4. Ablationsplan

Ein-Variablen-Leiter auf eingefrorenem `test`-Split + **Leave-One-Out (LOO)** auf dem Endsystem `S6`:

1. **`B0`** – OS-Suche Raw (`mdfind` / Windows Search)
2. **`B1`** – OS-Suche Fair (Stopwords entfernt + OR-Fallback)
3. **`B2`** – Dateiname + Ordnerpfad + EXIF-Text BM25
4. **`B3`** – Volltext + OS-OCR Multi-Field BM25F (ohne Vektoren)
5. **`S1`** – Dense Text Only: `bge-m3` (naive 500-Token-Chunks)
6. **`S2`** – Dense Text Only: `Qwen3-Embedding-0.6B` (Instruction-Prompt, 512d vs. 1024d Matryoshka)
7. **`S3`** – Repräsentation: `1 Vektor/Dokument` vs. `Split-Context Identity Header + File-Aggregation`
8. **`S4`** – Hybrid Text (`S3` + `B3` BM25F) + **Multimodal `SigLIP 2`** (unkalibrierte vs. kalibrierte Text/Foto-Fusion)
9. **`S5`** – `+ Episodische Priors`: `event_date` & EXIF-Datum vs. `mtime`, Offline-EXIF-Geo, Download-Provenienz (`WhereFroms` / `Zone.Identifier`)
10. **`S6`** – `+ Cross-Encoder Reranker` (`Qwen3-Reranker-0.6B` auf Top-20 Text-/OCR-Kandidaten) + **Adaptive Compute Routing**
11. **`S7`** – *Ceiling-/Kosten-Check:* `Qwen3-Embedding-4B` sowie `+ Lokale LLM-Query-Expansion` (lohnt sich der 3× RAM-/Latenzpreis?)

---

## 5. Indexing in der Praxis & Ressourcen-Disziplin

- **Hintergrund-Priorität:** macOS `QOS_CLASS_BACKGROUND` + `PRIO_DARWIN_BG`; Windows `PROCESS_MODE_BACKGROUND_BEGIN` / `BELOW_NORMAL_PRIORITY_CLASS` + gedrosselte Worker-Threads im Akkubetrieb.
- **Zwei-Stufen-Fortschritt (Sofort nutzbar bei großen Fotoordnern):**
  - *Pass 1 (Sekunden):* Dateinamen, Ordnerpfade, EXIF-Datum & Offline-GPS-Orte sind für 50.000 Dateien/Fotos in wenigen Sekunden durchsuchbar.
  - *Pass 2 (Minuten im Hintergrund, unterbrechbar/fortsetzbar über SQLite-Queue):* Fast-Text → `SigLIP 2` Foto-Embeddings → OCR für Scans → `Qwen3` Text-Embeddings.
- **Strikte Ausschlüsse & Secret-Hygiene:**
  - *Pruning:* `.git`, `node_modules`, `.venv`, `target`, `dist`, `__pycache__`, `AppData`, `Library/Caches`, `Library/Containers`, Browser-Profile, VMs.
  - *Secret-Blocklist (Pfad + Inhalt):* `.env*`, `.ssh/`, `.aws/`, `.gnupg/`, `*.pem`, `*.key`, `*.p12`, `*.kdbx`, `*credentials*`, `.zsh_history` + schneller Content-Regex-Filter gegen Private Keys, API-Keys (`sk-…`, `ghp_…`, `AKIA…`) und Seed-Phrasen vor jedem Index-Write.

---

## 6. Datenschutz & Index-Sicherheit

- **0 Netzwerk zur Laufzeit:** Lokale IPC über Unix Domain Socket (`0600`, macOS) bzw. Named Pipe mit User-ACL (Windows). Auf macOS zusätzlich verifizierbar unter `sandbox-exec` mit `(deny network-outbound)`.
- **Verschlüsselter Index at Rest:** Metadaten, Chunks und Pfade in **`SQLCipher` (AES-256)**; Schlüssel liegt im **macOS Keychain** bzw. **Windows Credential Manager (DPAPI)**. Vektor-Mmap-Dateien liegen in einem `0700`/User-ACL-geschützten Ordner (optional auf macOS im Keychain-gemounteten APFS-Sparsebundle) und sind vom unverschlüsselten Backup ausgeschlossen.

---

## 7. Abgrenzung & 3 nicht-offensichtliche, messbare Ideen fürs Writeup

1. **Zeit-Disentanglement (`event_date` & EXIF vs. lügendes `mtime`):**
   - Auf fast jedem migrierten Laptop oder kopierten Familien-Fotoordner auf Windows ist `mtime` das Kopierdatum (z. B. `2026`), nicht das Entstehungsjahr (`2014` oder `Sommer 2023`). Wir extrahieren deterministisch Inhaltsdaten (Seite-1-Header in DE/EN/ES/PT, PDF-Metadaten, EXIF `DateTimeOriginal`) und messen den Delta-Gewinn gegenüber klassischem `mtime`-Filtering.
2. **OS-Provenienz (`WhereFroms` / `Zone.Identifier`) + Offline-Geo als Zero-LLM Context:**
   - Sowohl macOS (`kMDItemWhereFroms`) als auch Windows (NTFS Alternate Data Stream `:Zone.Identifier`!) speichern bei Downloads die Ursprungs-Domain (z. B. `.mx`-Uni-Portal) – selbst wenn die Datei `scan_0034.pdf` heißt. Kombiniert mit dem 3-MB-Offline-EXIF-Geocoder für Fotos ergibt das reichhaltigen Episoden-Kontext zu **0 ms LLM-Kosten**.
3. **Kalibrierte Cross-Modale Fusion + Adaptive Compute Routing (15 ms → 95 ms):**
   - Ein großes ungelöstes Praxisproblem bei einheitlichen Datei+Foto-Suchen ist die **Inkommensurabilität der Scores** (`BM25` $[0, \infty)$, `Qwen3-Reranker` Logits, `SigLIP 2` Sigmoid-Logits). Wir lernen auf dem `dev`-Split eine saubere Score-Kalibrierung + Query-Modalitäts-Gate und koppeln sie mit einem Confidence-Router, der eindeutige Dateinamen-Treffer nach 15 ms ohne Reranker ausliefert (gemessen als **Recall@1-vs.-Latenz-Pareto-Kurve**).

---

## 8. Meilensteine: Ziel Ende Januar 2027 (Bewerbungen Juni 2027)

- **Phase 0 – Ende Dez 2026 (Setup & Eval-Fundament):** Repo-Struktur, Search-Diary starten, Modell-Auswahl & ONNX/GGUF-Artefakte (`SigLIP 2`, `Qwen3-Embedding-0.6B`, `Qwen3-Reranker-0.6B`) + Offline-Geodaten verifizieren, `make_messy_corpus.py` (`eval/public`), `eval/personal` v1 (Dokumente + Fotos) sowie Eval-Harness + Baselines `B0`–`B2`.
- **Phase 1 – Januar 2027, Woche 1 (Ingestion, OS-Adapter, OCR, EXIF-Geo & `B3`):** Crawler mit Secret-Guard + Cloud-Stub-Schutz, Fast-Path-Parser, die 4 OS-Adapter für macOS & Windows (FS-Events, `Apple Vision` / `Windows.Media.Ocr` + `RapidOCR-ONNX`, Provenienz, Keychain/DPAPI + `SQLCipher`), EXIF + Offline-GeoNames-Resolver und Volltext-Baseline `B3`.
- **Phase 2 – Januar 2027, Woche 2 (Multimodale Embeddings, Hybrid & Priors `S1`–`S5`):** `Qwen3-Embedding-0.6B` (GGUF) vs. `bge-m3`, `SigLIP 2` (ONNX) für Fotos, Split-Context Identity Header, `Tantivy` + `USearch` Hybrid-Suche, episodische Zeit-/Geo-/Provenienz-Priors und kalibrierte Text/Foto-Fusion (`S1`–`S5`).
- **Phase 3 – Januar 2027, Woche 3 (Reranker, Adaptive Routing & Tauri v2 Spotlight-UI):** `Qwen3-Reranker-0.6B` + Adaptive Compute Routing (`S6`), Ceiling-Ablationen (`S7`: `Qwen3-4B`, LLM-Query-Rewrite), Live-Watcher-Daemon, minimalistisches Tauri-v2-Overlay (Mac + Windows) & Praxistest inkl. großer Windows-Fotosammlung.
- **Phase 4 – Januar 2027, Woche 4 (Finale Ablationsläufe, Packaging & Exa-Level Writeup):** Eingefrorener Komplettlauf `B0`–`S7` + Leave-One-Out auf `eval/personal` & `eval/public`, Pareto-Plots, Fehler-Taxonomie, Ein-Klick-Installer (Mac & Windows) und Veröffentlichung des technischen Retrieval-Writeups + öffentlichen Repos/Benchmarks.
- **Ab Februar 2027 (Alltagseinsatz) → Juni 2027 (Bewerbungen):** Laufendes Dogfooding im Alltag; im Juni 2027 gezielte Bewerbungen bei Search-/Retrieval-Teams mit fertigem System, reproduzierbarem Benchmark und Writeup.
