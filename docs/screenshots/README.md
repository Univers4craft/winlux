# Screenshots

Images used by the top-level `README.md` and its translations (`README.fr.md`, `README.es.md`, `README.it.md`, `README.de.md`), which all point to the same files.

- **Source (December 2026 set)**: screenshots taken by the project's test benches between 18 and 26 December 2026, in Winlux virtual machines (QEMU, French locale, test account) built from `master` or from pull requests under test.
  - Desktop and programs: `desktop`, `start-menu`, `start-categories`, `explorer`, `explorer-light`, `notifications`, `settings`, `welcome`, `screen-capture`, `live-captions`, `file-dialog`, `sharex`, `keepassxc`, `lazpaint`, `obs-permission`, `audacity-installer`.
  - Games: `steam-sign-in`, `steam-library`, `game-brain-break`, `settings-games`. `steam-library` is cropped so that no account name or friends list appears.
  - Taskbar without XFCE: `taskbar-classic-dark`, `taskbar-floating-light`, `taskbar-statusbar-dark`, `taskbar-variants-light` are contact sheets of a fresh install of an ISO built without any XFCE package (each tile is one position, alignment or variant).
  - Everyday tools (23 December 2026, test virtual machine; every feature shown is on `master`): `explorer-tabs`, `file-menu`, `window-layouts`, `window-layouts-result`, `storage-cleanup`, `sign-in-pin`. The sign-in screen shows the test account of the virtual machine.
  - Winlux kernel: `kernel-boot-menu` and `kernel-desktop-uefi32` come from the test ISO built on the Winlux kernel (`core/main`), booted on 23 December 2026.
- **Source (November 2026 set)**: `notepad-plus-plus`, `windows-apps` and `one-kernel` are frames of the screen recordings of a v0.2.21 live session made on 22 November 2026 (`ffmpeg -ss <time> -frames:v 1`).
- **Method**: PNG captures resized to at most 1600 px wide when larger and saved as progressive JPEG (quality 80) with Pillow. No retouching apart from the crop noted above.
- **Content**: only Winlux's own interface and third-party programs or games shown running on it (ShareX, KeePassXC, LazPaint, OBS Studio, Audacity, Notepad++, 7-Zip, VLC, PuTTY, Steam, OpenTTD, Brain Break). No Microsoft software, logo, font or icon appears, and no personal account data. The welcome window shows the project's trademark notice.
- **Licence**: same as the project (GPL-3.0-or-later) for the project's own interface; third-party programs remain their owners' works.

Replace a screenshot by a newer one made the same way; keep the file name so the READMEs stay valid.
