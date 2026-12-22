# AGENTS.md – indexer-pur

## Projektziel & Kernregeln

`indexer-pur` ist ein **100 % lokaler, plattformübergreifender (macOS + Windows) Known-Item Datei- und Foto-Indexer** mit minimalistischem Spotlight-Suchfeld. Es ist ein fokussiertes Search/Retrieval-Engineering-Projekt (**Ziel: Ende Januar 2027**, Bewerbungs-Showcase: Juni 2027; Ergebnis: tiefes technisches Retrieval-Writeup auf Exa-Niveau + echter Alltagseinsatz auf MacBook Pro M5 16 GB sowie Windows-PC mit großen unsortierten Fotosammlungen).

### Nicht verhandelbare Leitplanken
1. **Kein Chat / kein RAG-Assistent:** Die Ausgabe ist eine blitzschnell gerankte Ergebnisliste von Dateien/Fotos mit Vorschau (QuickLook/Thumbnail) und Begründungs-Snippet – kein generativer Chat.
2. **100 % lokal zur Laufzeit:** Null ausgehende Netzwerkverbindungen im Such- und Indexierbetrieb (`HF_HUB_OFFLINE=1`, lokale IPC über Unix Domain Socket auf macOS bzw. Named Pipe auf Windows). Modelle und Offline-Geodaten werden ausschließlich in einem expliziten `setup`-Schritt mit gepinnten Hashes geladen.
3. **Private Daten verlassen nie das Gerät – auch nicht über Git:**
   - Reale persönliche Queries, Dateipfade oder Trefferlisten liegen ausschließlich unter `eval/personal/` (in `.gitignore`).
   - Ins Repository gehören nur Code, das synthetische öffentliche Benchmark-Set (`eval/public/`) sowie aggregierte Metrik-Tabellen ohne private Dateinamen.
4. **Eval-First:** Jede Änderung an Parsing, Chunking, Tokenisierung, Embeddings, Fusion, Zeit-/Geo-Priors oder Reranking wird gegen das Eval-Harness (`dev`-Split zum Tunen; `test`-Split bleibt bis zu offiziellen Ablationsläufen unangetastet!) gemessen (`Recall@1`, `Recall@5`, `MRR@10`, `NDCG@5`, `p50/p95`-Latenz, `phys_footprint` / Working-Set-RAM).
5. **Cross-Platform durch portable Runtimes statt doppelter Codebasis:**
   - **90 %+ geteilter Kern:** Inference über **ONNX Runtime** (`SigLIP 2` für Fotos, optional Text/OCR) und **`llama.cpp` / GGUF** (`Qwen3-Embedding-0.6B`, `Qwen3-Reranker-0.6B`), niemals Apple-exklusives MLX als einzige Runtime ohne Windows-Pfad.
   - **OS-spezifischer Code nur hinter 4 schmalen Adaptern:**
     1. `FsWatcher` (macOS `FSEvents` mit persistenter `EventId` / Windows `ReadDirectoryChangesW` bzw. USN-Fallback)
     2. `OcrEngine` (macOS `Apple Vision` / Windows `Windows.Media.Ocr` + `RapidOCR-ONNX` Fallback)
     3. `ProvenanceReader` (macOS `kMDItemWhereFroms` xattr + `SF_DATALESS` iCloud-Check / Windows `Zone.Identifier` ADS + `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS` OneDrive-Check)
     4. `Keystore` (macOS Keychain / Windows Credential Manager & DPAPI für den `SQLCipher`-Schlüssel)
6. **Hardware-Budget (16-GB-Laptop / normaler Windows-PC):**
   - Warmer Such-Footprint: **≤ 1,3 GB RAM**, `p95` Suchlatenz **< 120 ms**.
   - Hintergrund-Indexierung strikt gedrosselt (macOS `QOS_CLASS_BACKGROUND` + `PRIO_DARWIN_BG`; Windows `PROCESS_MODE_BACKGROUND_BEGIN` / `BELOW_NORMAL_PRIORITY_CLASS`), keine Cloud-Stub-Downloads auslösen (iCloud / OneDrive!), doppelter Secret-Schutz (Pfad-Blocklist + Content-Regex vor Index-Write).
7. **Git-Workflow (niemals selbst committen oder pushen):**
   - Niemals eigenständig `git commit` oder `git push` ausführen.
   - Immer wenn eine Aufgabe / ein Ticket abgeschlossen ist, am Ende der Antwort die fertigen Terminal-Commands zum Selbstausführen (`git add ...`, `git commit -m "..."`, `git push`) angeben.
8. **Linear als gemeinsames Status-Board (mehrere Agenten parallel):**
   - Vor Arbeitsbeginn das Ticket in Linear lesen: Steht dort schon ein anderer Agent als aktiv, nicht dieselben Dateien bearbeiten, sondern abstimmen oder ein anderes Ticket nehmen.
   - Sobald du an einem Ticket arbeitest: Ticket auf „In Progress“ setzen und einen Kommentar schreiben mit Agent/Modell, Branch bzw. Worktree und den Crates/Dateien, die du anfasst.
   - Bei Fund außerhalb deines Bereichs (z. B. Fehler in einer Crate, die ein anderer Agent bearbeitet): als Kommentar am betroffenen Ticket festhalten (Datei, Zeile, Fehlermeldung, Vorschlag), nicht selbst ändern.
   - Beim Abschluss oder Abbruch: kurzen Stand kommentieren (was fertig ist, was offen ist) und den Status entsprechend anpassen.
   - Keine privaten Daten in Linear: keine echten Dateinamen, Pfade, Queries oder Trefferlisten aus `eval/personal/` (Regel 3).

Alle Details zu Architektur, Baselines, Ablationsstufen und Meilensteinen stehen in [PLAN.md](./PLAN.md).
