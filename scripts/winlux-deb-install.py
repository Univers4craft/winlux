#!/usr/bin/python3
"""Installer un paquet .deb téléchargé (double-clic, xdg-open) — #394.

Un .deb téléchargé ne vient pas des sources de logiciels de Winlux : rien ne
l'a vérifié. La fenêtre montre donc, avant tout, ce qui va être installé
(nom, version, éditeur déclaré, description, taille, paquets ajoutés depuis
les sources) et la provenance du fichier. Le bouton par défaut est « Ne pas
installer » : Échap, Entrée ou la fermeture de la fenêtre n'installent rien.
Seul un clic sur « Installer » lance l'installation, qui passe par le relais
root de Winlux et donc par le Contrôle de compte d'utilisateur (mot de passe
d'un administrateur), comme la Boutique.

Un paquet qui ferait retirer des paquets déjà installés, ou fait pour une
autre architecture, est refusé sans proposer d'installer.

  winlux-deb-install FICHIER.deb          fenêtre de confirmation
  winlux-deb-install --plan FICHIER.deb   (diagnostic) ce qui serait installé, en JSON
"""
import json
import os
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = os.environ.get("WINLUX_ROOT_PREFIX", "")


def interface_lang():
    """WINLUX_LANG, sinon /etc/winlux/locale.conf (Paramètres > Langue), sinon LANG."""
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            for line in Path(ROOT + "/etc/winlux/locale.conf").read_text().splitlines():
                if line.startswith("LANG="):
                    code = line[5:].strip()
        except OSError:
            pass
    code = (code or os.environ.get("LANG", "fr"))[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


LANG = interface_lang()
# Texte français -> (anglais, espagnol, allemand).
_TR = {
    "Installer un paquet": ("Install a package", "Instalar un paquete", "Paket installieren"),
    "Installer « {name} » ?": ("Install “{name}”?", "¿Instalar «{name}»?", "„{name}“ installieren?"),
    "Ce fichier a été téléchargé : il ne vient pas des sources de logiciels de Winlux et personne ne l'a vérifié. "
    "Installez-le seulement si vous faites confiance à son éditeur.":
        ("This file was downloaded: it does not come from Winlux's software sources and nobody has checked it. "
         "Install it only if you trust its publisher.",
         "Este archivo se ha descargado: no viene de las fuentes de software de Winlux y nadie lo ha comprobado. "
         "Instálelo solo si confía en su editor.",
         "Diese Datei wurde heruntergeladen: Sie stammt nicht aus den Softwarequellen von Winlux und niemand hat "
         "sie geprüft. Installieren Sie sie nur, wenn Sie dem Herausgeber vertrauen."),
    "Fichier": ("File", "Archivo", "Datei"),
    "Version": ("Version", "Versión", "Version"),
    "Éditeur déclaré": ("Declared publisher", "Editor declarado", "Angegebener Herausgeber"),
    "Description": ("Description", "Descripción", "Beschreibung"),
    "Taille une fois installé": ("Size once installed", "Tamaño una vez instalado", "Größe nach der Installation"),
    "Paquets ajoutés depuis les sources de Winlux": ("Packages added from Winlux's sources",
                                                     "Paquetes añadidos desde las fuentes de Winlux",
                                                     "Aus den Winlux-Quellen hinzugefügte Pakete"),
    "aucun": ("none", "ninguno", "keine"),
    "Ne pas installer": ("Don't install", "No instalar", "Nicht installieren"),
    "Installer": ("Install", "Instalar", "Installieren"),
    "Fermer": ("Close", "Cerrar", "Schließen"),
    "Installation en cours…": ("Installing…", "Instalando…", "Wird installiert…"),
    "« {name} » est installé.": ("“{name}” is installed.", "«{name}» está instalado.",
                                 "„{name}“ ist installiert."),
    "L'installation n'a pas abouti (code {code}). Rien n'a été changé si l'autorisation a été refusée.":
        ("The installation did not complete (code {code}). Nothing was changed if the permission was refused.",
         "La instalación no se completó (código {code}). No se cambió nada si se rechazó el permiso.",
         "Die Installation wurde nicht abgeschlossen (Code {code}). Wurde die Berechtigung verweigert, "
         "wurde nichts geändert."),
    "Ce fichier n'est pas un paquet .deb lisible.": ("This file is not a readable .deb package.",
                                                     "Este archivo no es un paquete .deb legible.",
                                                     "Diese Datei ist kein lesbares .deb-Paket."),
    "Ce paquet est fait pour une autre architecture ({arch}) : il ne peut pas être installé ici.":
        ("This package is built for another architecture ({arch}): it cannot be installed here.",
         "Este paquete es para otra arquitectura ({arch}): no se puede instalar aquí.",
         "Dieses Paket ist für eine andere Architektur ({arch}): Es kann hier nicht installiert werden."),
    "L'installer retirerait des paquets déjà installés ({names}) : Winlux refuse de l'installer.":
        ("Installing it would remove packages already installed ({names}): Winlux refuses to install it.",
         "Instalarlo eliminaría paquetes ya instalados ({names}): Winlux se niega a instalarlo.",
         "Die Installation würde bereits installierte Pakete entfernen ({names}): Winlux verweigert sie."),
    "Ses dépendances ne peuvent pas être satisfaites depuis les sources de Winlux.":
        ("Its dependencies cannot be satisfied from Winlux's sources.",
         "Sus dependencias no se pueden satisfacer desde las fuentes de Winlux.",
         "Seine Abhängigkeiten können aus den Winlux-Quellen nicht erfüllt werden."),
    "Aucun moyen de demander l'autorisation d'un administrateur.":
        ("No way to ask for an administrator's permission.",
         "No hay forma de pedir el permiso de un administrador.",
         "Keine Möglichkeit, die Berechtigung eines Administrators anzufordern."),
}


def tr(text, **values):
    row = _TR.get(text)
    if row and LANG != "fr":
        text = row[("en", "es", "de").index(LANG)]
    return text.format(**values) if values else text


FIELDS = ("Package", "Version", "Architecture", "Maintainer", "Description", "Installed-Size")


def read_fields(path):
    """Champs de contrôle du paquet (dpkg-deb), None s'il n'est pas lisible."""
    try:
        out = subprocess.run(["dpkg-deb", "--field", "--", str(path), *FIELDS],
                             capture_output=True, text=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired):
        return None
    if out.returncode != 0:
        return None
    return parse_fields(out.stdout)


def parse_fields(text):
    """« Champ: valeur » avec lignes de suite (description longue)."""
    fields, key = {}, None
    for line in text.splitlines():
        if line[:1] in (" ", "\t") and key:
            fields[key] += "\n" + line.strip()
        elif ":" in line:
            key, value = line.split(":", 1)
            key = key.strip()
            fields[key] = value.strip()
    return fields if fields.get("Package") else None


def parse_simulation(text):
    """Lignes « Inst »/« Remv » de `apt-get -s` : (installés, retirés)."""
    installed, removed = [], []
    for line in text.splitlines():
        m = re.match(r"^(Inst|Remv) (\S+)", line)
        if m:
            (installed if m.group(1) == "Inst" else removed).append(m.group(2))
    return installed, removed


def native_architectures():
    archs = set()
    for cmd in (["dpkg", "--print-architecture"], ["dpkg", "--print-foreign-architectures"]):
        try:
            archs.update(subprocess.run(cmd, capture_output=True, text=True, timeout=10).stdout.split())
        except (OSError, subprocess.TimeoutExpired):
            pass
    return archs or {"amd64"}


def plan(path):
    """Ce que l'installation ferait : champs, paquets ajoutés et retirés, refus éventuel."""
    path = Path(path).resolve()
    fields = read_fields(path)
    if fields is None:
        return {"refusal": tr("Ce fichier n'est pas un paquet .deb lisible.")}
    result = {"path": str(path), "fields": fields, "added": [], "removed": [], "refusal": None}
    arch = fields.get("Architecture", "")
    if arch not in ("all", "") and arch not in native_architectures():
        result["refusal"] = tr("Ce paquet est fait pour une autre architecture ({arch}) : il ne peut pas être installé ici.",
                               arch=arch)
        return result
    try:
        sim = subprocess.run(["apt-get", "-s", "-q", "install", "--", str(path)], capture_output=True, text=True,
                             timeout=120, env={**os.environ, "LC_ALL": "C.UTF-8"})
    except (OSError, subprocess.TimeoutExpired):
        sim = None
    if sim is None or sim.returncode != 0:
        result["refusal"] = tr("Ses dépendances ne peuvent pas être satisfaites depuis les sources de Winlux.")
        return result
    installed, removed = parse_simulation(sim.stdout)
    result["added"] = [name for name in installed if name != fields["Package"]]
    result["removed"] = removed
    if removed:
        result["refusal"] = tr("L'installer retirerait des paquets déjà installés ({names}) : Winlux refuse de l'installer.",
                               names=", ".join(removed[:8]) + ("…" if len(removed) > 8 else ""))
    return result


def install_command(path):
    """Commande d'installation par le chemin d'administration habituel : le relais
    root de Winlux (Contrôle de compte d'utilisateur), sinon pkexec. Jamais de
    sudo : une autorisation est toujours demandée. None sans moyen de la demander."""
    apt = ["apt-get", "install", "-y", "-q", "-o", "Dpkg::Use-Pty=0", "-o", "DPkg::Lock::Timeout=120",
           "--", str(Path(path).resolve())]
    if os.geteuid() == 0:
        return apt
    socket_path = os.environ.get("WINLUX_ROOT_SOCKET", "/run/winlux-root.sock")
    if shutil.which("winlux-root") and os.path.exists(socket_path):
        return ["winlux-root", "exec", *apt]
    if shutil.which("pkexec"):
        return ["pkexec", *apt]
    return None


def size_text(kib):
    try:
        kib = int(kib)
    except (TypeError, ValueError):
        return "?"
    if kib >= 1024 * 1024:
        return f"{kib / 1024 / 1024:.1f} Go" if LANG == "fr" else f"{kib / 1024 / 1024:.1f} GB"
    if kib >= 1024:
        return f"{kib / 1024:.1f} Mo" if LANG == "fr" else f"{kib / 1024:.1f} MB"
    return f"{kib} Ko" if LANG == "fr" else f"{kib} KB"


def run_window(path):
    import gi
    gi.require_version("Gtk", "3.0")
    from gi.repository import GLib, Gtk, Pango
    import threading

    info = plan(path)
    fields = info.get("fields") or {}
    name = fields.get("Package") or Path(path).name
    win = Gtk.Window(title=tr("Installer un paquet"))
    win.set_default_size(560, -1)
    win.set_resizable(False)
    win.set_position(Gtk.WindowPosition.CENTER)
    win.connect("destroy", Gtk.main_quit)
    box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12, margin=18)
    win.add(box)

    def label(text, bold=False, wrap=True, selectable=False):
        widget = Gtk.Label(xalign=0)
        widget.set_line_wrap(wrap)
        widget.set_line_wrap_mode(Pango.WrapMode.WORD_CHAR)
        widget.set_max_width_chars(70)
        widget.set_selectable(selectable)
        if bold:
            widget.set_markup("<b>" + GLib.markup_escape_text(text) + "</b>")
        else:
            widget.set_text(text)
        return widget

    box.pack_start(label(tr("Installer « {name} » ?", name=name), bold=True), False, False, 0)
    box.pack_start(label(tr("Ce fichier a été téléchargé : il ne vient pas des sources de logiciels de Winlux et "
                            "personne ne l'a vérifié. Installez-le seulement si vous faites confiance à son éditeur.")),
                   False, False, 0)
    grid = Gtk.Grid(column_spacing=12, row_spacing=6)
    rows = [(tr("Fichier"), str(Path(path).resolve()))]
    if fields:
        added = info.get("added") or []
        rows += [(tr("Version"), fields.get("Version", "?")),
                 (tr("Éditeur déclaré"), fields.get("Maintainer", "?")),
                 (tr("Description"), fields.get("Description", "").split("\n")[0]),
                 (tr("Taille une fois installé"), size_text(fields.get("Installed-Size"))),
                 (tr("Paquets ajoutés depuis les sources de Winlux"), ", ".join(added) if added else tr("aucun"))]
    for i, (key, value) in enumerate(rows):
        grid.attach(label(key, wrap=False), 0, i, 1, 1)
        grid.attach(label(value, selectable=True), 1, i, 1, 1)
    box.pack_start(grid, False, False, 0)
    status = label("")
    box.pack_start(status, False, False, 0)
    buttons = Gtk.Box(spacing=8, halign=Gtk.Align.END)
    box.pack_start(buttons, False, False, 0)
    refuse = Gtk.Button(label=tr("Ne pas installer") if not info.get("refusal") else tr("Fermer"))
    refuse.connect("clicked", lambda _b: win.destroy())
    buttons.pack_start(refuse, False, False, 0)
    accept = None
    if info.get("refusal"):
        status.set_text(info["refusal"])
    else:
        accept = Gtk.Button(label=tr("Installer"))
        buttons.pack_start(accept, False, False, 0)

        def finished(code):
            refuse.set_label(tr("Fermer"))
            refuse.set_sensitive(True)
            if code == 0:
                status.set_text(tr("« {name} » est installé.", name=name))
            else:
                status.set_text(tr("L'installation n'a pas abouti (code {code}). Rien n'a été changé si "
                                   "l'autorisation a été refusée.", code=code))
            return False

        def install(_b):
            cmd = install_command(path)
            if cmd is None:
                status.set_text(tr("Aucun moyen de demander l'autorisation d'un administrateur."))
                return
            accept.destroy()
            refuse.set_sensitive(False)
            status.set_text(tr("Installation en cours…"))
            env = {**os.environ, "WINLUX_ROOT_APP": tr("Installer un paquet"), "DEBIAN_FRONTEND": "noninteractive"}

            def work():
                try:
                    code = subprocess.run(cmd, stdin=subprocess.DEVNULL, env=env).returncode
                except OSError:
                    code = 127
                GLib.idle_add(finished, code)
            threading.Thread(target=work, daemon=True).start()
        accept.connect("clicked", install)
    # Refus par défaut : le focus et le bouton par défaut sont sur « Ne pas
    # installer », Échap ferme sans rien faire.
    refuse.set_can_default(True)
    win.set_default(refuse)
    refuse.grab_focus()
    win.connect("key-press-event", lambda _w, e: e.keyval == 0xff1b and (win.destroy() or True))
    win.show_all()
    Gtk.main()
    return 0


def main(argv):
    if len(argv) == 3 and argv[1] == "--plan":
        print(json.dumps(plan(argv[2]), ensure_ascii=False, indent=1))
        return 0
    if len(argv) != 2 or argv[1].startswith("-"):
        print(__doc__.strip().splitlines()[0], file=sys.stderr)
        return 2
    return run_window(argv[1])


if __name__ == "__main__":
    sys.exit(main(sys.argv))
