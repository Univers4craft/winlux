<p align="center">
  <img src="integration/native/start.svg" alt="Winlux Prism logo" width="96">
</p>

<h1 align="center">Winlux</h1>

<p align="center">
  <strong>A Linux-based operating system that opens programs built for Windows (.exe) with a double-click: no Wine, no hidden virtual machine, one kernel.</strong>
</p>

<p align="center">
  <b>English</b> · <a href="README.fr.md">Français</a> · <a href="README.es.md">Español</a> · <a href="README.it.md">Italiano</a> · <a href="README.de.md">Deutsch</a>
</p>

<p align="center">
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><img src="https://img.shields.io/github/v/release/Univers4craft/winlux?label=latest%20release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0--or--later-blue" alt="License: GPL-3.0-or-later"></a>
  <img src="https://img.shields.io/badge/runtime-Rust-orange" alt="Runtime written in Rust">
  <img src="https://img.shields.io/badge/base-Ubuntu%2026.04%20LTS-E95420" alt="Ubuntu 26.04 LTS base">
</p>

<p align="center">
  <a href="https://univers4craft.github.io/winlux/"><b>Website &amp; user guide</b></a> ·
  <a href="https://github.com/Univers4craft/winlux/releases/latest"><b>Download the ISO</b></a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="wiki/Home.md">Wiki</a>
</p>

<p align="center">
  <img src="docs/screenshots/desktop.jpg" alt="The Winlux desktop in dark mode with the Prism logo, the aurora wallpaper and the centred taskbar" width="900">
</p>

---

## Contents

1. [What is Winlux?](#what-is-winlux)
2. [Where the project is going](#where-the-project-is-going)
3. [Screenshots](#screenshots)
4. [Project principles](#project-principles)
5. [Status at a glance](#status-at-a-glance)
6. [How it works](#how-it-works)
7. [What works today](#what-works-today)
8. [Games and Steam](#games-and-steam)
9. [The Winlux kernel and platform](#the-winlux-kernel-and-platform)
10. [Known limitations](#known-limitations)
11. [Install Winlux](#install-winlux)
12. [Update](#update)
13. [Use only the runtime on an existing Linux](#use-only-the-runtime-on-an-existing-linux)
14. [Build and test](#build-and-test)
15. [Repository layout](#repository-layout)
16. [Documentation](#documentation)
17. [Contributing and reporting bugs](#contributing-and-reporting-bugs)
18. [License](#license)

## What is Winlux?

Winlux is a complete operating system, shipped as an **installable ISO**, that brings together three things:

1. **A real Linux kernel** with native `apt` and `dpkg`. Linux software installs and runs as usual.
2. **A Windows compatibility layer written from scratch in Rust** (the Winlux *runtime*). It loads 64-bit (PE32+) and 32-bit (PE32) Windows executables directly and provides the system DLLs they expect (`kernel32`, `user32`, `gdi32`, `ntdll`, `advapi32`, `ole32`, `ws2_32`, Direct3D…), re-implemented on top of Linux.
3. **A desktop with a familiar layout**: Start menu, taskbar, file explorer, Settings, lock screen and task manager, with no Microsoft logo, font, icon or sound.

**The goal**: someone used to Windows double-clicks a `.exe` anywhere (desktop, USB stick, Downloads folder) and it simply opens, while the whole system stays a regular Linux with full access to their files. There is **only one kernel**: no Windows virtual machine runs in the background and no Windows licence is needed.

## Where the project is going

Winlux wants to be a system you install on an ordinary PC and keep using the programs and games built for Windows that you already have. Concretely, the work is heading towards:

| Goal | What it means |
|---|---|
| **Every `.exe` opens** | Each tested program installs to the end and opens its first window, up to its sign-in screen when it has one. That is the promise of **v0.3**; it is measured program by program on the test benches. |
| **Games** | Windows games start from their own launcher or from the Windows Steam client, with Direct3D 9/11/12 and OpenGL translated in-house. Kernel-mode anti-cheat will never be emulated. |
| **A platform of its own** | Winlux leaves its Ubuntu base step by step: a **Winlux kernel** (Linux LTS configured, built and packaged by the project), its own package repositories and signing keys, **no systemd** (Winlux has its own init), and later **its own display server**, first speaking the Wayland protocol, with Xorg kept until it is ready. This is a long effort, estimated at 9 to 17 months, done so that the system stays usable at every step. |
| **A desktop that is entirely Winlux** | The taskbar, Start menu, Explorer, Settings and the built-in apps are the project's own code. The XFCE components used until December 2026 are gone from `master` (see [the platform section](#the-winlux-kernel-and-platform)). |
| **Fast and quiet** | Programs open in a fraction of a second, the idle desktop uses as little CPU and memory as possible, and every optimisation is measured before and after. |
| **Nothing hidden** | Local accounts only, no telemetry, no bundled browser or antivirus, every download confirmed and checked (SHA-256), refusal as the default answer to every permission question. |

The detailed plan, with the issues behind each item, is in [ROADMAP.md](ROADMAP.md).

## Screenshots

Unless marked otherwise, these screenshots were taken between 18 and 26 December 2026 by the project's test benches, in Winlux virtual machines built from `master` or from pull requests under test (French locale, test account). The Windows programs and games are the publishers' official Windows builds. See [docs/screenshots/](docs/screenshots/README.md) for how they were made.

### Desktop

| | |
|---|---|
| <img src="docs/screenshots/start-menu.jpg" alt="Start menu with search, pinned apps and recommendations"><br>**Start menu**: search, pinned apps, “For you” recommendations from local activity. | <img src="docs/screenshots/start-categories.jpg" alt="All apps grouped by category in the Start menu, next to the Notifications settings page"><br>**All apps by category**, next to the **Notifications** page of Settings. |
| <img src="docs/screenshots/explorer.jpg" alt="Explorer home page in dark mode with quick access, drives and recent files"><br>**Explorer**: quick access, drives with letters (`C:` is your home folder, `Z:` the Linux root), recent files. | <img src="docs/screenshots/explorer-light.jpg" alt="Explorer home page in light mode with filters on recent files"><br>**Light theme**, with filters on recent files (documents, images, Windows programs, archives). |
| <img src="docs/screenshots/notifications.jpg" alt="Notification centre and calendar opened from the taskbar clock"><br>**Notifications and calendar** from the taskbar clock, with do-not-disturb. | <img src="docs/screenshots/settings.jpg" alt="Settings, Installed apps page listing Linux packages and Windows programs"><br>**Settings › Installed apps**: Linux packages and Windows programs in one list, each with its size and an Uninstall button. |
| <img src="docs/screenshots/welcome.jpg" alt="Welcome window with guided tour, keyboard, browser, stores, network, appearance and recovery"><br>**Welcome**: guided tour, keyboard, browser of your choice, software stores, network, appearance, recovery. | <img src="docs/screenshots/screen-capture.jpg" alt="Built-in screen capture tool selecting a region, with the copied-to-clipboard notification"><br>**Screen capture** built in: frame a region (Enter for the whole screen), copied to the clipboard and saved in Pictures. |
| <img src="docs/screenshots/live-captions.jpg" alt="Settings, Voice page with local voice typing and live captions turned on"><br>**Voice typing and live captions**, computed on the PC: nothing is sent online. | <img src="docs/screenshots/file-dialog.jpg" alt="Open file dialog of a Windows program showing C: and Z: drives"><br>**File dialogs** of Windows programs see your folders and drives. |

### Everyday tools

New in the last week of December 2026, all on `master` (photographed on 23 Dec 2026 in a test virtual machine).

| | |
|---|---|
| <img src="docs/screenshots/explorer-tabs.jpg" alt="Explorer with three tabs: Documents, a photo folder and Home"><br>**Explorer tabs**: several folders in one window, a new tab with the + button or from the right-click menu. | <img src="docs/screenshots/file-menu.jpg" alt="Right-click menu on a spreadsheet: open, open with, cut, copy, rename, delete, send to a nearby PC, compress to ZIP, 7z or TAR.GZ, properties"><br>**Right-click menu**: open with, compress to ZIP, 7z or TAR.GZ (also a password-protected ZIP), and **send to a nearby PC**. |
| <img src="docs/screenshots/window-layouts.jpg" alt="Grid of five window layouts shown over the maximise button"><br>**Window layouts**: hover the maximise button and pick a place for the window (halves, thirds, quarters). | <img src="docs/screenshots/window-layouts-result.jpg" alt="Explorer on the left half of the screen and Settings on the right half"><br>The result: two windows side by side; Winlux then offers the other open windows for the free half. |
| <img src="docs/screenshots/storage-cleanup.jpg" alt="Settings, Storage page with automatic cleanup, temporary files, recycle bin and Downloads rules, and a Clean now button"><br>**Settings › Storage**: automatic cleanup when space runs low (temporary files, old items in the recycle bin, Downloads only if you ask). | <img src="docs/screenshots/sign-in-pin.jpg" alt="Sign-in screen of a local account with a PIN field and a choice between password and PIN"><br>**Sign-in with a PIN** or a password, on local accounts only. |

### Taskbar without XFCE

The home-made taskbar, photographed on a fresh install of an ISO built without any XFCE package (23 December 2026; this is `master` since 25 December): three styles, four positions, two alignments, light and dark.

<p align="center"><img src="docs/screenshots/taskbar-classic-dark.jpg" alt="Eight screenshots of the classic taskbar in dark mode, at the bottom, top, left and right, centred or left-aligned" width="900"><br><b>Classic</b> style, dark: bottom, top, left and right, centred or left-aligned.</p>

<p align="center"><img src="docs/screenshots/taskbar-floating-light.jpg" alt="Eight screenshots of the floating taskbar in light mode in every position" width="900"><br><b>Floating</b> style, light.</p>

<p align="center"><img src="docs/screenshots/taskbar-statusbar-dark.jpg" alt="Eight screenshots of the status bar and dock layout in dark mode" width="900"><br><b>Status bar and dock</b> style, dark.</p>

<p align="center"><img src="docs/screenshots/taskbar-variants-light.jpg" alt="Taskbar variants: window names, search as an icon or hidden, small, large, floating small, auto-hide" width="900"><br>Variants: window names, search box, icon or hidden, small and large bar, auto-hide.</p>

### Windows programs

| | |
|---|---|
| <img src="docs/screenshots/sharex.jpg" alt="ShareX 22.5 main window with its keyboard shortcuts"><br>**ShareX 22.5** (.NET) opens on its main window. | <img src="docs/screenshots/keepassxc.jpg" alt="KeePassXC 2.8 welcome screen with its update question"><br>**KeePassXC 2.8** (Qt) opens and asks its first-launch question. |
| <img src="docs/screenshots/lazpaint.jpg" alt="LazPaint 7.3 with an empty canvas, tools and colour wheel"><br>**LazPaint 7.3** (Free Pascal) opens on its drawing window. | <img src="docs/screenshots/obs-permission.jpg" alt="OBS Studio first launch, Winlux asks whether OBS may use the microphone"><br>**OBS Studio** first launch: Winlux asks before a program may use the **microphone**. |
| <img src="docs/screenshots/audacity-installer.jpg" alt="Audacity 4.0 installer showing that the installation finished"><br>**Audacity 4.0** installs from its official `.msi` (18 Dec 2026). | <img src="docs/screenshots/windows-apps.jpg" alt="7-Zip, VLC and PuTTY windows open at the same time"><br>**7-Zip, VLC and PuTTY** side by side, each with its own taskbar button (v0.2.21, Nov 2026). |
| <img src="docs/screenshots/notepad-plus-plus.jpg" alt="Notepad++ editing a Python file next to the Winlux terminal"><br>**Notepad++** next to the Winlux terminal (v0.2.21, Nov 2026). | <img src="docs/screenshots/one-kernel.jpg" alt="Terminal listing Notepad++ as an ordinary Linux process"><br>**One kernel**: a Windows program is an ordinary Linux process (`ps` lists `notepad++.exe` under `winlux`). |

### Games and Steam

| | |
|---|---|
| <img src="docs/screenshots/steam-sign-in.jpg" alt="Windows Steam client sign-in window with a QR code"><br>The **Windows Steam client** opens on its sign-in window. | <img src="docs/screenshots/steam-library.jpg" alt="Steam library with a game installer showing its licence agreement"><br>Signed in: the **Steam library**, and a game (OpenTTD) installing through Steam (22 Dec 2026). |
| <img src="docs/screenshots/game-brain-break.jpg" alt="The game Brain Break running in its window"><br>**Brain Break**, a Windows game, starts and draws its window (23 Dec 2026). | <img src="docs/screenshots/settings-games.jpg" alt="Settings, Games page with the games library, play time and game folders"><br>**Settings › Games**: games library (Steam, GOG, itch.io and game folders), play time, game mode. |

### The Winlux kernel

| | |
|---|---|
| <img src="docs/screenshots/kernel-boot-menu.jpg" alt="Winlux boot menu in UEFI mode"><br>Boot menu of the test ISO built on the **Winlux kernel** (UEFI). | <img src="docs/screenshots/kernel-desktop-uefi32.jpg" alt="Winlux desktop with the welcome window, started with the Winlux kernel on a 32-bit UEFI machine"><br>The same ISO reaches the desktop in BIOS, UEFI and **32-bit UEFI** (shown) on 23 Dec 2026. |

## Project principles

These rules drive every decision. They are detailed in the wiki page [Goal and principles](wiki/But-et-principes.md) (French).

| Principle | What it means in practice |
|---|---|
| **Everything is home-made** | The Windows compatibility layer uses **no Wine, no Proton, no DXVK** and no third-party compatibility layer. A CI step rejects any dependency on Wine. Standard Linux building blocks remain welcome: FFmpeg for media, CUPS for printing, Samba for sharing, `mount.cifs`/`sshfs`/`rclone` for network drives. |
| **Clean-room implementation** | Only public documentation (Microsoft Learn, public SDK headers, published specifications) and observed behaviour are used. No Microsoft code or binary is read, decompiled or copied. See [AGENTS.md](AGENTS.md). |
| **No tie to Microsoft** | Apart from running `.exe` files, Winlux has nothing to do with Microsoft: **local accounts only**, no online account, no Microsoft application offered by default. One deliberate exception, planned: Secure Boot will go through the *shim* signed by the third-party UEFI authority, the only way to boot an off-the-shelf PC without changing firmware settings (for now, turn Secure Boot off). |
| **Its own visual identity** | The layout is familiar, the identity is the project's own. The Winlux logo is called **Prism**: a cut diamond, violet on the left (Linux) and cyan on the right (*lux*, light). |
| **Honest settings** | A section that matches nothing on the machine (no Bluetooth, no battery, no CPU tuning) is **hidden**, never greyed out or empty. |
| **Promise nothing that does not exist** | A partial feature is documented as partial. A Windows import that is not implemented stops the program with a clear message instead of pretending to succeed. |
| **Multilingual** | Desktop, Explorer, Settings and built-in apps are translated into **French, English, Spanish and German**; the installer also offers Italian and Portuguese. |

## Status at a glance

| | |
|---|---|
| **Latest release** | [**v0.2.21**](https://github.com/Univers4craft/winlux/releases/tag/v0.2.21) (17 November 2026). The `v0.2.22` tag exists but was never published as a release (its build failed); the next published version will be **v0.2.23**, prepared on `master`. |
| **Next milestone** | **v0.3**: every tested application installs and opens its first window, up to its sign-in screen when it has one. The full plan is in [ROADMAP.md](ROADMAP.md). |
| **Development** | Day-to-day work (branches, pull requests, CI, issues) happens on the maintainer's self-hosted Forgejo since 18 December 2026. GitHub `master` is kept in sync with it after each merge, and heavy CI jobs (Release, ISO, kernel) also run on GitHub Actions. On 29 December 2026, after a review that closed every issue already fixed on `master`: 190 open issues on Forgejo (11 urgent, 99 important, 80 minor) and 42 open pull requests; 166 older issues still open on GitHub. |
| **Hardware** | x86-64 PCs; BIOS, 64-bit UEFI or 32-bit UEFI boot. **Turn Secure Boot off** for now: the published ISOs are not signed yet ([steps](docs/SECURE-BOOT.md)). |
| **Windows programs** | **64-bit** and **32-bit** executables (32-bit since v0.2.20, still partial). .NET programs run on the home-made CLR or on the runtime they bundle. |
| **Verification** | Every change goes through a pull request and CI (formatting, Clippy, unit tests, real PE tests, MinGW and MSVC C suites, compared screenshots, ~1,800 regression checks). Every ISO is tested in virtual machines (live, BIOS/UEFI install, upgrade) before release, and bug fixes are checked again on a fresh ISO. See [CONTRIBUTING.md](CONTRIBUTING.md#how-changes-are-verified). |

> [!WARNING]
> **Upgrading from an old version.** An install of **v0.2.13 or later** upgrades in place. **v0.2.12 and earlier** must be reinstalled once from a recent ISO (v0.2.12's updater has a defect that prevents it from installing anything). After that, updates come from **Settings › OS update**. Back up your documents before any reinstall.

## How it works

```
┌────────────────────────────────────────────────────────────────────────┐
│ Desktop with a familiar layout                                         │
│  Native session: Openbox, home-made taskbar, Start menu and Settings   │
│  GTK Start menu, GTK Settings, lock screen, elevation prompt…          │
│  Home-made PE apps: Explorer, Task Manager, Registry Editor, Store,    │
│  Event Viewer…                                                         │
├────────────────────────────────────────────────────────────────────────┤
│ Winlux runtime (Rust, home-made)         │ Linux applications          │
│  PE32+ and PE32 loader, PEB/TEB, TLS     │  apt / dpkg, .deb, Flatpak, │
│  ~100 Windows DLLs re-implemented        │  Snap, AppImage             │
│  Registry, C:\ ↔ /home paths, elevation  │                             │
│  Home-made .NET CLR, msiexec, NSIS/Inno  │                             │
│  GDI/X11, Direct2D, D3D9/11/12 → GL/VK   │                             │
├────────────────────────────────────────────────────────────────────────┤
│ Ubuntu 26.04 LTS base: Xorg, PipeWire/ALSA, NetworkManager, CUPS,      │
│ Samba, FFmpeg, BlueZ… (signed Ubuntu packages managed by dpkg)         │
├────────────────────────────────────────────────────────────────────────┤
│ Linux kernel (a single kernel, no Windows VM)                          │
└────────────────────────────────────────────────────────────────────────┘
```

When you double-click `program.exe`:

1. The file is associated with the MIME type `application/x-ms-dos-executable` (and registered with `binfmt_misc`), which calls the `winlux-open` launcher.
2. `winlux-open` checks whether the program is a console or a GUI program (console programs open in the Winlux terminal), then runs `/usr/bin/winlux program.exe`.
3. The runtime reads the PE headers, maps the sections, applies relocations and resolves imports. Each Windows DLL (`kernel32.dll`, `user32.dll`…) is served by a built-in Rust implementation; DLLs shipped with the program are loaded for real.
4. It builds what a Windows program expects (PEB, TEB through the `GS` register, TLS, environment, command line), reads the manifest (elevation, DPI) and jumps to the entry point.
5. Each Windows API call becomes Linux calls: POSIX files with `C:\…` path translation, X11 windows, PipeWire/ALSA sound, sockets, OpenGL/Vulkan for Direct3D, CUPS for printing.

Each layer is described in the wiki page [Architecture](wiki/Architecture.md).

## What works today

This list describes the code on `master`. Some features are newer than the last published ISO.

### Verified Windows software

The official Windows builds of these programs, downloaded from their publishers, have been installed and run on Winlux on the test bench:

| Category | Software |
|---|---|
| Multimedia | **VLC**, **Audacity** (3.x; 4.0 installs, its window is still being fixed), **ScreenToGif**, **ShareX**, **OBS Studio** (window and preview) |
| Graphics | **Paint.NET** (installs, opens and draws), **LazPaint** (opens) |
| Files and documents | **7-Zip**, **Notepad++**, **SumatraPDF**, **Flow Launcher**, **KeePassXC** |
| Network | **PuTTY** (64 and 32-bit), **FileZilla**, **WinSCP** (32-bit) |
| Development | **Claude Code**, **Pythonwin** |
| Games | **Warzone 2100** (Direct3D 11), **SuperTuxKart 1.5** (Windows build), **Xonotic** (OpenGL/WGL), **Steam** (Windows client: sign-in, store, library, game installs), **Brain Break**; see [Games and Steam](#games-and-steam) |

**Being fixed after the December 2026 test campaign** (each defect has its own issue on Forgejo): GIMP 3.2, Firefox and Thunderbird (white window until a pending fix lands), Transmission, PeaZip, WinMerge, Greenshot, ImageGlass, LocalSend, the Minecraft Launcher.

**In progress, not yet usable end to end**: Office (the deployment tool downloads Office and checks its signatures, installation does not finish yet), Adobe Acrobat Reader, Teams, Adobe Creative Cloud, OneDrive, Discord. Each blocker has its own issue; the order of work is in [ROADMAP.md](ROADMAP.md).

### System and installation

- **Hybrid live ISO** (BIOS, UEFI, USB stick) with an xz-compressed SquashFS root and an in-memory write layer.
- **Graphical installer**: automatic whole-disk install by default, full manual partitioning behind an advanced mode, **LUKS encryption**, dual boot with an existing Windows, local account with avatar, Wi-Fi and proxy, import of data from a Windows partition, hardware benchmark and usage profiles, unattended install from an answer file. Adapts to screens from 1366×768 to 4K. Six languages.
- **Secure Boot**: not on the published ISOs yet, so turn it off in the firmware menu ([steps](docs/SECURE-BOOT.md)). The recipe can build a signed shim → GRUB → kernel chain, with your own keys for the kernel.
- **Recovery mode** in the GRUB menu: repair boot, go back to the previous restore point, rescue terminal, file system check ([docs/RECOVERY.md](docs/RECOVERY.md)).
- **Updates** from public GitHub releases, with an **Ed25519-signed** manifest and SHA-256 checks, installed into a **second system slot (A/B)**: if the new version fails to boot three times in a row, Winlux rolls back on its own ([docs/AB_UPDATES.md](docs/AB_UPDATES.md)).
- **Hardware detection** at boot (GPU, hypervisor, Bluetooth, battery, sensors); display drivers for QEMU, VirtualBox and VMware.
- Several users signed in at once with fast user switching, **remote desktop** (home-made RFB/VNC server), **file history**, restore points and a central log.

### Desktop

- Start menu: search, pins, “All apps” by category, recommendations, power and account menus. Installed Windows programs show up automatically with the icon taken from their `.exe`.
- Automatic display scaling from the real physical screen size (100 % to 300 %), from a 1366×768 laptop to a 4K monitor.
- Taskbar centred or left-aligned, notification area with Windows apps' tray icons (`Shell_NotifyIcon`), quick settings for network and volume.
- **Explorer** (home-made): tabs, dual pane, search, sorting, copy/cut/paste, recycle bin, **ZIP, 7z, RAR and tar** archives, “Extract all”, folder sharing from the context menu.
- **Settings**: more than forty pages, including Network, Wi-Fi, VPN, Sound, Display, Personalisation, Bluetooth, Power and battery, Graphics, Accounts, Parental controls, Privacy and security, Certificates, Network drives, Printers, Backup, Recovery and OS update ([details](wiki/Parametres.md)).
- Lock screen (Windows key + L, idle, resume), **elevation prompt** for programs that ask for administrator rights, **per-application permissions** (camera, microphone, screen capture, personal folders).
- Built-in apps: Task Manager (Ctrl+Shift+Esc), Registry Editor, Event Viewer, System Information, Task Scheduler, Firewall, Disk Management, Disk Cleanup, Store, Font Manager, Terminal, media player (FFmpeg), image viewer, PDF reader, calculator, screen capture and recording, clipboard history (Windows key + V), voice recorder, sticky notes.
- Accessibility: magnifier, screen reader, high contrast, keyboard aids.

### Windows compatibility

- **PE32+ x86-64** and **PE32 x86** loader (32-bit programs in the same process, without i386 libraries): sections, relocations, imports and delay-load imports, real DLLs loaded with `LoadLibrary`, TLS callbacks, `DllMain`, resources, manifests.
- About **100 DLL modules** re-implemented, including `kernel32`, `ntdll`, `user32`, `gdi32`, `advapi32`, `shell32`, `shlwapi`, `ole32`, `oleaut32`, `comctl32`, `comdlg32`, `ws2_32`, `winhttp`, `iphlpapi`, `bcrypt`, `crypt32`, `winmm`, `dsound`, `xaudio2`, `mmdevapi`, `xinput`, `dinput8`, `winspool`, `msvcrt`/`ucrtbase`.
- **Exceptions**: x64 SEH and MSVC C++ exceptions (`__CxxFrameHandler3`, `__try/__except/__finally`).
- **Graphics**: Win32 windows and messages on X11, GDI with Xft fonts, home-made software **Direct2D** and **DirectWrite**, **WIC** (BMP, PNG, JPEG, GIF, TIFF, WebP…), **Direct3D 11 translated to OpenGL**, **Direct3D 9 and 12** with a **Vulkan** backend, DXVA2 hardware video decoding (H.264).
- **Sound**: waveOut/waveIn, DirectSound, WASAPI and XAudio2 on PipeWire or ALSA. **Devices**: XInput/DirectInput gamepads, webcam (Media Foundation), microphone.
- **Windows registry**, persistent and shared by all applications, with `reg.exe`, `regedit.exe` and `.reg` import/export.
- **Installers**: built-in `msiexec` for `.msi`, **NSIS** and **Inno Setup** installers, an “Installed apps” page.
- **.NET**: a home-made CLR runs simple .NET programs (CIL interpreter, garbage collector, exceptions, P/Invoke). A self-contained .NET app that bundles its own `coreclr.dll` starts on that bundled runtime.
- **Linux integration**: `C:\` is your home folder, `Z:\` the Linux root, `E:`, `F:`… for USB sticks, disks and network drives; shared clipboard and drag and drop; Windows ↔ Linux cross-launching; printing to CUPS; network ports opened by `.exe` files shown in the firewall.

The API-by-API list is in [COMPATIBILITY.md](COMPATIBILITY.md) (French).

## Games and Steam

The game work started in earnest in December 2026, on a test machine with a dedicated GPU. What has been seen on screen so far:

- **Steam (Windows client)** installs, opens its sign-in window, signs in, shows its store and library, and installs games.
- **Brain Break**, a Windows game, starts and draws its window.
- **Freeciv** and **0 A.D.** install. **OpenTTD** installs through Steam.
- Earlier tests (November 2026): **Warzone 2100** (Direct3D 11), **SuperTuxKart 1.5** (Windows build) and **Xonotic** (OpenGL/WGL) run.
- Being fixed, one issue each: Bounce (Direct3D 11, a loop in `VirtualQuery`), Worms and Cavern Escape (32-bit OpenGL, `GLU32.dll`), TrackMania Nations Forever, Portal 2 (Direct3D 9).

**Settings › Games** gathers installed games (Steam, GOG, itch.io, game folders), counts play time and applies the game mode. Kernel-mode anti-cheat software is refused at install time with a clear message; it will never be emulated. More in [docs/JEUX.md](docs/JEUX.md) (French).

## The Winlux kernel and platform

The published v0.2.21 ISO still uses the Ubuntu kernel and packages. Since 27 December 2026, the ISO built from `master` boots on the Winlux kernel. The project is building its own platform, step by step, so that the system stays usable at every stage:

- **Winlux kernel**: a Linux **6.18 LTS** kernel configured, built and packaged (`.deb` for kernel, modules and headers) by the project. Its third version fixed the oversized modules (duplicated type information, Forgejo issue #1156) and landed on `master` on 25 December 2026. A test ISO built on it **boots, installs and reaches the desktop in BIOS, UEFI and 32-bit UEFI**. Measured against the Ubuntu kernel in the same virtual machine over 10 alternated boots, it uses the same memory, runs Windows programs the same, and boots in 3.46 s against 3.30 s (median, kernel to desktop). Since 27 December the ISO built from `master` on GitHub uses it, and installed machines switch to it at their first system update. The next published release will be the first one on the Winlux kernel.
- **Packages**: APT, `dpkg` and `.deb` stay, but with Winlux's own repositories and signing keys; in the end no Ubuntu or Debian binary repository will be used. Ubuntu's own patches are reviewed one by one.
- **No systemd**: Winlux has its own init and keeps it. `udev` and AppArmor stay.
- **Secure Boot**: the published ISOs must be started with Secure Boot off for now. Next: the shim signed by the third-party UEFI authority with a signed Winlux kernel, then the project's own keys, enrolled by the user.
- **Desktop without XFCE**: done on `master` since 25 December 2026. The taskbar is Winlux's own (three styles, four positions, auto-hide, window names), no XFCE package is installed any more, and a fresh install was verified to contain no XFCE package or process, also after a system update and a reboot.
- **Display**: Xorg for now; then Winlux's own display server, first speaking the Wayland protocol (with Xwayland for older X11 programs).

## Known limitations

- **32-bit programs**: many start, not all. The boundary between 32-bit code and our DLLs is the main source of defects (structure sizes, COM interfaces without proxies), and 32-bit OpenGL is still missing.
- **Large applications**: Office, Acrobat, Teams, Creative Cloud, OneDrive and Discord do not go all the way yet. Chromium-based apps (Electron, WebView2) are in progress, the WebBrowser control does not run scripts yet, and WPF is not there yet.
- **Games**: most games have not been tried yet; each one that fails gets its own issue.
- **Anti-cheat**: kernel-mode anti-cheat software is refused at install time with a clear message; it will never be emulated.
- **Real hardware**: a fix for the 32-bit UEFI tablet that did not find the system installed on its internal disk is on `master` (20 Dec 2026) but still has to be checked on the tablet itself, and sleep, laptop lid and a wide range of PCs remain to be validated.

## Install Winlux

### In a virtual machine (recommended to try it)

1. Download `winlux-live-<version>.iso` from the [latest release](https://github.com/Univers4craft/winlux/releases/latest) and check its SHA-256 against the `.sha256` file next to it.
2. Create an **x86-64** VM with at least **4 GiB of RAM**, **2 CPUs** and **24 GiB of disk**, BIOS or UEFI. QEMU/KVM, VirtualBox and VMware are supported.
3. Boot the ISO: the live session opens straight on the desktop. Nothing is written to disk until you install.
4. Run **“Install Winlux”** from the desktop, pick language and keyboard, and let the automatic install use the whole virtual disk.
5. On first boot, the welcome assistant creates your **local account** and lets you choose theme, wallpaper and applications.

### On a real PC

The installer can put Winlux next to Windows or on a whole disk, but **back up your data first**. Write the ISO to a USB stick (balenaEtcher, Ventoy, or `dd if=winlux-live-<version>.iso of=/dev/sdX bs=4M status=progress`), boot from it and follow the same steps. Read [the installer's safety rules](docs/INSTALLER-SAFETY.md) before touching a disk that holds data.

## Update

- **From the desktop**: Settings › OS update, then “Check for updates” and “Install”. Automatic updates can be enabled on the same page.
- **From the command line**:

```sh
winlux-update --check      # is a new version published?
winlux-update --apply      # download, verify and install
winlux-update --rollback   # go back to the previous version
winlux-update --auto enable
```

Winlux only queries the **latest public release** of the GitHub repository (never `master` commits, never pre-releases), without any token or account. Applications and documents are kept.

## Use only the runtime on an existing Linux

The runtime also works on its own, on an existing x86-64 Linux distribution:

```sh
git clone https://github.com/Univers4craft/winlux.git
cd winlux
cargo build --release -p winlux
target/release/winlux path/to/program.exe [arguments…]

# Optional: double-click .exe files from your Linux desktop
sudo integration/install.sh      # installs winlux, winlux-open, binfmt, MIME
sudo integration/uninstall.sh    # removes that integration
```

An X11 server is needed for GUI programs. Useful variables:

| Variable | Effect |
|---|---|
| `WINLUX_LOG=debug` (or `trace`, `json`) | Log level and format. |
| `WINLUX_TRACE=1` | Full loader trace (resolved imports, relocations). |
| `WINLUX_MISSING=ignore` | Keep going on an unimplemented import (returns 0; for diagnosis only). |
| `WINLUX_GUI=headless` | Graphics backend without a display, used by the tests. |

## Build and test

Requirements: x86-64 Linux, stable Rust, the `x86_64-pc-windows-msvc` target for test PEs, and MinGW-w64 for the C suites.

```sh
rustup target add x86_64-pc-windows-msvc

cargo build --release -p winlux          # the runtime: target/release/winlux
cargo test -p winlux                     # unit tests
bash scripts/build-tests.sh              # build the test PEs (testexe/)
bash scripts/test-runtime.sh             # run every test PE and check its output

sh scripts/test-all.sh                   # everything CI runs on the host
sh scripts/test-all.sh --rapide          # quick pass: no build, no PE tests
python3 -B scripts/test-campaign.py      # ~900 regression checks, one per fixed bug
```

Building the ISO needs an **Ubuntu 26.04** host with KVM; see [docs/BUILD.md](docs/BUILD.md). How CI is organised, and what a pull request must pass, is in [CONTRIBUTING.md](CONTRIBUTING.md).

## Repository layout

| Folder | Contents |
|---|---|
| `runtime/` | The Winlux runtime in Rust (crate `winlux`): PE loader, Windows DLLs (`dlls/`), .NET CLR (`clr/`), registry, paths, msiexec (`msi/`), NSIS/Inno installers (`setup/`), archives, imaging, audio, languages and keyboards, network drives, remote desktop, power, volumes, firewall, elevation, permissions. |
| `testexe/` | Windows programs written in `no_std` Rust and built as real `.exe` files: test PEs **and** the shell's own apps (`src/shell/`: Explorer, Task Manager, Registry Editor, Store…). |
| `testc/`, `testdll/` | C/C++ suites built with MinGW and clang-cl (MSVC), test DLLs. |
| `scripts/` | Native desktop session, installer, ISO build, system tools (`winlux-control`, `winlux-update`…) and all tests (`test-all.d/`, `campagne.d/`). |
| `integration/` | Launchers, MIME associations, binfmt, desktop session configuration (Openbox, GTK), udev rules, Store catalogue. |
| `assets/`, `theme/` | Prism logo, GRUB theme, wallpapers, avatars, GTK theme. |
| `docs/` | Technical documentation by topic and release notes (`docs/releases/`). |
| `wiki/`, `site/` | Wiki pages and the website sources. |
| `ROADMAP.md` | Current status, open work and priorities. |
| `Suivi.md` | Detailed task log kept by contributors (French). |

## Documentation

- **[Website](https://univers4craft.github.io/winlux/)**: overview, download and step-by-step user guide in English, French, German and Spanish.
- **[Wiki](wiki/Home.md)**: architecture, compatibility, registry, paths and permissions, network and disks, Settings, installation, release process, build, tests.
- **Technical reference** in `docs/`: [BUILD](docs/BUILD.md), [REGISTRY](docs/REGISTRY.md), [VOLUMES](docs/VOLUMES.md), [NATIVE-DESKTOP](docs/NATIVE-DESKTOP.md), [NATIVE-APT](docs/NATIVE-APT.md), [SECURE-BOOT](docs/SECURE-BOOT.md), [RECOVERY](docs/RECOVERY.md), [MSIEXEC](docs/MSIEXEC.md), [AB_UPDATES](docs/AB_UPDATES.md)… Most technical pages are in French for now.

## Contributing and reporting bugs

- **From Winlux**: Settings › Report a problem (or the button shown after a crash) prepares a report with version, hardware and log, personal data masked.
- **By hand**: open an [issue](https://github.com/Univers4craft/winlux/issues) on GitHub (the maintainer carries it over to the Forgejo where work is tracked) with the Winlux version (Settings › About), the program, the steps to reproduce, what you expected, what happened, and the log (`WINLUX_LOG=debug winlux program.exe`).
- **Code**: read [CONTRIBUTING.md](CONTRIBUTING.md) and [AGENTS.md](AGENTS.md). Issues and pull requests are written in **English**; French is welcome too.

## License

Winlux is distributed under the [GNU GPL, version 3 or later](LICENSE). The Prism logo, wallpapers, sounds and theme are original works of the project under the same licence. Linux software shipped in the ISO (kernel, Ubuntu packages, FFmpeg, Samba…) keeps its own licence, listed in [NOTICES](NOTICES).

Windows is a trademark of Microsoft Corporation. Winlux is an independent project: it is neither affiliated with Microsoft nor endorsed by it.
