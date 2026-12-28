# Checkliste: Indexer Pur auf einem echten Windows-PC

Windows 10/11, 64 Bit, Prozessor mit AVX2 (ab ca. 2013). **Nur** mit dem künstlichen Testkorpus prüfen, nicht mit privaten Ordnern.
Vorbereitung auf dem Mac: `eval/public/corpus` zippen, zusammen mit der `*-setup.exe` aus dem Actions-Artefakt auf den PC kopieren und das Korpus dort entpacken.

| # | Schritt | Erwartet |
|---|---|---|
| 1 | `*-setup.exe` doppelklicken. Bei der SmartScreen-Warnung „Weitere Informationen“ › „Trotzdem ausführen“ (nicht signiert). | Installation ohne Admin-Abfrage |
| 2 | „Indexer Pur“ im Startmenü öffnen. | Fenster öffnet sich, keine Meldung über fehlende DLLs, kein Konsolenfenster |
| 3 | Rückfrage zu den Modellen lesen, dann „Herunterladen“. | Größe und Zielordner stehen in der Frage, Fortschritt unter dem Suchfeld |
| 4 | „Ordner wählen“ und den entpackten Korpus-Ordner nehmen. | Status „Einlesen“, am Ende „Index aktuell“. Dauer notieren |
| 5 | WLAN/LAN trennen und suchen: `Studienbescheinigung von der Universität in Mexiko` | Passende Treffer, auch ohne Internet |
| 6 | Einen Treffer mit `Enter` öffnen, einen mit `Strg+Enter` im Explorer zeigen. | Datei öffnet sich, Explorer markiert die richtige Datei |
| 6a | Ein anderes Programm nach vorne holen, `Alt+Leertaste` drücken, dann noch einmal. | Suchfenster ohne Rahmen erscheint und verschwindet wieder, ebenso bei einem Klick daneben. Rechtsklick auf das Symbol im Infobereich › „Tastenkürzel“ zeigt einen Haken am aktiven Kürzel |
| 6b | Mit `↓` ein Foto wählen, `Leertaste`. Danach dasselbe mit einem Klick auf das Bild rechts, bei einem Touchscreen mit dem Finger. Einen Treffer mit `Alt+P` anheften, App neu starten. | Das Foto wächst sofort aus der Vorschau rechts heraus und schrumpft mit `Esc` oder `×` dorthin zurück, ohne Ruckeln. Der angeheftete Treffer steht im leeren Suchfeld |
| 6c | Eine PDF-Datei wählen, `Leertaste`. Dasselbe mit einer passwortgeschützten PDF. | „Vorschau wird geladen …“, dann die erste Seite (Dauer notieren), mit dem Mausrad scrollbar. Geschützt: nur der Textausschnitt, keine Passwortabfrage |
| 6d | Einen Treffer und eine Foto-Kachel mit der Maus auf den Desktop, in eine neue Mail und in einen Upload-Dialog im Browser ziehen. Einmal mit `Esc` abbrechen. | Die Datei kommt als Kopie an, das Original bleibt liegen. Das Suchfenster bleibt beim Ziehen stehen |
| 6e | Eine OneDrive-Datei suchen, die nur online liegt (Wolken-Symbol), und ziehen. | Hinweis „liegt nur in der Cloud“, nichts wird heruntergeladen |
| 6f | Symbol im Infobereich › „Bei der Anmeldung starten“ (anfangs ohne Haken) anklicken, ab- und wieder anmelden. | Keine Admin-Abfrage. Symbol ist da, kein Fenster geht auf, `Alt+Leertaste` öffnet die Suche |
| 6g | Im Task-Manager unter „Autostart“ „Indexer Pur“ deaktivieren, dann das Menü wieder öffnen. | Der Haken ist weg. Ein Klick setzt ihn wieder, der Task-Manager zeigt „Aktiviert“ |
| 6h | Während die App läuft, sie noch einmal über das Startmenü öffnen. | Das Suchfenster erscheint, im Infobereich bleibt es bei einem Symbol |
| 7 | Ein Foto suchen, im Task-Manager den Speicher von `indexer-pur.exe` notieren. | Vorschaubild erscheint (spätestens bei der zweiten Suche), höchstens 1,3 GB |
| 7a | iPhone-Fotos (HEIC): vor Schritt 4 die Testdatei `crates/indexer-os/src/ocr/fixtures/rotated.heic` in den Korpus-Ordner legen, jetzt `rotated` suchen. Fehlt das Vorschaubild: im Microsoft Store „HEIF-Bilderweiterungen“ und „HEVC-Videoerweiterungen“ installieren, im Installationsordner `indexer-pur.exe build --full --roots "<Korpus-Ordner>"` ausführen („Neu einlesen“ versucht unlesbare Fotos nicht noch einmal) und die App neu starten. | Die Datei wird auch ohne Erweiterungen über ihren Namen gefunden. Mit Erweiterungen zeigt das Vorschaubild oben Blau und Rot, unten Weiß und Grün |
| 8 | Symbol im Infobereich › „Beenden“, Task-Manager prüfen, App wieder öffnen. | Kein `indexer-pur.exe` läuft weiter. Nach dem Öffnen geht die Suche ohne neues Einlesen |
| 9 | Symbol im Infobereich › „Neu einlesen“, danach noch einmal suchen. | Kein Fehler „Zugriff verweigert“ |
| 10 | Unter „Einstellungen › Apps“ deinstallieren. Dann `%LOCALAPPDATA%\indexer-pur` löschen (Modelle, Index, Schlüssel). | App und Startmenü-Eintrag sind weg, im Task-Manager unter „Autostart“ steht nichts mehr |

Bei Fehlern notieren: Schritt, genaue Meldung und `%LOCALAPPDATA%\indexer-pur\.indexer\daemon.log`.
