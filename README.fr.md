<p align="center">
  <img src="integration/native/start.svg" alt="Logo Prisme de Winlux" width="96">
</p>

<h1 align="center">Winlux</h1>

<p align="center">
  <strong>Un système d'exploitation sur noyau Linux qui ouvre d'un double-clic les programmes conçus pour Windows (.exe) : sans Wine, sans machine virtuelle cachée, avec un seul noyau.</strong>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Français</b> · <a href="README.es.md">Español</a> · <a href="README.it.md">Italiano</a> · <a href="README.de.md">Deutsch</a>
</p>

<p align="center">
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><img src="https://img.shields.io/github/v/release/Univers4craft/winlux?label=derni%C3%A8re%20version" alt="Dernière version"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-GPL--3.0--or--later-blue" alt="Licence GPL 3 ou ultérieure"></a>
  <img src="https://img.shields.io/badge/runtime-Rust-orange" alt="Runtime écrit en Rust">
</p>

<p align="center">
  <a href="https://univers4craft.github.io/winlux/"><b>Site web et guide</b></a> ·
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><b>Télécharger l'ISO</b></a> ·
  <a href="ROADMAP.md">Feuille de route (anglais)</a> ·
  <a href="CONTRIBUTING.md">Contribuer (anglais)</a> ·
  <a href="wiki/Home.md">Wiki</a>
</p>

<p align="center">
  <img src="docs/screenshots/desktop.jpg" alt="Le bureau Winlux en mode sombre, avec le logo Prisme, le fond aurore et la barre des tâches centrée" width="900">
</p>

> Ce document est la traduction française du [README anglais](README.md), qui fait référence. Les parties purement techniques (compilation, arborescence du dépôt, runtime seul) y renvoient.

---

## Sommaire

1. [Qu'est-ce que Winlux ?](#quest-ce-que-winlux-)
2. [Où va le projet](#où-va-le-projet)
3. [Captures d'écran](#captures-décran)
4. [Principes du projet](#principes-du-projet)
5. [Où en est-on](#où-en-est-on)
6. [Ce qui marche aujourd'hui](#ce-qui-marche-aujourdhui)
7. [Jeux et Steam](#jeux-et-steam)
8. [Le noyau Winlux et la plateforme](#le-noyau-winlux-et-la-plateforme)
9. [Limites connues](#limites-connues)
10. [Installer Winlux](#installer-winlux)
11. [Mettre à jour](#mettre-à-jour)
12. [Pour aller plus loin](#pour-aller-plus-loin)

## Qu'est-ce que Winlux ?

Winlux est un système d'exploitation complet, livré sous forme d'**ISO installable**, qui réunit trois choses :

1. **Un vrai noyau Linux** avec `apt` et `dpkg`. Les logiciels Linux s'installent et tournent normalement.
2. **Une couche de compatibilité Windows écrite de zéro en Rust** (le *runtime* Winlux). Elle charge directement les exécutables Windows 64 bits (PE32+) et 32 bits (PE32) et fournit les DLL système qu'ils attendent (`kernel32`, `user32`, `gdi32`, `ntdll`, `advapi32`, `ole32`, `ws2_32`, Direct3D…), réécrites au-dessus de Linux.
3. **Un bureau à la disposition familière** : menu Démarrer, barre des tâches, explorateur de fichiers, Paramètres, écran de verrouillage et gestionnaire des tâches, sans logo, police, icône ni son de Microsoft.

**Le but** : une personne habituée à Windows double-clique sur un `.exe` où qu'il soit (bureau, clé USB, Téléchargements) et il s'ouvre, tandis que tout le système reste un Linux ordinaire avec un accès complet à ses fichiers. Il n'y a **qu'un seul noyau** : aucune machine virtuelle Windows ne tourne en arrière-plan et aucune licence Windows n'est nécessaire.

## Où va le projet

Winlux veut être un système qu'on installe sur un PC ordinaire en gardant les programmes et les jeux conçus pour Windows qu'on possède déjà. Concrètement, le travail va vers :

| Objectif | Ce que cela veut dire |
|---|---|
| **Tous les `.exe` s'ouvrent** | Chaque programme testé s'installe jusqu'au bout et ouvre sa première fenêtre, jusqu'à son écran de connexion s'il en a un. C'est la promesse de la **v0.3**, mesurée programme par programme sur les bancs de test. |
| **Les jeux** | Les jeux Windows démarrent depuis leur lanceur ou depuis le client Steam Windows, avec Direct3D 9/11/12 et OpenGL traduits par le projet. Les anti-triche en mode noyau ne seront jamais émulés. |
| **Une plateforme à nous** | Winlux quitte sa base Ubuntu pas à pas : un **noyau Winlux** (un Linux LTS configuré, compilé et empaqueté par le projet), ses propres dépôts de paquets et clés de signature, **pas de systemd** (Winlux a son propre init), puis **son propre serveur d'affichage**, parlant d'abord le protocole Wayland, Xorg restant en place tant qu'il n'est pas prêt. C'est un long chantier, estimé entre 9 et 17 mois, mené de façon que le système reste utilisable à chaque étape. |
| **Un bureau entièrement Winlux** | La barre des tâches, le menu Démarrer, l'Explorateur, les Paramètres et les applications intégrées sont le code du projet. Les composants XFCE utilisés jusqu'en décembre 2026 ont quitté `master`. |
| **Rapide et sobre** | Les programmes s'ouvrent en une fraction de seconde, le bureau au repos consomme le moins possible, et chaque optimisation est mesurée avant et après. |
| **Rien de caché** | Comptes locaux uniquement, aucune télémétrie, ni navigateur ni antivirus imposés, chaque téléchargement confirmé et vérifié (SHA-256), le refus comme réponse par défaut à toute demande d'autorisation. |

Le plan détaillé, avec les issues derrière chaque point, est dans [ROADMAP.md](ROADMAP.md) (anglais).

## Captures d'écran

Sauf mention contraire, ces captures ont été prises entre le 18 et le 26 décembre 2026 par les bancs de test du projet, dans des machines virtuelles Winlux construites depuis `master` ou depuis des pull requests en test (interface en français, compte de test). Les programmes et jeux Windows sont les versions Windows officielles de leurs éditeurs.

### Bureau

| | |
|---|---|
| <img src="docs/screenshots/start-menu.jpg" alt="Menu Démarrer"><br>**Menu Démarrer** : recherche, applications épinglées, recommandations « Pour vous » tirées de l'activité locale. | <img src="docs/screenshots/start-categories.jpg" alt="Toutes les applications par catégorie"><br>**Toutes les applications par catégorie**, à côté de la page **Notifications** des Paramètres. |
| <img src="docs/screenshots/explorer.jpg" alt="Accueil de l'Explorateur en mode sombre"><br>**Explorateur** : accès rapide, lecteurs avec lettres (`C:` est votre dossier personnel, `Z:` la racine Linux), fichiers récents. | <img src="docs/screenshots/explorer-light.jpg" alt="Accueil de l'Explorateur en mode clair"><br>**Thème clair**, avec des filtres sur les fichiers récents. |
| <img src="docs/screenshots/notifications.jpg" alt="Centre de notifications et calendrier"><br>**Notifications et calendrier** depuis l'horloge, avec le mode Ne pas déranger. | <img src="docs/screenshots/settings.jpg" alt="Paramètres, Applications installées"><br>**Paramètres › Applications installées** : paquets Linux et programmes Windows dans une seule liste. |
| <img src="docs/screenshots/welcome.jpg" alt="Fenêtre de bienvenue"><br>**Bienvenue** : visite guidée, clavier, navigateur au choix, boutiques de logiciels, réseau, apparence, récupération. | <img src="docs/screenshots/screen-capture.jpg" alt="Outil de capture d'écran"><br>**Capture d'écran** intégrée : une zone (Entrée pour tout l'écran), copiée et enregistrée dans Images. |
| <img src="docs/screenshots/live-captions.jpg" alt="Saisie vocale et sous-titres en direct"><br>**Saisie vocale et sous-titres en direct**, calculés sur le PC : rien n'est envoyé en ligne. | <img src="docs/screenshots/file-dialog.jpg" alt="Boîte d'ouverture de fichier d'un programme Windows"><br>Les **boîtes de fichiers** des programmes Windows voient vos dossiers et lecteurs. |

### Outils du quotidien

Nouveautés de la dernière semaine de décembre 2026, toutes sur `master` (photographiées le 23 déc. 2026 dans une machine virtuelle de test).

| | |
|---|---|
| <img src="docs/screenshots/explorer-tabs.jpg" alt="Explorateur avec trois onglets"><br>**Onglets dans l'Explorateur** : plusieurs dossiers dans une seule fenêtre, un nouvel onglet avec le bouton + ou par le clic droit. | <img src="docs/screenshots/file-menu.jpg" alt="Menu du clic droit sur un fichier"><br>**Clic droit** : ouvrir avec, compresser en ZIP, 7z ou TAR.GZ (aussi en ZIP avec mot de passe), et **envoyer à un PC à proximité**. |
| <img src="docs/screenshots/window-layouts.jpg" alt="Grille de dispositions des fenêtres"><br>**Dispositions des fenêtres** : survolez le bouton d'agrandissement et choisissez une place (moitiés, tiers, quarts). | <img src="docs/screenshots/window-layouts-result.jpg" alt="Explorateur à gauche et Paramètres à droite"><br>Le résultat : deux fenêtres côte à côte ; Winlux propose ensuite les autres fenêtres ouvertes pour la moitié libre. |
| <img src="docs/screenshots/storage-cleanup.jpg" alt="Paramètres, page Stockage avec le nettoyage automatique"><br>**Paramètres › Stockage** : nettoyage automatique quand la place manque (fichiers temporaires, vieux éléments de la corbeille, Téléchargements seulement si vous le demandez). | <img src="docs/screenshots/sign-in-pin.jpg" alt="Écran de connexion avec code PIN"><br>**Connexion par code PIN** ou mot de passe, avec des comptes locaux uniquement. |

### Barre des tâches sans XFCE

La barre des tâches maison, photographiée sur une installation neuve d'une ISO construite sans aucun paquet XFCE (23 décembre 2026 ; c'est `master` depuis le 25 décembre) : trois styles, quatre positions, deux alignements, clair et sombre.

<p align="center"><img src="docs/screenshots/taskbar-classic-dark.jpg" alt="Barre classique en sombre dans les quatre positions" width="900"><br>Style <b>classique</b>, sombre : en bas, en haut, à gauche et à droite, centrée ou alignée à gauche.</p>

<p align="center"><img src="docs/screenshots/taskbar-floating-light.jpg" alt="Barre flottante en clair dans les quatre positions" width="900"><br>Style <b>flottant</b>, clair.</p>

<p align="center"><img src="docs/screenshots/taskbar-statusbar-dark.jpg" alt="Barre d'état et dock en sombre" width="900"><br>Style <b>barre d'état et dock</b>, sombre.</p>

<p align="center"><img src="docs/screenshots/taskbar-variants-light.jpg" alt="Variantes de la barre des tâches" width="900"><br>Variantes : noms des fenêtres, recherche en champ, en icône ou masquée, petite et grande barre, masquage automatique.</p>

### Programmes Windows

| | |
|---|---|
| <img src="docs/screenshots/sharex.jpg" alt="ShareX 22.5"><br>**ShareX 22.5** (.NET) ouvre sa fenêtre principale. | <img src="docs/screenshots/keepassxc.jpg" alt="KeePassXC 2.8"><br>**KeePassXC 2.8** (Qt) s'ouvre et pose sa question de premier lancement. |
| <img src="docs/screenshots/lazpaint.jpg" alt="LazPaint 7.3"><br>**LazPaint 7.3** (Free Pascal) ouvre sa fenêtre de dessin. | <img src="docs/screenshots/obs-permission.jpg" alt="OBS Studio et la demande d'accès au micro"><br>**OBS Studio** au premier lancement : Winlux demande avant qu'un programme utilise le **micro**. |
| <img src="docs/screenshots/audacity-installer.jpg" alt="Installeur d'Audacity 4.0 terminé"><br>**Audacity 4.0** s'installe depuis son `.msi` officiel (18 déc. 2026). | <img src="docs/screenshots/windows-apps.jpg" alt="7-Zip, VLC et PuTTY"><br>**7-Zip, VLC et PuTTY** côte à côte, chacun avec son bouton dans la barre (v0.2.21, nov. 2026). |
| <img src="docs/screenshots/notepad-plus-plus.jpg" alt="Notepad++ et le terminal"><br>**Notepad++** à côté du terminal Winlux (v0.2.21, nov. 2026). | <img src="docs/screenshots/one-kernel.jpg" alt="Notepad++ vu comme un processus Linux"><br>**Un seul noyau** : un programme Windows est un processus Linux ordinaire. |

### Jeux et Steam

| | |
|---|---|
| <img src="docs/screenshots/steam-sign-in.jpg" alt="Fenêtre de connexion de Steam"><br>Le **client Steam Windows** ouvre sa fenêtre de connexion. | <img src="docs/screenshots/steam-library.jpg" alt="Bibliothèque Steam et installation d'un jeu"><br>Une fois connecté : la **bibliothèque Steam**, et un jeu (OpenTTD) qui s'installe par Steam (22 déc. 2026). |
| <img src="docs/screenshots/game-brain-break.jpg" alt="Le jeu Brain Break"><br>**Brain Break**, un jeu Windows, démarre et dessine sa fenêtre (23 déc. 2026). | <img src="docs/screenshots/settings-games.jpg" alt="Paramètres, page Jeux"><br>**Paramètres › Jeux** : bibliothèque (Steam, GOG, itch.io, dossiers de jeux), temps de jeu, mode jeu. |

### Le noyau Winlux

| | |
|---|---|
| <img src="docs/screenshots/kernel-boot-menu.jpg" alt="Menu de démarrage UEFI"><br>Menu de démarrage de l'ISO de test construite sur le **noyau Winlux** (UEFI). | <img src="docs/screenshots/kernel-desktop-uefi32.jpg" alt="Bureau démarré avec le noyau Winlux en UEFI 32 bits"><br>La même ISO arrive au bureau en BIOS, UEFI et **UEFI 32 bits** (ici) le 23 déc. 2026. |

## Principes du projet

| Principe | En pratique |
|---|---|
| **Tout est fait maison** | La couche de compatibilité n'utilise **ni Wine, ni Proton, ni DXVK**, ni aucune couche tierce. Une étape de CI refuse toute dépendance à Wine. Les briques Linux standard restent bienvenues (FFmpeg, CUPS, Samba…). |
| **Salle blanche** | Seules la documentation publique et le comportement observé servent. Aucun code ni binaire Microsoft n'est lu, décompilé ou copié. |
| **Aucun lien avec Microsoft** | Hormis l'exécution des `.exe`, Winlux n'a rien à voir avec Microsoft : **comptes locaux uniquement**, aucune application Microsoft proposée par défaut. |
| **Une identité à lui** | La disposition est familière, l'identité est celle du projet. Le logo s'appelle **Prisme** : un diamant taillé, violet à gauche (Linux), cyan à droite (*lux*, la lumière). |
| **Des réglages honnêtes** | Une section qui ne correspond à rien sur la machine est **masquée**, jamais grisée ni vide. |
| **Ne rien promettre qui n'existe pas** | Une fonction partielle est documentée comme partielle ; une importation Windows absente arrête le programme avec un message clair. |
| **Multilingue** | Bureau, Explorateur, Paramètres et applications intégrées en **français, anglais, espagnol et allemand** ; l'installeur propose aussi l'italien et le portugais. |

## Où en est-on

| | |
|---|---|
| **Dernière version publiée** | [**v0.2.21**](https://github.com/Univers4craft/winlux/releases/tag/v0.2.21) (17 novembre 2026). L'étiquette `v0.2.22` existe mais n'a jamais été publiée ; la prochaine version publiée sera la **v0.2.23**. |
| **Prochaine étape** | **v0.3** : chaque application testée s'installe et ouvre sa première fenêtre. |
| **Développement** | Le travail courant passe par le Forgejo auto-hébergé du mainteneur depuis le 18 décembre 2026 ; `master` sur GitHub est resynchronisé après chaque fusion, et les gros travaux de CI (Release, ISO, noyau) tournent aussi sur GitHub Actions. Au 29 décembre 2026, après une revue qui a fermé toutes les issues déjà corrigées sur `master` : 190 issues ouvertes sur Forgejo (11 urgentes, 99 importantes, 80 mineures) et 42 pull requests ; 166 anciennes issues encore ouvertes sur GitHub. |
| **Matériel** | PC x86-64 ; démarrage BIOS, UEFI 64 bits ou UEFI 32 bits. **Désactivez Secure Boot** pour l'instant : les ISO publiées ne sont pas encore signées ([marche à suivre](docs/SECURE-BOOT.md)). |
| **Programmes Windows** | Exécutables **64 bits** et **32 bits** (32 bits depuis la v0.2.20, encore partiel). |
| **Vérification** | Chaque changement passe par une pull request et la CI (format, Clippy, tests unitaires, vrais tests PE, captures comparées, ~1 800 vérifications). Chaque ISO est testée en machines virtuelles avant publication. |

> [!WARNING]
> **Depuis une ancienne version** : une installation **v0.2.13 ou plus récente** se met à jour sur place. **v0.2.12 et avant** doivent être réinstallées une fois depuis une ISO récente. Sauvegardez vos documents avant toute réinstallation.

## Ce qui marche aujourd'hui

La liste complète et à jour (logiciels vérifiés, système, bureau, compatibilité Windows) est dans le [README anglais](README.md#what-works-today). En résumé :

- **Logiciels Windows vérifiés** : 7-Zip, VLC, PuTTY, Notepad++, ShareX, KeePassXC, LazPaint, Audacity (installation), OBS Studio (premier lancement), des programmes .NET et des jeux (voir ci-dessous).
- **Système** : installation BIOS/UEFI/UEFI 32 bits, mise à jour depuis les Paramètres avec retour arrière, comptes locaux, contrôle parental, impression, partage réseau.
- **Bureau** : menu Démarrer, barre des tâches, Explorateur, Paramètres, notifications, capture d'écran, saisie vocale et sous-titres en local, plus de quarante pages de Paramètres.
- **En cours, pas encore utilisable de bout en bout** : Office, Acrobat Reader, Teams, Creative Cloud, OneDrive, Discord. Chaque blocage a son issue.

## Jeux et Steam

Le travail sur les jeux a vraiment commencé en décembre 2026, sur une machine de test avec carte graphique dédiée. Ce qui a été vu à l'écran :

- **Steam (client Windows)** s'installe, ouvre sa fenêtre de connexion, se connecte, affiche sa boutique et sa bibliothèque, et installe des jeux.
- **Brain Break**, un jeu Windows, démarre et dessine sa fenêtre.
- **Freeciv** et **0 A.D.** s'installent. **OpenTTD** s'installe par Steam.
- Tests précédents (novembre 2026) : **Warzone 2100** (Direct3D 11), **SuperTuxKart 1.5** (version Windows) et **Xonotic** (OpenGL/WGL) tournent.
- En correction, une issue chacun : Bounce (Direct3D 11), Worms et Cavern Escape (OpenGL 32 bits), TrackMania Nations Forever, Portal 2 (Direct3D 9).

**Paramètres › Jeux** rassemble les jeux installés, compte le temps de jeu et applique le mode jeu. Les anti-triche en mode noyau sont refusés à l'installation avec un message clair. Plus de détails : [docs/JEUX.md](docs/JEUX.md).

## Le noyau Winlux et la plateforme

L'ISO publiée v0.2.21 utilise encore le noyau et les paquets d'Ubuntu. Depuis le 27 décembre 2026, l'ISO construite depuis `master` démarre sur le noyau Winlux. Le projet construit sa propre plateforme, pas à pas, pour que le système reste utilisable à chaque étape :

- **Noyau Winlux** : un noyau Linux **6.18 LTS** configuré, compilé et empaqueté (`.deb` du noyau, des modules et des en-têtes) par le projet. Sa troisième version a corrigé les modules trop lourds (informations de types en double, issue Forgejo #1156) et est arrivée sur `master` le 25 décembre 2026. Une ISO de test construite dessus **démarre, s'installe et arrive au bureau en BIOS, UEFI et UEFI 32 bits**. Comparé au noyau Ubuntu dans la même machine virtuelle sur 10 démarrages alternés, il consomme autant de mémoire, fait tourner les programmes Windows pareil, et démarre en 3,46 s contre 3,30 s (médiane, du noyau au bureau). Depuis le 27 décembre, l'ISO construite depuis `master` sur GitHub l'utilise, et les machines installées y passent à leur première mise à jour du système. La prochaine version publiée sera la première sur le noyau Winlux.
- **Paquets** : APT, `dpkg` et les `.deb` restent, mais avec des dépôts et des clés de signature Winlux ; à terme, plus aucun dépôt binaire Ubuntu ou Debian.
- **Pas de systemd** : Winlux a son propre init et le garde. `udev` et AppArmor restent.
- **Secure Boot** : à désactiver pour l'instant, les ISO publiées ne sont pas signées. Ensuite : le shim signé par l'autorité UEFI tierce avec un noyau Winlux signé, puis les clés du projet, enrôlées par l'utilisateur.
- **Bureau sans XFCE** : fait sur `master` depuis le 25 décembre 2026. La barre des tâches est celle de Winlux, plus aucun paquet XFCE n'est installé, et une installation neuve a été vérifiée sans aucun paquet ni processus XFCE, y compris après une mise à jour et un redémarrage.
- **Affichage** : Xorg pour l'instant ; ensuite le serveur d'affichage de Winlux, parlant d'abord Wayland (avec Xwayland pour les anciens programmes X11).

## Limites connues

- **Programmes 32 bits** : beaucoup démarrent, pas tous ; l'OpenGL 32 bits manque encore.
- **Grosses applications** : Office, Acrobat, Teams, Creative Cloud, OneDrive et Discord ne vont pas encore au bout.
- **Jeux** : la plupart n'ont pas encore été essayés ; chaque échec reçoit son issue.
- **Anti-triche** : les anti-triche en mode noyau ne seront jamais émulés.
- **Matériel réel** : le correctif de la tablette UEFI 32 bits est sur `master` mais doit encore être vérifié sur la tablette ; la veille, le capot et une large gamme de PC restent à valider.

## Installer Winlux

### Dans une machine virtuelle (recommandé pour essayer)

1. Téléchargez `winlux-live-<version>.iso` depuis la [dernière version](https://github.com/Univers4craft/winlux/releases/latest) et vérifiez son SHA-256 avec le fichier `.sha256` voisin.
2. Créez une VM **x86-64** avec au moins **4 Gio de RAM**, **2 processeurs** et **24 Gio de disque**, en BIOS ou UEFI (QEMU/KVM, VirtualBox, VMware).
3. Démarrez l'ISO : la session live s'ouvre directement sur le bureau, rien n'est écrit sur le disque.
4. Lancez **« Installer Winlux »** depuis le bureau, choisissez langue et clavier, et laissez l'installation automatique utiliser tout le disque virtuel.
5. Au premier démarrage, l'assistant de bienvenue crée votre **compte local**.

### Sur un vrai PC

L'installeur peut placer Winlux à côté de Windows ou sur un disque entier, mais **sauvegardez vos données d'abord**. Écrivez l'ISO sur une clé USB (balenaEtcher, Ventoy ou `dd`), démarrez dessus et suivez les mêmes étapes. Lisez [les règles de sécurité de l'installeur](docs/INSTALLER-SAFETY.md) avant de toucher un disque qui contient des données.

## Mettre à jour

- **Depuis le bureau** : Paramètres › Mise à jour du système, puis « Rechercher des mises à jour » et « Installer ».
- **En ligne de commande** : `winlux-update --check`, `--apply`, `--rollback`, `--auto enable`.

Winlux n'interroge que la **dernière version publique** du dépôt GitHub, sans jeton ni compte. Applications et documents sont conservés.

## Pour aller plus loin

- Utiliser seulement le runtime sur un Linux existant, compiler et tester, arborescence du dépôt : voir le [README anglais](README.md#use-only-the-runtime-on-an-existing-linux).
- [Wiki](wiki/Home.md), [feuille de route](ROADMAP.md), [compatibilité](COMPATIBILITY.md), [contribuer](CONTRIBUTING.md).
- Un bug ? Ouvrez une issue : une issue par défaut, avec les étapes pour le reproduire, ce qui était attendu et ce qui se passe.

## Licence

Winlux est distribué sous licence **GPL 3.0 ou ultérieure**. Voir [LICENSE](LICENSE).

Windows est une marque de Microsoft Corporation. Winlux est un projet indépendant : il n'est ni affilié à Microsoft, ni approuvé par elle.
