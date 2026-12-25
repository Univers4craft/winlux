#!/usr/bin/python3
"""Persist appearance choices and apply them to GTK, Openbox and XFCE.

    winlux-personalize theme|accent|wallpaper|panel-size|start-icon VALEUR
    winlux-personalize taskbar-style classic|floating   barre des tâches (#703)
    winlux-personalize search box|icon|hidden           recherche de la barre
    winlux-personalize reset default
    winlux-personalize export FICHIER.wlxtheme   thème complet en un fichier
    winlux-personalize import FICHIER.wlxtheme   applique un thème partagé

Un thème Winlux (.wlxtheme) est une archive zip : theme.json (mode de couleur,
couleur d'accent, taille de la barre, sons système) et l'image du fond.
"""
import json
import configparser
from pathlib import Path
import re
import shutil
import subprocess
import sys
import xml.etree.ElementTree as ET
import os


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
    return code if code in ("fr", "en", "es", "de") else "fr"


_LANG = _interface_lang()
_COL = {"en": 0, "es": 1, "de": 2}

# Texte français -> (anglais, espagnol, allemand).
_TR = {
    'Thème inconnu': ('Unknown theme', 'Tema desconocido', 'Unbekanntes Design'),
    'Couleur invalide': ('Invalid color', 'Color no válido', 'Ungültige Farbe'),
    'Image invalide': ('Invalid image', 'Imagen no válida', 'Ungültiges Bild'),
    'Format d’image non reconnu': ('Image format not recognized', 'Formato de imagen no reconocido', 'Bildformat nicht erkannt'),
    'Taille invalide': ('Invalid size', 'Tamaño no válido', 'Ungültige Größe'),
    'Réglage inconnu': ('Unknown setting', 'Ajuste desconocido', 'Unbekannte Einstellung'),
    'Image trop volumineuse': ('Image too large', 'Imagen demasiado grande', 'Bild zu groß'),
    'Le service de fond d’écran n’est pas initialisé': ('The wallpaper service is not initialized', 'El servicio de fondo de pantalla no está inicializado', 'Der Hintergrunddienst ist nicht initialisiert'),
    'Préférence appliquée.': ('Preference applied.', 'Preferencia aplicada.', 'Einstellung übernommen.'),
    'Fichier de thème invalide': ('Invalid theme file', 'Archivo de tema no válido', 'Ungültige Designdatei'),
    'Thème enregistré.': ('Theme saved.', 'Tema guardado.', 'Design gespeichert.'),
    'Thème appliqué.': ('Theme applied.', 'Tema aplicado.', 'Design übernommen.'),
    'usage : winlux-personalize theme|accent|wallpaper|panel-size VALEUR': ('usage: winlux-personalize theme|accent|wallpaper|panel-size VALUE', 'uso: winlux-personalize theme|accent|wallpaper|panel-size VALOR', 'Verwendung: winlux-personalize theme|accent|wallpaper|panel-size WERT'),
}


def _t(text):
    """Texte dans la langue de l'interface (le français sert de clé)."""
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


HOME=Path.home()
PREF=HOME/".config/winlux/appearance.json"

def text_on(color):
    """Texte noir ou blanc, celui qui se lit le mieux sur cette couleur (WCAG)."""
    def channel(value):
        value/=255
        return value/12.92 if value<=0.03928 else ((value+0.055)/1.055)**2.4
    r,g,b=(int(color[i:i+2],16) for i in (1,3,5))
    lum=0.2126*channel(r)+0.7152*channel(g)+0.0722*channel(b)
    return "#000000" if (lum+0.05)/0.05>=1.05/(lum+0.05) else "#ffffff"

def palette(dark):
    """(fond, texte, surface) des fenêtres et de la barre de titre."""
    return ("#181b24","#ecedf5","#242a38") if dark else ("#f3f5fa","#202430","#ffffff")

# Pictogrammes des boutons Réduire, Agrandir et Fermer en mode clair (#103) : ceux
# du thème sont prévus pour une barre de titre sombre (#e5d7f3 sur blanc : 1,3:1).
TITLE_BUTTONS_LIGHT={"window.active.button.unpressed.image.color":"#202430",
                     "window.inactive.button.unpressed.image.color":"#6b6676",
                     "window.active.button.disabled.image.color":"#a8a2b2",
                     "window.inactive.button.disabled.image.color":"#c4bfcc"}

def openbox_themerc(source,dark,accent):
    """Thème openbox du compte (Winlux-user) : couleurs du mode et de l'accent.
    Poignée basse (redimensionnement) et coins de la couleur de la barre de
    titre : un trait sombre restait sous les fenêtres en mode clair (#881)."""
    bg,fg,surface=palette(dark)
    replacements={"window.active.title.bg.color":surface,"window.active.client.color":surface,
                  "window.active.border.color":accent,"window.active.label.text.color":fg,
                  "window.inactive.title.bg.color":bg,"window.inactive.label.text.color":fg,
                  "window.inactive.client.color":bg,
                  "window.inactive.border.color":"#343b4b" if dark else "#c9cdd8",
                  "window.active.handle.bg.color":surface,"window.active.grip.bg.color":surface,
                  "window.inactive.handle.bg.color":bg,"window.inactive.grip.bg.color":bg}
    if not dark: replacements.update(TITLE_BUTTONS_LIGHT)
    lines=[]
    for line in source.splitlines():
        key=line.split(":",1)[0]
        lines.append(f"{key}: {replacements[key]}" if key in replacements else line)
    return "\n".join(lines)+"\n"

TASKBAR=HOME/".config/winlux/taskbar.conf"
TASKBAR_STYLES=("classic","floating","statusbar")
SWITCHES=("off","on")  # AUTOHIDE (barre masquée) et LABELS (noms des fenêtres)
SEARCH_MODES=("box","icon","hidden")
TASKBAR_POSITIONS=("bottom","top","left","right")
# Barre verticale (#110) : largeur fixe, où l'heure et la date tiennent en
# entier ; la taille choisie règle alors celle des icônes.
VERTICAL_WIDTH=76
VERTICAL_ICONS={"32":24,"40":28,"48":32,"56":36,"64":40}
FLOAT_RADIUS=10  # coins des capsules de la barre flottante : rayon visible, en cercle, à toutes les tailles
FLOAT_MARGIN=(3,8,6)  # vide transparent autour de chaque capsule : haut, côtés, bas (px)

def taskbar_preferences():
    """STYLE (classic|floating|statusbar), SEARCH (box|icon|hidden), POSITION
    (bottom|top|left|right, #110), AUTOHIDE et LABELS (off|on) de la barre du
    compte. statusbar : barre d'état en haut et dock flottant en bas."""
    values={"STYLE":"classic","SEARCH":"box","POSITION":"bottom","AUTOHIDE":"off","LABELS":"off"}
    try:
        for line in TASKBAR.read_text(encoding="utf-8").splitlines():
            key,_,value=line.partition("=")
            if key=="STYLE" and value in TASKBAR_STYLES: values[key]=value
            if key=="SEARCH" and value in SEARCH_MODES: values[key]=value
            if key=="POSITION" and value in TASKBAR_POSITIONS: values[key]=value
            if key in ("AUTOHIDE","LABELS") and value in SWITCHES: values[key]=value
    except (OSError,UnicodeDecodeError): pass
    return values

TASKBAR_KEYS=("STYLE","SEARCH","POSITION","AUTOHIDE","LABELS")
TASKBAR_KINDS={"taskbar-style":"STYLE","search":"SEARCH","taskbar-position":"POSITION","taskbar-autohide":"AUTOHIDE","taskbar-labels":"LABELS"}

def save_taskbar_preferences(values):
    TASKBAR.parent.mkdir(parents=True,exist_ok=True)
    temp=TASKBAR.with_suffix(".tmp")
    # Les autres clés du fichier (ALIGN, écrit par winlux-control, #32) restent.
    try: others=[line for line in TASKBAR.read_text(encoding="utf-8").splitlines() if line.partition("=")[0] not in TASKBAR_KEYS and line]
    except (OSError,UnicodeDecodeError): others=[]
    temp.write_text("".join(f"{key}={values[key]}\n" for key in TASKBAR_KEYS)+"".join(line+"\n" for line in others),encoding="utf-8")
    temp.replace(TASKBAR)

def mix(color,other,amount):
    """color mélangée à other (0 = color, 1 = other)."""
    a=[int(color[i:i+2],16) for i in (1,3,5)];b=[int(other[i:i+2],16) for i in (1,3,5)]
    return "#"+"".join(f"{round(x+(y-x)*amount):02x}" for x,y in zip(a,b))

def panel_css(dark,accent,floating=False,position="bottom"):
    """Barre des tâches (#703) : suit le thème clair/sombre et l'accent.

    Dans le thème GTK du compte, rechargé par la barre dès que xsettings
    change de nom : le passage clair/sombre et le style flottant s'appliquent
    sans relancer xfce4-panel. Le bloc « Winlux panel » de ~/.config/gtk-3.0/
    gtk.css ne garde que la forme (priorité utilisateur, sans couleur).
    Repères sous les fenêtres : point gris = ouverte, trait d'accent = active."""
    if dark: bar,fg,hover,active,dot,line=("#1c1a26","#f3f0fa","rgba(255,255,255,0.08)","rgba(255,255,255,0.12)","#9a93ad","rgba(255,255,255,0.09)")
    else: bar,fg,hover,active,dot,line=("#f3f0f9","#1d1a24","rgba(0,0,0,0.05)","rgba(255,255,255,0.95)","#8c8698","rgba(0,0,0,0.10)")
    mark=mix(accent,"#ffffff",0.45) if dark else accent
    # Filet de séparation du côté du bureau (#110) : au-dessus d'une barre en
    # bas, dessous en haut, sur le bord intérieur d'une barre verticale.
    edge={"top":"bottom","left":"right","right":"left"}.get(position,"top")
    css=(f".xfce4-panel {{background-color:{bar}; background-image:none; color:{fg}; border-{edge}:1px solid {line};}} "
         f".xfce4-panel label, .xfce4-panel button, .xfce4-panel button label {{color:{fg}; text-shadow:none;}} "
         f".xfce4-panel box, .xfce4-panel button {{background-color:transparent;}} "
         f".xfce4-panel button:hover {{background-color:{hover};}} "
         f".xfce4-panel button:checked, .xfce4-panel button:active {{background-color:{active};}} "
         f".xfce4-panel .tasklist button {{background-image:linear-gradient({dot},{dot}); background-size:6px 3px; "
         f"background-position:50% 100%; background-repeat:no-repeat;}} "
         f".xfce4-panel .tasklist button:checked {{background-color:{active}; background-image:linear-gradient({mark},{mark}); background-size:16px 3px;}} "
         )
    if floating:
        # Barre flottante (#889, maquette 5-B) : deux capsules (barre et
        # panneau 2 en bas à droite), décollées du bord. La fenêtre de chaque
        # panneau garde toute sa hauteur (réservation d'écran intacte) ; une
        # bordure transparente (FLOAT_MARGIN) l'entoure et seul l'intérieur
        # est peint, arrondi sur les quatre coins. xfce4-panel 4.20 ne tient
        # pas compte de cette bordure : il peint sa fenêtre jusqu'à ses bords,
        # le rayon s'applique donc tel quel au bord de la capsule. Un rayon en
        # ellipse (16 px en largeur, 11 et 14 en hauteur) faisait une capsule
        # presque ronde en taille Petite et carrée en Grande (#81) : un seul
        # rayon, en cercle, garde les mêmes coins à toutes les tailles. picom rend le reste
        # transparent. Les greffons externes (genmon) ont leur propre fenêtre,
        # posée dans celle du panneau : un vide transparent y perce un trou
        # jusqu'au bureau. xfce4-panel 4.20 peint sa fenêtre jusqu'au bord de
        # l'écran ; un vide sous les seuls greffons externes crénelait le bas
        # de la capsule (#70). Leur fenêtre est donc peinte sur toute sa
        # hauteur, avec le trait du bas de la capsule. Les boutons gardent la
        # même marge (survol et repères dans la capsule).
        top,side,bottom=FLOAT_MARGIN
        # Capsule en haut de l'écran (#110) : le plus grand vide côté bureau.
        if position=="top": top,bottom=bottom,top
        css+=(f"#XfcePanelWindow.xfce4-panel {{background-color:{bar}; background-image:none; background-clip:padding-box; "
              f"border-style:solid; border-color:transparent; border-width:{top}px {side}px {bottom}px {side}px; "
              f"border-radius:{FLOAT_RADIUS}px; "
              f"box-shadow:inset 0 0 0 1px {line};}} "
              f"#XfcePanelWindowWrapper.xfce4-panel {{background-color:{bar}; background-image:none; background-clip:padding-box; "
              f"border:none; border-radius:0; box-shadow:inset 0 -1px 0 {line};}} "
              f".xfce4-panel button {{margin-top:{top}px; margin-bottom:{bottom}px;}} ")
    else:
        css+="#XfcePanelWindowWrapper.xfce4-panel {border:none;} "
    return css

def appearance_css(dark,accent,floating=None):
    """gtk.css commun à toutes les applications GTK (priorité « utilisateur »)."""
    bg,fg,surface=palette(dark)
    # Barre verticale (#110) : toujours classique, sans capsule.
    taskbar=taskbar_preferences()
    if floating is None:
        floating=taskbar["STYLE"] in ("floating","statusbar") and taskbar["POSITION"] in ("bottom","top")
    # Pas de « window box » : les fenêtres qui ont leurs propres couleurs (UAC,
    # autorisations, signalement) gardaient des boîtes repeintes sous leur texte.
    on_accent=text_on(accent)
    return f"window, list, viewport {{background-color:{bg}; color:{fg};}} #sidebar, #sidebar list {{background-color:{surface}; color:{fg};}} #sidebar row:selected, #sidebar row:selected label, selection {{background-color:{accent}; color:{on_accent};}} button {{background:{surface}; color:{fg}; border-color:{accent};}} entry {{background:{surface}; color:{fg};}} .card {{background:{surface};color:{fg};}} "+panel_css(dark,accent,floating,taskbar["POSITION"])

THEMES=HOME/".local/share/themes"
MARKER="/* Winlux appearance */"
END_MARKER="/* End Winlux appearance */"

def write_gtk_theme(dark,css):
    """Thème GTK du compte : Adwaita (clair ou sombre) + couleurs et accent Winlux.

    Les couleurs vivaient dans ~/.config/gtk-3.0/gtk.css, que GTK ne relit
    jamais : les fenêtres ouvertes gardaient l'ancien thème. Un thème nommé,
    lui, est rechargé par toutes les fenêtres quand xsettings change de nom ;
    deux emplacements par mode font changer le nom à chaque réglage (accent)."""
    mode="dark" if dark else "light"
    try: current=configparser.ConfigParser(interpolation=None);current.read(HOME/".config/gtk-3.0/settings.ini");current=current.get("Settings","gtk-theme-name",fallback="")
    except (configparser.Error,OSError): current=""
    name=f"Winlux-{mode}-2" if current==f"Winlux-{mode}-1" else f"Winlux-{mode}-1"
    folder=THEMES/name/"gtk-3.0";folder.mkdir(parents=True,exist_ok=True)
    base="gtk-contained-dark.css" if dark else "gtk-contained.css"
    (folder/"gtk.css").write_text(f'@import url("resource:///org/gtk/libgtk/theme/Adwaita/{base}");\n'+MARKER+"\n"+css+"\n"+END_MARKER+"\n")
    # L'ancien bloc de ~/.config/gtk-3.0/gtk.css passerait au-dessus du thème.
    style=HOME/".config/gtk-3.0/gtk.css"
    if style.exists():
        old=style.read_text()
        cleaned=re.sub(r"\n?"+re.escape(MARKER)+r".*?"+re.escape(END_MARKER)+r"\n?","",old,flags=re.S)
        if cleaned!=old: style.write_text(cleaned)
    return name

COMPACT="/* Winlux compact panel */"
END_COMPACT="/* End Winlux compact panel */"

def compact_panel_css(size,path=None):
    """Barre « Petite » (32 px, #58) : sans les marges verticales des boutons.

    Le bloc « Winlux panel » de ~/.config/gtk-3.0/gtk.css donne 4 px de marge
    et 4 px de retrait en haut et en bas à chaque bouton : à 32 px, il restait
    16 px pour l'heure sur deux lignes et la cloche, et la date comme la
    pastille des notifications étaient coupées. En barre flottante, la capsule
    n'a que 23 px : les textes de la barre passent aussi à 8 points pour que
    l'heure et la date y tiennent. Bloc ajouté à la fin du même
    fichier (même priorité, déclaré après, il l'emporte) et retiré aux autres
    tailles. Renvoie True si le fichier a changé : GTK ne relit pas ce
    fichier, la barre doit être relancée."""
    path=path or HOME/".config/gtk-3.0/gtk.css"
    try: old=path.read_text(encoding="utf-8")
    except FileNotFoundError: old=""
    except (OSError,UnicodeDecodeError): return False
    new=re.sub(r"\n?"+re.escape(COMPACT)+r".*?"+re.escape(END_COMPACT)+r"\n?","\n",old,flags=re.S).rstrip("\n")
    if str(size)=="32":
        new+=("\n" if new else "")+COMPACT+"\n.xfce4-panel button { margin-top: 0; margin-bottom: 0; padding-top: 0; padding-bottom: 0; } .xfce4-panel label { font-size: 8pt; }\n"+END_COMPACT
    new=new+"\n" if new else ""
    if new==old: return False
    path.parent.mkdir(parents=True,exist_ok=True)
    temp=path.with_suffix(".css.tmp");temp.write_text(new,encoding="utf-8");temp.replace(path)
    return True

def sync_system_theme(dark):
    """/etc/winlux/preferences.conf (THEME, lu par le bureau Win32) suit le thème réel."""
    tool=shutil.which("winlux-control")
    if not tool or os.environ.get("WINLUX_PERSONALIZE_NO_SYSTEM"): return
    try: subprocess.run([tool,"theme-dark" if dark else "theme-light"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=10)
    except (OSError,subprocess.SubprocessError): pass

def apply(kind,value):
    try: state=json.loads(PREF.read_text())
    except (OSError,ValueError): state={"theme":"dark","accent":"#6a3df0"}
    if kind=="theme" and value not in ("dark","light"): raise ValueError(_t("Thème inconnu"))
    if kind=="accent" and not re.fullmatch(r"#[0-9a-fA-F]{6}",value): raise ValueError(_t("Couleur invalide"))
    if kind in ("wallpaper", "start-icon") and not (kind == "start-icon" and value == "default"):
        path=Path(value).resolve(strict=True)
        if not path.is_file(): raise ValueError(_t("Image invalide"))
        from gi.repository import GdkPixbuf
        if not GdkPixbuf.Pixbuf.get_file_info(str(path)): raise ValueError(_t("Format d’image non reconnu"))
        value=str(path)
    if kind=="panel-size" and value not in ("32","40","48","56","64"): raise ValueError(_t("Taille invalide"))
    if kind=="taskbar-style" and value not in TASKBAR_STYLES: raise ValueError(_t("Réglage inconnu"))
    if kind=="search" and value not in SEARCH_MODES: raise ValueError(_t("Réglage inconnu"))
    if kind=="taskbar-position" and value not in TASKBAR_POSITIONS: raise ValueError(_t("Réglage inconnu"))
    if kind in ("taskbar-autohide","taskbar-labels") and value not in SWITCHES: raise ValueError(_t("Réglage inconnu"))
    if kind not in ("theme","accent","wallpaper","panel-size","start-icon")+tuple(TASKBAR_KINDS): raise ValueError(_t("Réglage inconnu"))
    def query(channel,prop,value,typ):
        if channel=="xsettings":
            # Réglages XSETTINGS du compte : winlux-xsettings (xsettingsd).
            subprocess.run(["winlux-xsettings","set",prop,typ,value],check=True)
            return
        args=["xfconf-query","-c",channel,"-p",prop]
        exists=subprocess.run(args,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode==0
        subprocess.run(args+([] if exists else ["-n","-t",typ])+["-s",value],check=True)
    if kind=="start-icon":
        folder=HOME/".local/share/winlux/start"
        folder.mkdir(parents=True,exist_ok=True)
        icon="/usr/share/winlux/native/start.svg"
        if value != "default":
            image=Path(value)
            if image.stat().st_size > 20 * 1024 * 1024: raise ValueError(_t("Image trop volumineuse"))
            suffix=image.suffix.lower() if re.fullmatch(r"\.[a-z0-9]{1,8}", image.suffix.lower()) else ".img"
            icon=str(folder/("icon"+suffix))
            if image != Path(icon): shutil.copyfile(image,icon)
        launcher=folder/"winlux-start.desktop"
        launcher.write_text("[Desktop Entry]\nType=Application\nName=Démarrer\nExec=/usr/bin/winlux-start-menu\nIcon="+icon+"\nTerminal=false\n")
        subprocess.run(["xfconf-query","-c","xfce4-panel","-p","/plugins/plugin-1/items",
                        "-a","-t","string","-s",str(launcher)],check=True)
    elif kind=="wallpaper":
        props=subprocess.check_output(["xfconf-query","-c","xfce4-desktop","-l"],text=True).splitlines()
        targets=[p for p in props if p.endswith("/last-image")]
        if not targets: raise ValueError(_t("Le service de fond d’écran n’est pas initialisé"))
        for prop in targets: query("xfce4-desktop",prop,value,"string")
        # Fond Aurore animé (#3079) : repris en revenant à Aurore, arrêté
        # sur un autre fond ; rien n'est lancé s'il est désactivé.
        if shutil.which("winlux-fond-anime"):
            subprocess.run(["winlux-fond-anime","ensure"],stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=10,check=False)
    elif kind in TASKBAR_KINDS:
        # Barre des tâches (#703) : réglage du compte dans taskbar.conf, lu par
        # winlux-tray (recherche) et winlux-control align-* (ordre, séparateurs).
        values=taskbar_preferences()
        before=dict(values)
        values[TASKBAR_KINDS[kind]]=value
        save_taskbar_preferences(values)
        # Longueur, ancrage et second panneau de la barre flottante : posés
        # par winlux-control align-* ci-dessous, au même endroit que l'ordre.
        if kind in ("taskbar-style","taskbar-position","taskbar-autohide","taskbar-labels") or "hidden" in (before["SEARCH"],values["SEARCH"]):
            # Séparateurs extensibles et présence de la recherche : winlux-control
            # remet l'ordre en place (et relance la barre seulement s'il change).
            # Alignement du compte (#32), à défaut celui du système, remis
            # tel quel : WINLUX_ALIGN_RESTORE n'écrit pas le réglage système.
            align=""
            try:
                for line in TASKBAR.read_text(encoding="utf-8").splitlines():
                    if line.startswith("ALIGN=") and line[6:] in ("left","center"): align=line[6:]
            except (OSError,UnicodeDecodeError): pass
            try:
                for line in Path("/etc/winlux/preferences.conf").read_text().splitlines():
                    if not align and line.startswith("TASKBAR_ALIGN=") and line[14:] in ("left","center"): align=line[14:]
            except OSError: pass
            align=align or "left"
            try: subprocess.run(["winlux-control","align-"+align],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=30,
                                env=dict(os.environ,WINLUX_CONTROL_NO_STATUS="1",WINLUX_ALIGN_RESTORE="1"))
            except (OSError,subprocess.SubprocessError): pass
        if kind=="search":
            print(_t("Préférence appliquée."))
            return
    elif kind=="panel-size":
        if taskbar_preferences()["POSITION"] in ("bottom","top"):
            query("xfce4-panel","/panels/panel-1/size",value,"uint")
        else:
            # Barre verticale (#110) : largeur fixe, la taille va aux icônes.
            query("xfce4-panel","/panels/panel-1/icon-size",str(VERTICAL_ICONS[value]),"uint")
        # Barre flottante : le panneau 2 (état, heure) garde la même hauteur.
        try:
            panels=subprocess.run(["xfconf-query","-c","xfce4-panel","-p","/panels"],capture_output=True,text=True,timeout=5).stdout
            if "2" in [line.strip() for line in panels.splitlines()]: query("xfce4-panel","/panels/panel-2/size",value,"uint")
        except (OSError,subprocess.SubprocessError): pass
        if compact_panel_css(value):
            try: subprocess.Popen(["xfce4-panel","-r"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,start_new_session=True)
            except OSError: pass
        # Menu Windows + X posé juste au-dessus de la barre redimensionnée.
        try: subprocess.run(["winlux-run","place-menu","",value],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=15)
        except (OSError,subprocess.SubprocessError): pass
    state[kind]=value
    PREF.parent.mkdir(parents=True,exist_ok=True)
    temp=PREF.with_suffix(".tmp");temp.write_text(json.dumps(state));temp.replace(PREF)
    dark=state.get("theme","dark")=="dark"
    accent=state.get("accent","#6a3df0")
    theme=write_gtk_theme(dark,appearance_css(dark,accent))
    gtk_preferences=HOME/".config/gtk-3.0/settings.ini"
    gtk_config=configparser.ConfigParser(interpolation=None)
    gtk_config.optionxform=str
    gtk_config.read(gtk_preferences)
    if not gtk_config.has_section("Settings"):gtk_config.add_section("Settings")
    # Le mode sombre passe par le seul nom du thème, que xsettings transmet aux
    # fenêtres déjà ouvertes. La préférence sombre de settings.ini n'est lue
    # qu'au démarrage d'une application : à 1, les fenêtres ouvertes restaient
    # sombres après le passage au thème clair (mode Automatique compris).
    gtk_config.set("Settings","gtk-application-prefer-dark-theme","0")
    gtk_config.set("Settings","gtk-theme-name",theme)
    gtk_preferences.parent.mkdir(parents=True,exist_ok=True)
    with gtk_preferences.open("w") as stream:gtk_config.write(stream)
    query("xsettings","/Net/ThemeName",theme,"string")
    # Icônes Prisme claires ou sombres, sauf si l'utilisateur a choisi un autre thème.
    try: icons=(subprocess.run(["winlux-xsettings","get","/Net/IconThemeName"],capture_output=True,text=True).stdout or "").strip()
    except (OSError,subprocess.SubprocessError): icons=""
    if icons in ("","Winlux","Winlux-Sombre") and (Path(os.environ.get("WINLUX_ICON_ROOT","/usr/share/icons"))/"Winlux-Sombre").is_dir():
        query("xsettings","/Net/IconThemeName","Winlux-Sombre" if dark else "Winlux","string")
    sync_system_theme(dark)
    source=Path("/usr/share/themes/Winlux/openbox-3/themerc")
    if source.is_file():
        text=openbox_themerc(source.read_text(),dark,accent)
        target=HOME/".local/share/themes/Winlux-user/openbox-3/themerc"
        target.parent.mkdir(parents=True,exist_ok=True);target.write_text(text)
        rc=HOME/".config/openbox/rc.xml"
        if rc.exists():
            ns="http://openbox.org/3.4/rc";ET.register_namespace("",ns)
            tree=ET.parse(rc);name=tree.getroot().find(f"{{{ns}}}theme/{{{ns}}}name")
            if name is not None:
                name.text="Winlux-user";tree.write(rc,encoding="utf-8",xml_declaration=True)
                subprocess.run(["openbox","--reconfigure"],check=True)
    print(_t("Préférence appliquée."))

# ── Thèmes partageables (.wlxtheme) ─────────────────────────────────────────

THEME_FORMAT = "winlux-theme-1"
THEME_MAX = 25 * 1024 * 1024
SOUNDS_OFF = HOME / ".config/winlux/system-sounds-off"
WALL_SUFFIXES = (".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif")


def theme_settings(state, sounds):
    """Réglages d'un thème, validés (valeurs inconnues ignorées)."""
    out = {"format": THEME_FORMAT}
    if state.get("theme") in ("dark", "light"): out["theme"] = state["theme"]
    if re.fullmatch(r"#[0-9a-fA-F]{6}", str(state.get("accent", ""))): out["accent"] = state["accent"].lower()
    if str(state.get("panel-size", "")) in ("32", "40", "48", "56", "64"): out["panel-size"] = str(state["panel-size"])
    if isinstance(sounds, bool): out["sounds"] = sounds
    return out


def export_theme(state, target, sounds=True):
    import zipfile
    settings = theme_settings(state, sounds)
    settings["name"] = Path(target).stem[:64]
    wallpaper = Path(state.get("wallpaper") or "")
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as archive:
        if wallpaper.is_file() and wallpaper.suffix.lower() in WALL_SUFFIXES and wallpaper.stat().st_size <= THEME_MAX - 65536:
            settings["wallpaper"] = "wallpaper" + wallpaper.suffix.lower()
            archive.write(wallpaper, settings["wallpaper"])
        archive.writestr("theme.json", json.dumps(settings, ensure_ascii=False, indent=1))
    return settings


def read_theme(source):
    """(réglages, image du fond ou None, extension) d'un .wlxtheme ; ValueError s'il est invalide."""
    import zipfile
    try:
        archive = zipfile.ZipFile(source)
    except (OSError, zipfile.BadZipFile):
        raise ValueError(_t("Fichier de thème invalide"))
    with archive:
        members = {info.filename: info for info in archive.infolist()}
        if "theme.json" not in members or sum(i.file_size for i in members.values()) > THEME_MAX:
            raise ValueError(_t("Fichier de thème invalide"))
        if any(name != "theme.json" and not re.fullmatch(r"wallpaper\.[a-z]{3,4}", name) for name in members):
            raise ValueError(_t("Fichier de thème invalide"))
        try: raw = json.loads(archive.read("theme.json").decode("utf-8"))
        except (ValueError, UnicodeDecodeError): raise ValueError(_t("Fichier de thème invalide"))
        if not isinstance(raw, dict) or raw.get("format") != THEME_FORMAT:
            raise ValueError(_t("Fichier de thème invalide"))
        settings = theme_settings(raw, raw.get("sounds"))
        settings["name"] = re.sub(r"[^\w .-]", "", str(raw.get("name", "")))[:64].strip() or "theme"
        name = raw.get("wallpaper")
        if name in members and Path(name).suffix in WALL_SUFFIXES:
            return settings, archive.read(name), Path(name).suffix
    return settings, None, ""


def import_theme(source):
    settings, picture, suffix = read_theme(source)
    if picture:
        folder = HOME / ".local/share/winlux/themes" / settings["name"]
        folder.mkdir(parents=True, exist_ok=True)
        target = folder / ("wallpaper" + suffix)
        target.write_bytes(picture)
        apply("wallpaper", str(target))
    for kind in ("theme", "accent", "panel-size"):
        if kind in settings: apply(kind, settings[kind])
    if settings.get("sounds") is True:
        try: SOUNDS_OFF.unlink()
        except OSError: pass
    elif settings.get("sounds") is False:
        SOUNDS_OFF.parent.mkdir(parents=True, exist_ok=True)
        SOUNDS_OFF.touch()
    return settings


if __name__=="__main__":
    if len(sys.argv) == 3 and sys.argv[1] in ("export", "import"):
        try:
            if sys.argv[1] == "export":
                try: current = json.loads(PREF.read_text())
                except (OSError, ValueError): current = {"theme": "dark", "accent": "#6a3df0"}
                export_theme(current, sys.argv[2], not SOUNDS_OFF.exists())
                print(_t("Thème enregistré."))
            else:
                import_theme(sys.argv[2])
                print(_t("Thème appliqué."))
        except (OSError, ValueError, subprocess.SubprocessError) as error:
            print(str(error), file=sys.stderr)
            raise SystemExit(1)
        raise SystemExit(0)
    try:
        if len(sys.argv)!=3: raise ValueError(_t("usage : winlux-personalize theme|accent|wallpaper|panel-size VALEUR"))
        if sys.argv[1] == "reset" and sys.argv[2] == "default":
            for kind, value in (("taskbar-autohide", "off"), ("taskbar-labels", "off"), ("taskbar-position", "bottom"), ("taskbar-style", "classic"), ("search", "box"), ("theme", "dark"), ("accent", "#6a3df0"), ("panel-size", "40"),
                                ("start-icon", "default"), ("wallpaper", "/usr/share/winlux/wallpapers/winlux-prisme-aurore.png")):
                apply(kind, value)
        else: apply(sys.argv[1],sys.argv[2])
    except (OSError,ValueError,subprocess.SubprocessError) as error:
        print(str(error),file=sys.stderr);raise SystemExit(1)
