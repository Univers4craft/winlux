<p align="center">
  <img src="integration/native/start.svg" alt="Logo Prisma di Winlux" width="96">
</p>

<h1 align="center">Winlux</h1>

<p align="center">
  <strong>Un sistema operativo basato su Linux che apre con un doppio clic i programmi creati per Windows (.exe): senza Wine, senza macchina virtuale nascosta, con un solo kernel.</strong>
</p>

<p align="center">
  <a href="README.md">English</a> · <a href="README.fr.md">Français</a> · <a href="README.es.md">Español</a> · <b>Italiano</b> · <a href="README.de.md">Deutsch</a>
</p>

<p align="center">
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><img src="https://img.shields.io/github/v/release/Univers4craft/winlux?label=ultima%20versione" alt="Ultima versione"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licenza-GPL--3.0--or--later-blue" alt="Licenza GPL 3 o successiva"></a>
  <img src="https://img.shields.io/badge/runtime-Rust-orange" alt="Runtime scritto in Rust">
</p>

<p align="center">
  <a href="https://univers4craft.github.io/winlux/"><b>Sito web e guida</b></a> ·
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><b>Scarica la ISO</b></a> ·
  <a href="ROADMAP.md">Roadmap (inglese)</a> ·
  <a href="CONTRIBUTING.md">Contribuire (inglese)</a> ·
  <a href="wiki/Home.md">Wiki</a>
</p>

<p align="center">
  <img src="docs/screenshots/desktop.jpg" alt="Il desktop di Winlux in modalità scura, con il logo Prisma, lo sfondo aurora e la barra delle applicazioni centrata" width="900">
</p>

> Questo documento è la traduzione italiana del [README in inglese](README.md), che fa da riferimento. Le parti puramente tecniche (compilazione, struttura del repository, uso del solo runtime) rimandano a esso.

---

## Indice

1. [Che cos'è Winlux?](#che-cosè-winlux)
2. [Dove va il progetto](#dove-va-il-progetto)
3. [Screenshot](#screenshot)
4. [Principi del progetto](#principi-del-progetto)
5. [A che punto siamo](#a-che-punto-siamo)
6. [Che cosa funziona oggi](#che-cosa-funziona-oggi)
7. [Giochi e Steam](#giochi-e-steam)
8. [Il kernel Winlux e la piattaforma](#il-kernel-winlux-e-la-piattaforma)
9. [Limiti noti](#limiti-noti)
10. [Installare Winlux](#installare-winlux)
11. [Aggiornare](#aggiornare)
12. [Per saperne di più](#per-saperne-di-più)

## Che cos'è Winlux?

Winlux è un sistema operativo completo, distribuito come **ISO installabile**, che riunisce tre cose:

1. **Un vero kernel Linux** con `apt` e `dpkg`. Il software Linux si installa e funziona come sempre.
2. **Uno strato di compatibilità Windows scritto da zero in Rust** (il *runtime* di Winlux). Carica direttamente gli eseguibili Windows a 64 bit (PE32+) e a 32 bit (PE32) e fornisce le DLL di sistema che si aspettano (`kernel32`, `user32`, `gdi32`, `ntdll`, `advapi32`, `ole32`, `ws2_32`, Direct3D…), riscritte sopra Linux.
3. **Un desktop dalla disposizione familiare**: menu Start, barra delle applicazioni, esplora file, Impostazioni, schermata di blocco e gestione attività, senza loghi, caratteri, icone o suoni di Microsoft.

**L'obiettivo**: chi è abituato a Windows fa doppio clic su un `.exe` ovunque si trovi (desktop, chiavetta USB, Download) e il programma si apre, mentre tutto il sistema resta un Linux normale con pieno accesso ai propri file. C'è **un solo kernel**: nessuna macchina virtuale Windows gira in background e non serve alcuna licenza Windows.

## Dove va il progetto

Winlux vuole essere un sistema da installare su un PC qualunque continuando a usare i programmi e i giochi creati per Windows che si hanno già. In concreto, il lavoro va verso:

| Obiettivo | Che cosa significa |
|---|---|
| **Ogni `.exe` si apre** | Ogni programma provato si installa fino in fondo e apre la sua prima finestra, fino alla schermata di accesso se ne ha una. È la promessa della **v0.3**, misurata programma per programma sui banchi di prova. |
| **Giochi** | I giochi Windows partono dal loro launcher o dal client Steam per Windows, con Direct3D 9/11/12 e OpenGL tradotti dal progetto. Gli anti-cheat in modalità kernel non saranno mai emulati. |
| **Una piattaforma propria** | Winlux lascia passo dopo passo la base Ubuntu: un **kernel Winlux** (un Linux LTS configurato, compilato e pacchettizzato dal progetto), repository di pacchetti e chiavi di firma propri, **niente systemd** (Winlux ha il suo init) e più avanti **un proprio server grafico**, che parlerà prima il protocollo Wayland, mantenendo Xorg nel frattempo. È un lavoro lungo, stimato tra 9 e 17 mesi, condotto in modo che il sistema resti utilizzabile a ogni passo. |
| **Un desktop interamente Winlux** | La barra delle applicazioni, il menu Start, l'Esplora file, le Impostazioni e le app integrate sono codice del progetto. I componenti XFCE usati finora sono in via di rimozione. |
| **Veloce e leggero** | I programmi si aprono in una frazione di secondo, il desktop a riposo consuma il minimo e ogni ottimizzazione viene misurata prima e dopo. |
| **Niente di nascosto** | Solo account locali, nessuna telemetria, nessun browser o antivirus imposto, ogni download confermato e verificato (SHA-256), e il rifiuto come risposta predefinita a ogni richiesta di autorizzazione. |

Il piano dettagliato, con le issue dietro ogni punto, è in [ROADMAP.md](ROADMAP.md) (inglese).

## Screenshot

Salvo diversa indicazione, questi screenshot sono stati presi tra il 18 e il 23 dicembre 2026 dai banchi di prova del progetto, in macchine virtuali Winlux costruite da `master` o da pull request in prova (interfaccia in francese, account di prova). I programmi e i giochi Windows sono le versioni ufficiali dei rispettivi editori.

### Desktop

| | |
|---|---|
| <img src="docs/screenshots/start-menu.jpg" alt="Menu Start"><br>**Menu Start**: ricerca, app aggiunte e suggerimenti basati sull'attività locale. | <img src="docs/screenshots/start-categories.jpg" alt="Tutte le app per categoria"><br>**Tutte le app per categoria**, accanto alla pagina **Notifiche** delle Impostazioni. |
| <img src="docs/screenshots/explorer.jpg" alt="Home di Esplora file in modalità scura"><br>**Esplora file**: accesso rapido, unità con lettera (`C:` è la tua cartella personale, `Z:` la radice di Linux), file recenti. | <img src="docs/screenshots/explorer-light.jpg" alt="Home di Esplora file in modalità chiara"><br>**Tema chiaro**, con filtri sui file recenti. |
| <img src="docs/screenshots/notifications.jpg" alt="Centro notifiche e calendario"><br>**Notifiche e calendario** dall'orologio, con Non disturbare. | <img src="docs/screenshots/settings.jpg" alt="Impostazioni, App installate"><br>**Impostazioni › App installate**: pacchetti Linux e programmi Windows in un'unica lista. |
| <img src="docs/screenshots/welcome.jpg" alt="Finestra di benvenuto"><br>**Benvenuto**: visita guidata, tastiera, browser a scelta, store di software, rete, aspetto, ripristino. | <img src="docs/screenshots/screen-capture.jpg" alt="Strumento di cattura dello schermo"><br>**Cattura dello schermo** integrata: un'area (Invio per tutto lo schermo), copiata e salvata in Immagini. |
| <img src="docs/screenshots/live-captions.jpg" alt="Dettatura vocale e sottotitoli in diretta"><br>**Dettatura vocale e sottotitoli in diretta**, calcolati sul PC: niente viene inviato online. | <img src="docs/screenshots/file-dialog.jpg" alt="Finestra di apertura file di un programma Windows"><br>Le **finestre dei file** dei programmi Windows vedono le tue cartelle e unità. |

### Barra delle applicazioni senza XFCE

La barra delle applicazioni del progetto, fotografata su un'installazione nuova di una ISO costruita senza alcun pacchetto XFCE (23 dicembre 2026, pull request in revisione): tre stili, quattro posizioni, due allineamenti, chiaro e scuro.

<p align="center"><img src="docs/screenshots/taskbar-classic-dark.jpg" alt="Barra classica scura nelle quattro posizioni" width="900"><br>Stile <b>classico</b>, scuro: in basso, in alto, a sinistra e a destra, centrata o allineata a sinistra.</p>

<p align="center"><img src="docs/screenshots/taskbar-floating-light.jpg" alt="Barra fluttuante chiara nelle quattro posizioni" width="900"><br>Stile <b>fluttuante</b>, chiaro.</p>

<p align="center"><img src="docs/screenshots/taskbar-statusbar-dark.jpg" alt="Barra di stato e dock in scuro" width="900"><br>Stile <b>barra di stato e dock</b>, scuro.</p>

<p align="center"><img src="docs/screenshots/taskbar-variants-light.jpg" alt="Varianti della barra delle applicazioni" width="900"><br>Varianti: nomi delle finestre, ricerca come campo, icona o nascosta, barra piccola e grande, nascondimento automatico.</p>

### Programmi Windows

| | |
|---|---|
| <img src="docs/screenshots/sharex.jpg" alt="ShareX 22.5"><br>**ShareX 22.5** (.NET) apre la sua finestra principale. | <img src="docs/screenshots/keepassxc.jpg" alt="KeePassXC 2.8"><br>**KeePassXC 2.8** (Qt) si apre e pone la sua domanda del primo avvio. |
| <img src="docs/screenshots/lazpaint.jpg" alt="LazPaint 7.3"><br>**LazPaint 7.3** (Free Pascal) apre la sua finestra di disegno. | <img src="docs/screenshots/obs-permission.jpg" alt="OBS Studio e la richiesta di accesso al microfono"><br>**OBS Studio** al primo avvio: Winlux chiede prima che un programma usi il **microfono**. |
| <img src="docs/screenshots/audacity-installer.jpg" alt="Installer di Audacity 4.0 completato"><br>**Audacity 4.0** si installa dal suo `.msi` ufficiale (18 dic. 2026). | <img src="docs/screenshots/windows-apps.jpg" alt="7-Zip, VLC e PuTTY"><br>**7-Zip, VLC e PuTTY** affiancati, ognuno con il suo pulsante nella barra (v0.2.21, nov. 2026). |
| <img src="docs/screenshots/notepad-plus-plus.jpg" alt="Notepad++ e il terminale"><br>**Notepad++** accanto al terminale di Winlux (v0.2.21, nov. 2026). | <img src="docs/screenshots/one-kernel.jpg" alt="Notepad++ visto come processo Linux"><br>**Un solo kernel**: un programma Windows è un normale processo Linux. |

### Giochi e Steam

| | |
|---|---|
| <img src="docs/screenshots/steam-sign-in.jpg" alt="Finestra di accesso di Steam"><br>Il **client Steam per Windows** apre la sua finestra di accesso. | <img src="docs/screenshots/steam-library.jpg" alt="Libreria di Steam e installazione di un gioco"><br>Dopo l'accesso: la **libreria di Steam** e un gioco (OpenTTD) che si installa tramite Steam (22 dic. 2026). |
| <img src="docs/screenshots/game-brain-break.jpg" alt="Il gioco Brain Break"><br>**Brain Break**, un gioco Windows, parte e disegna la sua finestra (23 dic. 2026). | <img src="docs/screenshots/settings-games.jpg" alt="Impostazioni, pagina Giochi"><br>**Impostazioni › Giochi**: libreria (Steam, GOG, itch.io, cartelle di giochi), tempo di gioco, modalità gioco. |

### Il kernel Winlux

| | |
|---|---|
| <img src="docs/screenshots/kernel-boot-menu.jpg" alt="Menu di avvio UEFI"><br>Menu di avvio della ISO di prova costruita sul **kernel Winlux** (UEFI). | <img src="docs/screenshots/kernel-desktop-uefi32.jpg" alt="Desktop avviato con il kernel Winlux in UEFI a 32 bit"><br>La stessa ISO arriva al desktop in BIOS, UEFI e **UEFI a 32 bit** (qui) il 23 dic. 2026. |

## Principi del progetto

| Principio | In pratica |
|---|---|
| **Tutto fatto in casa** | Lo strato di compatibilità non usa **né Wine, né Proton, né DXVK**, né alcuno strato di terzi. Un passaggio di CI rifiuta qualsiasi dipendenza da Wine. I componenti Linux standard restano benvenuti (FFmpeg, CUPS, Samba…). |
| **Camera bianca** | Si usano solo la documentazione pubblica e il comportamento osservato. Nessun codice o binario Microsoft viene letto, decompilato o copiato. |
| **Nessun legame con Microsoft** | A parte l'esecuzione dei file `.exe`, Winlux non ha nulla a che fare con Microsoft: **solo account locali**, nessuna app Microsoft proposta di default. |
| **Un'identità propria** | La disposizione è familiare, l'identità è del progetto. Il logo si chiama **Prisma**: un diamante tagliato, viola a sinistra (Linux) e ciano a destra (*lux*, la luce). |
| **Impostazioni oneste** | Una sezione che non corrisponde a nulla sulla macchina viene **nascosta**, mai mostrata in grigio o vuota. |
| **Non promettere ciò che non esiste** | Una funzione parziale è documentata come parziale; un'importazione Windows mancante ferma il programma con un messaggio chiaro. |
| **Multilingue** | Desktop, Esplora file, Impostazioni e app integrate in **francese, inglese, spagnolo e tedesco**; l'installer offre anche italiano e portoghese. |

## A che punto siamo

| | |
|---|---|
| **Ultima versione pubblicata** | [**v0.2.21**](https://github.com/Univers4craft/winlux/releases/tag/v0.2.21) (17 novembre 2026). L'etichetta `v0.2.22` esiste ma non è mai stata pubblicata; la prossima versione pubblicata sarà la **v0.2.23**. |
| **Prossimo traguardo** | **v0.3**: ogni applicazione provata si installa e apre la sua prima finestra. |
| **Sviluppo** | Dal 18 dicembre 2026 il lavoro quotidiano avviene sul Forgejo self-hosted del manutentore; `master` su GitHub viene sincronizzato dopo ogni merge e i lavori di CI pesanti (Release, ISO, kernel) girano anche su GitHub Actions. Al 23 dicembre 2026: 485 issue aperte (62 urgenti) e 270 pull request su Forgejo, 207 vecchie issue ancora aperte su GitHub. |
| **Hardware** | PC x86-64; avvio BIOS, UEFI a 64 bit o UEFI a 32 bit; **disattivate Secure Boot** per ora: le ISO pubblicate non sono ancora firmate ([istruzioni](docs/SECURE-BOOT.md)). |
| **Programmi Windows** | Eseguibili a **64 bit** e **32 bit** (32 bit dalla v0.2.20, ancora parziale). |
| **Verifica** | Ogni modifica passa da una pull request e dalla CI (formattazione, Clippy, test unitari, veri test PE, screenshot confrontati, circa 1.800 controlli). Ogni ISO viene provata in macchine virtuali prima della pubblicazione. |

> [!WARNING]
> **Da una versione vecchia**: un'installazione **v0.2.13 o successiva** si aggiorna sul posto. **v0.2.12 e precedenti** vanno reinstallate una volta da una ISO recente. Fai un backup dei tuoi documenti prima di reinstallare.

## Che cosa funziona oggi

L'elenco completo e aggiornato è nel [README in inglese](README.md#what-works-today). In sintesi:

- **Software Windows verificato**: 7-Zip, VLC, PuTTY, Notepad++, ShareX, KeePassXC, LazPaint, Audacity (installazione), OBS Studio (primo avvio), programmi .NET e giochi (vedi sotto).
- **Sistema**: installazione BIOS/UEFI/UEFI a 32 bit, aggiornamento dalle Impostazioni con ritorno alla versione precedente, account locali, controllo parentale, stampa, condivisione in rete.
- **Desktop**: menu Start, barra delle applicazioni, Esplora file, Impostazioni, notifiche, cattura dello schermo, dettatura e sottotitoli locali, più di quaranta pagine di Impostazioni.
- **In corso, non ancora utilizzabili fino in fondo**: Office, Acrobat Reader, Teams, Creative Cloud, OneDrive, Discord. Ogni blocco ha la sua issue.

## Giochi e Steam

Il lavoro sui giochi è iniziato davvero a dicembre 2026, su una macchina di prova con scheda grafica dedicata. Ciò che si è visto finora sullo schermo:

- **Steam (client per Windows)** si installa, apre la finestra di accesso, effettua l'accesso, mostra il negozio e la libreria e installa giochi.
- **Brain Break**, un gioco Windows, parte e disegna la sua finestra.
- **Freeciv** e **0 A.D.** si installano. **OpenTTD** si installa tramite Steam.
- Prove precedenti (novembre 2026): **Warzone 2100** (Direct3D 11), **SuperTuxKart 1.5** (versione Windows) e **Xonotic** (OpenGL/WGL) funzionano.
- In correzione, con una issue ciascuno: Bounce (Direct3D 11), Worms e Cavern Escape (OpenGL a 32 bit), TrackMania Nations Forever, Portal 2 (Direct3D 9).

**Impostazioni › Giochi** raccoglie i giochi installati, conta il tempo di gioco e applica la modalità gioco. Gli anti-cheat in modalità kernel vengono rifiutati all'installazione con un messaggio chiaro.

## Il kernel Winlux e la piattaforma

Oggi Winlux usa il kernel e i pacchetti di Ubuntu 26.04. Il progetto costruisce la propria piattaforma passo dopo passo, perché il sistema resti utilizzabile a ogni tappa:

- **Kernel Winlux**: un kernel Linux **6.18 LTS** configurato, compilato e pacchettizzato (`.deb` di kernel, moduli e header) dal progetto, sul ramo sperimentale `core/main`. Al 23 dicembre 2026 la sua seconda versione si compila in CI e una ISO di prova costruita su di esso **si avvia, si installa e arriva al desktop in BIOS, UEFI e UEFI a 32 bit**. Nella stessa macchina virtuale usa la stessa memoria del kernel Ubuntu (circa 20 MB in meno) e i programmi Windows funzionano allo stesso modo, ma si avvia ancora più lentamente: 6,3 s dal kernel al desktop, contro 3,4 s con quello di Ubuntu. È un **difetto noto in corso di correzione**, non lo stato definitivo: i suoi moduli pesano il doppio del dovuto (305 MB contro 147 MB, per informazioni sui tipi duplicate; issue Forgejo #1156), la correzione è già inviata e una terza versione che la contiene è in costruzione e verrà rimisurata. Non è ancora nella ISO pubblicata.
- **Pacchetti**: APT, `dpkg` e i `.deb` restano, ma con repository e chiavi di firma di Winlux; alla fine non sarà usato alcun repository binario Ubuntu o Debian.
- **Niente systemd**: Winlux ha il suo init e lo mantiene. `udev` e AppArmor restano.
- **Secure Boot**: per ora le ISO pubblicate si avviano con Secure Boot disattivato. Poi: lo shim firmato dall'autorità UEFI di terze parti con un kernel Winlux firmato, e in seguito le chiavi del progetto, registrate dall'utente.
- **Desktop senza XFCE**: la barra delle applicazioni è ora quella di Winlux; si è verificato che un'installazione nuova costruita senza pacchetti XFCE non contiene alcun pacchetto o processo XFCE, anche dopo un aggiornamento. Arriva su `master` con la pull request in revisione.
- **Grafica**: Xorg per ora; poi il server grafico di Winlux, che parlerà prima Wayland (con Xwayland per i vecchi programmi X11).

## Limiti noti

- **Programmi a 32 bit**: molti partono, non tutti; manca ancora OpenGL a 32 bit.
- **Grandi applicazioni**: Office, Acrobat, Teams, Creative Cloud, OneDrive e Discord non arrivano ancora fino in fondo.
- **Giochi**: la maggior parte non è ancora stata provata; ogni fallimento riceve la sua issue.
- **Anti-cheat**: gli anti-cheat in modalità kernel non saranno mai emulati.
- **Hardware reale**: la correzione per il tablet UEFI a 32 bit è su `master` ma va ancora verificata sul tablet stesso; sospensione, coperchio del portatile e un'ampia gamma di PC restano da validare.

## Installare Winlux

### In una macchina virtuale (consigliato per provarlo)

1. Scarica `winlux-live-<versione>.iso` dall'[ultima versione](https://github.com/Univers4craft/winlux/releases/latest) e verifica il suo SHA-256 con il file `.sha256` accanto.
2. Crea una VM **x86-64** con almeno **4 GiB di RAM**, **2 CPU** e **24 GiB di disco**, BIOS o UEFI (QEMU/KVM, VirtualBox, VMware).
3. Avvia la ISO: la sessione live si apre direttamente sul desktop e nulla viene scritto sul disco.
4. Avvia **«Installa Winlux»** dal desktop, scegli lingua e tastiera e lascia che l'installazione automatica usi tutto il disco virtuale.
5. Al primo avvio, l'assistente di benvenuto crea il tuo **account locale**.

### Su un PC reale

L'installer può mettere Winlux accanto a Windows o su un disco intero, ma **fai prima un backup**. Scrivi la ISO su una chiavetta USB (balenaEtcher, Ventoy o `dd`), avvia da essa e segui gli stessi passaggi. Leggi [le regole di sicurezza dell'installer](docs/INSTALLER-SAFETY.md) (inglese) prima di toccare un disco con dati.

## Aggiornare

- **Dal desktop**: Impostazioni › Aggiornamento del sistema, poi «Cerca aggiornamenti» e «Installa».
- **Da riga di comando**: `winlux-update --check`, `--apply`, `--rollback`, `--auto enable`.

Winlux interroga solo l'**ultima versione pubblica** del repository GitHub, senza token né account. App e documenti vengono conservati.

## Per saperne di più

- Usare solo il runtime su un Linux esistente, compilare e provare, struttura del repository: vedi il [README in inglese](README.md#use-only-the-runtime-on-an-existing-linux).
- [Wiki](wiki/Home.md), [roadmap](ROADMAP.md), [compatibilità](COMPATIBILITY.md), [contribuire](CONTRIBUTING.md).
- Un bug? Apri una issue: una per difetto, con i passaggi per riprodurlo, ciò che ci si aspettava e ciò che succede.

## Licenza

Winlux è distribuito con licenza **GPL 3.0 o successiva**. Vedi [LICENSE](LICENSE).

Windows è un marchio di Microsoft Corporation. Winlux è un progetto indipendente: non è affiliato a Microsoft né da essa approvato.
