#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
scope=system
case "${1:-}" in --system) shift ;; --runtime) scope=runtime; shift ;; esac
version=${1:-$(cat "$root/VERSION")}
case "$version" in *[!A-Za-z0-9._+-]*|'') echo "version invalide : $version" >&2; exit 1 ;; esac
test "$#" -le 1 || { echo 'usage: build-update-bundle.sh [--system|--runtime] [version]' >&2; exit 2; }
for tool in tar sha256sum find sort readlink; do command -v "$tool" >/dev/null 2>&1 || { echo "$tool est requis" >&2; exit 1; }; done
mkdir -p "$root/build"
work=$(mktemp -d "$root/build/update-$version.XXXXXX")
trap 'rm -rf "$work"' EXIT HUP INT TERM
raw="$work/raw"
payload="$work/package/payload"
mkdir -p "$raw" "$payload/usr/bin" "$payload/usr/share/winlux"
runtime=${WINLUX_UPDATE_RUNTIME:-"$root/target/release/winlux"}
if test "$scope" = system; then
    stage=${WINLUX_UPDATE_STAGE:-"$root/build/winlux-live-test/initramfs-root"}
    boot=${WINLUX_UPDATE_BOOT:-"$root/build/winlux-live-test/iso-root/boot"}
    for required in init usr/bin/winlux opt/winlux/tests/gui_demo.exe usr/share/winlux/BUILD-INFO; do test -f "$stage/$required" || { echo "stage système incomplet : $required ; reconstruisez l'ISO" >&2; exit 1; }; done
    test "$(cat "$stage/usr/share/winlux/version")" = "$version" || { echo 'version du stage différente du paquet demandé ; reconstruisez l’ISO avec cette version' >&2; exit 1; }
    test -d "$stage/lib/modules" || { echo 'modules noyau absents du stage' >&2; exit 1; }
    # Shared libraries are replaced by a complete OS update; the installer must
    # retain a utility binary that does not depend on those live libraries.
    busybox_linkage=$(LC_ALL=C ldd "$stage/bin/busybox" 2>&1 || true)
    case "$busybox_linkage" in *'not a dynamic executable'*|*'statically linked'*) ;;
        *) echo 'le paquet système exige BusyBox statique (busybox-static)' >&2; exit 1 ;;
    esac
    if test -f "$root/scripts/source-fingerprint.sh"; then
        expected=$(sh "$root/scripts/source-fingerprint.sh")
        test -f "$stage/usr/share/winlux/source-fingerprint" && test "$(cat "$stage/usr/share/winlux/source-fingerprint")" = "$expected" || { echo "stage système périmé ; reconstruisez l'ISO avant le paquet système" >&2; exit 1; }
    fi
    if test -f "$stage/usr/share/winlux/update-backend" && grep -qx apt "$stage/usr/share/winlux/update-backend"; then
        python3 "$root/scripts/build-apt-update.py" "$stage" "$version" "$root/build"
        exit 0
    fi
    for path in bin usr lib lib64 opt/winlux init; do
        if test -e "$stage/$path"; then mkdir -p "$raw/$(dirname -- "$path")"; cp -a "$stage/$path" "$raw/$path"; fi
    done
    # Par sécurité, le noyau et l'initramfs ne sont remplacés que si
    # WINLUX_UPDATE_INCLUDE_BOOT=1 est demandé : sur certaines machines
    # virtuelles un noyau étranger casse l'affichage.
    if test "${WINLUX_UPDATE_INCLUDE_BOOT:-0}" = 1; then
        mkdir -p "$raw/boot"
        for name in vmlinuz winlux-initramfs.cpio.gz; do test -s "$boot/$name" || { echo "fichier de démarrage absent : $boot/$name" >&2; exit 1; }; cp "$boot/$name" "$raw/boot/$name"; done
        components=runtime,desktop,applications,updater,integration,kernel,drivers,libraries,boot
    else
        # Préserver aussi les pilotes de l'installation existante.
        if test -d "$raw/lib/modules"; then rm -rf "$raw/lib/modules"; fi
        components=runtime,desktop,applications,updater,integration,libraries
    fi
    # New configuration defaults are visible without overwriting the user's /etc.
    if test -d "$stage/etc"; then mkdir -p "$raw/usr/share/winlux/defaults/etc"; cp -a "$stage/etc/." "$raw/usr/share/winlux/defaults/etc/"; fi
    runtime="$stage/usr/bin/winlux"
    action=reboot
else
    if ! test -x "$runtime"; then
        cargo build --release -p winlux --manifest-path "$root/Cargo.toml"
        # Une mise à jour doit dire de quel commit elle vient (#398).
        case "$("$runtime" --version 2>/dev/null)" in
            *"(commit inconnu)"*|"")
                echo "build: le commit de construction est inconnu (pas de dépôt git lisible). Relancez avec WINLUX_COMMIT=<commit>." >&2
                exit 1 ;;
        esac
    fi
    action=restart-session
    components=runtime,updater
fi
mkdir -p "$raw/usr/bin" "$raw/usr/share/winlux"
cp "$runtime" "$raw/usr/bin/winlux"
cp "$root/scripts/winlux-update.sh" "$raw/usr/bin/winlux-update"
cp "$root/scripts/winlux-update-progress.py" "$raw/usr/bin/winlux-update-progress"
chmod 755 "$raw/usr/bin/winlux-update-progress"
chmod 755 "$raw/usr/bin/winlux" "$raw/usr/bin/winlux-update"
printf '%s\n' "$version" >"$raw/usr/share/winlux/version"
printf '%s\n' "$scope" >"$raw/usr/share/winlux/update-scope"
if test "$scope" = runtime; then
    sh "$root/scripts/build-info.sh" "$version" runtime >"$raw/usr/share/winlux/BUILD-INFO"
fi
files="$work/package/FILES"
links="$work/package/LINKS"
: >"$files"; : >"$links"
find "$raw" -mindepth 1 -print | LC_ALL=C sort >"$work/paths"
while IFS= read -r source; do
    path=${source#"$raw"/}
    # These systemd slice names contain literal backslashes and cannot be
    # represented by the format-2 inventory. Winlux uses its own init;
    # retain any existing copies instead of replacing them.
    case "$path" in
        'usr/lib/systemd/system/system-systemd\x2dcryptsetup.slice'|'usr/lib/systemd/system/system-systemd\x2dveritysetup.slice')
            echo "Unité systemd conservée : $path" >&2; continue ;;
    esac
    case "$path" in ''|*[!A-Za-z0-9._+@%=/:-]*) echo "nom de fichier non pris en charge : $path" >&2; exit 1 ;; esac
    if test -L "$source"; then
        target=$(readlink "$source")
        case "$target" in ''|*[!A-Za-z0-9._+@%=/:-]*) echo "cible de lien invalide : $path" >&2; exit 1 ;; esac
        # Les paquets Ubuntu contiennent des liens vers la configuration de
        # l'installation (/etc, /var). Ils restent gérés par l'installation
        # initiale, en dehors de l'inventaire remplaçable de l'updater.
        case "$target" in /*) link_absolute=$target ;; *) link_absolute="${path%/*}/$target" ;; esac
        resolved=$(printf '%s\n' "$link_absolute" | awk -F/ '{ n=0; for(i=1;i<=NF;i++) { if($i=="" || $i==".") continue; if($i=="..") { if(n==0) exit 1; n--; } else parts[++n]=$i; } for(i=1;i<=n;i++) printf "%s%s", i==1 ? "" : "/", parts[i]; print ""; }') || { echo "lien hors racine : $path" >&2; exit 1; }
        case "$resolved" in
            dev/null)
                test "$target" = /dev/null || { echo "cible de masque non canonique : $path -> $target" >&2; exit 1; }
                case "${path%/*}:${path##*/}" in
                    lib/systemd/system:*.service|usr/lib/systemd/system:*.service) ;;
                    *) echo "masque /dev/null hors unité système : $path" >&2; exit 1 ;;
                esac ;;
            etc/*|var/*) echo "Lien de configuration préservé : $path -> $target" >&2; continue ;;
            usr/*|lib/*|lib64/*|bin/*|opt/winlux/*|boot/*|init) ;;
            *) echo "lien hors système : $path -> $target" >&2; exit 1 ;;
        esac
        printf '%s %s\n' "$path" "$target" >>"$links"
    elif test -d "$source"; then mkdir -p "$payload/$path";
    elif test -f "$source"; then
        mkdir -p "$payload/$(dirname -- "$path")"
        cp "$source" "$payload/$path"
        mode=644; if test -x "$source"; then mode=755; fi
        chmod "$mode" "$payload/$path"
        printf '%s %s %s\n' "$(sha256sum "$payload/$path" | cut -d' ' -f1)" "$mode" "$path" >>"$files"
    else echo "fichier spécial refusé : $path" >&2; exit 1; fi
done <"$work/paths"
printf 'format=2\nversion=%s\nscope=%s\naction=%s\ncomponents=%s\n' "$version" "$scope" "$action" "$components" >"$work/package/META"
bundle="$root/build/winlux-update-$version.tar.gz"
manifest="$root/build/winlux-update-manifest.txt"
tar -C "$work/package" --owner=0 --group=0 --numeric-owner -czf "$work/bundle.tar.gz" META FILES LINKS payload
checksum=$(sha256sum "$work/bundle.tar.gz" | cut -d' ' -f1)
{ cat "$work/package/META"; printf 'asset=%s\nsha256=%s\n' "$(basename -- "$bundle")" "$checksum";
  printf 'download_bytes=%s\nunpacked_kib=%s\n' "$(wc -c <"$work/bundle.tar.gz" | tr -d ' ')" "$(du -sk "$payload" | cut -f1)";
} >"$work/manifest.txt"
notes_source=${WINLUX_UPDATE_NOTES:-"$root/docs/releases/$version.md"}
if test -f "$notes_source"; then
    test "$(wc -c <"$notes_source")" -le 24576 || { echo 'notes de version trop longues (24 Kio maximum)' >&2; exit 1; }
    cp "$notes_source" "$work/notes.txt"
    printf 'notes_asset=winlux-release-notes.txt\nnotes_sha256=%s\n' "$(sha256sum "$work/notes.txt" | cut -d' ' -f1)" >>"$work/manifest.txt"
    mv "$work/notes.txt" "$root/build/winlux-release-notes.txt"
fi
mv "$work/bundle.tar.gz" "$bundle"
mv "$work/manifest.txt" "$manifest"
echo "Paquet de mise à jour $scope : $bundle"
echo "Manifeste : $manifest"
