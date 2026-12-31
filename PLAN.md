# Masterplan: `lailaps` (Ende Dez 2026 – Januar 2027)

## 0. Kontext, Ziel & geschärfte Leitfrage

- **Ziel:** Ein blitzschneller, 100 % lokaler Datei- und Foto-Indexer mit minimalistischer Spotlight-Oberfläche für **macOS (MacBook Pro M5, 16 GB)** und **Windows (inkl. großer, unsortierter Fotosammlungen)** – gebaut als tiefes Search-/Retrieval-Engineering-Projekt mit rigoroser Evaluation, Ablationsstudie und technischem Writeup.
- **Bewusster Nicht-Scope:** Kein Chat, keine LLM-Textzusammenfassung im Suchpfad, kein Dokumenten-Verwaltungs-UI, keine Cloud-Sync-Features.

### Leitfrage (Pareto-Formulierung)
> **„Multimodales Known-Item Personal Retrieval unter striktem Hardware-Budget: Welche mehrstufige, plattformübergreifende Retrieval-Architektur maximiert `Recall@1` und `MRR` bei vagen, mehrsprachigen Episoden-Anfragen (DE/EN/ES/PT) über ~50.000 persönliche Dokumente, Scans und unsortierte Fotos – unter den Nebenbedingungen `< 120 ms` p95 Query-Latenz, `≤ 1,3 GB` warmem RAM-Footprint und `0 %` Regression auf exakten Dateinamen-/Keyword-Suchen gegenüber Betriebssystem-Suche und BM25?“**

---

## 1. Eval zuerst: Realistisches, leckfreies Eval-Set

### 1.1 Privater Benchmark (`eval/personal/`, gitignored: ~200–240 Queries, strikter Split `60 dev / 180 test`)
Referenzierung über `content_blake3` (damit Verschieben/Umbenennen die Ground Truth nicht bricht) und **Graded Relevance** (`2` = exakt gesuchte Datei/Version/Foto, `1` = ältere Version oder anderes Foto derselben Szene/Serie, `0` = falsch).

**Drei Erhebungsquellen gegen Lexical-Leakage-Bias:**
1. **Memory-First & Search-Diary (~80 Queries):** Reale Suchbedürfnisse aus dem Gedächtnis notieren, *bevor* im Dateisystem nachgesehen wird (erfundene Beispiele: *„Studienbescheinigung Auslandssemester“*, *„Mietvertrag Kaution“*, *„Garantie Waschmaschine“*) + laufendes Such-Tagebuch im Januar.
2. **Stratifiziertes 5-Sekunden-Flashcard-Sampling (~80 Queries):** Zufällige Stichprobe aus schweren Dateien/Fotos; Dokument/Foto wird maximal 5 Sekunden angezeigt, ausgeblendet, dann freie Suchformulierung aus der Erinnerungsperspektive.
3. **Foto- & Navigational-Slices (~60–80 Queries):**
   - Unsortierte Fotos (*„Hund im Schnee“*, *„Strand Sonnenuntergang“*, *„Kassenzettel abfotografiert auf Holztisch“*, *„Geburtstagskuchen im Garten 2019“*).
   - Kurze exakte Alltags-Queries (*„Rechnung 2024“*, *„package.json“*, *„Handbuch pdf“*) als Anti-Regressions-Test.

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
| **Dateisystem-Events** | `FSEvents` (`sinceWhen` im Adapter vorhanden) | `ReadDirectoryChangesW` |
| **Cloud-Stub-Schutz** | `SF_DATALESS` Flag (keine iCloud-Downloads triggern!) | `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` / `OFFLINE` (keine OneDrive-Downloads triggern!) |
| **Native Schnell-OCR** | Apple `Vision` (`VNRecognizeTextRequest`, auto DE/EN/ES/PT auf ANE) | `Windows.Media.Ocr` (WinRT) + `RapidOCR` (`onnxruntime`) als sprachstabiler Fallback |
| **Provenienz & Keystore** | `kMDItemWhereFroms` xattr; macOS Keychain | NTFS `Zone.Identifier` (`HostUrl` / `ReferrerUrl`); Windows Credential Manager / DPAPI |

**Laufende Aktualisierung (FEL-240):** Der Daemon beobachtet die indexierten Ordner und startet nach Änderungen `build --refresh` als eigenen Prozess mit Hintergrund-Priorität (5 s Ruhe abwarten, mindestens 30 s Abstand). Unveränderte Dateien (Pfad, `mtime`, Größe) liefern Text und Vektoren aus dem vorhandenen, versiegelten Index; danach tauscht der Daemon nur die Daten und behält die geladenen Modelle. Was bei gestopptem Daemon passiert ist, findet ein Abgleich beim Start, deshalb werden keine Event-IDs gespeichert. Ordner, die der Prozess gerade nicht lesen darf, behalten ihren letzten Stand.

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
- **Hybrid-Suche:** Multi-Field BM25F (`Tantivy`: `filename^3.0`, `folder_path^1.5`, `geo_provenance^2.0`, `header^2.0`, `body^1.0`, mehrsprachige Stoppwortfilterung DE/EN/ES/PT + ASCII-Folding; Wörter ab 5 Buchstaben auch als Teil längerer Wörter im Dateinamen, „Kaution“ → `Mietkautionsbürgschaft.pdf`) + exakte Vektorsuche (`USearch` fp16, kein HNSW: der Graph übersah bei kurzen Anfragen den besten Treffer) + File-Level-Aggregation (`top1 + 0.15 * top2` mit Längendämpfung).
- **Cross-Modal Fusion & Reranking:**
  - Parallel bei jeder Query (< 20 ms): Query-Vektor für `Qwen3-Embedding` (Text) + Query-Vektor für `SigLIP 2 Text-Tower` (Fotos) + BM25F.
  - *Nur Ablation, nicht im Produkt (FEL-242):* Text-Kandidaten (Top-20 Dateien) werden von **`Qwen3-Reranker-0.6B`** (GGUF Q8_0, ~600 MB) nachgerankt.
  - Kalibrierte Late-Fusion zwischen Text-Reranker-Logits und `SigLIP 2`-Foto-Scores (gelernt auf dem `dev`-Split), damit bei *„Foto vom Hund im Schnee“* Fotos oben stehen und bei *„Studienbescheinigung Mexiko“* das PDF (oder das abfotografierte Dokument!).
- **Zeit- & Typ-Filter aus der Anfrage:** Deterministischer Parser (< 1 ms, kein LLM) für Zeitangaben (*„letzten Sommer“*, *„2019“*) und Modalität (*„Foto/Bild“*, *„PDF“*, *„Folie“*, *„Tabelle“*) als **weicher Prior** (kein harter `mtime`-Filter!). Ausnahme: Ein explizit gewählter `/Ordner` ist ein **harter** Filter (§3.4).
- **Lokale LLM-Query-Umschreibung:** Im Live-Standardpfad **aus** (spart 2,5 GB RAM und ~500 ms); wird in Ablationsstufe `S7` als Offline-Ceiling bzw. optionaler „Deep-Search“-Fallback evaluiert.

### 3.4 Minimale UI (macOS & Windows)

Ein schwebendes Suchfeld, das auch Laien am Familien-PC ohne Erklärung bedienen: Spotlight-*Stil* ohne Apple-Logo, -Namen oder -Icons; Bedien-Vorbild zusätzlich [Maccy](https://github.com/p0deje/Maccy) (tastaturzentriert, dichte Liste, macht nur eine Sache). Kein Chat, keine generierten Antworten: nur eine gerankte Trefferliste mit Vorschau und Begründung.

**Quelle der Wahrheit** ist der Vertrag IPC v2 in `crates/lailaps-ipc` (`IpcRequest::Search { query, limit, request_id, scope, disabled_priors }`, `ListFolders`, `SearchHitDto` mit `modality`/`date`/`reasons`/`thumbnail_path`, `QueryPriorDto`, `FolderDto`) mit Fixture `ui/fixtures/ipc-v2.json` und Vertragstests auf beiden Seiten. `ui/app.js` spricht nur über `ui/backend.js` mit dem Daemon; im Browser antwortet `ui/mock.js` im selben Format. Markierung unten: ✅ = so in `ui/` bzw. im Vertrag umgesetzt, ⚠ = Lücke mit zuständigem Ticket.

**Fenster (Tauri-v2-Hülle, FEL-231).** ✅ Rahmenlos mit Glas-Effekt vom System (ab macOS 26 Liquid Glass, davor Vibrancy, Windows Acrylic), 720 px breit, im oberen Drittel des Bildschirms mit dem Mauszeiger, so hoch wie der Inhalt, hell/dunkel nach System. Globaler Hotkey `Alt+Leertaste` (macOS `⌥Leertaste`) holt es aus jedem Programm und räumt es wieder weg; drei weitere Kürzel stehen im Tray-Menü zur Wahl. Fokusverlust blendet aus, außer ein Dialog oder die Schnellvorschau ist offen oder eine Datei wird gerade herausgezogen. Ordnerwahl, „Ordner neu lesen“, „Fehlende Dateien herunterladen“, Kürzel und „Beenden“ liegen im Symbol in der Menüleiste bzw. im Infobereich; dieselben Schritte bietet das Fenster an, wenn sie nötig sind (siehe Einrichtung). Gehört das Kürzel beim Start schon einem anderen Programm, nimmt die App das nächste freie und sagt das in einem Dialog (FEL-292). „Bei der Anmeldung starten“ im selben Menü ist anfangs aus und gilt nur für den eigenen Benutzer (macOS Anmeldeobjekt über `SMAppService`, Windows `Run`-Schlüssel in HKCU, keine Admin-Rechte); der Haken zeigt, was das System meldet, auch nach einer Änderung in den Systemeinstellungen oder im Task-Manager. Bei der Anmeldung startet die App ohne Fenster. Natives `WKWebView` / `WebView2`. Mac-Programm: `make app` baut, signiert und installiert `Lailaps.app` nach `/Applications` (Daten in `~/Library/Application Support/lailaps`). ⚠ Auf Windows noch nicht gelaufen; Zeit bis zum Erscheinen (< 100 ms) nicht gemessen.

**Suchfeld, Ordner-Scope und Priors.**
- ✅ Platzhalter „Suchen … (/ für Ordner)“, mit Scope „In diesem Ordner suchen …“. Der Ordner-Knopf rechts im Feld öffnet dieselbe Auswahl wie `/`; schon getippte Wörter kommen danach zurück (FEL-293).
- **Slash-Scope ist ein harter Filter.** ✅ `/` am Feldanfang zeigt Ordnervorschläge aus dem Index (nicht aus dem Dateisystem): Name, grauer Elternpfad, Dateianzahl, max. 9 Zeilen. Gleichnamige Ordner erscheinen als Gruppe „Alle „Fotos““ (Union aller Ordner namens `Fotos`) plus Einzeleinträge. `/Fotos/2019` matcht die letzten Pfadsegmente; Groß-/Kleinschreibung und Akzente egal; Unterordner eingeschlossen; in der UI immer `/`, auch auf Windows. `Tab`/`Enter` übernimmt als Chip, Leerzeichen gehören zum Namen (`/Urlaub Bariloche`); heißt kein Ordner so, wird der längste exakte Name davor zum Chip und der Rest zur Suche (`/Fotos Hund`, FEL-295), `⌫` im leeren Feld entfernt den Chip, `×` am Chip ebenso. Der Chip zeigt im Tooltip alle enthaltenen Pfade. Im Vertrag ist `scope` eine Liste absoluter Ordnerpfade.
- **Invariante:** Eine Suche mit Scope liefert nie eine Datei außerhalb des Scopes (Test in FEL-230). ✅ Der Filter greift *während* BM25F-, USearch- und SigLIP-Suche, damit kleine Ordner nicht leer ausgehen.
- **Zeit- und Typ-Hinweise bleiben weiche Priors** (§3.3). ✅ Was der Parser verstanden hat, kommt als `priors` zurück und steht als Chip-Zeile „Verstanden: Typ: Foto · Zeit: Winter“ über der Liste. `×` schaltet einen Prior ab (Key geht in `disabled_priors`, gleiche Anfrage, Auswahl bleibt), ein zweiter Klick schaltet ihn wieder an. Abgeschaltet bleibt er nur, solange dieselbe Suche weitergeht (gleiche ersten zwei Buchstaben), eine neue beginnt mit allen (FEL-295). Begründung der Trennung: Den Ordner hat der Nutzer ausdrücklich gewählt, die Absicht ist sicher. Zeit/Typ sind aus Freitext geraten, und `mtime` lügt oft (§7.1); als harter Filter würden sie den Recall zerstören.

**Eine Suchstufe (FEL-242).** ✅ Jeder Tastendruck schickt sofort eine Suche mit neuer `request_id`; Antworten auf ältere IDs werden verworfen. `Enter`, `⌘/Ctrl+1–9` und die anderen Tasten warten auf die Antwort zur aktuellen Eingabe, damit nie ein Treffer der vorigen Suche aufgeht (FEL-288). Fußzeile: „N Treffer“, bei voller Antwort „Die 14 besten Treffer“, weil 14 die Obergrenze der Anfrage ist (FEL-300). Die frühere zweite Stufe `refined` (S6-Reranker + Router) ist aus dem Produkt entfernt: auf `eval/public` dev und dem Screenshot-Benchmark brachte sie dieselbe Qualität wie `S5` bei p95 226 bzw. 418 ms statt unter 80 ms, dazu 610 MB Download. Im Eval bleibt sie als Ablationsstufe; neu bewerten, wenn `eval/personal` echte Anfragen an lange Dokumente hat. Daemon-Seite: Überholte Anfragen in der Warteschlange werden mit `Error("superseded …")` übersprungen, eine laufende Suche wird nicht abgebrochen. Budget: `p95 < 120 ms` über die IPC.

**Ergebnisliste und Foto-Raster.**
- ✅ Dichte Liste, `limit` 14: Zeile 1 Dateiname, Zeile 2 Badge vom Daemon (`PDF · S. 1 · Spanisch · Aug 2024`) + Snippet. Links Foto-Thumbnail oder farbiges Typ-Kürzel (PDF, Dokument, Tabelle, Folien), rechts Hotkey-Hinweis `⌘1`–`⌘9` und ggf. Pin-Symbol. Anfragewörter ab 3 Zeichen werden in Name und Snippet hervorgehoben (akzentgefaltet, Wortanfang).
- **Foto-Raster-Regel:** ✅ Nur wenn unter den Treffern **≥ 3 Fotos** sind **und mindestens eins in den Top 3** steht, erscheint oben ein Raster „Fotos“ (alle Foto-Treffer, vier Kacheln je Zeile mit Monat/Jahr, FEL-294), darunter „Dokumente“. Sonst bleiben Fotos in der normalen Liste an ihrem Rang. So reißt ein einzelnes Foto die Liste nicht auseinander, und Fotos weit unten springen nicht über ein besseres Dokument. Navigation und `⌘1–9` folgen der Anzeige (erst Raster, dann Dokumente). Die Nummern auf den Kacheln erscheinen nur, solange `⌘`/`Ctrl` gedrückt ist.
- ✅ Fehlt ein Thumbnail noch, steht dort ein neutrales Bildzeichen; das Fenster fragt nach 0,3, 1,2 und 4 s noch einmal nach und tauscht nur das Bild aus (FEL-289).
- ✅ **Maus:** Ein Klick wählt aus, ohne die Liste neu aufzubauen, ein Doppelklick öffnet. Die Fußzeile hat Knöpfe „Öffnen“, „Im Finder/Explorer zeigen“, „Anheften“ und „Vorschau“ mit dem Kürzel daneben, „Pfad kopieren“ steht in der Vorschau-Spalte (FEL-293).
- ✅ Beim Tippen wächst das Fenster sofort, schrumpft aber erst 0,5 s nach der letzten Taste (FEL-298).
- Das Raster ist reine Darstellung. ⚠ FEL-232 muss deshalb den **Daemon-Rang** protokollieren, nicht die Anzeigeposition.

**Vorschau-Spalte rechts.** ✅ Großes Thumbnail (Foto, quadratisch; unbeschnitten erst nach dem offiziellen Lauf, FEL-294) bzw. die gefundene Textstelle als Zitat, ohne Textstelle das Typ-Kürzel groß (FEL-298), Dateiname, Badge, „Gefunden über“-Chips aus `reasons` (`filename`, `folder`, `text`, `ocr`, `image_content`, `place`, `date`, `modality`, `provenance`; Text rendert der Daemon, z. B. „enthält „Kaution““, „ähnliche Bedeutung“, „passendes Motiv“, „Ort Bariloche“; bei „enthält“ stehen nur Wörter, die in Name oder Textausschnitt wirklich vorkommen) und „Ordner“ = Elternordner (Home als `~`). ⚠ Daemon füllt Snippets und `thumbnail_path` noch nicht (FEL-229/FEL-231). Ein Klick auf das Bild öffnet dieselbe große Vorschau wie `⌘Y`.

**Tastenbelegung** (✅ in `app.js`; Modifier: macOS `⌘`/`⌥`, Windows `Ctrl`/`Alt`):

| Taste | Wirkung |
| --- | --- |
| `↑` `↓` (im Foto-Raster zeilenweise, dazu `←` `→` am Feldende) | Auswahl bewegen |
| `Enter` / Doppelklick | Öffnen |
| `⌘/Ctrl+Enter` | Im Finder/Explorer zeigen; Fotos aus einer Apple-Fotos-Mediathek in der Fotos-App (FEL-238) |
| `⌘/Ctrl+1–9` | Treffer 1–9 direkt öffnen |
| `⌘/Ctrl+Y` | Schnellvorschau, wie im Finder; die Leertaste tippt im Suchfeld immer ein Leerzeichen (FEL-295); macOS QuickLook (`qlmanage`), Windows zeigt Bilder (JPG, PNG, WebP, BMP) groß im Fenster, bei PDFs die erste Seite (`Windows.Data.Pdf` in einem PowerShell-Kindprozess, die WebView bekommt nur ein PNG), sonst Thumbnail bzw. Textausschnitt, auch bei geschützten oder kaputten PDFs. Reine Cloud-Dateien werden dafür nicht heruntergeladen. `Esc`, `Leertaste` oder noch einmal `⌘/Ctrl+Y` schließt |
| `⌥P` / `Alt+P` | Anheften / lösen |
| `⌘/Ctrl+C` (ohne Textauswahl im Feld) | Pfad kopieren |
| `/` am Feldanfang · `Tab` · `⌫` im leeren Feld | Ordner wählen · übernehmen · Chip entfernen |
| `Esc` | Leert Feld *und* Scope; ist beides leer, schließt das Fenster |

✅ Die Hinweise zeigen auf macOS `⌘`/`⌥`, sonst `Strg`/`Alt`; die Tasten funktionieren überall mit beiden.

**Drag & Drop.** Treffer (Zeile oder Kachel) in andere Programme ziehen (Mail, Upload-Dialog, Explorer). ✅ Die Seite meldet nur den Beginn, die Hülle startet den Datei-Drag des Systems (`crates/lailaps-app/src/drag.rs`; macOS `NSDraggingSession`, Windows `SHDoDragDrop`). Immer Kopie, nie Verschieben; nur Pfade, die der Daemon als Treffer geliefert hat, und dieselben Dateitypen wie beim Öffnen. Reine Cloud-Dateien werden dafür nicht heruntergeladen, es erscheint ein Hinweis. ⚠ Mit der Maus noch auf keinem System geprüft.

**Leeres Feld, Pins und Verlauf.** ✅ Ohne Eingabe zeigt das Fenster „Angeheftet“ und „Zuletzt geöffnet“ (nur Dateien, die sich über die Suche wirklich öffnen oder zeigen ließen, max. 5, Angeheftete nicht doppelt). „Verlauf löschen“ steht in der Fußzeile, „Aus Verlauf entfernen“ in der Vorschau-Spalte (FEL-296). Gibt es beides noch nicht, stehen dort drei anklickbare Beispielsuchen und das aktive Tastenkürzel (FEL-292). **Pins und Verlauf verändern das Ranking nicht** (Eval bleibt sauber): Ein angehefteter Treffer bekommt nur das Pin-Symbol. ✅ Beides liegt verschlüsselt in `.lailaps/home.json` (gleicher Schlüssel wie der Index). Die App speichert nur Pfade, die der Daemon als Treffer geliefert hat, und überschreibt die Datei nicht, wenn sie sich nicht lesen ließ.

**Leer- und Fehlerzustände.**
- ✅ **Einrichtung (FEL-290):** Fehlende Modelle und fehlende Ordner sind eigene Zustände im Fenster, mit Größe, Quelle und Zielordner bzw. Erklärung und einem Knopf für den nächsten Schritt („Jetzt herunterladen“, „Ordner wählen“). Nach dem Download geht es ohne Neustart weiter; ein abgebrochenes erstes Lesen läuft beim nächsten Start von selbst weiter.
- ✅ **Lesen der Ordner (FEL-291):** „Schritt 1–3 von 3“ (Dateien lesen, Texte auswerten, Fotos auswerten) mit Prozentzahl je Schritt; Schritt 1 hat noch keine, weil der Index-Aufbau dafür keinen Stand meldet. Solange sucht das Fenster nicht, danach läuft die offene Suche von selbst. „Lailaps ist bereit. Mit ⌥ Leertaste jederzeit öffnen.“ verschwindet nach 8 s im Vordergrund.
- ✅ **Fehler** sagen, was nicht ging und was zu tun ist, mit Knopf; die technische Ausgabe steht hinter „Log anzeigen“. Meldungen des Daemons zeigt das Fenster nie wörtlich. Antwortet er nicht: „Die Suche antwortet nicht“ + „Suche neu starten“.
- ✅ Der Hund steht nur dort, wo sonst nichts steht: erster Start, Lesen, keine Treffer.
- ✅ Keine Treffer (FEL-297): kurzer Tipp (weniger Wörter, nur ein Ort oder ein Jahr), dazu die durchsuchten Ordner und **„Ordner hinzufügen“** (behält die bisherigen und liest alles neu); mit Scope stattdessen „Keine Treffer in „Fotos““ + **„Überall suchen“** (entfernt den Chip).
- ✅ Kein Ordner passt: „Kein Ordner heißt „…“. Tippe weiter oder lösche den Schrägstrich, um normal zu suchen.“
- ✅ Schlägt Öffnen, Zeigen, Ziehen oder die Vorschau fehl, nennt der Hinweis die Aktion und den Grund: verschoben oder gelöscht, keine Berechtigung, Programm oder Skript, nur in der Cloud, Fotos nicht freigegeben (FEL-300). Die Hülle liefert dafür kurze Kennungen, die Texte stehen in `ui/app.js`.
- ⚠ Suchen schon während des ersten Lesens (Pass 1 durchsuchbar, Pass 2 läuft) und „N Cloud-Platzhalter übersprungen“ (iCloud/OneDrive, nie herunterladen, §5): Dafür fehlt ein Feld im Vertrag (FEL-229/FEL-231).

**Datenschutz.**
- ✅ Keine Netzwerkzugriffe aus der WebView: CSP `default-src 'self'; img-src 'self' data: asset: http://asset.localhost; style-src 'self' 'unsafe-inline'; script-src 'self'`; keine externen Fonts, CDNs oder Telemetrie.
- ✅ Einzige Tür nach außen ist `backend.js` → Tauri-Befehle → lokale IPC (Unix Domain Socket / Named Pipe, §6). `thumbnail_path` ist immer ein lokaler Pfad, nie eine URL, und kommt über das Tauri-Asset-Protokoll. ⚠ Der Asset-Scope muss auf den Thumbnail-Cache beschränkt sein, sonst kann die WebView beliebige Dateien lesen (FEL-231).
- Mock und Fixture enthalten nur synthetische Daten. Geöffnete Treffer als Relevanz-Urteile nur nach `eval/personal/` (FEL-232, abschaltbar).

**Barrierefreiheit.** ✅ `role="dialog"`, beschriftetes Eingabefeld, Chip-Knöpfe mit `aria-label`, sichtbarer Fokus an Chips, `prefers-reduced-motion`. ✅ Listen und Raster haben `listbox`/`group`/`option`-Rollen, das Suchfeld nennt die Auswahl über `aria-activedescendant`; eine unsichtbare Zeile sagt Trefferzahl, „Keine Treffer“, Fehler und Hinweise an, sobald das Tippen pausiert. Schrift ab 11 px, Klickflächen ab 24 px, Textkontrast ab 4,5:1 auf einfarbigem Grund gemessen (FEL-299). ⚠ Mit VoiceOver/Narrator und auf echtem Glas noch nicht geprüft.

**Entschiedene Fragen (22.12.2026).**
1. *Mehrere Ordner-Chips gleichzeitig?* **nein, ein Chip.** Den häufigsten Fall (mehrere Ordner gleichen Namens) deckt schon „Alle „Fotos““ ab. Ein Chip hält das Bild „ich suche nur hier“ für Laien eindeutig; mehrere Chips würfen die Frage UND oder ODER auf. Der Vertrag (`scope: Vec<String>`) erlaubt mehrere Ordner später ohne IPC-Änderung, wenn FEL-232 (Anteil Scope-Suchen) Bedarf zeigt. Ein neues `/` ersetzt den bestehenden Chip (heutiges Verhalten).
2. *Ordner-Vorschläge auch mitten in der Anfrage?* **nur am Feldanfang** (heutiges Verhalten). Mitten im Text ist `/` mehrdeutig (`1/2019`, `und/oder`, eingefügte Pfade), und ein unerwartet aufklappendes Menü stört beim Tippen. Wer nachträglich einschränken will, setzt den Cursor an den Anfang und tippt `/`. Im Praxistest beobachten, ob jemand `/` hinten versucht.
3. *Leeres Feld mit Scope = „neueste Dateien im Ordner“?* **ja**, als klar beschriftete Liste „Neueste in „Fotos““, sortiert nach Inhaltsdatum (EXIF-Aufnahmedatum für Fotos, sonst `date` wie im Vertrag), kein Relevanz-Ranking. Damit ist ein gewählter Ordner sofort nützlich („die Fotos von letzter Woche“). ✅ Leere `query` plus Scope: Der Daemon antwortet mit den neuesten Dateien, nach Datum absteigend (FEL-240). In FEL-232 diese Öffnungen nicht als Antwort auf eine Anfrage werten. Ohne Scope bleibt das leere Feld bei Pins/Verlauf.

---

## 4. Ablationsplan

Ein-Variablen-Leiter auf eingefrorenem `test`-Split + **Leave-One-Out (LOO)** auf dem Endsystem `S5` (der Reranker `S6` ist seit FEL-242 nicht mehr im Produkt):

1. **`B0`** – OS-Suche Raw (`mdfind` / Windows Search)
2. **`B1`** – OS-Suche Fair (Stopwords entfernt + OR-Fallback)
3. **`B2`** – Dateiname + Ordnerpfad + EXIF-Text BM25
4. **`B3`** – Volltext + OS-OCR Multi-Field BM25F (ohne Vektoren)
5. **`S1`** – Dense Text Only: `bge-m3` (naive 500-Token-Chunks)
6. **`S2`** – Dense Text Only: `Qwen3-Embedding-0.6B` (Instruction-Prompt, 512d vs. 1024d Matryoshka)
7. **`S3`** – Repräsentation: `1 Vektor/Dokument` vs. `Split-Context Identity Header + File-Aggregation`
8. **`S4`** – Hybrid Text (`S3` + `B3` BM25F) + **Multimodal `SigLIP 2`** (unkalibrierte vs. kalibrierte Text/Foto-Fusion)
9. **`S5`** – `+ Episodische Priors`: `event_date` & EXIF-Datum vs. `mtime`, Offline-EXIF-Geo, Download-Provenienz (`WhereFroms` / `Zone.Identifier`), neueste Version zuerst bei fast gleichem Text (FEL-256, im LOO als `S5-no-versions`), Dateityp-Prior aus der Query (`Excel`, `Word`, `slides`, `PDF`; `S5-no-file-type-prior`) und Stichwort-Treffer gewichtet nach dem abgedeckten Anteil der Query, ein als Zeit verstandenes Jahr zählt dabei nicht als Wort (`S5-no-coverage`, beide FEL-257), dazu Tippfehler-Hilfe: Zu einem Wort, das in keiner Datei steht und nach Tippfehler aussieht, kommt das ähnlichste vorhandene Wort dazu (FEL-258), und Nummern-Regel: Steht eine Nummer oder ein Code der Query genau so in einer Datei, zählt das als starker Stichwort-Beleg (FEL-259)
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

## 8. Meilensteine: Ziel Ende Januar 2027

- **Phase 0 – Ende Dez 2026 (Setup & Eval-Fundament):** Repo-Struktur, Search-Diary starten, Modell-Auswahl & ONNX/GGUF-Artefakte (`SigLIP 2`, `Qwen3-Embedding-0.6B`, `Qwen3-Reranker-0.6B`) + Offline-Geodaten verifizieren, `make_messy_corpus.py` (`eval/public`), `eval/personal` v1 (Dokumente + Fotos) sowie Eval-Harness + Baselines `B0`–`B2`.
- **Phase 1 – Januar 2027, Woche 1 (Ingestion, OS-Adapter, OCR, EXIF-Geo & `B3`):** Crawler mit Secret-Guard + Cloud-Stub-Schutz, Fast-Path-Parser, die 4 OS-Adapter für macOS & Windows (FS-Events, `Apple Vision` / `Windows.Media.Ocr` + `RapidOCR-ONNX`, Provenienz, Keychain/DPAPI + `SQLCipher`), EXIF + Offline-GeoNames-Resolver und Volltext-Baseline `B3`.
- **Phase 2 – Januar 2027, Woche 2 (Multimodale Embeddings, Hybrid & Priors `S1`–`S5`):** `Qwen3-Embedding-0.6B` (GGUF) vs. `bge-m3`, `SigLIP 2` (ONNX) für Fotos, Split-Context Identity Header, `Tantivy` + `USearch` Hybrid-Suche, episodische Zeit-/Geo-/Provenienz-Priors und kalibrierte Text/Foto-Fusion (`S1`–`S5`).
- **Phase 3 – Januar 2027, Woche 3 (Reranker, Adaptive Routing & Tauri v2 Spotlight-UI):** `Qwen3-Reranker-0.6B` + Adaptive Compute Routing (`S6`), Ceiling-Ablationen (`S7`: `Qwen3-4B`, LLM-Query-Rewrite), Live-Watcher-Daemon, minimalistisches Tauri-v2-Overlay (Mac + Windows) & Praxistest inkl. großer Windows-Fotosammlung.
- **Phase 4 – Januar 2027, Woche 4 (Finale Ablationsläufe, Packaging & Writeup):** Eingefrorener Komplettlauf `B0`–`S7` + Leave-One-Out auf `eval/personal` & `eval/public`, Pareto-Plots, Fehler-Taxonomie, Ein-Klick-Installer (Mac & Windows) und Veröffentlichung des technischen Retrieval-Writeups + öffentlichen Repos/Benchmarks.
- **Ab Februar 2027:** Laufender Alltagseinsatz.
