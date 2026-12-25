#!/bin/sh
# Build the Winlux kernel from verified kernel.org sources (CORE-2.1 to 2.6).
#
#   sh core/kernel/build.sh OUT_DIR [CACHE_DIR]
#
# Meant to run inside the build container (core/kernel/Dockerfile), launched
# by .github/workflows/kernel.yml on the Forgejo 302 runner, never on a
# desktop machine (heavy: all allowed CPUs, several GB of RAM, ~20 GB disk).
# The host distribution plays no part: compiler, tools and libraries come
# from the container image.
#
# Output in OUT_DIR: the .deb packages made by the kernel's own `bindeb-pkg`
# (image with modules, headers, libc-dev), the final .config, the config and
# module reports, SHA256SUMS. Nothing is published from here.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(CDPATH= cd -- "$here/../.." && pwd)
out=${1:?output directory required}
cache=${2:-"$out/cache"}
. "$here/kernel.env"
jobs=${WINLUX_KERNEL_JOBS:-$(nproc)}
mkdir -p "$out" "$cache"
out=$(CDPATH= cd -- "$out" && pwd)
cache=$(CDPATH= cd -- "$cache" && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/winlux-kernel.XXXXXX")
trap 'rm -rf "$work"' EXIT HUP INT TERM

tarball=linux-$KERNEL_VERSION.tar.xz
base=https://cdn.kernel.org/pub/linux/kernel/$KERNEL_SERIES
for file in "$tarball" "linux-$KERNEL_VERSION.tar.sign"; do
    test -s "$cache/$file" || curl -fL --retry 3 --connect-timeout 20 -o "$cache/$file.part" "$base/$file"
    test -s "$cache/$file" || mv "$cache/$file.part" "$cache/$file"
done

# Signature: the .sign file signs the uncompressed tarball. The keys come
# from kernel.org's WKD, and only the pinned primary fingerprints count.
GNUPGHOME="$work/gnupg"; export GNUPGHOME
mkdir -m 700 "$GNUPGHOME"
gpg -q --auto-key-locate clear,wkd --locate-keys torvalds@kernel.org gregkh@kernel.org >/dev/null 2>&1 \
    || { echo "kernel.org keys unavailable (WKD)" >&2; exit 1; }
xz -cd "$cache/$tarball" | gpg --status-fd 3 --verify "$cache/linux-$KERNEL_VERSION.tar.sign" - 3>"$work/gpg-status" 2>"$work/gpg-log" || {
    cat "$work/gpg-log" >&2; echo "kernel source signature: invalid" >&2; exit 1; }
signer=$(awk '$2 == "VALIDSIG" { print $NF }' "$work/gpg-status")
case " $KERNEL_SIGNERS " in
    *" $signer "*) echo "kernel source signed by $signer (pinned)" ;;
    *) echo "kernel source signed by an unexpected key: ${signer:-none}" >&2; exit 1 ;;
esac
sha256sum "$cache/$tarball" | sed "s|$cache/||" >"$out/SOURCE-SHA256"

tar -xJf "$cache/$tarball" -C "$work"
src="$work/linux-$KERNEL_VERSION"
reference=$(ls "$here"/reference/*.config)
cp "$reference" "$src/.config"
(cd "$src" && ./scripts/kconfig/merge_config.sh -m .config "$here/config/winlux.config" >"$work/merge.log" 2>&1) \
    || { cat "$work/merge.log" >&2; exit 1; }
make -C "$src" -s olddefconfig
cp "$src/.config" "$out/config-$KERNEL_VERSION-winlux"
python3 -I "$here/config-report.py" "$reference" "$here/config/winlux.config" "$src/.config" >"$out/config-report.txt"

release=$(make -C "$src" -s kernelrelease)
echo "Building $release with $jobs jobs"
make -C "$src" -j"$jobs" bindeb-pkg \
    KDEB_PKGVERSION="$KERNEL_VERSION-$WINLUX_REVISION" \
    INSTALL_MOD_STRIP=1 \
    KBUILD_BUILD_USER=winlux KBUILD_BUILD_HOST=winlux-build \
    KBUILD_BUILD_TIMESTAMP="$(date -u -d "@${SOURCE_DATE_EPOCH:-$(date +%s)}")"
mv "$work"/*.deb "$out"/

# Drivers the image and the init expect: checked on the installed tree of
# the image package, the same files the ISO would embed.
image_deb=$(ls "$out"/linux-image-"$release"_*.deb | head -n 1)
mkdir "$work/image"
dpkg-deb -x "$image_deb" "$work/image"
python3 -I "$here/check-modules.py" "$work/image" "$release" "$repo" >"$out/modules-report.txt" || {
    cat "$out/modules-report.txt" >&2; exit 1; }
cat "$out/modules-report.txt"
# Modules must ship zstd-compressed, as the image build and Ubuntu expect.
plain=$(find "$work/image" -name '*.ko' | wc -l)
test "$plain" -eq 0 || { echo "$plain uncompressed modules in the image package (.ko.zst expected)" >&2; exit 1; }
# Module BTF must be split against vmlinux: a small module only carries its
# own few types. pahole 1.30 repeated the whole vmlinux type graph in every
# module and doubled their size (Forgejo #1156).
checked=0
for ko in kernel/drivers/hid/hid-cherry.ko.zst kernel/drivers/hid/hid-a4tech.ko.zst kernel/drivers/input/misc/pcspkr.ko.zst; do
    f="$work/image/lib/modules/$release/$ko"
    test -f "$f" || continue
    zstd -qdc "$f" >"$work/btf-check.ko"
    types=$(bpftool btf dump file "$work/btf-check.ko" -B "$src/vmlinux" | grep -c '^\[')
    echo "module BTF: $ko holds $types types of its own"
    test "$types" -lt 200 || { echo "module BTF not deduplicated against vmlinux ($ko: $types types)" >&2; exit 1; }
    checked=$((checked + 1))
done
test "$checked" -gt 0 || { echo "module BTF check: no sample module found" >&2; exit 1; }
(cd "$out" && sha256sum ./*.deb "config-$KERNEL_VERSION-winlux" >SHA256SUMS)
echo "$release" >"$out/kernel-release"
echo "Winlux kernel $release ready in $out"
