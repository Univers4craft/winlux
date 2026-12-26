# Leaving XFCE: inventory, acceptance list and plan

Status: plan, 2026-12-20. Nothing is replaced yet. Tracking issue: Forgejo
#799.

Goal set by damien: at the end, **no XFCE package is left in Winlux**. The
taskbar and the desktop are rewritten as Winlux components, with the same
look and every feature they have today (including the ones still waiting in
open pull requests), and the OS stays usable after each step.

Done means, on a system installed from a fresh ISO:

- `dpkg -l` lists nothing matching `xfce`, `xfdesktop`, `thunar`, `tumbler`,
  `exo`, `xfconf`, `garcon`, `mousepad`, `ristretto`;
- no process with one of those names runs in the session;
- an automatic check (CI and campaign) fails if one of them comes back, so an
  update cannot bring it in again.

## 1. What still depends on XFCE

Session today (both `scripts/winlux-native-session.sh`, live/root session, and
`scripts/winlux-user-session.sh`, installed account): Openbox (ours, already
not XFCE) + picom + **xfce4-panel** with genmon plugins + **xfdesktop** +
**Thunar --daemon** + **xfsettingsd**, with `xfconfd` and `tumblerd`
activated over D-Bus. `XDG_CURRENT_DESKTOP=XFCE` and `XDG_MENU_PREFIX=xfce-`
are exported (`winlux-native-session.sh:11`, `winlux-user-session.sh:33`).

Packages: `DESKTOP_REQUIRED` in `scripts/prepare-apt-base.py:46-54` (the
`Depends` of `winlux-desktop`, written by `scripts/stage-apt-root.py:159`)
names `xfdesktop4`, `xfce4-panel`, `xfce4-genmon-plugin`, `xfconf`,
`xfce4-settings`, `thunar`, `gvfs`. `PACKAGES` in
`scripts/prepare-desktop-packages.py:9-33` adds `xfce4-whiskermenu-plugin`,
`mousepad`, `thunar-volman`, `tumbler`, `ristretto`.
`scripts/stage-desktop-components.sh:7` refuses to build without `xfdesktop`,
`xfce4-panel`, `xfce4-popup-whiskermenu`, `mousepad` and `Thunar`.
`prepare-apt-base.py:132` checks Thunar's translations at build time.

The v0.2.21 ISO has 39 XFCE-family packages installed, 42 MiB on disk
(`xfce4-panel` 8.0, `thunar-data` 5.9, `xfce4-settings` 5.5,
`xfdesktop4-data` 3.9, `mousepad` 2.0, `libxfce4ui-common` 1.8,
`gvfs-backends` 1.7, the rest under 1.5 each).

| Component | What it does today | Evidence | What we already have | What must be written | Size | Regression risk |
|---|---|---|---|---|---|---|
| **xfce4-panel** + 6 genmon plugins, launcher, tasklist, systray, separators | The whole taskbar: Start and Task view buttons, window buttons, search box, status (network, sound, battery), notification bell, clock, tray icons and overflow, centring counterweight | `integration/native/config/xfce4/xfconf/xfce-perchannel-xml/xfce4-panel.xml`, `config/xfce4/panel/genmon-*.rc`, `scripts/winlux-tray.py` (render, serve, balance, edge), `scripts/winlux-clock.sh`, `scripts/winlux-control.sh:574-770` (align, floating, second panel), `scripts/winlux-personalize.py:84-140,240-280` (style, search, size, CSS) | Every drawn element already exists in our code: `winlux-tray.py` computes status, search, notification icons and tooltips; `winlux-clock.sh` the clock; popups (`winlux-popup`, `winlux-system-tools quick`), Start menu and Task view are ours | A resident taskbar program (`winlux-taskbar`) drawing the same elements itself: EWMH window list, X11 struts, XEmbed tray, positions and styles from `taskbar.conf`. Removes the genmon polling, the SVG files, the `balance`/`edge` counterweight tricks and the xfconf rewrites | Large (the biggest step) | High: the taskbar is used all the time. Mitigated by the acceptance list below and the existing taskbar tests, which get rewritten against the new program |
| **xfdesktop** | Wallpaper per monitor, desktop icons (Trash, Explorer, Computer, Documents, `.desktop` and `winlux-lnk-*.desktop` shortcuts), selection, drag and drop, open, rename, right-click | session scripts above, `xfconf -c xfce4-desktop` in `winlux-native-session.sh:143-169`, `winlux-personalize.py` (wallpaper), `winlux-control.sh:771-787` (icons), `runtime/src/fondanime/main.rs:160` (reads xfconf), `runtime/src/dlls/winfile.rs:45`, `runtime/src/setup/mod.rs:1019` | Right-click menu is already ours (`winlux-desktop-action.sh`, open PR 776/791), paste (`winlux-desktop-paste.py`), rename (`winlux-rename.py`), trust (`winlux-trust-shortcuts.py`), animated wallpaper (`winlux-fond-anime`), Explorer for folders | A desktop program (`winlux-desktop`): root window background per output, icon grid with positions saved per account, selection rectangle, keyboard, drag and drop (XDND both ways, reusing the clipboard bridge formats), double-click through `winlux-open`/`xdg-open`, F5 | Large | High: every user sees it; shortcuts made by installers must keep appearing |
| **Thunar --daemon** (+ `thunar-volman`, `uca.xml`) | Provides `org.xfce.FileManager` for xfdesktop (open files and launchers), opens the Trash and folders from the desktop, custom actions on `.exe`/`.lnk` | `winlux-native-session.sh:92-95,300-313`, `winlux-user-session.sh:113-130`, `docs/NATIVE-DESKTOP.md:14-17`, `config/Thunar/uca.xml` | `org.freedesktop.FileManager1` is already ours (`integration/native/filemanager/winlux-filemanager1.py`), the Explorer opens folders and the Trash | Nothing new once xfdesktop is gone: the new desktop calls the Explorer directly. Drop the daemon, the waits on `org.xfce.FileManager`, `uca.xml`, the Thunar translation check and CI step | Small (after the desktop) | Low |
| **xfsettingsd** + **xfconf** (`xfconfd`) + `xfce4-settings` | XSETTINGS manager: GTK theme, icon theme, DPI/scale, fonts reach running GTK apps live; xfconf stores panel, desktop and xsettings values | `winlux-native-session.sh:102-189`, `winlux-user-session.sh:136-193`, 16 `xfconf-query -c xsettings` calls in `winlux-personalize.py`, `winlux-settings-pages.py`, `winlux-native-config.py`, `winlux-lock.py`, `winlux-mouse.py`... | Our settings files already hold the real values (`appearance.json`, `gtk-3.0/settings.ini`, `preferences.conf`) | Replace the XSETTINGS manager with the small standalone `xsettingsd` (Ubuntu package, not XFCE) fed by a file we write, or a 200-line one of ours; one helper (`winlux-xsettings set`) replaces every `xfconf-query -c xsettings` | Small to medium | Medium: theme switch, dark mode and scale must still apply live to open windows |
| **tumbler** (+ glycin loaders it starts) | Thumbnails for xfdesktop and Thunar | measured below; `integration/native/thumbnailers/winlux-windows.thumbnailer` | Explorer makes its own thumbnails (`testexe/src/shell/thumbs.rs`) | Nothing: leaves with xfdesktop and Thunar. Our `.exe` thumbnailer file stays for other file managers | Small | Low |
| **exo** (`exo-open`, `xfce4/helpers.rc`, `helpers/*.desktop` of type `X-XFCE-Helper`) | Opens the browser, file manager, terminal chosen in Settings | `scripts/winlux-assistant.py`, `integration/winlux-browser`, `integration/native/browser/winlux-browser-downloads.py`, `winlux-native-config.py`, `config/xfce4/helpers.rc` | `xdg-open`, `xdg-mime`, our `winlux-browser`, `winlux-terminal` | Call `xdg-open`/our wrappers instead; turn the helpers into plain `.desktop` defaults in `mimeapps.list` | Small | Low |
| **xfce4-whiskermenu-plugin** | Nothing any more: the Start button runs our `winlux-start-menu` | `whiskermenu-1.rc`, `gtk-3.0/gtk.css:1-4`, `prepare-desktop-packages.py:9`, `stage-desktop-components.sh:7` | Our Start menu | Remove dead config and package | Tiny | None expected |
| **mousepad** | Text editor opened for Linux text files and by some menu entries | `winlux-shell-app.sh`, `winlux-desktop-action.sh`, `winlux-start-menu.py`, `winlux-parental.py`, `jeux/winlux-games.py`, `testexe/src/shell/wm.rs`, `explorer.rs` | Our Notepad (`testexe/src/shell/notepad.rs`, `winlux-shell-app notepad`) | Point every caller and the text MIME defaults to Notepad | Small | Low to medium (encoding, large files: check Notepad on them) |
| **ristretto** | Image viewer installed but not referenced by our code | only `prepare-desktop-packages.py` | Our image viewer (`testexe/src/shell/imageviewer.rs`) | Check MIME defaults, then remove | Tiny | Low |
| `XDG_CURRENT_DESKTOP=XFCE`, `XDG_MENU_PREFIX=xfce-` | Tells apps and autostart entries the session is XFCE | session scripts, `testexe/src/shell/sysmon.rs:1197,1204` | — | Set `Winlux` (keep `XFCE` as a second value only if a real app needs it, tested), update `sysmon.rs` and autostart filtering | Small | Medium: some autostart entries use `OnlyShowIn` |
| **gvfs** | Trash, network locations and volume monitors for GTK apps (used by xfdesktop, Thunar, and by other GTK apps) | `prepare-apt-base.py:51`, `prepare-desktop-packages.py:30` | — | Not XFCE (GNOME project): **kept** unless damien wants it out; once Thunar and xfdesktop are gone it only starts when an app asks | — | — |
| CI | `ci.yml:900` installs `xfce4-panel xfce4-genmon-plugin` to run `test-taskbar-icons`, `test-panel-tooltips --barre`, `test-taskbar-boot-centering`, `test-taskbar-live-align`; `ci.yml:262` checks Thunar translations; `ci.yml:454,575-583` taskbar logic tests | `.github/workflows/ci.yml` | — | Same checks against `winlux-taskbar` under Xvfb; new guard `test-no-xfce.py` | Medium | Low |

## 2. Memory measured

v0.2.21 ISO root filesystem, run in an isolated Xvfb (1920×1080) with
`bwrap`, no VM, no window on a real screen; Openbox, then the same four
programs the session starts, values read 30 s later from
`/proc/<pid>/smaps_rollup` (PSS, so shared libraries are split between
processes; RSS in brackets).

| Process | PSS | (RSS) |
|---|---|---|
| xfce4-panel | 51.7 MB | (142 MB) |
| 2 panel plugin wrappers | 19.3 MB | (71 MB) |
| Thunar --daemon | 44.3 MB | (128 MB) |
| xfsettingsd | 44.3 MB | (124 MB) |
| xfdesktop | 29.8 MB | (64 MB) |
| tumblerd | 16.8 MB | (33 MB) |
| xfconfd | 1.3 MB | (11 MB) |
| **XFCE total** | **≈ 207 MB** | |
| started by them: glycin image loaders, gvfs daemons and 5 volume monitors, a11y bus | ≈ 30 MB | |

Openbox alone, for scale: 9 MB PSS. The genmon plugins also start a reader
every 2 to 5 s; open PR 452 measured about 9 % of one core at idle in a VM
for the taskbar alone.

The replacements will take some of this back (a GTK program costs 25 to
40 MB PSS). Expected net gain: 120 to 160 MB per session, to be measured on
the new ISO with the same method.

## 3. Taskbar acceptance list (nothing may be lost)

Source of each line in brackets. Items marked *open PR* are not on master yet
but are part of what damien expects; the new taskbar includes them and the
PR is closed as superseded.

Layout and position

1. Edge: bottom (default), top, left, right; per account (`POSITION` in
   `taskbar.conf`). Top: horizontal, tray on the top right. Left/right:
   vertical, always classic style, 76 px wide so time, date, network and
   sound fit; size sets the icon size; search shown as an icon. *(open PR 112,
   issue 113)*
2. Alignment: centred or left; centred means Start + window buttons truly in
   the middle of the screen, whatever the width of the right block, 4K
   included. Per account. Switch live, without restarting. *(`winlux-control
   align-*`, #420, #429, #920; per account: open PR 40)*
3. Style: classic (full width) or floating: two capsules detached from the
   edge (main capsule, and status + clock capsule bottom right), radius
   10 px at every size, continuous bottom. *(#889, open PRs 75, 85)*
4. Size: Small 32, Medium 40, Large 48, Very large 56; at Small, time, date
   and bell badge stay whole. *(Settings, open PR 64)*
5. Reserved screen space (maximised windows stop at the bar), in every
   position and style.
6. Start menu, Windows + X menu, quick settings, calendar and notifications
   open next to the bar, on its side, for every position and alignment.
   *(`winlux-run place-menu`, open PRs 61, 112)*
7. Start button stays at its place while the bar starts (no jump).
   *(#753, `test-taskbar-boot-centering.py`)*

Contents, left to right

8. Start button (Winlux logo, `start.svg`), opens `winlux-start-menu`.
9. Search: box with "Search" text, icon only, or hidden; icon only under
   1500 px wide; click opens Start with search; tooltip "Search (Windows +
   S)". *(winlux-tray `search`)*
10. Task view button (`winlux-taskview`).
11. Window buttons: icon only, one per window (no grouping), the window's own
    icon including `.exe` windows (`_NET_WM_ICON`); grey dot under an open
    window, accent line under the active one; click activates / minimises;
    tooltip with the window title; middle click and right-click menu (close).
    *(`winlux-taskbar`, `test-taskbar.py`)*
12. Launchers added by the Assistant setting (numbered from 30).
    *(`docs/ASSISTANT-IA.md`)*
13. Widgets button when enabled (plugin 11), on-screen keyboard icon when
    enabled (plugin 12). *(`winlux-control.sh:598,608`)*
14. Tray: XEmbed icons from Linux apps and from `.exe` programs
    (`runtime/src/dlls/notifyicon.rs`); the network applet hidden; overflow
    arrow where icons can be put away one by one. *(#927, `test-tray-overflow.py`)*
15. Status button: network (Wi-Fi name, Ethernet, VPN, hotspot), sound
    (muted, unavailable), battery (level, charging bolt, none on desktops);
    one wide target; tooltip with each line; click opens quick settings.
    *(winlux-tray `status`)*
16. Clock: time and date in the interface language (12 h in English),
    tooltip with the long date, click opens calendar and notifications.
    *(`winlux-clock.sh`)*
17. Notification bell with a badge (1 to 9, then 9+), click opens the
    notification centre. *(winlux-tray `notifications`)*
18. No stray tooltip, no empty pixel button next to Start. *(#645, #646)*

Look and behaviour

19. Dark and light, following the account theme, with the accent colour;
    switch live. *(#703, `winlux-taskbar`)*
20. Interface language fr/en/es/de, switch live. *(open PR 499)*
21. Rises from the bottom edge in 0.4 s, only once complete, also after a
    locked start. *(open PR 610, issue 603)*
22. Restarted within 2 s if it stops; not restarted in a loop. *(open PRs 303,
    511, issue 244)*
23. Second session / second account gets its own bar. *(`test-second-session-taskbar.py`)*
24. Idle cost close to zero: redraw only on change (no polling every 2 s).
    *(issue 381)*

Validated by damien on 2026-12-20, coded on the local branch
`claude/barre-formats` of the "appearance and taskbar" thread (not yet on the
Forgejo), all per account in `taskbar.conf`, default unchanged:

25. Third style "status bar at the top, dock at the bottom"
    (`STYLE=statusbar`): floating dock at the bottom with Start, search and
    windows; full-width 40 px bar at the top with tray, status, clock and
    bell. Left/right positions keep the vertical classic bar.
26. Auto-hide (`AUTOHIDE=on`): the bar hides and comes back when the pointer
    touches its edge; with the status bar only the dock hides.
27. Window names (`LABELS=on`): window buttons show the title next to the
    icon.

The new taskbar reads the same `taskbar.conf` keys (`ALIGN`, `STYLE`,
`SEARCH`, `POSITION`, `AUTOHIDE`, `LABELS`) and the same size: the open PRs
above define the settings contract, the new program only replaces what draws
it. They should be merged first by the merge queue; nothing is rewritten on
top of them.

Left aside (never asked): combining the windows of one program, a bar on
every screen.

## 4. Desktop acceptance list

1. Wallpaper per output, "zoom" style, default wallpaper on a new screen
   (open PR 498, issue 476), animated Aurora layer on top (`winlux-fond-anime`).
2. System icons: Trash only by default, Explorer, Computer, Documents
   optional in Settings (#30). Trash icon shows empty/full.
3. Shortcut icons from `~/Desktop` (account language folder name),
   `.desktop`, `winlux-lnk-*.desktop`, `.lnk`, files and folders, with their
   icons and thumbnails; installers' new shortcuts appear without refresh.
4. Single click selects, rubber-band selection, Ctrl/Shift, keyboard
   (arrows, Enter, Delete, F2, F5, Ctrl+A/C/X/V), double click opens through
   `winlux-open` / `xdg-open`; folders and Trash open in the Explorer.
5. Right-click on empty space: Winlux menu (`winlux-desktop-action.sh`, open
   PRs 776, 791); on an item: Open, Rename, Delete, Properties, Empty trash.
6. Drag and drop with the Explorer, `.exe` windows and Linux apps, both ways;
   cut/copy/paste shared with the clipboard bridge.
7. Positions kept per account; icons stay on the primary screen.
8. Show desktop (Windows + D) keeps working.

## 5. Order, most rewarding first

Each step is one issue and one PR on the Forgejo, tested in a disposable VM;
the OS stays usable after each one.

1. **Remove what is already dead** (whiskermenu plugin and its config,
   `ristretto`, `thunar-volman`, references to `xfce4-screenshooter` and
   `xfce4-appfinder`). Visible: nothing, a smaller ISO. No real work and
   nothing to break: can start right away.
2. **xfsettingsd + xfconf for xsettings → xsettingsd**. Visible: about
   44 MB less, no XFCE shortcuts or display handling running behind our
   settings. Small.
3. **Taskbar** (`winlux-taskbar`): all of section 3. Visible: the same bar,
   steadier (no restart dance, no counterweight, no D-Bus dialog), the four
   positions, near-zero idle cost, about 70 MB less. Largest step; done in
   sub-PRs (core + window buttons, status/clock/bell, tray, styles and
   positions, animation and keeper) behind a session switch until complete.
4. **Desktop** (`winlux-desktop`): all of section 4. Visible: one consistent
   right-click menu, no XFCE menus left, about 30 MB less. Large.
5. **Thunar, tumbler, exo, mousepad**: callers moved to the Explorer,
   Notepad and `xdg-open`. Visible: about 60 MB less, only Winlux windows.
   Small once step 4 is in.
6. **Purge**: remove every XFCE package from `DESKTOP_REQUIRED` and
   `PACKAGES`, `config/xfce4`, `config/Thunar`, xfconf migrations; set
   `XDG_CURRENT_DESKTOP`; guard test `test-no-xfce.py` (package lists, staged
   tree, and in the VM `dpkg -l` + process list); CI moved off
   `xfce4-panel`.
7. **Fresh ISO, install from scratch, full campaign**, then the complete
   screenshot series: desktop and bar in every position and style, light and
   dark.

## 6. Can XFCE come back through the Ubuntu base or an update?

Checked on the v0.2.21 image (`/var/lib/dpkg/status`,
`/var/lib/apt/extended_states`) and in the update code.

- **Nothing in the base pulls XFCE.** Among the 941 installed packages, the
  only one that depends on, or recommends, an XFCE package is our own
  `winlux-desktop` (`Depends: thunar, xfce4-genmon-plugin, xfce4-panel,
  xfce4-settings, xfconf, xfdesktop4`). The other XFCE libraries are only
  pulled by those. Ubuntu Base has no desktop task or metapackage installed.
- **11 XFCE packages are marked manual**, because the image installs them by
  name (`apt-get install` in `prepare-apt-base.py:126` and
  `prepare-desktop-packages.py:107`): `mousepad`, `ristretto`, `thunar`,
  `thunar-volman`, `tumbler`, `xfce4-genmon-plugin`, `xfce4-panel`,
  `xfce4-settings`, `xfce4-whiskermenu-plugin`, `xfconf`, `xfdesktop4`.
  Dropping them from `Depends` is not enough: on an installed system they
  would stay forever, and `apt autoremove` would never take them.
- **Recommends are not disabled system-wide**: the image is built and our
  tools install with `--no-install-recommends`, but a user's
  `apt install` in a terminal follows Recommends.
- **The update paths cannot remove packages today**:
  `winlux-update-apt.py:713` installs the new `winlux-desktop` with
  `apt-get --no-remove`, and `winlux-sysupdate.sh:64` runs `apt-get upgrade`,
  which never removes and keeps back a package whose new version needs a
  removal.

What we do about it (cause, not effect):

1. `winlux-desktop` drops every XFCE package from `Depends` and declares
   `Conflicts:` (with `Replaces:` where files moved) on the full XFCE list.
   It is already `Essential: yes` and `Protected: yes`, so apt can never
   remove it to make room for an XFCE package: XFCE cannot be reinstalled by
   a dependency, a Recommends, a user's `apt install` or a `full-upgrade`.
   *Changed by #1443:* the `Conflicts:` became an APT pin (priority -1) with
   the same effect for APT, because the A/B updater of v0.2.22 installs the
   package with `dpkg --install`, which refused it on every system installed
   with XFCE. See `docs/XFCE-PURGE.md`.
2. The XFCE-free `winlux-desktop` is installed by `winlux-update-apt` with a
   checked removal: it simulates the install, accepts only removals from the
   XFCE list, purges them (with their configuration), refuses anything else.
   `winlux-sysupdate` keeps `apt-get upgrade` for Ubuntu packages.
3. The image stops naming XFCE packages; the guard `test-no-xfce.py` checks
   the package lists and the staged tree at build time, and in the VM:
   `dpkg -l`, the process list, `apt-get -s full-upgrade` (no XFCE package in
   the plan) and `apt-get -s install thunar` (must be refused).

Two choices for damien:

- **Block XFCE for good** (recommended, `Conflicts`) or only stop shipping it
  (a user could then install Thunar or Mousepad themselves on purpose).
- **Rollback across this version**: going back from the XFCE-free
  `winlux-desktop` to an older one would need the XFCE packages again, which
  are no longer on the disk. Recommended: Settings refuses that one rollback
  (with a clear message) and offers a restore point instead.
