# Huthcard - Zeiterfassung mit Magnetkartenleser

Dieses Projekt liefert eine komplette Lösung für die Zeiterfassung auf einem Raspberry Pi mit DietPi. Es besteht aus einem robusten Rust-Backend, einem Rust-Daemon für den USB-Magnetkartenleser sowie einer Next.js-Weboberfläche, die die erfassten Zeiten in Echtzeit darstellt.

## Architektur

- **huthcard-server (Rust)**: HTTP-API mit SQLite-Datenbank. Verwaltet alle Buchungen, erzeugt automatisch Start-/Stopp-Paare und stellt die Daten für das Frontend bereit.
- **huthcard-reader (Rust)**: Lauscht auf dem USB-Input-Device des Kartenlesers, wandelt die Tasten-Events in Kartennummern um und meldet jeden Swipe an die API.
- **web (Next.js)**: Zeigt die letzten Buchungen und Statistiken an. Die Anwendung läuft hinter nginx und ruft das Backend via REST ab.

Ein Swipe startet eine Zeitbuchung. Derselbe Ausweis beendet die offene Buchung. Alle Daten landen in einer SQLite-Datei (`/opt/huthcard/data/huthcard.db`).

## Installation auf DietPi

1. Repository auf dem Zielsystem klonen und in den Ordner wechseln:
   ```bash
   git clone https://github.com/<dein-user>/huthcard.git
   cd huthcard
   ```
2. Installationsskript als root ausführen:
   ```bash
   sudo ./install.sh
   ```

Das Skript erledigt automatisch:
- apt-Abhängigkeiten, Node.js 20 sowie Rustup installieren.
- Systembenutzer `huthcard` anlegen und den kompletten Projektstand nach `/opt/huthcard` synchronisieren.
- Beide Rust-Projekte in Release-Qualität bauen und nach `/opt/huthcard/bin` kopieren.
- Die Next.js-App direkt in `/opt/huthcard/web` per `npm ci` installieren und `next build` ausführen (Build-Artefakte bleiben dort bestehen).
- Beispielkonfigurationen nach `/etc/huthcard/*.env` kopieren (nur wenn noch nicht vorhanden).
- systemd-Units (`huthcard-server`, `huthcard-reader`, `huthcard-web`) installieren/aktivieren.
- nginx mit dem Reverse-Proxy-Setup aus `nginx/huthcard.conf` konfigurieren.

> **Wichtig:** Nach der Installation unbedingt `/etc/huthcard/reader.env` öffnen und `READER_DEVICE` auf den richtigen Pfad des Kartenlesers setzen (z. B. `/dev/input/by-id/...`). Anschließend die Dienste neu starten (`sudo systemctl restart huthcard-reader`).

## Dienste & Prüfung

- Status prüfen: `systemctl status huthcard-server` (analog für reader/web)
- Logs streamen: `journalctl -u huthcard-server -f`
- Nginx-Konfiguration testen: `sudo nginx -t`

Die Weboberfläche ist nach erfolgreicher Installation unter `http://<PI-IP>/` erreichbar.

## Konfiguration

Alle Laufzeitvariablen liegen in `/etc/huthcard/`:

- `server.env` – `HUTHCARD_BIND`, `HUTHCARD_DB_PATH` (Standard `/opt/huthcard/data/huthcard.db`)
- `reader.env` – `READER_DEVICE`, `HUTHCARD_ENDPOINT`, `READER_RETRY_SECS`
- `web.env` – `API_BASE_URL`, `PORT`, `NODE_ENV`

Nach Änderungen die entsprechenden Dienste neu starten.

## API-Überblick

| Endpoint | Methode | Beschreibung |
| --- | --- | --- |
| `/api/swipe` | POST `{ "card_id": "123" }` | Startet oder beendet eine Buchung. |
| `/api/entries?limit=200` | GET | Liefert die letzten Buchungen inkl. Label und Zeitstempeln. |
| `/api/cards` | GET | Listet alle bekannten Karten. |
| `/api/cards/{card_id}` | PUT `{ "label": "Max" }` | Setzt oder überschreibt die Bezeichnung einer Karte. |
| `/health` | GET | Gesundheitstest (liefert `ok`). |

Die Next.js-App konsumiert ausschließlich `/api/entries`. Eigene Integrationen können dieselben Endpunkte verwenden.

## Entwicklung & Tests

### Server lokal starten
```bash
cd server
cargo run
```
Die API lauscht dann auf `0.0.0.0:8080` (per `HUTHCARD_BIND` anpassbar).

### Kartenleser-Daemon testen
```bash
cd reader-daemon
cargo run -- --device /dev/input/eventX --endpoint http://127.0.0.1:8080/api/swipe
```
Je nach System braucht der Prozess Zugriff auf das Input-Gerät (`sudo` bzw. Mitgliedschaft in der Gruppe `input`).

### Frontend entwickeln
```bash
cd web
npm install
npm run dev
```
Die Entwicklungsinstanz läuft auf `http://localhost:3000`. Über `API_BASE_URL=http://localhost:8080 npm run dev` lässt sich die API konfigurieren.

## Wartung

- Datenbank-Backup: `/opt/huthcard/data/huthcard.db` regelmäßig sichern.
- Updates: neues Git-Release ziehen, `./install.sh` erneut ausführen (führt erneuten Build/Deploy aus), danach ggf. Dienste neu starten.

Viel Erfolg mit der Huthcard-Zeiterfassung! Für Erweiterungen (z. B. zusätzliche Auswertungen) reicht es aus, neue Endpunkte im Rust-Server zu ergänzen oder im Next.js-Frontend weitere Seiten anzulegen.
