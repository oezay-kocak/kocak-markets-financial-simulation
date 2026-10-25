# Kocak Markets — Änderungs- und Prüfbericht

- **Datum:** 25. Oktober 2026
- **Offizieller Name:** Kocak Markets
- **Untertitel:** Financial & Economic Simulation | AI-Assisted Development

## Änderungen

- Öffentliche Präsentation in README, Case Study, Modellbeschreibung, Architektur und Demo-Dokumentation vereinheitlicht.
- Kurze GitHub-, Portfolio- und Bewerbungstexte auf Deutsch und Englisch vorbereitet; Banking, Business Analysis und KI-gestützte Entwicklung anhand vorhandener Funktionen und dokumentierter Arbeit eingeordnet.
- Qt-Fenstertitel, Startdialoge, Kopfzeile, Kommandohilfe und sichtbare Beschriftungen des älteren Tkinter-Einstiegs aktualisiert. Zwei veraltete UI-Hinweise auf die frühere Oberfläche durch aktuelle Nutzungshinweise ersetzt.
- Paketbeschreibung und Suchbegriffe aktualisiert. Die sechs aktuellen Dokumentationsbilder aus einer tatsächlich simulierten Welt neu erzeugt.

## Kompatibilität und Historie

Die bestehende V1 bleibt unverändert die fachliche Grundlage. Paketversion `0.2.0`, Python-Paket und Distribution `kojakstreet`, Startbefehl, Launcher, Klassenname `KojakStreetWindow`, Umgebungsvariable `KOJAKSTREET_DATA_DIR`, Speicherpfade, `spielstand.dat`, `kojakstreet.duckdb` und Checkpoint-Schemata bleiben erhalten. Qt erhält einen neuen Anzeigenamen, ohne den für Speicherpfade relevanten `applicationName` umzubenennen.

Der Arbeitsordner, vorhandene Build-Artefakte, die experimentelle EXE-Build-Identität und das bestehende Icon behalten ihre technischen Namen. Die experimentelle EXE wird weiterhin nicht als freigegebene Auslieferung dargestellt. Historische Berichte, Migrationsplan und ältere Bilder in `screenshots/` behalten ihren damaligen Namen; die aktuelle Produkttour verwendet `docs/assets/`.

Simulationskern, Adapter, Daten- und Persistenzmodule werden nicht geändert. Vorhandene Spielstände und Datenbanken werden nicht als Testdaten verwendet. Alle Laufzeitprüfungen verwenden isolierte Speicherorte. Bereits vorhandene, nicht eingecheckte V2-Audit-Dateien gehören nicht zu dieser Umbenennung.

## Prüfungen

Lokal geprüft unter Windows mit Python 3.12.14, PySide6 6.11.1, DuckDB 1.5.5, NumPy 2.5.1 und pyqtgraph 0.14.0. Dies ist kein neuer Nachweis für Linux, Python 3.11 oder entfernte GitHub-CI-Läufe.

| Prüfung | Ergebnis |
| --- | --- |
| Vollständige bestehende Testsuite | **732 von 732 bestanden**, keine Fehler und keine übersprungenen Tests; ein vollständiger Lauf in 1691,37 Sekunden (28 Minuten 11 Sekunden) |
| Zusätzliche gezielte UI-/Handelsprüfung | 3 bestanden: Fenstertitel, Kopfzeile sowie realer Spot-/Futures-/FX-Handel mit sauberem Beenden |
| Start über den tatsächlichen Qt-Einstieg und Live-Prozess (automatisiertes Qt-Offscreen-Rendering) | Bestanden: alle neun Ansichten, Handel, Monatsbericht, Speichern/Laden und identische viertägige Fortsetzung; 27,832 Sekunden |
| Wheel bauen, getrennt installieren und außerhalb des Checkouts starten | Bestanden: Paketimporte, kompatible Root-Module, Qt-Start und Beenden |
| Namen und Speicherpfade | Bestanden: neuer Anzeigename, Fenster- und Dialogtitel; Qt-`applicationName` und aufgelöster Speicherpfad unverändert; Kopfzeile bei 1366 und 1680 Pixeln lesbar |
| Screenshots | 6 neu erzeugt und visuell geprüft; Heterogeneous World, Seed 1729, 75 echte Tagesschritte; Welt-/Spieler-/RNG-Digest durch die Aufnahme unverändert |
| Python-Kompilierung und Änderungsformat | Bestanden für `src`, `tests`, `tools` und die geänderten Tkinter-Dateien; `git diff --check` ohne Befund |
| Veröffentlichungsdateien und interne Links | 29 Markdown-Dokumente und 297 lokale Links ohne Fehler; vorhandene, nicht eingecheckte V2-Audits separat behandelt |
| Bestandsschutz | Prüfsummen von 77 geschützten Dateien einschließlich vorhandenem Root-Spielstand, Simulationskern und Adaptern unverändert; 74 vorhandene V2-Audit-Dateien sowie Git-HEAD unverändert |

Der erste Pakettest stieß im temporären Windows-Verzeichnis auf einen Zugriffsfehler. Ein erster Startpfad-Test mit diesem Verzeichnis wurde beendet. Beide Prüfungen wurden mit frischen temporären Verzeichnissen innerhalb des Projektordners erfolgreich wiederholt; dafür war keine Änderung der Anwendung erforderlich.

Der vollständige Dokumentationsscan einschließlich der bereits vorhandenen V2-Audits meldet neun Befunde: sechs Verweise auf Verzeichnisse oder nicht zur Veröffentlichung ausgewählte Logs, zwei große JSON-Dateien und ein persönlicher Absolutpfad. Diese vorhandenen Dateien wurden nicht verändert. Die Prüfung der eigentlichen Veröffentlichungsdateien schließt ausschließlich diesen vorgefundenen, nicht eingecheckten Audit-Bestand aus.

## Veröffentlichungsstatus zum Abschluss der Umbenennungsprüfung

Zum Abschluss der oben dokumentierten Umbenennungsprüfung lagen alle Änderungen lokal vor; es erfolgten dabei kein GitHub-Push, keine Repository-Umbenennung und keine Änderung der GitHub-About-Einstellungen. Die anschließende Veröffentlichung wurde vom Projektinhaber ausdrücklich freigegeben. Sie verwendet ausschließlich das bestehende Repository und den vorgesehenen Branch, ohne V2-Audits, Force-Push oder Änderung der Sichtbarkeit. Die bestehende Git-Historie bleibt erhalten.

[README](../README.md) · [Case Study](project_background.md) · [Portfolio-Texte](portfolio_profile.md) · [Historische Prüfnachweise](portfolio-closeout-2026-10-08.md)
