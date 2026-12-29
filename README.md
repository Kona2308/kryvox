# Kryvox

Leichter Windows-Browser mit Glasoptik, Seitenleiste und Desktop-Apps. Geschrieben in Rust, Seiten laufen in Microsoft WebView2.

![Startseite im Stil Liquid Glass](docs/bilder/liquid-glass.png)

## Installieren

1. [`KryvoxSetup.exe`](https://github.com/Kona2308/kryvox/releases/latest/download/KryvoxSetup.exe) herunterladen und starten.
2. „Installieren“ wählen. Administratorrechte sind nicht nötig.

Das Setup prüft, ob die WebView2-Laufzeit vorhanden ist. Fehlt sie, lädt es sie direkt von Microsoft und prüft vor dem Start die Signatur. Entfernen lässt sich Kryvox unter „Installierte Apps“.

Das Setup ist nicht signiert. Windows SmartScreen kann deshalb warnen. Prüfsummen stehen in `SHA256SUMS.txt` beim jeweiligen Release. Wer nichts installieren möchte, nimmt dort die einzelne `kryvox.exe`.

Entwickelt und getestet unter Windows 11 (64 Bit).

## Funktionen

- **Sieben Stile:** Liquid Glass, Glas klar, Glas getönt, Milchglas, Neumorph, Claymorph und Klassisch. Rundung, Unschärfe, Tönung, Lichtbrechung, Glanz, Kulisse und Übergänge sind einstellbar.
- **Desktop-Apps:** Website öffnen, „Teilen“, „Als Desktop-App speichern“. Die Seite bekommt ein eigenes Fenster, Symbol und eine Verknüpfung.
- **Seitenleiste** mit Panels für Discord, WhatsApp, Twitch, Spotify und eigene Seiten.
- **Tabs** oben oder seitlich, mit Schlafmodus und RAM-Ziel.
- **Erweiterungen** aus dem Chrome Web Store, zum Beispiel uBlock Origin Lite.
- **Themes** zum Speichern, Exportieren und Importieren, eigenes CSS, eigene Bilder und Töne.
- **Passwort-Import** aus Chrome, Edge, Opera, Brave, Firefox und Passwortmanagern per CSV-Datei.
- Lesezeichen, Verlauf, Downloads, private Fenster, Control-Panel und frei belegbare Tastenkürzel.

| Stile wählen | Als Desktop-App speichern |
| --- | --- |
| ![Designseite](docs/bilder/design.png) | ![Menü Teilen](docs/bilder/teilen.png) |

## Selbst bauen

Benötigt werden Rust (stable, MSVC) und Node.js 22.

    npm ci
    npm run check
    npm run build
    cargo build --release
    cargo build --release -p setup

Ergebnis: `target/release/kryvox.exe` und `target/release/KryvoxSetup.exe`. Die Oberfläche ist eingebettet, `npm run build` muss daher zuerst laufen. Symbole erzeugt `cargo run -p logo` neu.

## Startoptionen

| Option | Wirkung |
| --- | --- |
| `--reset-theme` | Aussehen auf Standard setzen |
| `--privat` | Privates Fenster öffnen |
| `--app=<Kennung>` | Gespeicherte Desktop-App öffnen |
| `--datenordner=<Ordner>` | Anderen Datenordner verwenden |
| `--messen=<Datei.json>` | Startzeiten in eine Datei schreiben |

Das Setup kennt `/silent`, `/nodesktop` und `/dir=<Ordner>`.

## Daten

Daten liegen in `%LOCALAPPDATA%\Kryvox`. Passwörter und Passkeys verwalten WebView2 und Windows, Kryvox speichert sie nicht selbst. Beim Import legt Kryvox sie verschlüsselt im Passwortspeicher seines WebView2-Profils ab. Dafür gibt es keine offizielle Schnittstelle. Passt das Format einer künftigen WebView2-Version nicht, bricht der Import ab, ohne etwas zu ändern.

Kryvox ist ein eigenständiges Projekt und steht in keiner Verbindung zu Apple, Microsoft, Opera oder Google.

## Lizenz

[MIT](LICENSE)
