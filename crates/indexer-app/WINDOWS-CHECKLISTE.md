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
| 6b | Mit `↓` ein Foto wählen, `Leertaste`. Einen Treffer mit `Alt+P` anheften, App neu starten. | Foto erscheint groß, `Esc` schließt. Der angeheftete Treffer steht im leeren Suchfeld |
| 7 | Ein Foto suchen, im Task-Manager den Speicher von `indexer-pur.exe` notieren. | Vorschaubild erscheint (spätestens bei der zweiten Suche), höchstens 1,3 GB |
| 8 | Symbol im Infobereich › „Beenden“, Task-Manager prüfen, App wieder öffnen. | Kein `indexer-pur.exe` läuft weiter. Nach dem Öffnen geht die Suche ohne neues Einlesen |
| 9 | Symbol im Infobereich › „Neu einlesen“, danach noch einmal suchen. | Kein Fehler „Zugriff verweigert“ |
| 10 | Unter „Einstellungen › Apps“ deinstallieren. Dann `%LOCALAPPDATA%\indexer-pur` löschen (Modelle, Index, Schlüssel). | App und Startmenü-Eintrag sind weg |

Bei Fehlern notieren: Schritt, genaue Meldung und `%LOCALAPPDATA%\indexer-pur\.indexer\daemon.log`.
