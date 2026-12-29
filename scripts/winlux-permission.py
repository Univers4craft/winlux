#!/usr/bin/python3
"""Autorisations des applications Windows (.exe).

Usage :
  winlux-permission ask CAPACITÉ NOM CHEMIN_EXE   fenêtre « Autoriser … ? »
        code de sortie 0 : autorisé, 1 : refusé, 2 : fermée sans réponse
  winlux-permission list                          décisions mémorisées (TSV)
  winlux-permission set CAPACITÉ allow|deny CHEMIN_EXE
  winlux-permission forget CHEMIN_EXE             tout redemander à cette appli

La fenêtre enregistre elle-même la réponse, se ferme seule si le programme
qui demande a quitté, et ne s'ouvre pas si la réponse est déjà connue.

Capacités : files, camera, microphone, screen, network, sandbox, input. Le runtime Winlux
(runtime/src/permissions.rs) pose la question et mémorise la réponse dans
~/.config/winlux/permissions.tsv (capacité<TAB>allow|deny<TAB>chemin).
"""
import os
import sys
from pathlib import Path


# ── Langue de l'interface (Paramètres > Langue) : fr, en, es ou de ──────────

def _interface_lang():
    code = os.environ.get("WINLUX_LANG", "")
    if not code:
        try:
            with open("/etc/winlux/locale.conf", encoding="utf-8") as conf:
                for line in conf:
                    if line.startswith("LANG="):
                        code = line[5:].strip()
        except OSError:
            pass
    code = (code or os.environ.get("LANG", "fr"))[:2].lower()
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


_LANG = _interface_lang()
_COL = {"en": 0, "es": 1, "de": 2}

# Texte français -> (anglais, espagnol, allemand).
_TR = {
    "Autoriser « {app} » à accéder à vos fichiers personnels ?": (
        "Allow “{app}” to access your personal files?",
        "¿Permitir que «{app}» acceda a sus archivos personales?",
        "Darf „{app}“ auf Ihre persönlichen Dateien zugreifen?"),
    "Autoriser « {app} » à utiliser votre caméra ?": (
        "Allow “{app}” to use your camera?",
        "¿Permitir que «{app}» use la cámara?",
        "Darf „{app}“ Ihre Kamera verwenden?"),
    "Autoriser « {app} » à utiliser votre micro ?": (
        "Allow “{app}” to use your microphone?",
        "¿Permitir que «{app}» use el micrófono?",
        "Darf „{app}“ Ihr Mikrofon verwenden?"),
    "Autoriser « {app} » à voir votre écran ?": (
        "Allow “{app}” to see your screen?",
        "¿Permitir que «{app}» vea su pantalla?",
        "Darf „{app}“ Ihren Bildschirm sehen?"),
    "Autoriser « {app} » à utiliser le réseau ?": (
        "Allow “{app}” to use the network?",
        "¿Permitir que «{app}» use la red?",
        "Darf „{app}“ das Netzwerk verwenden?"),
    "Documents, Images, Musique, Vidéos, Bureau et Téléchargements. L’application pourra les lire et les modifier.": (
        "Documents, Pictures, Music, Videos, Desktop and Downloads. The app will be able to read and change them.",
        "Documentos, Imágenes, Música, Vídeos, Escritorio y Descargas. La aplicación podrá leerlos y modificarlos.",
        "Dokumente, Bilder, Musik, Videos, Desktop und Downloads. Die App kann sie lesen und ändern."),
    "L’application pourra voir l’image de votre webcam tant qu’elle est ouverte.": (
        "The app will be able to see your webcam picture while it is open.",
        "La aplicación podrá ver la imagen de su cámara web mientras esté abierta.",
        "Die App kann das Bild Ihrer Webcam sehen, solange sie geöffnet ist."),
    "L’application pourra entendre ce que capte votre micro tant qu’elle est ouverte.": (
        "The app will be able to hear what your microphone picks up while it is open.",
        "La aplicación podrá oír lo que capta el micrófono mientras esté abierta.",
        "Die App kann hören, was Ihr Mikrofon aufnimmt, solange sie geöffnet ist."),
    "L’application pourra capturer tout ce qui s’affiche, y compris les fenêtres des autres programmes.": (
        "The app will be able to capture everything on screen, including other programs' windows.",
        "La aplicación podrá capturar todo lo que se muestra, incluidas las ventanas de otros programas.",
        "Die App kann alles erfassen, was angezeigt wird, auch die Fenster anderer Programme."),
    "L’application pourra se connecter à Internet et à votre réseau local.": (
        "The app will be able to connect to the Internet and your local network.",
        "La aplicación podrá conectarse a Internet y a su red local.",
        "Die App kann sich mit dem Internet und Ihrem lokalen Netzwerk verbinden."),
    "Lancer « {app} » sans son isolation ?": (
        "Start “{app}” without its isolation?",
        "¿Iniciar «{app}» sin su aislamiento?",
        "„{app}“ ohne seine Isolierung starten?"),
    "Cette application (Chromium ou Electron) ne démarre pas encore avec son bac à sable sous Winlux. Sans lui, elle démarre, mais une page web piégée qu’elle afficherait aurait plus de prise sur vos fichiers.": (
        "This app (Chromium or Electron) cannot start with its sandbox on Winlux yet. Without it, the app starts, but a booby-trapped web page it displays would have more hold over your files.",
        "Esta aplicación (Chromium o Electron) aún no puede iniciarse con su entorno aislado en Winlux. Sin él, la aplicación se inicia, pero una página web trampa que muestre tendría más acceso a sus archivos.",
        "Diese App (Chromium oder Electron) kann unter Winlux noch nicht mit ihrer Sandbox starten. Ohne sie startet die App, aber eine präparierte Webseite, die sie anzeigt, hätte mehr Zugriff auf Ihre Dateien."),
    "Autoriser « {app} » à taper au clavier et à piloter la souris à votre place ?": (
        "Allow “{app}” to type and control the mouse for you?",
        "¿Permitir que «{app}» escriba y controle el ratón por usted?",
        "Darf „{app}“ für Sie tippen und die Maus steuern?"),
    "L’application pourra appuyer sur des touches, écrire du texte et cliquer dans les autres fenêtres, comme si vous le faisiez (macros d’un clavier ou d’une souris, par exemple). Rien n’est tapé tant que l’écran est verrouillé.": (
        "The app will be able to press keys, type text and click in other windows as if you were doing it (keyboard or mouse macros, for example). Nothing is typed while the screen is locked.",
        "La aplicación podrá pulsar teclas, escribir texto y hacer clic en otras ventanas como si lo hiciera usted (macros de un teclado o un ratón, por ejemplo). No se escribe nada mientras la pantalla esté bloqueada.",
        "Die App kann Tasten drücken, Text eingeben und in andere Fenster klicken, als ob Sie es täten (zum Beispiel Tastatur- oder Mausmakros). Solange der Bildschirm gesperrt ist, wird nichts eingegeben."),
    "Autoriser": ("Allow", "Permitir", "Zulassen"),
    "Ne pas autoriser": ("Don't allow", "No permitir", "Nicht zulassen"),
    "Vous pourrez changer d’avis dans Paramètres > Confidentialité et sécurité.": (
        "You can change your mind in Settings > Privacy & security.",
        "Puede cambiar de opinión en Configuración > Privacidad y seguridad.",
        "Sie können dies unter Einstellungen > Datenschutz und Sicherheit ändern."),
    "Demande d’autorisation": ("Permission request", "Solicitud de permiso", "Berechtigungsanfrage"),
    "{app} attend votre réponse dans une fenêtre. {question} Sans réponse : refus pour cette fois dans {delai} s.": (
        "{app} is waiting for your answer in a window. {question} Without an answer: denied this time in {delai} s.",
        "{app} espera su respuesta en una ventana. {question} Sin respuesta: se deniega esta vez en {delai} s.",
        "{app} wartet in einem Fenster auf Ihre Antwort. {question} Ohne Antwort: diesmal abgelehnt in {delai} s."),
}


def _t(text):
    """Texte dans la langue de l'interface (le français sert de clé)."""
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


# ── Verrou des fenêtres de consentement (#1696) ─────────────────────────────
# Partagé avec la saisie simulée du runtime (runtime/src/dlls/saisie.rs) :
# la fenêtre le prend en exclusif avant de s'afficher et le garde jusqu'à sa
# fermeture. Un envoi SendInput en cours se termine d'abord ; aucun autre ne
# commence tant que la fenêtre est là. Seule la personne peut y répondre.

def consent_lock_path():
    if os.environ.get("WINLUX_CONSENT_LOCK"):
        return os.environ["WINLUX_CONSENT_LOCK"]
    display = os.environ.get("DISPLAY", "").rpartition(":")[2].split(".")[0]
    number = "".join(c for c in display if c.isdigit()) or "0"
    return f"/tmp/winlux-consent-{number}.lock"


def _lock_exclusive(path, timeout):
    """Descripteur verrouillé en exclusif, ou None (lien, autre compte,
    délai dépassé)."""
    import fcntl
    import stat
    import time
    # Jamais à travers un lien symbolique posé dans /tmp par un autre compte ;
    # la saisie simulée refuse elle-même tout envoi sans ces verrous.
    try:
        fd = os.open(path, os.O_RDONLY | os.O_CREAT | os.O_NOFOLLOW, 0o644)
    except OSError:
        return None
    info = os.fstat(fd)
    if not stat.S_ISREG(info.st_mode) or info.st_uid not in (os.getuid(), 0):
        os.close(fd)
        return None
    end = time.monotonic() + timeout
    while True:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return fd
        except OSError:
            if time.monotonic() >= end:
                os.close(fd)
                return None
            time.sleep(0.005)


def hold_consent_lock(timeout=10.0):
    """Verrous à garder ouverts jusqu'à la fermeture de la fenêtre (#1711).

    D'abord la porte : dès qu'elle est prise, aucune nouvelle saisie simulée
    ne démarre (elle n'y passe qu'un instant). Ensuite le verrou principal :
    on attend la fin des envois déjà commencés, un lot au plus. Si un verrou
    est impossible (fichier posé par un autre compte), la fenêtre s'affiche
    quand même : la saisie simulée refuse alors déjà tout."""
    path = consent_lock_path()
    gate = _lock_exclusive(os.path.splitext(path)[0] + ".porte", timeout)
    main = _lock_exclusive(path, timeout)
    return [fd for fd in (gate, main) if fd is not None]


CAPABILITIES = ("files", "camera", "microphone", "screen", "network", "sandbox", "input")
QUESTIONS = {
    "files": ("Autoriser « {app} » à accéder à vos fichiers personnels ?",
              "Documents, Images, Musique, Vidéos, Bureau et Téléchargements. L’application pourra les lire et les modifier.",
              "folder-documents"),
    "camera": ("Autoriser « {app} » à utiliser votre caméra ?",
               "L’application pourra voir l’image de votre webcam tant qu’elle est ouverte.", "camera-web"),
    "microphone": ("Autoriser « {app} » à utiliser votre micro ?",
                   "L’application pourra entendre ce que capte votre micro tant qu’elle est ouverte.",
                   "audio-input-microphone"),
    "screen": ("Autoriser « {app} » à voir votre écran ?",
               "L’application pourra capturer tout ce qui s’affiche, y compris les fenêtres des autres programmes.",
               "video-display"),
    "network": ("Autoriser « {app} » à utiliser le réseau ?",
                "L’application pourra se connecter à Internet et à votre réseau local.", "network-workgroup"),
    "sandbox": ("Lancer « {app} » sans son isolation ?",
                "Cette application (Chromium ou Electron) ne démarre pas encore avec son bac à sable sous Winlux. Sans lui, elle démarre, mais une page web piégée qu’elle afficherait aurait plus de prise sur vos fichiers.",
                "security-medium"),
    "input": ("Autoriser « {app} » à taper au clavier et à piloter la souris à votre place ?",
              "L’application pourra appuyer sur des touches, écrire du texte et cliquer dans les autres fenêtres, comme si vous le faisiez (macros d’un clavier ou d’une souris, par exemple). Rien n’est tapé tant que l’écran est verrouillé.",
              "input-keyboard"),
}
TIMEOUT_SECONDS = 120
WATCH_MILLISECONDS = 500


# ── Mémoire des choix (même format que le runtime) ──────────────────────────

def store_path():
    if os.environ.get("WINLUX_PERMISSIONS_FILE"):
        return Path(os.environ["WINLUX_PERMISSIONS_FILE"])
    config = os.environ.get("XDG_CONFIG_HOME") or str(Path.home() / ".config")
    return Path(config) / "winlux/permissions.tsv"


def load():
    """[(capacité, décision, chemin)] dans l'ordre du fichier, une ligne par paire."""
    entries = {}
    try:
        text = store_path().read_text(errors="replace")
    except OSError:
        return []
    for line in text.splitlines():
        parts = line.split("\t", 2)
        if len(parts) == 3 and parts[0] in CAPABILITIES and parts[1] in ("allow", "deny") and parts[2]:
            entries[(parts[0], parts[2])] = parts[1]
    return [(cap, decision, exe) for (cap, exe), decision in entries.items()]


def save(entries):
    path = store_path()
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + f".tmp.{os.getpid()}")
    tmp.write_text("".join(f"{cap}\t{decision}\t{exe}\n" for cap, decision, exe in entries))
    os.replace(tmp, path)


def set_decision(cap, decision, exe):
    if cap not in CAPABILITIES or decision not in ("allow", "deny") or not exe:
        raise ValueError("capacité, décision ou programme invalide")
    entries = [e for e in load() if not (e[0] == cap and e[2] == exe)]
    entries.append((cap, decision, exe))
    save(entries)


def forget(exe):
    save([e for e in load() if e[2] != exe])


def by_app():
    """{chemin: {capacité: décision}} trié par nom d'application."""
    apps = {}
    for cap, decision, exe in load():
        apps.setdefault(exe, {})[cap] = decision
    return dict(sorted(apps.items(), key=lambda item: Path(item[0]).name.casefold()))


def stored(cap, exe):
    """Décision déjà mémorisée pour ce programme, ou None."""
    for c, decision, path in load():
        if c == cap and path == exe:
            return decision
    return None


def remember_answer(cap, exe, code):
    """La fenêtre mémorise elle-même la réponse : elle reste acquise même si
    le programme qui a posé la question a quitté ou a été tué entre-temps."""
    if code in (0, 1):
        try:
            set_decision(cap, "allow" if code == 0 else "deny", exe)
        except (OSError, ValueError) as error:
            print(f"winlux-permission : {error}", file=sys.stderr)


def process_start(pid):
    """Date de démarrage du processus (champ 22 de /proc/PID/stat), ou None
    s'il n'existe plus : distingue un numéro de processus réutilisé."""
    try:
        with open(f"/proc/{pid}/stat", encoding="utf-8", errors="replace") as stat:
            fields = stat.read().rsplit(")", 1)[1].split()
    except (OSError, IndexError):
        return None
    # fields[0] est l'état (champ 3) ; un zombie a déjà quitté.
    if not fields or fields[0] in ("Z", "X"):
        return None
    return fields[19] if len(fields) > 19 else None


def requester():
    """(pid, démarrage) du programme qui pose la question : le parent direct,
    sauf WINLUX_PERMISSION_PARENT."""
    try:
        pid = int(os.environ.get("WINLUX_PERMISSION_PARENT") or os.getppid())
    except ValueError:
        pid = os.getppid()
    return pid, process_start(pid)


def watch(cap, exe, parent):
    """Code de sortie si la fenêtre doit se fermer seule, sinon None :
    réponse donnée entre-temps (autre fenêtre du même programme), ou
    programme demandeur terminé (plus personne n'attend la réponse)."""
    decision = stored(cap, exe)
    if decision is not None:
        return 0 if decision == "allow" else 1
    pid, start = parent
    if pid > 1 and start is not None and process_start(pid) != start:
        return 2
    return None


# ── Fenêtre de demande ──────────────────────────────────────────────────────

def notice(cap, name, stream=None):
    """Une ligne sur stderr quand la fenêtre s'ouvre : une commande lancée
    depuis un terminal (pip…) ne doit pas attendre en silence (#1592)."""
    stream = stream if stream is not None else sys.stderr
    if stream is None:
        return
    question = _t(QUESTIONS[cap][0]).format(app=name)
    line = _t("{app} attend votre réponse dans une fenêtre. {question} "
              "Sans réponse : refus pour cette fois dans {delai} s.").format(app=name, question=question,
                                                               delai=TIMEOUT_SECONDS)
    try:
        print(f"winlux : {line}", file=stream, flush=True)
    except (OSError, ValueError):
        pass


def ask(cap, name, exe):
    parent = requester()
    early = watch(cap, exe, parent)
    if early is not None:
        return early
    import gi
    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk, GLib, Gtk

    # Affichage injoignable : « impossible de demander » (code 2, refus pour
    # cette fois), jamais un plantage lu comme « Refuser » et mémorisé (#1038).
    if not Gtk.init_check(sys.argv)[0] or Gdk.Screen.get_default() is None:
        return 2
    question, detail, icon = QUESTIONS[cap]
    result = {"code": 2}
    css = Gtk.CssProvider()
    css.load_from_data(b"""
      window.winlux-consent { background: #202020; color: #f3f3f3; }
      /* The user gtk.css (light theme) must not repaint the inner boxes. */
      .winlux-consent box, .winlux-consent label { background-color: transparent; color: inherit; }
      .winlux-consent .consent-title { font-size: 19px; font-weight: 600; }
      .winlux-consent .consent-detail { color: #d0d0d0; font-size: 13px; }
      .winlux-consent .consent-path { color: #9a9a9a; font-size: 11px; }
      .winlux-consent .consent-footer { background: #2b2b2b; padding: 18px 24px; }
      .winlux-consent .consent-note { color: #a8a8a8; font-size: 11px; }
      /* The default button (accent) is the refusal (#1016): Enter and Escape choose it. */
      button.consent-default { background: #b19af9; color: #000; border: none; border-radius: 4px;
                               padding: 7px 22px; font-weight: 600; box-shadow: none; text-shadow: none; }
      button.consent-default:hover { background: #48b2e9; }
      button.consent-other { background: #3a3a3a; color: #f3f3f3; border: 1px solid #4a4a4a; border-radius: 4px;
                             padding: 7px 22px; box-shadow: none; text-shadow: none; }
      button.consent-other:hover { background: #454545; }
    """)
    Gtk.StyleContext.add_provider_for_screen(Gdk.Screen.get_default(), css, 900)
    window = Gtk.Window(title=_t("Demande d’autorisation"))
    window.get_style_context().add_class("winlux-consent")
    window.set_type_hint(Gdk.WindowTypeHint.DIALOG)
    window.set_keep_above(True)
    window.set_resizable(False)
    window.set_position(Gtk.WindowPosition.CENTER)
    window.set_default_size(460, -1)
    window.set_icon_name(icon)

    def finish(code, save=False):
        if result.get("done"):
            return
        result["done"] = True
        result["code"] = code
        if save:
            remember_answer(cap, exe, code)
        window.hide()
        Gtk.main_quit()

    def poll():
        code = watch(cap, exe, parent)
        if code is not None:
            finish(code)
            return False
        return True

    window.connect("delete-event", lambda *_: finish(2) or False)
    # Échap vaut un refus pour cette fois, comme fermer la fenêtre (#1016).
    window.connect("key-press-event",
                   lambda _w, ev: (finish(2) or True) if ev.keyval == Gdk.KEY_Escape else False)
    outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
    window.add(outer)
    body = Gtk.Box(spacing=16, margin=24)
    outer.pack_start(body, False, False, 0)
    image = Gtk.Image.new_from_icon_name(icon, Gtk.IconSize.DIALOG)
    image.set_valign(Gtk.Align.START)
    body.pack_start(image, False, False, 0)
    text = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
    body.pack_start(text, True, True, 0)
    for content, style in ((_t(question).format(app=name), "consent-title"), (_t(detail), "consent-detail"),
                           (exe, "consent-path")):
        label = Gtk.Label(label=content, xalign=0, wrap=True, max_width_chars=48)
        label.get_style_context().add_class(style)
        text.pack_start(label, False, False, 0)
    footer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
    footer.get_style_context().add_class("consent-footer")
    outer.pack_start(footer, False, False, 0)
    buttons = Gtk.Box(spacing=8, homogeneous=True)
    allow = Gtk.Button(label=_t("Autoriser"))
    allow.get_style_context().add_class("consent-other")
    allow.connect("clicked", lambda *_: finish(0, save=True))
    deny = Gtk.Button(label=_t("Ne pas autoriser"))
    deny.get_style_context().add_class("consent-default")
    deny.set_can_default(True)
    deny.connect("clicked", lambda *_: finish(1, save=True))
    buttons.pack_start(allow, True, True, 0)
    buttons.pack_start(deny, True, True, 0)
    footer.pack_start(buttons, False, False, 0)
    note = Gtk.Label(label=_t("Vous pourrez changer d’avis dans Paramètres > Confidentialité et sécurité."),
                     xalign=0, wrap=True)
    note.get_style_context().add_class("consent-note")
    footer.pack_start(note, False, False, 0)
    # Par prudence, Entrée ne vaut pas « Autoriser » : le focus va sur le refus.
    result["lock"] = hold_consent_lock()
    window.show_all()
    window.set_default(deny)
    deny.grab_focus()
    window.present()
    notice(cap, name)
    GLib.timeout_add_seconds(TIMEOUT_SECONDS, lambda: finish(2) or False)
    GLib.timeout_add(WATCH_MILLISECONDS, poll)
    Gtk.main()
    for fd in result.get("lock") or []:
        os.close(fd)
    return result["code"]


def main(argv):
    command = argv[1] if len(argv) > 1 else ""
    try:
        if command == "ask" and len(argv) == 5 and argv[2] in QUESTIONS:
            return ask(argv[2], argv[3], argv[4])
        if command == "list" and len(argv) == 2:
            for cap, decision, exe in load():
                print(f"{cap}\t{decision}\t{exe}")
            return 0
        if command == "set" and len(argv) == 5:
            set_decision(argv[2], argv[3], argv[4])
            return 0
        if command == "forget" and len(argv) == 3:
            forget(argv[2])
            return 0
    except (OSError, ValueError) as error:
        print(f"winlux-permission : {error}", file=sys.stderr)
        return 3
    print(__doc__.strip(), file=sys.stderr)
    return 3


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
