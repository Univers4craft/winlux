#!/usr/bin/python3
"""Imprimante USB branchée : file d'impression créée toute seule (#165).

Lancé en root par la règle udev 70-winlux-usb-printer.rules (imprimante
branchée) et une fois au démarrage par winlux-system-services, une fois CUPS
prêt. Comme cups-browsed pour le réseau et ipp-usb pour l'IPP sur USB : une
imprimante usb:// sans file en reçoit une, avec le pilote que CUPS associe à
son identifiant IEEE 1284, sinon un pilote générique d'après les langages
qu'elle annonce. Seule imprimante de la machine : elle devient celle par
défaut. Sans pilote qui convienne, rien n'est créé (la page Imprimantes des
Paramètres le dit)."""
import os
import re
import subprocess
import sys
import time

LOG = "/run/winlux/printer-auto.log"


def log(message):
    try:
        with open(LOG, "a", encoding="utf-8") as handle:
            handle.write(time.strftime("%H:%M:%S ") + message + "\n")
    except OSError:
        pass
    print(message, file=sys.stderr)


def run(argv, timeout=30):
    try:
        # Messages de CUPS en anglais : lus par ce script, jamais montrés.
        return subprocess.run(argv, capture_output=True, text=True, timeout=timeout,
                              env=dict(os.environ, LC_ALL="C", LANG="C"))
    except (OSError, subprocess.SubprocessError):
        return None


def usb_devices(text):
    """[(uri, make-and-model, device-id)] des imprimantes usb:// de `lpinfo -l -v`."""
    devices, current = [], None
    for line in text.splitlines():
        if line.startswith("Device: uri = "):
            current = {"uri": line[len("Device: uri = "):].strip()}
            devices.append(current)
            continue
        key, _, value = line.strip().partition(" = ")
        if current is not None and key in ("make-and-model", "info", "device-id"):
            current[key] = value.strip()
    found = []
    for device in devices:
        if not device["uri"].startswith("usb://"):
            continue
        name = device.get("make-and-model") or device.get("info") or ""
        if name.lower() in ("", "unknown"):
            name = device.get("info") or device["uri"].split("://", 1)[1].split("?")[0].replace("/", " ")
        found.append((device["uri"], name, device.get("device-id", "")))
    return found


def queued_uris(text):
    """URI des files existantes, d'après `lpstat -v`."""
    uris = set()
    for line in text.splitlines():
        match = re.search(r":\s+(\S+://\S+)\s*$", line)
        if match:
            uris.add(match.group(1))
    return uris


def driver_for(device_id):
    """Pilote pour lpadmin -m (même choix que Paramètres > Imprimantes)."""
    if device_id:
        match = run(["lpinfo", "--device-id", device_id, "-m"])
        for line in (match.stdout.splitlines() if match and not match.returncode else ()):
            if line.split():
                return line.split()[0]
    fields = dict(part.split(":", 1) for part in device_id.split(";") if ":" in part)
    languages = {item.strip().upper() for item in (fields.get("CMD") or fields.get("COMMAND SET") or "").split(",")}
    models = run(["lpinfo", "-m"])
    listed = models.stdout if models and not models.returncode else ""
    for wanted, ppd in ((("POSTSCRIPT", "PS", "POSTSCRIPT2", "BR-SCRIPT"), "generic.ppd"),
                        (("PDF",), "Generic-PDF_Printer-PDF.ppd"),
                        (("PCL", "PCL5", "PCL5E", "PCLXL", "PCL6"), "generpcl.ppd")):
        if languages & set(wanted):
            for line in listed.splitlines():
                if line.split() and line.split()[0].endswith(ppd):
                    return line.split()[0]
    return None


def queue_name(label, taken):
    base = re.sub(r"[^A-Za-z0-9_-]+", "_", label)[:40].strip("_") or "Imprimante"
    name, number = base, 2
    while name.lower() in taken:
        name, number = f"{base}_{number}", number + 1
    return name


def cups_ready(wait):
    end = time.monotonic() + wait
    while True:
        answer = run(["lpstat", "-r"], timeout=10)
        if answer is not None and answer.returncode == 0 and "not running" not in answer.stdout:
            return True
        if time.monotonic() >= end:
            return False
        time.sleep(1)


def main(argv):
    wait = 60 if "--boot" in argv else 30
    if "--now" not in argv:
        # L'imprimante vient d'être branchée : le backend usb la voit un peu après.
        time.sleep(2)
    if not cups_ready(wait):
        log("CUPS ne répond pas : imprimante USB non configurée")
        return 1
    found = run(["lpinfo", "-l", "-v", "--include-schemes", "usb"], timeout=60)
    if found is None or found.returncode:
        found = run(["lpinfo", "-l", "-v"], timeout=60)
    if found is None or found.returncode:
        log("lpinfo refusé : " + ((found.stderr or "").strip()[-200:] if found else "introuvable"))
        return 1
    queues = run(["lpstat", "-v"], timeout=10)
    existing = queued_uris(queues.stdout if queues and not queues.returncode else "")
    names = run(["lpstat", "-p"], timeout=10)
    taken = {line.split()[1].lower() for line in (names.stdout.splitlines() if names and not names.returncode else ())
             if line.startswith("printer ") and len(line.split()) > 1}
    created = 0
    for uri, label, device_id in usb_devices(found.stdout):
        if uri in existing:
            continue
        driver = driver_for(device_id)
        if driver is None:
            log(f"aucun pilote installé pour « {label} » ({uri}) : file non créée")
            continue
        name = queue_name(label, taken)
        answer = run(["lpadmin", "-p", name, "-E", "-v", uri, "-m", driver, "-D", label[:127]], timeout=60)
        if answer is None or answer.returncode:
            log(f"lpadmin refusé pour « {label} » : " + ((answer.stderr or "").strip()[-200:] if answer else ""))
            continue
        taken.add(name.lower())
        created += 1
        log(f"imprimante USB ajoutée : {name} ({driver})")
        default = run(["lpstat", "-d"], timeout=10)
        has_default = default is not None and default.returncode == 0 and "destination:" in default.stdout
        if len(taken) == 1 and not has_default:
            run(["lpadmin", "-d", name], timeout=30)
            log(f"{name} devient l'imprimante par défaut")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
