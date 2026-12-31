# Checkliste: Lailaps auf einem echten Windows-PC

Windows 10/11, 64 Bit, Prozessor mit AVX2 (ab ca. 2013). **Nur** mit dem künstlichen Testkorpus prüfen, nicht mit privaten Ordnern.
Vorbereitung auf dem Mac: `eval/public/corpus` zippen, zusammen mit der `*-setup.exe` aus dem Actions-Artefakt auf den PC kopieren und das Korpus dort entpacken.

| # | Schritt | Erwartet |
|---|---|---|
| 1 | `*-setup.exe` doppelklicken. Bei der SmartScreen-Warnung „Weitere Informationen“ › „Trotzdem ausführen“ (nicht signiert). | Installation ohne Admin-Abfrage |
| 2 | „Lailaps“ im Startmenü öffnen. | Fenster öffnet sich, keine Meldung über fehlende DLLs, kein Konsolenfenster |
| 3 | „Einmalig 1,1 GB herunterladen“ lesen, das Fenster schließen, mit `Alt+Leertaste` zurückholen, dann „Jetzt herunterladen“. | Größe und Zielordner stehen im Fenster, der Fortschritt läuft als Prozentzahl. Danach fragt das Fenster ohne Neustart nach Ordnern |
| 4 | „Ordner wählen“ und den entpackten Korpus-Ordner nehmen. | „Schritt 1 von 3“ bis „Schritt 3 von 3“, am Ende „Lailaps ist bereit. Mit Alt+Leertaste jederzeit öffnen.“ Dauer notieren |
| 5 | WLAN/LAN trennen und suchen: `Studienbescheinigung von der Universität in Mexiko` | Passende Treffer, auch ohne Internet |
| 6 | Einen Treffer mit `Enter` öffnen, einen mit `Strg+Enter` im Explorer zeigen. | Datei öffnet sich, Explorer markiert die richtige Datei |
| 6a | Ein anderes Programm nach vorne holen, `Alt+Leertaste` drücken, dann noch einmal. | Suchfenster ohne Rahmen erscheint und verschwindet wieder, ebenso bei einem Klick daneben. Rechtsklick auf das Symbol im Infobereich › „Tastenkürzel“ zeigt einen Haken am aktiven Kürzel |
| 6a2 | „Beenden“, in einem anderen Programm (z. B. PowerToys) `Alt+Leertaste` belegen, Lailaps öffnen. | Meldung nennt das belegte und das neue Kürzel, das neue funktioniert |
| 6a3 | Alles nur mit der Maus: Ordner-Knopf im Suchfeld, Treffer anklicken, unten „Im Explorer zeigen“, „Anheften“, „Vorschau“, „Öffnen“, rechts „Pfad kopieren“. | Jeder Knopf tut, was er sagt; danach kann man sofort weitertippen |
| 6a4 | Fotos suchen (mehr als vier Treffer), mit `↓` `↑` `←` `→` durch das Raster gehen, dann `Strg` halten. Danach nach Unsinn suchen und „Ordner hinzufügen“ nehmen. | Auswahl springt zeilenweise und weiter zu den Dokumenten; Nummern stehen nur bei gehaltenem `Strg` auf den Kacheln. „Keine Treffer“ nennt die durchsuchten Ordner; nach dem Lesen stehen dort die alten und der neue |
| 6b | Mit `↓` ein Foto wählen, `Strg+Y`. Danach dasselbe mit einem Klick auf das Bild rechts, bei einem Touchscreen mit dem Finger. Einen Treffer mit `Alt+P` anheften, App neu starten. | Das Foto wächst sofort aus der Vorschau rechts heraus und schrumpft mit `Esc` oder `×` dorthin zurück, ohne Ruckeln. Der angeheftete Treffer steht im leeren Suchfeld |
| 6c | Eine PDF-Datei wählen, `Strg+Y`. Dasselbe mit einer passwortgeschützten PDF. | „Vorschau wird geladen …“, dann die erste Seite (Dauer notieren), mit dem Mausrad scrollbar. Geschützt: nur der Textausschnitt, keine Passwortabfrage |
| 6d | Einen Treffer und eine Foto-Kachel mit der Maus auf den Desktop, in eine neue Mail und in einen Upload-Dialog im Browser ziehen. Einmal mit `Esc` abbrechen. | Die Datei kommt als Kopie an, das Original bleibt liegen. Das Suchfenster bleibt beim Ziehen stehen |
| 6e | Eine OneDrive-Datei suchen, die nur online liegt (Wolken-Symbol), und ziehen. | Hinweis „liegt nur in der Cloud“, nichts wird heruntergeladen |
| 6f | Symbol im Infobereich › „Bei der Anmeldung starten“ (anfangs ohne Haken) anklicken, ab- und wieder anmelden. | Keine Admin-Abfrage. Symbol ist da, kein Fenster geht auf, `Alt+Leertaste` öffnet die Suche |
| 6g | Im Task-Manager unter „Autostart“ „Lailaps“ deaktivieren, dann das Menü wieder öffnen. | Der Haken ist weg. Ein Klick setzt ihn wieder, der Task-Manager zeigt „Aktiviert“ |
| 6h | Während die App läuft, sie noch einmal über das Startmenü öffnen. | Das Suchfenster erscheint, im Infobereich bleibt es bei einem Symbol |
| 7 | Ein Foto suchen, im Task-Manager den Speicher von `lailaps.exe` notieren. | Vorschaubild erscheint nach kurzer Zeit von selbst, vorher ein neutrales Bildzeichen, höchstens 1,3 GB |
| 7a | iPhone-Fotos (HEIC): vor Schritt 4 die Testdatei `crates/lailaps-os/src/ocr/fixtures/rotated.heic` in den Korpus-Ordner legen, jetzt `rotated` suchen. Fehlt das Vorschaubild: im Microsoft Store „HEIF-Bilderweiterungen“ und „HEVC-Videoerweiterungen“ installieren, im Installationsordner `lailaps.exe build --full --roots "<Korpus-Ordner>"` ausführen („Ordner neu lesen“ versucht unlesbare Fotos nicht noch einmal) und die App neu starten. | Die Datei wird auch ohne Erweiterungen über ihren Namen gefunden. Mit Erweiterungen zeigt das Vorschaubild oben Blau und Rot, unten Weiß und Grün |
| 8 | Symbol im Infobereich › „Beenden“, Task-Manager prüfen, App wieder öffnen. | Kein `lailaps.exe` läuft weiter. Nach dem Öffnen geht die Suche ohne neues Einlesen |
| 9 | Symbol im Infobereich › „Ordner neu lesen“, danach noch einmal suchen. | Kein Fehler „Zugriff verweigert“ |
| 10 | Unter „Einstellungen › Apps“ deinstallieren. Dann `%LOCALAPPDATA%\lailaps-data` löschen (Modelle, Index, Schlüssel). | App und Startmenü-Eintrag sind weg, im Task-Manager unter „Autostart“ steht nichts mehr |

Bei Fehlern notieren: Schritt, genaue Meldung und `%LOCALAPPDATA%\lailaps-data\.lailaps\daemon.log`.
