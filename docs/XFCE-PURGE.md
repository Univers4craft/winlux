# Removing XFCE: purge list and verification recipe (step 6 of #799)

Step 6 runs once the session starts `winlux-taskbar` and `winlux-desktop-shell`
instead of `xfce4-panel` and `xfdesktop` (step 3b). Everything below is ready;
the guard `scripts/test-no-xfce.py` already runs in CI and fails if a new XFCE
package is added to the image.

## 1. Packages that leave

Named by the image today (`STILL_SHIPPED` in `test-no-xfce.py`), removed from
`DESKTOP_REQUIRED` (`prepare-apt-base.py`) and `PACKAGES`
(`prepare-desktop-packages.py`):

| Package | Replaced by |
|---|---|
| `xfce4-panel`, `xfce4-genmon-plugin`, `xfce4-whiskermenu-plugin` | `winlux-taskbar` (PR 833) |
| `xfdesktop4` | `winlux-desktop-shell` (PR 835) |
| `xfce4-settings`, `xfconf` | `xsettingsd` + `winlux-xsettings` (PR 818), JSON settings files |
| `thunar`, `thunar-volman`, `tumbler` | Explorer, desktop paste (PR 844); automount was off |
| `mousepad`, `ristretto` | Notepad (PR 842), Image viewer (PR 843) |

Pulled only by those and removed with them (all installed packages of
v0.2.21 that match `XFCE_REMOVABLE` in `winlux-update-apt.py`):
`exo-utils`, `libexo-*`, `libgarcon-*`, `libmousepad0`, `libthunarx-3-0`,
`libtumbler-*`, `libxfce4panel-*`, `libxfce4ui-*`, `libxfce4util*`,
`libxfce4windowing-*`, `libxfconf-0-3`, `thunar-data`, `tumbler-common`,
`xfce4-helpers`, `xfdesktop4-data`.

## 2. What step 6 changed

1. Package lists: the packages above are gone from `DESKTOP_REQUIRED`
   (`prepare-apt-base.py`) and `PACKAGES` (`prepare-desktop-packages.py`);
   `scripts/test-no-xfce.py` fails if one comes back.
2. `winlux-desktop` (Essential, Protected) ships an APT pin,
   `/etc/apt/preferences.d/90winlux-no-xfce`, that gives every XFCE program
   (`XFCE_BLOCKED` in `prepare-apt-base.py`) priority -1: APT can never
   install one again, by hand, through a dependency or with `full-upgrade`.
   Libraries are not listed: a third-party application may need one, and they
   start nothing. There is no `Conflicts:` (nor `Breaks:`): the updater of
   v0.2.22 and earlier installs the package with `dpkg --install`, which
   refuses a package that conflicts with an installed one, so systems
   installed with XFCE could not update (#1443). Their XFCE programs stay
   installed after that update, unused (the native session starts none of
   them), and the pin would keep them from security updates: at each boot
   while some are left, the init runs `/usr/share/winlux/purge-xfce`
   (`scripts/winlux-purge-xfce.sh`) in the background, which purges them
   once `apt-get -s purge` shows that nothing but XFCE packages would go.
3. Settings without xfconf:
   - wallpaper: `~/.config/winlux/wallpaper.json` (`{"default": path,
     "outputs": {output: path}}`), written by Personalisation, read by the
     desktop, the animated wallpaper, the lock screen, system tools and
     transfer;
   - desktop icons: `desktop.json` (`"icons"`), written by Settings;
   - taskbar size, Start icon, alignment, on-screen keyboard, assistant and
     widgets buttons: read by `winlux-taskbar` from its own files.
   An account set up under XFCE gets its wallpaper and desktop icons carried
   over once by `winlux-native-config`.
4. Sessions and the live init start `winlux-taskbar` and
   `winlux-desktop-shell` only (no Thunar daemon, no xfconf defaults);
   `XDG_CURRENT_DESKTOP=Winlux`, `QT_QPA_PLATFORMTHEME=gtk3` so Qt programs
   keep the GTK theme and dialogs; OnlyShowIn/NotShowIn follow the session. Windows programs never
   see those Qt variables: the runtime takes them out at start and gives them
   back only to the Linux programs it starts (`runtime/src/session_env.rs`,
   #1773).
5. Removed: `integration/native/config/xfce4`, `config/Thunar`,
   `integration/native/helpers` (exo), the xfce4-panel migrations of
   `winlux-native-config`, the `xfce-mimeapps.list` writes.
6. `.exe` icons on the desktop (tumbler before): `winlux-desktop-shell`
   asks the shipped thumbnailer (`winlux-applications thumbnail`) and keeps
   the result in `~/.cache/thumbnails`.
7. Tests: the tests that read the shipped xfce4-panel, Thunar or exo files
   now check the Winlux taskbar, desktop and mimeapps instead;
   `test-taskbar-icons`, `test-taskbar-boot-centering` and
   `test-taskbar-live-align` only drove a real xfce4-panel and are removed
   (the Winlux taskbar is checked under Xvfb by `test-taskbar`); CI no longer
   installs `xfce4-panel` or `xfce4-genmon-plugin`.
8. Update path: `winlux-update-apt` simulates the install; if APT wants to
   remove XFCE packages only, it installs with `--purge`; any other removal
   still stops the update. A return to a version that still needs XFCE is
   refused, with a restore point offered.

## 3. Verification recipe (disposable VM, then the fresh ISO)

1. Install the previous release, create an account, pin Mousepad, set a
   wallpaper, choose a text and image association.
2. Update to the step-6 build through Settings > Updates.
3. In the guest, as root: `python3 /path/to/test-no-xfce.py --guest`.
   It checks `dpkg -l` (nothing installed, no config-files left), the process
   list, `apt-get -s full-upgrade` (no XFCE package in the plan) and
   `apt-get -s install thunar` (refused).
4. Then `apt-get update && apt-get full-upgrade -y` and run step 3 again.
5. Check by hand: taskbar in the four positions and the centred style, the
   desktop menu, the pins moved to Notepad and Image viewer, the wallpaper
   kept, Ctrl+Alt+L, Ctrl+Alt+Delete, the intro animation and the startup
   sound.
6. Settings > Updates > go back: refused, the message points to
   Recovery; a restore point from before the update brings the old version
   back.
7. Fresh ISO, clean install, same checks, full campaign, then the screenshot
   series (every position and style, light and dark).

At build time: `python3 scripts/test-no-xfce.py --stage <staged root>` checks
the staged image (dpkg status and leftover XFCE programs).
