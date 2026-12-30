<p align="center">
  <img src="integration/native/start.svg" alt="Winlux-Logo Prisma" width="96">
</p>

<h1 align="center">Winlux</h1>

<p align="center">
  <strong>Ein Linux-basiertes Betriebssystem, das für Windows gebaute Programme (.exe) per Doppelklick öffnet: ohne Wine, ohne versteckte virtuelle Maschine, mit nur einem Kernel.</strong>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.fr.md">Français</a> · <a href="README.es.md">Español</a> · <a href="README.it.md">Italiano</a> · <b>Deutsch</b>
</p>

<p align="center">
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><img src="https://img.shields.io/github/v/release/Univers4craft/winlux?label=neueste%20Version" alt="Neueste Version"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/Lizenz-GPL--3.0--or--later-blue" alt="Lizenz GPL 3 oder neuer"></a>
  <img src="https://img.shields.io/badge/runtime-Rust-orange" alt="Runtime in Rust geschrieben">
</p>

<p align="center">
  <a href="https://univers4craft.github.io/winlux/"><b>Website und Anleitung</b></a> ·
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><b>ISO herunterladen</b></a> ·
  <a href="ROADMAP.md">Roadmap (Englisch)</a> ·
  <a href="CONTRIBUTING.md">Mitwirken (Englisch)</a> ·
  <a href="wiki/Home.md">Wiki</a>
</p>

<p align="center">
  <img src="docs/screenshots/desktop.jpg" alt="Der Winlux-Desktop im dunklen Modus mit dem Prisma-Logo, dem Aurora-Hintergrund und der zentrierten Taskleiste" width="900">
</p>

> Dieses Dokument ist die deutsche Übersetzung der [englischen README](README.md), die maßgeblich ist. Rein technische Teile (Bauen, Aufbau des Repositorys, nur die Runtime nutzen) verweisen darauf.

---

## Inhalt

1. [Was ist Winlux?](#was-ist-winlux)
2. [Wohin das Projekt geht](#wohin-das-projekt-geht)
3. [Bildschirmfotos](#bildschirmfotos)
4. [Grundsätze des Projekts](#grundsätze-des-projekts)
5. [Aktueller Stand](#aktueller-stand)
6. [Was heute funktioniert](#was-heute-funktioniert)
7. [Spiele und Steam](#spiele-und-steam)
8. [Der Winlux-Kernel und die Plattform](#der-winlux-kernel-und-die-plattform)
9. [Bekannte Einschränkungen](#bekannte-einschränkungen)
10. [Winlux installieren](#winlux-installieren)
11. [Aktualisieren](#aktualisieren)
12. [Weiterführendes](#weiterführendes)

## Was ist Winlux?

Winlux ist ein vollständiges Betriebssystem, ausgeliefert als **installierbare ISO**, das drei Dinge vereint:

1. **Einen echten Linux-Kernel** mit `apt` und `dpkg`. Linux-Software wird wie gewohnt installiert und ausgeführt.
2. **Eine von Grund auf in Rust geschriebene Windows-Kompatibilitätsschicht** (die Winlux-*Runtime*). Sie lädt Windows-Programme mit 64 Bit (PE32+) und 32 Bit (PE32) direkt und stellt die System-DLLs bereit, die sie erwarten (`kernel32`, `user32`, `gdi32`, `ntdll`, `advapi32`, `ole32`, `ws2_32`, Direct3D…), neu geschrieben auf Linux.
3. **Einen Desktop mit vertrautem Aufbau**: Startmenü, Taskleiste, Datei-Explorer, Einstellungen, Sperrbildschirm und Task-Manager, ohne Logos, Schriften, Symbole oder Klänge von Microsoft.

**Das Ziel**: Wer an Windows gewöhnt ist, doppelklickt auf eine `.exe`, egal wo sie liegt (Desktop, USB-Stick, Downloads), und sie öffnet sich einfach, während das ganze System ein normales Linux bleibt, mit vollem Zugriff auf die eigenen Dateien. Es gibt **nur einen Kernel**: Keine Windows-VM läuft im Hintergrund, und es wird keine Windows-Lizenz benötigt.

## Wohin das Projekt geht

Winlux soll ein System sein, das man auf einem gewöhnlichen PC installiert und dabei die für Windows gebauten Programme und Spiele weiter nutzt, die man schon hat. Konkret geht die Arbeit in diese Richtung:

| Ziel | Was das bedeutet |
|---|---|
| **Jede `.exe` öffnet sich** | Jedes getestete Programm installiert sich vollständig und öffnet sein erstes Fenster, bis zum Anmeldebildschirm, falls es einen hat. Das ist das Versprechen von **v0.3**, Programm für Programm auf den Testständen gemessen. |
| **Spiele** | Windows-Spiele starten aus ihrem eigenen Launcher oder aus dem Windows-Client von Steam, mit Direct3D 9/11/12 und OpenGL, die vom Projekt selbst übersetzt werden. Anti-Cheat im Kernelmodus wird niemals emuliert. |
| **Eine eigene Plattform** | Winlux löst sich Schritt für Schritt von seiner Ubuntu-Basis: ein **Winlux-Kernel** (ein vom Projekt konfiguriertes, gebautes und paketiertes Linux LTS), eigene Paketquellen und Signaturschlüssel, **kein systemd** (Winlux hat sein eigenes Init) und später **ein eigener Display-Server**, der zuerst das Wayland-Protokoll spricht, während Xorg so lange bleibt. Das ist eine lange Arbeit, geschätzt auf 9 bis 17 Monate, so durchgeführt, dass das System in jedem Schritt benutzbar bleibt. |
| **Ein Desktop ganz aus Winlux** | Taskleiste, Startmenü, Explorer, Einstellungen und die eingebauten Apps sind Code des Projekts. Die bis Dezember 2026 genutzten XFCE-Komponenten sind aus `master` entfernt. |
| **Schnell und sparsam** | Programme öffnen sich in Sekundenbruchteilen, der Desktop im Leerlauf verbraucht so wenig wie möglich, und jede Optimierung wird vorher und nachher gemessen. |
| **Nichts versteckt** | Nur lokale Konten, keine Telemetrie, kein aufgezwungener Browser oder Virenschutz, jeder Download bestätigt und geprüft (SHA-256), und Ablehnen als Standardantwort auf jede Berechtigungsanfrage. |

Der ausführliche Plan, mit den Issues hinter jedem Punkt, steht in [ROADMAP.md](ROADMAP.md) (Englisch).

## Bildschirmfotos

Sofern nicht anders angegeben, wurden diese Bilder zwischen dem 18. und 26. Dezember 2026 von den Testständen des Projekts aufgenommen, in Winlux-VMs, die aus `master` oder aus Pull Requests im Test gebaut wurden (Oberfläche auf Französisch, Testkonto). Die Windows-Programme und -Spiele sind die offiziellen Windows-Versionen ihrer Hersteller.

### Desktop

| | |
|---|---|
| <img src="docs/screenshots/start-menu.jpg" alt="Startmenü"><br>**Startmenü**: Suche, angeheftete Apps und Empfehlungen aus der lokalen Aktivität. | <img src="docs/screenshots/start-categories.jpg" alt="Alle Apps nach Kategorie"><br>**Alle Apps nach Kategorie**, neben der Seite **Benachrichtigungen** der Einstellungen. |
| <img src="docs/screenshots/explorer.jpg" alt="Explorer-Startseite im dunklen Modus"><br>**Explorer**: Schnellzugriff, Laufwerke mit Buchstaben (`C:` ist dein persönlicher Ordner, `Z:` die Linux-Wurzel), zuletzt verwendete Dateien. | <img src="docs/screenshots/explorer-light.jpg" alt="Explorer-Startseite im hellen Modus"><br>**Helles Design**, mit Filtern für zuletzt verwendete Dateien. |
| <img src="docs/screenshots/notifications.jpg" alt="Benachrichtigungscenter und Kalender"><br>**Benachrichtigungen und Kalender** über die Uhr, mit Nicht stören. | <img src="docs/screenshots/settings.jpg" alt="Einstellungen, Installierte Apps"><br>**Einstellungen › Installierte Apps**: Linux-Pakete und Windows-Programme in einer Liste. |
| <img src="docs/screenshots/welcome.jpg" alt="Willkommensfenster"><br>**Willkommen**: geführte Tour, Tastatur, Browser nach Wahl, Software-Stores, Netzwerk, Aussehen, Wiederherstellung. | <img src="docs/screenshots/screen-capture.jpg" alt="Bildschirmaufnahme-Werkzeug"><br>Eingebaute **Bildschirmaufnahme**: ein Bereich (Eingabe für den ganzen Bildschirm), kopiert und in Bilder gespeichert. |
| <img src="docs/screenshots/live-captions.jpg" alt="Spracheingabe und Live-Untertitel"><br>**Spracheingabe und Live-Untertitel**, auf dem PC berechnet: nichts wird ins Internet gesendet. | <img src="docs/screenshots/file-dialog.jpg" alt="Dateidialog eines Windows-Programms"><br>Die **Dateidialoge** der Windows-Programme sehen deine Ordner und Laufwerke. |

### Werkzeuge für jeden Tag

Neu in der letzten Dezemberwoche 2026, alles auf `master` (aufgenommen am 23. Dez. 2026 in einer Test-VM).

| | |
|---|---|
| <img src="docs/screenshots/explorer-tabs.jpg" alt="Explorer mit drei Tabs"><br>**Tabs im Explorer**: mehrere Ordner in einem Fenster, ein neuer Tab mit + oder über das Kontextmenü. | <img src="docs/screenshots/file-menu.jpg" alt="Kontextmenü einer Datei"><br>**Kontextmenü**: öffnen mit, als ZIP, 7z oder TAR.GZ packen (auch ZIP mit Passwort) und **an einen PC in der Nähe senden**. |
| <img src="docs/screenshots/window-layouts.jpg" alt="Raster der Fensteranordnungen"><br>**Fensteranordnungen**: mit der Maus über die Maximieren-Schaltfläche fahren und einen Platz wählen (Hälften, Drittel, Viertel). | <img src="docs/screenshots/window-layouts-result.jpg" alt="Explorer links, Einstellungen rechts"><br>Das Ergebnis: zwei Fenster nebeneinander; Winlux schlägt danach die anderen offenen Fenster für die freie Hälfte vor. |
| <img src="docs/screenshots/storage-cleanup.jpg" alt="Einstellungen, Seite Speicher mit automatischer Bereinigung"><br>**Einstellungen › Speicher**: automatische Bereinigung bei wenig Platz (temporäre Dateien, alte Einträge im Papierkorb, Downloads nur auf Wunsch). | <img src="docs/screenshots/sign-in-pin.jpg" alt="Anmeldebildschirm mit PIN"><br>**Anmeldung mit PIN** oder Passwort, nur mit lokalen Konten. |

### Taskleiste ohne XFCE

Die eigene Taskleiste, aufgenommen auf einer frischen Installation einer ISO, die ohne jedes XFCE-Paket gebaut wurde (23. Dezember 2026; seit dem 25. Dezember ist das `master`): drei Stile, vier Positionen, zwei Ausrichtungen, hell und dunkel.

<p align="center"><img src="docs/screenshots/taskbar-classic-dark.jpg" alt="Klassische Taskleiste dunkel in allen vier Positionen" width="900"><br><b>Klassischer</b> Stil, dunkel: unten, oben, links und rechts, zentriert oder linksbündig.</p>

<p align="center"><img src="docs/screenshots/taskbar-floating-light.jpg" alt="Schwebende Taskleiste hell in allen vier Positionen" width="900"><br><b>Schwebender</b> Stil, hell.</p>

<p align="center"><img src="docs/screenshots/taskbar-statusbar-dark.jpg" alt="Statusleiste und Dock dunkel" width="900"><br>Stil <b>Statusleiste und Dock</b>, dunkel.</p>

<p align="center"><img src="docs/screenshots/taskbar-variants-light.jpg" alt="Varianten der Taskleiste" width="900"><br>Varianten: Fensternamen, Suche als Feld, Symbol oder ausgeblendet, kleine und große Leiste, automatisch ausblenden.</p>

### Windows-Programme

| | |
|---|---|
| <img src="docs/screenshots/sharex.jpg" alt="ShareX 22.5"><br>**ShareX 22.5** (.NET) öffnet sein Hauptfenster. | <img src="docs/screenshots/keepassxc.jpg" alt="KeePassXC 2.8"><br>**KeePassXC 2.8** (Qt) öffnet sich und stellt seine Frage beim ersten Start. |
| <img src="docs/screenshots/lazpaint.jpg" alt="LazPaint 7.3"><br>**LazPaint 7.3** (Free Pascal) öffnet sein Zeichenfenster. | <img src="docs/screenshots/obs-permission.jpg" alt="OBS Studio und die Mikrofon-Anfrage"><br>**OBS Studio** beim ersten Start: Winlux fragt, bevor ein Programm das **Mikrofon** nutzen darf. |
| <img src="docs/screenshots/audacity-installer.jpg" alt="Abgeschlossener Installer von Audacity 4.0"><br>**Audacity 4.0** installiert sich aus seiner offiziellen `.msi` (18. Dez. 2026). | <img src="docs/screenshots/windows-apps.jpg" alt="7-Zip, VLC und PuTTY"><br>**7-Zip, VLC und PuTTY** nebeneinander, jedes mit eigener Schaltfläche in der Taskleiste (v0.2.21, Nov. 2026). |
| <img src="docs/screenshots/notepad-plus-plus.jpg" alt="Notepad++ und das Terminal"><br>**Notepad++** neben dem Winlux-Terminal (v0.2.21, Nov. 2026). | <img src="docs/screenshots/one-kernel.jpg" alt="Notepad++ als Linux-Prozess"><br>**Ein Kernel**: Ein Windows-Programm ist ein gewöhnlicher Linux-Prozess. |

### Spiele und Steam

| | |
|---|---|
| <img src="docs/screenshots/steam-sign-in.jpg" alt="Anmeldefenster von Steam"><br>Der **Windows-Client von Steam** öffnet sein Anmeldefenster. | <img src="docs/screenshots/steam-library.jpg" alt="Steam-Bibliothek und Installation eines Spiels"><br>Nach der Anmeldung: die **Steam-Bibliothek** und ein Spiel (OpenTTD), das über Steam installiert wird (22. Dez. 2026). |
| <img src="docs/screenshots/game-brain-break.jpg" alt="Das Spiel Brain Break"><br>**Brain Break**, ein Windows-Spiel, startet und zeichnet sein Fenster (23. Dez. 2026). | <img src="docs/screenshots/settings-games.jpg" alt="Einstellungen, Seite Spiele"><br>**Einstellungen › Spiele**: Bibliothek (Steam, GOG, itch.io, Spieleordner), Spielzeit, Spielmodus. |

### Der Winlux-Kernel

| | |
|---|---|
| <img src="docs/screenshots/kernel-boot-menu.jpg" alt="UEFI-Startmenü"><br>Startmenü der Test-ISO, gebaut auf dem **Winlux-Kernel** (UEFI). | <img src="docs/screenshots/kernel-desktop-uefi32.jpg" alt="Desktop, gestartet mit dem Winlux-Kernel unter 32-Bit-UEFI"><br>Dieselbe ISO erreicht am 23. Dez. 2026 den Desktop unter BIOS, UEFI und **32-Bit-UEFI** (hier). |

## Grundsätze des Projekts

| Grundsatz | In der Praxis |
|---|---|
| **Alles selbst gemacht** | Die Kompatibilitätsschicht nutzt **weder Wine noch Proton noch DXVK** und keine fremde Kompatibilitätsschicht. Ein CI-Schritt lehnt jede Abhängigkeit von Wine ab. Übliche Linux-Bausteine bleiben willkommen (FFmpeg, CUPS, Samba…). |
| **Reinraum** | Es werden nur öffentliche Dokumentation und beobachtetes Verhalten genutzt. Kein Code und keine Binärdatei von Microsoft wird gelesen, dekompiliert oder kopiert. |
| **Keine Bindung an Microsoft** | Abgesehen vom Ausführen von `.exe`-Dateien hat Winlux nichts mit Microsoft zu tun: **nur lokale Konten**, keine Microsoft-App wird standardmäßig angeboten. |
| **Eigene Identität** | Der Aufbau ist vertraut, die Identität gehört dem Projekt. Das Logo heißt **Prisma**: ein geschliffener Diamant, links violett (Linux), rechts cyan (*lux*, das Licht). |
| **Ehrliche Einstellungen** | Ein Bereich, der auf dem Gerät keine Entsprechung hat, wird **ausgeblendet**, nie ausgegraut oder leer gezeigt. |
| **Nichts versprechen, was es nicht gibt** | Eine unvollständige Funktion ist als unvollständig dokumentiert; ein fehlender Windows-Import beendet das Programm mit einer klaren Meldung. |
| **Mehrsprachig** | Desktop, Explorer, Einstellungen und eingebaute Apps auf **Französisch, Englisch, Spanisch und Deutsch**; der Installer bietet auch Italienisch und Portugiesisch. |

## Aktueller Stand

| | |
|---|---|
| **Neueste veröffentlichte Version** | [**v0.2.21**](https://github.com/Univers4craft/winlux/releases/tag/v0.2.21) (17. November 2026). Das Tag `v0.2.22` existiert, wurde aber nie veröffentlicht; die nächste veröffentlichte Version wird **v0.2.23**. |
| **Nächstes Ziel** | **v0.3**: Jede getestete Anwendung installiert sich und öffnet ihr erstes Fenster. |
| **Entwicklung** | Seit dem 18. Dezember 2026 läuft die tägliche Arbeit auf dem selbst gehosteten Forgejo des Maintainers; `master` auf GitHub wird nach jedem Merge synchronisiert, und schwere CI-Jobs (Release, ISO, Kernel) laufen auch auf GitHub Actions. Stand 29. Dezember 2026, nach einer Durchsicht, die alle auf `master` bereits behobenen Issues geschlossen hat: 190 offene Issues auf Forgejo (11 dringend, 99 wichtig, 80 gering) und 42 offene Pull Requests; 166 ältere Issues noch offen auf GitHub. |
| **Hardware** | x86-64-PCs; Start per BIOS, 64-Bit-UEFI oder 32-Bit-UEFI. **Secure Boot vorerst ausschalten**: Die veröffentlichten ISOs sind noch nicht signiert ([Anleitung](docs/SECURE-BOOT.md)). |
| **Windows-Programme** | **64-Bit**- und **32-Bit**-Programme (32 Bit seit v0.2.20, noch unvollständig). |
| **Prüfung** | Jede Änderung läuft über einen Pull Request und die CI (Formatierung, Clippy, Unit-Tests, echte PE-Tests, verglichene Bildschirmfotos, rund 1.800 Prüfungen). Jede ISO wird vor der Veröffentlichung in VMs getestet. |

> [!WARNING]
> **Von einer alten Version**: Eine Installation ab **v0.2.13** wird an Ort und Stelle aktualisiert. **v0.2.12 und älter** müssen einmal aus einer aktuellen ISO neu installiert werden. Sichere deine Dokumente vor jeder Neuinstallation.

## Was heute funktioniert

Die vollständige, aktuelle Liste steht in der [englischen README](README.md#what-works-today). Kurz gefasst:

- **Geprüfte Windows-Software**: 7-Zip, VLC, PuTTY, Notepad++, ShareX, KeePassXC, LazPaint, Audacity (Installation), OBS Studio (erster Start), .NET-Programme und Spiele (siehe unten).
- **System**: Installation unter BIOS/UEFI/32-Bit-UEFI, Aktualisierung aus den Einstellungen mit Rückkehr zur vorherigen Version, lokale Konten, Jugendschutz, Drucken, Freigaben im Netzwerk.
- **Desktop**: Startmenü, Taskleiste, Explorer, Einstellungen, Benachrichtigungen, Bildschirmaufnahme, lokale Spracheingabe und Untertitel, mehr als vierzig Seiten Einstellungen.
- **In Arbeit, noch nicht durchgehend nutzbar**: Office, Acrobat Reader, Teams, Creative Cloud, OneDrive, Discord. Jede Blockade hat ihr eigenes Issue.

## Spiele und Steam

Die Arbeit an Spielen hat im Dezember 2026 richtig begonnen, auf einem Testrechner mit eigener Grafikkarte. Was bisher auf dem Bildschirm zu sehen war:

- **Steam (Windows-Client)** installiert sich, öffnet sein Anmeldefenster, meldet sich an, zeigt Shop und Bibliothek und installiert Spiele.
- **Brain Break**, ein Windows-Spiel, startet und zeichnet sein Fenster.
- **Freeciv** und **0 A.D.** installieren sich. **OpenTTD** installiert sich über Steam.
- Frühere Tests (November 2026): **Warzone 2100** (Direct3D 11), **SuperTuxKart 1.5** (Windows-Version) und **Xonotic** (OpenGL/WGL) laufen.
- In Korrektur, mit je einem Issue: Bounce (Direct3D 11), Worms und Cavern Escape (32-Bit-OpenGL), TrackMania Nations Forever, Portal 2 (Direct3D 9).

**Einstellungen › Spiele** sammelt die installierten Spiele, zählt die Spielzeit und wendet den Spielmodus an. Anti-Cheat im Kernelmodus wird bei der Installation mit einer klaren Meldung abgelehnt.

## Der Winlux-Kernel und die Plattform

Die veröffentlichte ISO v0.2.21 nutzt noch den Kernel und die Pakete von Ubuntu. Seit dem 27. Dezember 2026 startet die aus `master` gebaute ISO mit dem Winlux-Kernel. Das Projekt baut Schritt für Schritt seine eigene Plattform, damit das System in jeder Phase benutzbar bleibt:

- **Winlux-Kernel**: ein Linux-Kernel **6.18 LTS**, vom Projekt konfiguriert, gebaut und paketiert (`.deb` für Kernel, Module und Header). Seine dritte Version hat die zu schweren Module behoben (doppelte Typinformationen, Forgejo-Issue #1156) und ist am 25. Dezember 2026 auf `master` gelandet. Eine darauf gebaute Test-ISO **startet, installiert sich und erreicht den Desktop unter BIOS, UEFI und 32-Bit-UEFI**. Gegenüber dem Ubuntu-Kernel in derselben VM, über 10 abwechselnde Starts gemessen, braucht er gleich viel Speicher, Windows-Programme laufen gleich, und er startet in 3,46 s statt 3,30 s (Median, Kernel bis Desktop). Seit dem 27. Dezember nutzt ihn die auf GitHub aus `master` gebaute ISO, und installierte Rechner wechseln beim ersten System-Update zu ihm. Die nächste veröffentlichte Version wird die erste mit dem Winlux-Kernel sein.
- **Pakete**: APT, `dpkg` und `.deb` bleiben, aber mit eigenen Paketquellen und Signaturschlüsseln von Winlux; am Ende wird keine Binär-Paketquelle von Ubuntu oder Debian mehr genutzt.
- **Kein systemd**: Winlux hat sein eigenes Init und behält es. `udev` und AppArmor bleiben.
- **Secure Boot**: vorerst ausschalten, die veröffentlichten ISOs sind nicht signiert. Danach: der von der Drittanbieter-UEFI-Stelle signierte Shim mit einem signierten Winlux-Kernel, später die Schlüssel des Projekts, vom Benutzer registriert.
- **Desktop ohne XFCE**: seit dem 25. Dezember 2026 auf `master` erledigt. Die Taskleiste ist die von Winlux, kein XFCE-Paket wird mehr installiert, und eine frische Installation enthält nachweislich kein XFCE-Paket und keinen XFCE-Prozess, auch nach einem Update und einem Neustart.
- **Grafik**: vorerst Xorg; danach der eigene Display-Server von Winlux, der zuerst Wayland spricht (mit Xwayland für ältere X11-Programme).

## Bekannte Einschränkungen

- **32-Bit-Programme**: Viele starten, nicht alle; 32-Bit-OpenGL fehlt noch.
- **Große Anwendungen**: Office, Acrobat, Teams, Creative Cloud, OneDrive und Discord laufen noch nicht bis zum Ende.
- **Spiele**: Die meisten wurden noch nicht ausprobiert; jeder Fehlschlag bekommt sein Issue.
- **Anti-Cheat**: Anti-Cheat im Kernelmodus wird niemals emuliert.
- **Echte Hardware**: Die Korrektur für das 32-Bit-UEFI-Tablet ist auf `master`, muss aber noch auf dem Tablet selbst geprüft werden; Ruhezustand, Laptop-Deckel und eine breite Auswahl an PCs sind noch zu prüfen.

## Winlux installieren

### In einer virtuellen Maschine (zum Ausprobieren empfohlen)

1. Lade `winlux-live-<version>.iso` von der [neuesten Version](https://github.com/Univers4craft/winlux/releases/latest) herunter und prüfe die SHA-256-Summe mit der danebenliegenden `.sha256`-Datei.
2. Erstelle eine **x86-64**-VM mit mindestens **4 GiB RAM**, **2 CPUs** und **24 GiB Festplatte**, BIOS oder UEFI (QEMU/KVM, VirtualBox, VMware).
3. Starte die ISO: Die Live-Sitzung öffnet sich direkt auf dem Desktop, nichts wird auf die Festplatte geschrieben.
4. Starte **„Winlux installieren“** vom Desktop, wähle Sprache und Tastatur und lass die automatische Installation die ganze virtuelle Festplatte nutzen.
5. Beim ersten Start legt der Willkommensassistent dein **lokales Konto** an.

### Auf einem echten PC

Der Installer kann Winlux neben Windows oder auf eine ganze Festplatte installieren, aber **sichere vorher deine Daten**. Schreibe die ISO auf einen USB-Stick (balenaEtcher, Ventoy oder `dd`), starte davon und folge denselben Schritten. Lies [die Sicherheitsregeln des Installers](docs/INSTALLER-SAFETY.md) (Englisch), bevor du eine Festplatte mit Daten anfasst.

## Aktualisieren

- **Vom Desktop**: Einstellungen › Systemaktualisierung, dann „Nach Updates suchen“ und „Installieren“.
- **Auf der Kommandozeile**: `winlux-update --check`, `--apply`, `--rollback`, `--auto enable`.

Winlux fragt nur die **neueste öffentliche Version** des GitHub-Repositorys ab, ohne Token oder Konto. Apps und Dokumente bleiben erhalten.

## Weiterführendes

- Nur die Runtime auf einem vorhandenen Linux nutzen, bauen und testen, Aufbau des Repositorys: siehe die [englische README](README.md#use-only-the-runtime-on-an-existing-linux).
- [Wiki](wiki/Home.md), [Roadmap](ROADMAP.md), [Kompatibilität](COMPATIBILITY.md), [Mitwirken](CONTRIBUTING.md).
- Ein Fehler? Öffne ein Issue: eines pro Fehler, mit den Schritten zum Nachstellen, dem erwarteten und dem tatsächlichen Verhalten.

## Lizenz

Winlux steht unter der Lizenz **GPL 3.0 oder neuer**. Siehe [LICENSE](LICENSE).

Windows ist eine Marke der Microsoft Corporation. Winlux ist ein unabhängiges Projekt: Es ist weder mit Microsoft verbunden noch von Microsoft gebilligt.
