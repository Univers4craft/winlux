# Compilation et installation de Winlux

## Prérequis

| Outil | Version minimale | Usage |
|-------|-----------------|-------|
| Linux x86-64 | Voir les validations VM ; minimum non établi | Hôte d'exécution |
| Rust stable | Version stable utilisée en CI ; MSRV non établi | Compilation du runtime |
| Cargo | (inclus avec Rust) | Gestionnaire de paquets |
| `x86_64-pc-windows-msvc` | cible Rust | Exécutables PE de test |
| `rust-lld` | (inclus avec Rust) | Éditeur de liens PE |
| `gcc-mingw-w64-x86-64` | — | Tests C MinGW (optionnel) |
| `timeout` (coreutils) | — | Scripts de test |
| `libasound.so.2` | Bibliothèque d'exécution | Audio ALSA (optionnel, pas besoin des en-têtes -dev) |
| `libmpg123.so.0`, `libfaad.so.2` | Bibliothèques d'exécution | MP3/AAC et tests audio explicites |

### Installer Rust

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup target add x86_64-pc-windows-msvc
```

## Compilation depuis zéro

```sh
git clone https://github.com/Univers4craft/winlux.git
cd winlux

# Compiler le runtime
cargo build --release -p winlux

# Compiler les exécutables PE de test
bash scripts/build-tests.sh
```

Le binaire se trouve dans `target/release/winlux`.

## Lancer les tests

```sh
# Tests unitaires (nombre évolutif ; voir la sortie de Cargo)
cargo test -p winlux

# Tests runtime séquentiels
bash scripts/test-runtime.sh

# Tests runtime en parallèle (les 10 PE simultanés)
bash scripts/test-runtime-parallel.sh

# Tests réseau et commandes système
sh scripts/test-network.sh
sh scripts/test-control.sh

# Tests du système de mise à jour
bash scripts/test-updater.sh

# Tests MinGW (nécessite gcc-mingw-w64-x86-64)
sh scripts/build-mingw-tests.sh
sh scripts/test-mingw.sh
```

## Installation sur une machine réelle

```sh
# Compiler en release
cargo build --release -p winlux

# Installer (nécessite les droits d'administration)
sudo integration/install.sh

# Cela installe :
#   /usr/bin/winlux          — le runtime
#   /usr/bin/winlux-open     — lanceur de double-clic
#   /usr/bin/winlux-update   — outil de mise à jour
#   /usr/bin/winlux-control  — commandes système
#   Enregistrement binfmt pour les .exe
#   Association MIME des fichiers .exe
#   Fichier .desktop pour l'ouverture graphique

# Désinstaller
sudo integration/uninstall.sh
```

Après installation, un double-clic sur un `.exe` l'ouvre via Winlux.
Les programmes console s'ouvrent dans un terminal ; les programmes
graphiques sont lancés directement.

## Construction de l'ISO

L'ISO de test contient un système Linux minimal avec Winlux préinstallé.

### Prérequis supplémentaires pour l'ISO

```sh
sudo apt-get install -y \
  xorriso grub-pc-bin grub-efi-amd64-bin \
  linux-image-generic xserver-xorg-core \
  x11-xserver-utils qemu-system-x86
```

Cette liste seule n'est pas exhaustive : voir les précontrôles de
`scripts/build-live-iso.sh` et les paquets du workflow de release, notamment
Xvfb, polices, libinput, BusyBox statique, codecs et conversion PNG par
ImageMagick ou FFmpeg. Le noyau doit correspondre aux modules présents.
Le chemin de construction reste dépendant du noyau et de la distribution hôte.

### Construire l'ISO

```sh
# Le noyau doit être lisible par l'utilisateur
WINLUX_KERNEL=/boot/vmlinuz-$(uname -r) bash scripts/build-live-iso.sh
```

L'image se trouve dans `build/winlux-live-test.iso` avec sa somme
SHA-256 dans `build/winlux-live-test.iso.sha256`.

### Tester l'ISO dans QEMU

```sh
# Test BIOS
bash scripts/test-live-iso-qemu.sh build/winlux-live-test.iso bios

# Test UEFI
bash scripts/test-live-iso-qemu.sh build/winlux-live-test.iso uefi
```

Configuration QEMU par défaut : 2 Gio RAM, 2 CPU. Configurable avec
`WINLUX_QEMU_MEMORY` et `WINLUX_QEMU_CPUS`.

L'installation autonome sur disque virtuel et les démarrages sans ISO BIOS/UEFI
ont été validés séparément. Voir [l'installateur expérimental et ses tests](INSTALLER-SAFETY.md).
Ne pas confondre `scripts/install.sh` (effacement d'un disque) avec
`integration/install.sh` (installation du runtime dans un Linux existant).

### VM graphique persistante

```sh
# Créer le disque QCOW2 (24 Gio, 4 Gio RAM, 4 CPU)
scripts/create-test-vm.sh --create-only

# Démarrer la VM
scripts/create-test-vm.sh

# Après modification des sources, reconstruire
scripts/create-test-vm.sh --refresh
```

### Navigateurs

Aucun navigateur n'est intégré à l'ISO : l'utilisateur choisit le sien, et
Winlux le télécharge chez son éditeur (voir [BROWSERS.md](BROWSERS.md)).
`WINLUX_EDGE_DEB` est refusé, et `scripts/check-image-redistributable.sh` fait
échouer la construction si un logiciel propriétaire d'éditeur tiers s'y trouve.

## Dépannage

### Le programme plante avec « import manquant »

L'import Windows appelé n'est pas encore implémenté dans Winlux.
Par défaut, Winlux arrête le programme et enregistre l'import manquant
dans son journal (`~/.local/share/winlux/`).

`WINLUX_MISSING=ignore` permet de continuer en renvoyant 0 (risque de
résultats incorrects).

### « lecture impossible » ou « en-tête PE invalide »

Le fichier n'est pas un exécutable PE32+ x86-64 valide. Winlux ne prend
en charge que les binaires 64 bits.

### « DLL, pas un exécutable »

Winlux ne peut pas lancer directement une DLL. Lancez l'exécutable qui
l'utilise.

### Le test ISO échoue sous UEFI

Augmentez la RAM : `WINLUX_QEMU_MEMORY=4096`. L'initramfs enrichi
nécessite plus de mémoire pour la décompression UEFI.

### Pas de son

Vérifiez que `libasound.so.2` est installée. Le pont ALSA n'a pas été
validé sur tous les périphériques audio.

### Le bureau ne s'affiche pas

Le shell graphique nécessite un serveur X11 fonctionnel. Vérifiez que
Xorg ou Xvfb est démarré. `WINLUX_GUI=headless` active le backend de
test sans affichage.

### Les logs sont trop verbeux / pas assez

Voir la section suivante sur la configuration des logs.

## Logs et verbosité

Winlux utilise un système de logs structurés configurable.

| Variable d'environnement | Effet |
|--------------------------|-------|
| `WINLUX_LOG=error` | Erreurs uniquement |
| `WINLUX_LOG=warn` | Avertissements et erreurs (défaut) |
| `WINLUX_LOG=info` | Messages informatifs |
| `WINLUX_LOG=debug` | Détails de débogage ; préférer cette variable à un argument CLI non filtré |
| `WINLUX_LOG=trace` ou `WINLUX_TRACE=1` | Traces complètes du chargeur |
| `WINLUX_TRACE_IMPORTS=1` | Une ligne `winlux: import <module> : <dll>!<nom ou #ordinal> = <adresse>` par import relié, pour tout PE chargé : ce qu'un programme demande à Winlux quand la trace d'API ne montre pas l'appel attendu. Seuls les noms de la table d'imports sont écrits (#1111) |
| `WINLUX_THREAD_TRACE=1` | Fils, sans WINLUX_APITRACE (qui change le comportement et décale les horloges) : une ligne `winlux[warn/fil]: <tid> <appel> -> <retour> @<secondes CLOCK_MONOTONIC>` sur la sortie d'erreur et dans le journal pour CreateThread, _beginthreadex, _beginthread, ResumeThread, les attentes (entrée et retour), GetExitCodeThread, CloseHandle, SetEvent, ResetEvent, ReleaseMutex, ReleaseSemaphore et la fin de chaque fil. Le rapport de faute donne `winlux: fil <tid> @<secondes>` sur la même horloge. Pas de sections critiques, SRW, variables de condition ni WaitOnAddress (#2405) |
| `WINLUX_DIAG_LCMAP=1` | Avec `WINLUX_APITRACE` (une liste comme `lcmapstringex` suffit) : une ligne `winlux[lcmap] <tid> drapeaux <x> source [<8 premiers caractères en hexadécimal>] (<n>) taille <cchDest> = <rendu> [<8 premiers caractères rendus>] erreur <e>` par appel de LCMapStringW/Ex, que la trace des retours ne montre pas (#3219) |
| `WINLUX_MSG_TIMING=<ms>` | Chronométrage du dessin des fenêtres, sur la sortie d'erreur, au-delà du seuil en millisecondes (`1` : tout ce qui dépasse 1 ms) : `winlux[temps] <hwnd> message <msg> <ms> ms @<secondes CLOCK_MONOTONIC>` pour chaque procédure de fenêtre, `ConfigureNotify` à chaque redimensionnement venu du gestionnaire de fenêtres, `dessin` (thème, rejeu des commandes, envoi à X) et `commande` pour chaque commande GDI lente. Sert à voir où passe le temps quand une fenêtre se redessine lentement après un agrandissement |
| `WINLUX_APITRACE_DELAY=<secondes>` | Avec `WINLUX_APITRACE`, rien n'est écrit dans le journal d'API avant ce délai après le premier appel tracé : on voit un programme au repos sans que son démarrage remplisse le journal (#3219). Les lignes gardent l'horloge `@<secondes>` du premier appel |
| `WINLUX_WOW32_HISTORY=1` | Programmes 32 bits : les 64 derniers passages de chaque fil entre le code x86 et le runtime (fonction, esp, adresse de retour, quatre premiers arguments ; rappels x86 compris), écrits sur la sortie d'erreur et dans le journal à chaque faute x86 (fil fautif) et à la fin du processus (ExitProcess, TerminateProcess, RaiseFailFastException, exception non gérée : tous les fils), sans autre réglage (#2368). Un fail-fast exécuté par le code x86 lui-même (`int 0x29`) ou une faute fatale non rattrapée passe par le gestionnaire de plantage : l'historique de tous les fils y est écrit sur la sortie d'erreur seulement, pas dans le journal (#2426) |
| `WINLUX_WOW32_HISTORY=flux` ou `flux:motif` | Programmes 32 bits : chaque passage est écrit tout de suite sur la sortie d'erreur (`winlux[wow32] …`), filtré sur le motif sans tenir compte de la casse (`flux:SetWindowPos`, `flux:user32`) ; SendMessage et CallWindowProc compris |
| `WINLUX_WINDOW_DIAG=1` | Création, placement et affichage des fenêtres ; messages CB_* des listes déroulantes ; WM_DRAWITEM avec les commandes de dessin qu'il produit ; réponse à TVN_GETDISPINFO ; SetParent |
| `WINLUX_WOW32_STEP=Fonction[:message]` (avec `WINLUX_TRACE=1`) | Programmes 32 bits : au retour de chaque appel de la passerelle dont le nom contient `Fonction` (deuxième argument égal à `message`, en hexadécimal), le code x86 est suivi pas à pas sur 200 000 instructions ; une faute écrit les 1 024 derniers EIP/ESP |
| `WINLUX_GETPROC_STUBS=1` | Diagnostic : `GetProcAddress` rend, pour une fonction absente d'une DLL intégrée, un bouchon journalisé (`manquants.log`, stderr) au lieu de NULL. Un programme empaqueté qui résout ses imports à la main liste ainsi toutes ses fonctions manquantes en une passe ; il ne s'arrête qu'en appelant l'une d'elles. Désactivé par défaut |
| `WINLUX_LOG=debug,json` | Format JSON structuré |
| `WINLUX_LOG=json` | JSON en mode debug |

En mode JSON, chaque ligne est un objet :
```json
{"level":"debug","target":"loader","msg":"12 relocations appliquées (décalage 0x400000)"}
```

En mode texte (défaut) :
```
winlux[debug/loader]: 12 relocations appliquées (décalage 0x400000)
```
