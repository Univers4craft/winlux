#!/usr/bin/env python3
"""Build the Winlux core dependency inventory (docs/core) from a built APT base.

Usage: core-inventory.py BASE_DIR REPO_DIR OUT_JSON

BASE_DIR is a directory where these members of build/apt-base/root.tar were
extracted (no build, no VM, read-only):
    tar -xf root.tar --wildcards './var/lib/dpkg/status' './var/lib/dpkg/info/*' \
        './usr/share/doc/*/copyright' './usr/lib/os-release'
The licence fields are read from the Debian copyright files (DEP-5 when the
package uses it, a keyword guess otherwise): a first pass, not legal advice.
"""
import json, re, runpy, sys
from collections import Counter, defaultdict
from pathlib import Path

base, repo, out = map(Path, sys.argv[1:4])

def parse_status(text):
    for block in text.split("\n\n"):
        fields, key = {}, None
        for line in block.splitlines():
            if line[:1] in (" ", "\t") and key:
                fields[key] += "\n" + line.strip()
            elif ":" in line:
                key, _, value = line.partition(":")
                fields[key] = value.strip()
        if "Package" in fields and "install ok installed" in fields.get("Status", ""):
            yield fields

def dep_names(value):
    names = []
    for group in filter(None, (g.strip() for g in value.split(","))):
        alts = [re.split(r"[\s(:]", a.strip(), 1)[0] for a in group.split("|")]
        names.append(alts)
    return names

LICENSE_NORMAL = [
    (r"^gpl-?2\+?|^gplv2|gnu general public license.*version 2", "GPL-2.0"),
    (r"^gpl-?3|^gplv3|version 3 of the gnu general public", "GPL-3.0"),
    (r"^lgpl-?2", "LGPL-2.x"), (r"^lgpl-?3", "LGPL-3.0"),
    (r"^agpl", "AGPL-3.0"), (r"^mpl", "MPL-2.0"),
    (r"^bsd-?2|^bsd-2-clause", "BSD-2-Clause"), (r"^bsd-?3|^bsd-3-clause", "BSD-3-Clause"),
    (r"^bsd", "BSD"), (r"^expat|^mit", "MIT"), (r"^x11|^x/mit|^hpnd|^mit/x", "MIT/X11-style"),
    (r"^isc", "ISC"), (r"^zlib", "Zlib"), (r"^apache", "Apache-2.0"),
    (r"^public.?domain|^pd$", "Public-domain"), (r"^ofl|^sil", "OFL-1.1"),
    (r"^openssl|^ssleay", "OpenSSL"), (r"^cc0", "CC0-1.0"), (r"^cc-by", "CC-BY"),
    (r"^artistic", "Artistic"), (r"^python|^psf", "PSF"), (r"^curl", "curl"),
    (r"^bsl|^boost", "BSL-1.0"), (r"^ftl|freetype", "FTL"), (r"^libpng|^png", "libpng"),
    (r"^ijg", "IJG"), (r"^gfdl", "GFDL"), (r"^unicode", "Unicode"),
    (r"^permissive|^other|^custom", "Other-permissive"),
    (r"^redistributable|^non-free|^proprietary|^intel|^amd|^firmware", "Non-free/firmware"),
]

def normalise(token):
    low = token.lower().strip()
    for pattern, name in LICENSE_NORMAL:
        if re.search(pattern, low):
            return name
    return token.strip() or "Unknown"

def licenses_of(doc):
    path = base / "usr/share/doc" / doc / "copyright"
    if not path.is_file():
        return [], "missing"
    text = path.read_text(errors="replace")
    found = re.findall(r"^License:\s*(.+)$", text, re.M)
    if found:
        tokens = set()
        for item in found:
            for part in re.split(r"\s+(?:or|and)\s+|\s*\|\s*|,\s*", item):
                if part.strip():
                    tokens.add(normalise(part))
        return sorted(tokens), "dep5"
    low = text.lower()
    guesses = set()
    for needle, name in (("general public license", "GPL (unstructured)"),
                         ("lesser general public", "LGPL (unstructured)"),
                         ("library general public", "LGPL (unstructured)"),
                         ("bsd", "BSD (unstructured)"), ("mit license", "MIT (unstructured)"),
                         ("permission is hereby granted", "MIT/X11-style"),
                         ("public domain", "Public-domain"), ("apache license", "Apache-2.0"),
                         ("redistribution and use", "BSD (unstructured)"),
                         ("non-free", "Non-free/firmware"), ("redistributable", "Non-free/firmware")):
        if needle in low:
            guesses.add(name)
    return sorted(guesses) or ["Unknown"], "free-text"

def license_class(name, lic, source):
    text = " ".join(lic).lower()
    if re.search(r"firmware|microcode|regdb", name) and name != "wireless-regdb" or "non-free" in text or "nxp-sof" in text:
        return "non-free-firmware"
    if source == "missing" or lic == ["Unknown"]:
        return "to-verify"
    if re.search(r"(^|[^l])gpl|agpl", text):
        return "strong-copyleft"
    if re.search(r"lgpl|mpl", text):
        return "weak-copyleft"
    return "permissive"

def classify(name, section):
    rules = [
        ("kernel-firmware", r"firmware|microcode|regdb|^linux-|kmod|^udev|libudev"),
        ("boot-install", r"^grub|efibootmgr|shim|parted|dosfstools|e2fsprogs|cryptsetup|ntfs-3g|xorriso|squashfs|busybox|libarchive|kbd|console-setup|mokutil"),
        ("package-management", r"^apt|^dpkg|debconf|debian|ubuntu|keyring|^libapt|gpgv|^gnupg|^gpg|flatpak|ostree|appstream"),
        ("init-services", r"systemd|^dbus|polkit|pkexec|elogind|^libpam|^login|passwd|^sudo|^util-linux|^mount|^procps|^cron|^rsyslog|^logrotate|avahi|^nftables|^iptables|cups|^samba|wsdd|^ipp-usb|^libsystemd|^libdbus"),
        ("network", r"network-manager|networkmanager|^libnm|wpasupplicant|openvpn|dnsmasq|^iw$|^iproute|ca-certificates|openssl|^libssl|^curl|^libcurl|^openssh|^rsync|^libnss|^sshfs|cifs|nfs|rclone|bluez|blueman|^libbluetooth|libmm-glib|modemmanager"),
        ("audio-video", r"pipewire|wireplumber|pulse|alsa|^libasound|ffmpeg|^libav|^libsw|^libpostproc|gstreamer|^libva|^libvdpau|faad|mpg123|espeak|^libsnd|^libopus|^libvorbis|^libflac|^libmp3|^libx26|^libvpx|^libdav1d|^libaom|^libsvtav1|^librav1e|^libtheora|^libspeex|^libogg|^libwebp|^libjxl|^libopenjp"),
        ("graphics-x11", r"^xserver|^xorg|^x11|^xfonts|^libx|^xkb|^libxkb|^xvfb|^xterm|^xinput|^mesa|^libgl|^libegl|^libgbm|^libdrm|^libvulkan|^mesa-vulkan|libllvm|^libwayland|^libpixman|^picom|^xdotool|^wmctrl|^libxcb|^libepoxy|^xscreensaver|^libglvnd|^libglx|^libgles|^x11-"),
        ("desktop-toolkit", r"gtk|glib|gio|gdk|pango|cairo|harfbuzz|fontconfig|freetype|^fonts-|^libqt|^qt|librsvg|^gir1|^python3-gi|atk|at-spi|^libjpeg|^libpng|^libtiff|^libicu|^libxml|^libxslt|adwaita|hicolor|icon-theme|shared-mime|desktop-file|xdg-|^libnotify|^libsecret|gnome-keyring|^libgcr|^libcanberra|^libstartup|^libwnck|^libxfce|^libexo|^libgarcon|^libthunar|^libmenu|^libfribidi|^libthai|^libdatrie|^libgraphite|^libsoup|^libjson-glib|^libgudev|^libudisks|^libblockdev|^libbd|^libgvfs|^libnautilus|^libgnome|^dconf|^libdconf|^gsettings"),
        ("desktop-apps", r"^openbox|^xfce|^xfdesktop|^xfconf|^thunar|^mousepad|^ristretto|^tumbler|gvfs|udisks|upower|gnome-disk|brightnessctl|ddcutil|^rfkill|^policykit-1-gnome|^language-pack|^locales"),
        ("runtime-base", r"^libc6|^libc-|^libgcc|^libstdc|^libm|^libz|^zlib|^libbz2|^liblzma|^libzstd|^liblz4|^libcrypt|^libffi|^libpcre|^libselinux|^libacl|^libattr|^libcap|^libuuid|^libblkid|^libmount|^libsmartcols|^libtinfo|^libncurses|^ncurses|^libreadline|^readline|^bash|^dash|^coreutils|^findutils|^grep|^sed|^tar|^gzip|^xz|^bzip2|^zstd|^diffutils|^hostname|^debianutils|^base-|^tzdata|^libexpat|^libsqlite|^libgmp|^libmpfr|^libnettle|^libhogweed|^libgnutls|^libtasn1|^libp11|^libidn|^libunistring|^libkeyutils|^libkrb|^libgssapi|^libk5|^libcom-err|^libsasl|^libldap|^libpsl|^libnghttp|^librtmp|^libssh|^libbrotli|^libsemanage|^libsepol|^libaudit|^libcap-ng|^libpam|^libelf|^libdw|^libbsd|^libmd|^libjansson|^libnl|^libpcap|^libedit|^libgpg|^libassuan|^libksba|^libnpth|^libjson|^libyaml|^libevent|^libuv|^libdb|^libgdbm|^libtirpc|^libnsl|^python3|^libpython|^perl|^libperl|^mawk|^sensible|^libdebconf|^init-system|^login|^passwd|^libsystemd|^libudev|^libapparmor|^libkmod|^libargon|^libdevmapper|^libcryptsetup|^libjson-c|^libpopt|^libfdisk|^libext2fs|^libss2|^logsave|^e2fs"),
    ]
    for role, pattern in rules:
        if re.search(pattern, name):
            return role
    if section.startswith(("libs", "universe/libs", "multiverse/libs", "restricted/libs")):
        return "other-libraries"
    return "other"

ubuntu_specific = re.compile(r"ubuntu|^language-pack|^base-files$|keyring$|^apport|^snapd|^netplan|^lsb-release|^ubuntu-pro|^motd|^update-notifier|^software-properties|^ubuntu-advantage|^shim-signed|^grub-efi-amd64-signed|^linux-(image|modules|generic)")

def info_file(name, arch, ext):
    for cand in (f"{name}:{arch}.{ext}", f"{name}.{ext}"):
        f = base / "var/lib/dpkg/info" / cand
        if f.is_file(): return f
    return None

def scripts_of(name, arch):
    return [e for e in ("preinst", "postinst", "prerm", "postrm") if info_file(name, arch, e)]

def units_of(name, arch):
    f = info_file(name, arch, "list")
    if not f: return []
    return sorted({Path(l).name for l in f.read_text().splitlines()
                   if re.search(r"/systemd/(system|user)/[^/]+\.(service|socket|timer|path)$", l)})

packages = list(parse_status((base / "var/lib/dpkg/status").read_text(errors="replace")))
by_name = {p["Package"]: p for p in packages}
provides = defaultdict(list)
for p in packages:
    for alts in dep_names(p.get("Provides", "")):
        for alt in alts:
            provides[alt].append(p["Package"])

ns = runpy.run_path(str(repo / "scripts/prepare-apt-base.py"))
requested = set(ns["PACKAGES"])
desktop_required = set(ns["DESKTOP_REQUIRED"])

edges, reverse = defaultdict(set), defaultdict(set)
for p in packages:
    for field in ("Pre-Depends", "Depends"):
        for alts in dep_names(p.get(field, "")):
            for alt in alts:
                targets = [alt] if alt in by_name else provides.get(alt, [])
                if targets:
                    for t in targets:
                        edges[p["Package"]].add(t); reverse[t].add(p["Package"])
                    break

def closure(roots):
    seen, stack = set(), list(roots)
    while stack:
        n = stack.pop()
        if n in seen or n not in by_name: continue
        seen.add(n); stack.extend(edges[n])
    return seen

desktop_closure = closure(desktop_required & by_name.keys())
inventory = []
for p in sorted(packages, key=lambda p: p["Package"]):
    name = p["Package"]
    source = (p.get("Source") or name).split()[0]
    doc = name
    lic, lic_from = licenses_of(doc)
    section = p.get("Section", "")
    inventory.append({
        "package": name, "version": p.get("Version", ""), "source": source,
        "architecture": p.get("Architecture", ""), "section": section,
"priority": p.get("Priority", ""),
        "essential": p.get("Essential") == "yes", "installed_kib": int(p.get("Installed-Size", "0") or 0),
        "requested_by_winlux": name in requested, "desktop_required": name in desktop_required,
        "in_desktop_closure": name in desktop_closure,
        "role": classify(name, section), "ubuntu_specific": bool(ubuntu_specific.search(name)) or "ubuntu" in p.get("Version", ""),
        "ubuntu_patched_version": "ubuntu" in p.get("Version", ""),
        "licenses": lic, "license_source": lic_from,
        "license_class": license_class(name, lic, lic_from),
        # Firmware and microcode are vendor blobs: repackaged, never compiled.
        "buildable_from_source": license_class(name, lic, lic_from) != "non-free-firmware",
        "depends": sorted(edges[name]), "required_by_count": len(reverse[name]),
        "maintainer_scripts": scripts_of(name, p.get("Architecture","")),
        "systemd_units": units_of(name, p.get("Architecture","")),
    })

summary = {
    "packages": len(inventory),
    "installed_mib": round(sum(i["installed_kib"] for i in inventory) / 1024),
    "requested_by_winlux": sum(i["requested_by_winlux"] for i in inventory),
    "desktop_closure": len(desktop_closure),
    "ubuntu_patched_versions": sum(i["ubuntu_patched_version"] for i in inventory),
    "ubuntu_specific_packages": sorted(i["package"] for i in inventory if i["ubuntu_specific"] and not i["ubuntu_patched_version"]),
    "by_role": Counter(i["role"] for i in inventory),
    "mib_by_role": {r: round(sum(i["installed_kib"] for i in inventory if i["role"] == r) / 1024) for r in set(i["role"] for i in inventory)},
    "license_families": Counter(l for i in inventory for l in i["licenses"]),
    "license_missing": sorted(i["package"] for i in inventory if i["license_source"] == "missing"),
    "license_unknown": sorted(i["package"] for i in inventory if i["licenses"] == ["Unknown"]),
    "largest": sorted(((i["package"], round(i["installed_kib"]/1024)) for i in inventory), key=lambda x: -x[1])[:30],
    "most_required": sorted(((i["package"], i["required_by_count"]) for i in inventory), key=lambda x: -x[1])[:25],
    "with_maintainer_scripts": sum(bool(i["maintainer_scripts"]) for i in inventory),
    "systemd_units": {i["package"]: i["systemd_units"] for i in inventory if i["systemd_units"]},
    "source_packages": len({i["source"] for i in inventory}),
}
summary["license_classes"] = Counter(i["license_class"] for i in inventory)
release = dict(l.split("=", 1) for l in next(f for f in (base / "etc/os-release", base / "usr/lib/os-release") if f.is_file()).read_text().splitlines() if "=" in l)
meta = {"generator": "scripts/core-inventory.py", "base": release.get("PRETTY_NAME", "").strip('"'),
        "ubuntu_base_tarball": ns["BASE"], "ubuntu_base_sha256": ns["BASE_SHA256"],
        "note": "Kernel (winlux-kernel, copied from the build host's linux-image-generic) and the Winlux-owned files are not in this base."}
body = ",\n".join(json.dumps(i, ensure_ascii=False, separators=(",", ":")) for i in inventory)
out.write_text('{"meta":' + json.dumps(meta, ensure_ascii=False) + ',\n"summary":' + json.dumps(summary, ensure_ascii=False)
               + ',\n"packages":[\n' + body + "\n]}\n")
print(f"{len(inventory)} packages -> {out}")
