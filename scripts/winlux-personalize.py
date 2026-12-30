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
    return code if code in ("fr", "en", "es", "de") else ("en" if code.isalpha() and code not in ("c", "po") else "fr")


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
                  "window.inactive.handle.bg.color":bg,"window.inactive.grip.bg.color":bg,
                  # Alt+Tab (Forgejo #797) : fond et texte du thème, sélection à l'accent.
                  "osd.bg.color":surface,"osd.label.text.color":fg,"osd.active.label.text.color":fg,
                  "osd.hilight.bg.color":accent,"osd.unhilight.bg.color":surface,
                  "osd.inactive.label.text.color":"#b6adbd" if dark else "#6b6676",
                  "osd.border.color":"#48536b" if dark else "#c9c2d6"}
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

def appearance_css(dark,accent,floating=None):
    """gtk.css commun à toutes les applications GTK (priorité « utilisateur »)."""
    # La barre de Winlux (#799) a ses propres couleurs : plus de règles
    # .xfce4-panel ici (#1152). floating est gardé pour les appels existants.
    bg,fg,surface=palette(dark)
    # Pas de « window box » : les fenêtres qui ont leurs propres couleurs (UAC,
    # autorisations, signalement) gardaient des boîtes repeintes sous leur texte.
    on_accent=text_on(accent)
    return f"window, list, viewport {{background-color:{bg}; color:{fg};}} #sidebar, #sidebar list {{background-color:{surface}; color:{fg};}} #sidebar row:selected, #sidebar row:selected label, selection {{background-color:{accent}; color:{on_accent};}} button {{background:{surface}; color:{fg}; border-color:{accent};}} entry {{background:{surface}; color:{fg};}} .card {{background:{surface};color:{fg};}} "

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

def sync_system_theme(dark):
    """/etc/winlux/preferences.conf (THEME, lu par le bureau Win32) suit le thème réel."""
    tool=shutil.which("winlux-control")
    if not tool or os.environ.get("WINLUX_PERSONALIZE_NO_SYSTEM"): return
    try: subprocess.run([tool,"theme-dark" if dark else "theme-light"],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=10)
    except (OSError,subprocess.SubprocessError): pass

# Ajustement du fond (#1292), lu par winlux-desktop-shell : « fill » remplit
# l'écran en coupant ce qui dépasse, « fit » montre toute l'image, « stretch »
# la déforme à la taille de l'écran, « tile » la répète, « center » la pose
# à sa taille au milieu.
WALLPAPER_FITS=("fill","fit","stretch","tile","center")

def read_wallpapers(path):
    try: stored=json.loads(path.read_text(encoding="utf-8"))
    except (OSError,ValueError): return {}
    return stored if isinstance(stored,dict) else {}

def set_wallpaper_fit(value):
    """Ajustement du fond : seule la clé « fit » de wallpaper.json change."""
    if value not in WALLPAPER_FITS: raise ValueError(_t("Réglage inconnu"))
    wallpapers=HOME/".config/winlux/wallpaper.json"
    stored=read_wallpapers(wallpapers)
    stored["fit"]=value
    wallpapers.parent.mkdir(parents=True,exist_ok=True)
    temporary=wallpapers.with_suffix(".tmp")
    temporary.write_text(json.dumps(stored,ensure_ascii=False))
    temporary.replace(wallpapers)
    print(_t("Préférence appliquée."))

def set_wallpaper_color(value):
    """Fond de couleur unie (#1293) : « color » de wallpaper.json, lu par le
    bureau de Winlux et l'écran de verrouillage. « none » revient à l'image,
    restée sous « default »."""
    if value!="none" and not re.fullmatch(r"#[0-9a-fA-F]{6}",value): raise ValueError(_t("Couleur invalide"))
    wallpapers=HOME/".config/winlux/wallpaper.json"
    stored=read_wallpapers(wallpapers)
    if value=="none": stored.pop("color",None)
    else: stored["color"]=value.lower()
    wallpapers.parent.mkdir(parents=True,exist_ok=True)
    temporary=wallpapers.with_suffix(".tmp")
    temporary.write_text(json.dumps(stored,ensure_ascii=False))
    temporary.replace(wallpapers)
    # Le fond animé Aurore n'a rien à faire sous une couleur unie.
    if shutil.which("winlux-fond-anime"):
        subprocess.run(["winlux-fond-anime","ensure"],stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=10,check=False)
    print(_t("Préférence appliquée."))

def set_output_wallpaper(output,value):
    """Fond d'un seul écran (#1297) : outputs[sortie] de wallpaper.json, lu
    par le bureau de Winlux avant le fond commun « default »."""
    if not re.fullmatch(r"[A-Za-z0-9._-]{1,32}",output): raise ValueError(_t("Réglage inconnu"))
    path=Path(value).resolve(strict=True)
    if not path.is_file(): raise ValueError(_t("Image invalide"))
    from gi.repository import GdkPixbuf
    if not GdkPixbuf.Pixbuf.get_file_info(str(path))[0]: raise ValueError(_t("Format d’image non reconnu"))
    wallpapers=HOME/".config/winlux/wallpaper.json"
    stored=read_wallpapers(wallpapers)
    outputs=stored.get("outputs") if isinstance(stored.get("outputs"),dict) else {}
    outputs[output]=str(path)
    stored["outputs"]=outputs
    stored.pop("color",None)  # une image choisie remplace la couleur unie
    wallpapers.parent.mkdir(parents=True,exist_ok=True)
    temporary=wallpapers.with_suffix(".tmp")
    temporary.write_text(json.dumps(stored,ensure_ascii=False))
    temporary.replace(wallpapers)
    if shutil.which("winlux-fond-anime"):
        subprocess.run(["winlux-fond-anime","ensure"],stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,timeout=10,check=False)
    print(_t("Préférence appliquée."))

# ── Couleur d'accentuation tirée du fond (#1295) ────────────────────────────

def dominant_color(pixels):
    """Couleur dominante d'une suite de (r, g, b) : les teintes vives comptent
    plus, le gris, le presque noir et le presque blanc ne comptent pas.
    None s'il n'y a aucune couleur franche."""
    buckets={}
    for r,g,b in pixels:
        high,low=max(r,g,b),min(r,g,b)
        if high<40 or low>225: continue
        saturation=(high-low)/high
        if saturation<0.2: continue
        entry=buckets.setdefault((r>>5,g>>5,b>>5),[0.0,0,0,0,0])
        entry[0]+=saturation;entry[1]+=r;entry[2]+=g;entry[3]+=b;entry[4]+=1
    if not buckets: return None
    _weight,r,g,b,count=max(buckets.values(),key=lambda e:e[0])
    return "#%02x%02x%02x"%(round(r/count),round(g/count),round(b/count))

def usable_accent(color):
    """Accent lisible : ni trop sombre ni trop pâle, assez saturé."""
    import colorsys
    r,g,b=(int(color[i:i+2],16)/255 for i in (1,3,5))
    h,sat,v=colorsys.rgb_to_hsv(r,g,b)
    r,g,b=colorsys.hsv_to_rgb(h,max(sat,0.45),min(max(v,0.55),0.9))
    return "#%02x%02x%02x"%(round(r*255),round(g*255),round(b*255))

def accent_from_picture(path):
    """Accent d'une image (réduite à 48 × 27 pour le calcul), ou None."""
    try:
        import gi
        gi.require_version("GdkPixbuf","2.0")
        from gi.repository import GdkPixbuf
        image=GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path),48,27,False)
    except Exception: return None
    data,stride,channels=image.get_pixels(),image.get_rowstride(),image.get_n_channels()
    pixels=[]
    for y in range(image.get_height()):
        for x in range(image.get_width()):
            o=y*stride+x*channels
            if channels==4 and data[o+3]<128: continue
            pixels.append((data[o],data[o+1],data[o+2]))
    color=dominant_color(pixels)
    return usable_accent(color) if color else None

def current_wallpaper():
    try: value=json.loads((HOME/".config/winlux/wallpaper.json").read_text(encoding="utf-8")).get("default")
    except (OSError,ValueError,AttributeError): return None
    return value if isinstance(value,str) and Path(value).is_file() else None

def set_accent_auto(value):
    """accent-auto on|off|refresh : l'accent suit le fond (diaporama compris)."""
    if value not in ("on","off","refresh"): raise ValueError(_t("Réglage inconnu"))
    try: state=json.loads(PREF.read_text())
    except (OSError,ValueError): state={}
    if value=="refresh":
        if state.get("accent-auto")!="on": return
        picture=current_wallpaper()
        color=accent_from_picture(picture) if picture else None
        if color and color!=state.get("accent"): apply("accent",color,auto=True)
        return
    if value=="off":
        apply("accent-auto","off")
        return
    picture=current_wallpaper()
    color=(accent_from_picture(picture) if picture else None) or state.get("accent") or "#6a3df0"
    apply("accent",color,auto=True)

def apply(kind,value,auto=False):
    try: state=json.loads(PREF.read_text())
    except (OSError,ValueError): state={"theme":"dark","accent":"#6a3df0"}
    # Un accent choisi à la main arrête l'accent automatique (#1295).
    if kind=="accent": state["accent-auto"]="on" if auto else "off"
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
    if kind in ("accent-surfaces","accent-auto") and value not in SWITCHES: raise ValueError(_t("Réglage inconnu"))
    if kind not in ("theme","accent","wallpaper","panel-size","start-icon","accent-surfaces","accent-auto")+tuple(TASKBAR_KINDS): raise ValueError(_t("Réglage inconnu"))
    def query(channel,prop,value,typ):
        if channel=="xsettings":
            # Réglages XSETTINGS du compte : winlux-xsettings (xsettingsd).
            subprocess.run(["winlux-xsettings","set",prop,typ,value],check=True)
            return
        raise ValueError(_t("Réglage inconnu"))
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
        # La barre de Winlux (#799) relit ce lanceur d'elle-même.
    elif kind=="wallpaper":
        # Fond de tous les écrans (#799) : wallpaper.json, lu par le bureau
        # de Winlux (rechargé dès que le fichier change) et par le fond animé.
        if not Path(value).is_file(): raise ValueError(_t("Image introuvable"))
        wallpapers=HOME/".config/winlux/wallpaper.json"
        wallpapers.parent.mkdir(parents=True,exist_ok=True)
        temporary=wallpapers.with_suffix(".tmp")
        stored={"default":str(Path(value).resolve()),"outputs":{}}
        # L'ajustement choisi (#1292) reste en place quand l'image change.
        fit=read_wallpapers(wallpapers).get("fit")
        if fit in WALLPAPER_FITS: stored["fit"]=fit
        temporary.write_text(json.dumps(stored,ensure_ascii=False))
        temporary.replace(wallpapers)
        # Accent automatique (#1295) : il suit le nouveau fond.
        if state.get("accent-auto")=="on":
            state["accent"]=accent_from_picture(value) or state.get("accent","#6a3df0")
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
        # La barre de Winlux (#799) lit panel-size dans appearance.json,
        # écrit plus bas, et suit le fichier.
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
    if len(sys.argv)==4 and sys.argv[1]=="wallpaper-output":
        try: set_output_wallpaper(sys.argv[2],sys.argv[3])
        except (OSError,ValueError,subprocess.SubprocessError) as error:
            print(str(error),file=sys.stderr);raise SystemExit(1)
        raise SystemExit(0)
    try:
        if len(sys.argv)!=3: raise ValueError(_t("usage : winlux-personalize theme|accent|wallpaper|panel-size VALEUR"))
        if sys.argv[1] == "reset" and sys.argv[2] == "default":
            for kind, value in (("taskbar-autohide", "off"), ("taskbar-labels", "off"), ("taskbar-position", "bottom"), ("taskbar-style", "classic"), ("search", "box"), ("theme", "dark"), ("accent", "#6a3df0"), ("panel-size", "40"),
                                ("start-icon", "default"), ("wallpaper", "/usr/share/winlux/wallpapers/winlux-prisme-aurore.png")):
                apply(kind, value)
        elif sys.argv[1] == "wallpaper-fit": set_wallpaper_fit(sys.argv[2])
        elif sys.argv[1] == "wallpaper-color": set_wallpaper_color(sys.argv[2])
        elif sys.argv[1] == "accent-auto": set_accent_auto(sys.argv[2])
        else: apply(sys.argv[1],sys.argv[2])
    except (OSError,ValueError,subprocess.SubprocessError) as error:
        print(str(error),file=sys.stderr);raise SystemExit(1)
