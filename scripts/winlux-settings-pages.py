#!/usr/bin/python3
"""Pages des Paramètres natifs branchées sur les vrais services du système.

Module chargé par winlux-settings (fenêtre GTK du bureau natif). Chaque page
agit sur ce qui tourne réellement dans la session : BlueZ, PipeWire (pactl),
APT (winlux-sysupdate), lecteurs réseau (winlux-drives), registre Windows,
xsettings (xfconf) et Openbox. Une page dont le matériel ou le service est
absent n'apparaît pas ; une section impossible sur cette machine est masquée.
"""
import configparser
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import xml.etree.ElementTree as ET
import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import Gdk, GdkPixbuf, Gio, GLib, Gtk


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
    'Options de connexion': ('Sign-in options', 'Opciones de inicio de sesión', 'Anmeldeoptionen'),
    'Code PIN': ('PIN', 'PIN', 'PIN'),
    'Ajoutez d’abord un mot de passe à votre compte : le code PIN et l’empreinte s’utilisent à sa place à la connexion.': ('Add a password to your account first: the PIN and fingerprint are used instead of it at sign-in.', 'Primero añada una contraseña a su cuenta: el PIN y la huella se usan en su lugar al iniciar sesión.', 'Fügen Sie Ihrem Konto zuerst ein Kennwort hinzu: PIN und Fingerabdruck ersetzen es bei der Anmeldung.'),
    'Bloqué après trop d’essais : il revient après votre prochaine connexion par mot de passe.': ('Blocked after too many attempts: it comes back after your next sign-in with your password.', 'Bloqueado tras demasiados intentos: vuelve tras su próximo inicio de sesión con contraseña.', 'Nach zu vielen Versuchen gesperrt: Sie ist nach Ihrer nächsten Anmeldung mit Kennwort wieder verfügbar.'),
    'Configuré : tapez-le à la place du mot de passe pour vous connecter ou déverrouiller.': ('Set up: type it instead of your password to sign in or unlock.', 'Configurado: escríbalo en lugar de la contraseña para iniciar sesión o desbloquear.', 'Eingerichtet: Geben Sie sie statt des Kennworts ein, um sich anzumelden oder zu entsperren.'),
    'Modifier le code PIN': ('Change PIN', 'Cambiar el PIN', 'PIN ändern'),
    'Un code chiffré, propre à ce PC, pour vous connecter plus vite. Votre mot de passe reste valable.': ('A number code that belongs to this PC, to sign in faster. Your password still works.', 'Un código numérico propio de este equipo para iniciar sesión más rápido. Su contraseña sigue siendo válida.', 'Ein Zahlencode nur für diesen PC, um sich schneller anzumelden. Ihr Kennwort bleibt gültig.'),
    'Configurer': ('Set up', 'Configurar', 'Einrichten'),
    'Un doigt enregistré.': ('One finger registered.', 'Un dedo registrado.', 'Ein Finger registriert.'),
    '{n} doigts enregistrés.': ('{n} fingers registered.', '{n} dedos registrados.', '{n} Finger registriert.'),
    'Posez-le sur le lecteur pour vous connecter ou déverrouiller.': ('Place it on the reader to sign in or unlock.', 'Póngalo en el lector para iniciar sesión o desbloquear.', 'Legen Sie ihn auf den Leser, um sich anzumelden oder zu entsperren.'),
    'Posez le doigt sur le lecteur pour vous connecter, sans rien taper.': ('Place your finger on the reader to sign in without typing anything.', 'Ponga el dedo en el lector para iniciar sesión sin escribir nada.', 'Legen Sie den Finger auf den Leser, um sich ohne Eingabe anzumelden.'),
    'Reconnaissance d’empreinte digitale': ('Fingerprint recognition', 'Reconocimiento de huella digital', 'Fingerabdruckerkennung'),
    'Ajouter un doigt': ('Add a finger', 'Añadir un dedo', 'Finger hinzufügen'),
    'Configurer un code PIN': ('Set up a PIN', 'Configurar un PIN', 'PIN einrichten'),
    'Mot de passe actuel': ('Current password', 'Contraseña actual', 'Aktuelles Kennwort'),
    'Nouveau code PIN': ('New PIN', 'Nuevo PIN', 'Neue PIN'),
    'Confirmer le code PIN': ('Confirm PIN', 'Confirmar el PIN', 'PIN bestätigen'),
    'De 4 à 32 chiffres. Évitez les chiffres répétés ou qui se suivent (1111, 1234).': ('4 to 32 digits. Avoid repeated or consecutive digits (1111, 1234).', 'De 4 a 32 dígitos. Evite dígitos repetidos o consecutivos (1111, 1234).', '4 bis 32 Ziffern. Vermeiden Sie wiederholte oder aufeinanderfolgende Ziffern (1111, 1234).'),
    'Supprimer le code PIN': ('Remove PIN', 'Quitar el PIN', 'PIN entfernen'),
    'Supprimer les empreintes': ('Remove fingerprints', 'Quitar las huellas', 'Fingerabdrücke entfernen'),
    'Confirmez votre mot de passe. Vous vous connecterez ensuite avec lui.': ('Confirm your password. You’ll sign in with it afterwards.', 'Confirme su contraseña. Después iniciará sesión con ella.', 'Bestätigen Sie Ihr Kennwort. Sie melden sich danach damit an.'),
    'Confirmez d’abord votre mot de passe.': ('Confirm your password first.', 'Confirme primero su contraseña.', 'Bestätigen Sie zuerst Ihr Kennwort.'),
    'Posez votre doigt sur le lecteur, puis levez-le. Recommencez jusqu’à ce que la barre soit pleine.': ('Place your finger on the reader, then lift it. Repeat until the bar is full.', 'Ponga el dedo en el lector y levántelo. Repita hasta que la barra esté llena.', 'Legen Sie den Finger auf den Leser und heben Sie ihn wieder an. Wiederholen Sie das, bis der Balken voll ist.'),
    'Encore une fois : posez puis levez le même doigt.': ('Once more: place and lift the same finger.', 'Otra vez: ponga y levante el mismo dedo.', 'Noch einmal: Denselben Finger auflegen und anheben.'),
    'Empreinte enregistrée. Posez ce doigt sur le lecteur pour vous connecter.': ('Fingerprint saved. Place this finger on the reader to sign in.', 'Huella guardada. Ponga este dedo en el lector para iniciar sesión.', 'Fingerabdruck gespeichert. Legen Sie diesen Finger auf den Leser, um sich anzumelden.'),
    'Fermer': ('Close', 'Cerrar', 'Schließen'),
    # Personnalisation : aperçu (#898)
    'Couleur unie': ('Solid color', 'Color sólido', 'Volltonfarbe'),
    # Comptes : carte d'en-tête (#898)
    'Compte local': ('Local account', 'Cuenta local', 'Lokales Konto'),
    'Paramètres associés': ('Related settings', 'Configuración relacionada', 'Verwandte Einstellungen'),
    'Sauvegarde': ('Backup', 'Copia de seguridad', 'Sicherung'),
    'Copier vos documents sur un disque ou un dossier partagé.': ('Copy your documents to a drive or a shared folder.', 'Copiar sus documentos en un disco o una carpeta compartida.', 'Ihre Dokumente auf ein Laufwerk oder in einen freigegebenen Ordner kopieren.'),
    # Réseau : carte de connexion et pages voisines (#898)
    'Ethernet': ('Ethernet', 'Ethernet', 'Ethernet'),
    'VPN': ('VPN', 'VPN', 'VPN'),
    'Lecteurs réseau': ('Network drives', 'Unidades de red', 'Netzlaufwerke'),
    'Partage et transfert': ('Sharing and transfer', 'Compartir y transferir', 'Freigabe und Übertragung'),
    'Point d’accès sans fil mobile': ('Mobile hotspot', 'Zona con cobertura inalámbrica móvil', 'Mobiler Hotspot'),
    'Renouveler la connexion': ('Renew connection', 'Renovar la conexión', 'Verbindung erneuern'),
    'adresse {address}': ('address {address}', 'dirección {address}', 'Adresse {address}'),
    'Aucune connexion. Branchez un câble réseau ou choisissez un réseau Wi-Fi.': ('No connection. Plug in a network cable or choose a Wi-Fi network.', 'Sin conexión. Conecte un cable de red o elija una red Wi-Fi.', 'Keine Verbindung. Schließen Sie ein Netzwerkkabel an oder wählen Sie ein WLAN.'),
    'Ajouter, connecter et déconnecter un VPN.': ('Add, connect and disconnect a VPN.', 'Agregar, conectar y desconectar una VPN.', 'VPN hinzufügen, verbinden und trennen.'),
    'Partager la connexion de ce PC en Wi-Fi.': ('Share this PC’s connection over Wi-Fi.', 'Compartir la conexión de este PC por Wi-Fi.', 'Die Verbindung dieses PCs per WLAN teilen.'),
    'Dossiers partagés d’autres PC, ouverts dans l’Explorateur.': ('Shared folders from other PCs, opened in Explorer.', 'Carpetas compartidas de otros PC, abiertas en el Explorador.', 'Freigegebene Ordner anderer PCs, im Explorer geöffnet.'),
    'Partager un dossier, envoyer des fichiers à un PC proche.': ('Share a folder, send files to a nearby PC.', 'Compartir una carpeta, enviar archivos a un PC cercano.', 'Einen Ordner freigeben, Dateien an einen PC in der Nähe senden.'),
    # Voix : dictée et sous-titres en direct (#662)
    'Voix': ('Speech', 'Voz', 'Sprache'),
    'La reconnaissance vocale tourne entièrement sur ce PC : aucun son n’est envoyé en ligne.': ('Speech recognition runs entirely on this PC: no audio is sent online.', 'El reconocimiento de voz funciona por completo en este PC: no se envía ningún audio en línea.', 'Die Spracherkennung läuft vollständig auf diesem PC: Es wird kein Ton online gesendet.'),
    'Standard (environ {size} Mo)': ('Standard (about {size} MB)', 'Estándar (unos {size} MB)', 'Standard (etwa {size} MB)'),
    'Précise, plus lente (environ {size} Mo)': ('Accurate, slower (about {size} MB)', 'Precisa, más lenta (unos {size} MB)', 'Genau, langsamer (etwa {size} MB)'),
    'Reconnaissance vocale installée': ('Speech recognition installed', 'Reconocimiento de voz instalado', 'Spracherkennung installiert'),
    'Passer au modèle précis': ('Switch to the accurate model', 'Cambiar al modelo preciso', 'Zum genauen Modell wechseln'),
    'Passer au modèle standard': ('Switch to the standard model', 'Cambiar al modelo estándar', 'Zum Standardmodell wechseln'),
    'Modèle de reconnaissance vocale': ('Speech recognition model', 'Modelo de reconocimiento de voz', 'Spracherkennungsmodell'),
    'Modèle Whisper libre, téléchargé une fois, empreinte vérifiée. Français, anglais, allemand, espagnol et d’autres langues.': ('Free Whisper model, downloaded once, fingerprint checked. French, English, German, Spanish and other languages.', 'Modelo Whisper libre, descargado una vez, huella verificada. Francés, inglés, alemán, español y otros idiomas.', 'Freies Whisper-Modell, einmal heruntergeladen, Prüfsumme kontrolliert. Französisch, Englisch, Deutsch, Spanisch und weitere Sprachen.'),
    'Détection automatique': ('Automatic detection', 'Detección automática', 'Automatische Erkennung'),
    'Dictée vocale': ('Voice typing', 'Dictado por voz', 'Spracheingabe'),
    'Windows + H dans une zone de texte : ce que vous dites y est tapé, ponctuation comprise. « À la ligne » passe à la ligne.': ('Windows + H in a text box: what you say is typed there, punctuation included. Say “new line” to start a new line.', 'Windows + H en un cuadro de texto: lo que dice se escribe allí, con la puntuación. Diga «nueva línea» para cambiar de línea.', 'Windows + H in einem Textfeld: Was Sie sagen, wird dort mit Satzzeichen geschrieben. „Neue Zeile“ beginnt eine neue Zeile.'),
    'Langue de la dictée': ('Voice typing language', 'Idioma del dictado', 'Sprache der Spracheingabe'),
    'Essayer la dictée': ('Try voice typing', 'Probar el dictado', 'Spracheingabe testen'),
    'Sous-titres en direct': ('Live captions', 'Subtítulos en directo', 'Liveuntertitel'),
    'Windows + Ctrl + L : une bande affiche le texte de ce qui sort des haut-parleurs.': ('Windows + Ctrl + L: a band shows the text of what comes out of the speakers.', 'Windows + Ctrl + L: una banda muestra el texto de lo que sale por los altavoces.', 'Windows + Strg + L: Ein Band zeigt den Text dessen, was aus den Lautsprechern kommt.'),
    'Langue des sous-titres': ('Caption language', 'Idioma de los subtítulos', 'Untertitelsprache'),
    'En bas de l’écran': ('Bottom of the screen', 'Parte inferior de la pantalla', 'Unten am Bildschirm'),
    'En haut de l’écran': ('Top of the screen', 'Parte superior de la pantalla', 'Oben am Bildschirm'),
    'Son sous-titré': ('Captioned audio', 'Audio subtitulado', 'Untertitelter Ton'),
    'Son du PC': ('PC audio', 'Audio del PC', 'PC-Ton'),
    'Son du PC et micro': ('PC audio and microphone', 'Audio del PC y micrófono', 'PC-Ton und Mikrofon'),
    # Appareils mobiles (Téléphone connecté)
    'Téléphone connecté': ('Connected phone', 'Teléfono conectado', 'Verbundenes Telefon'),
    'Notifications, SMS et fichiers de votre téléphone Android sur ce PC, avec l’application KDE Connect.': ('Your Android phone’s notifications, texts and files on this PC, with the KDE Connect app.', 'Notificaciones, SMS y archivos de su teléfono Android en este PC, con la aplicación KDE Connect.', 'Benachrichtigungen, SMS und Dateien Ihres Android-Telefons auf diesem PC, mit der App KDE Connect.'),
    'Autoriser la connexion de mes téléphones': ('Allow my phones to connect', 'Permitir que mis teléfonos se conecten', 'Verbindung meiner Telefone zulassen'),
    'Ports ouverts sur les réseaux privés seulement.': ('Ports opened on private networks only.', 'Puertos abiertos solo en redes privadas.', 'Ports nur in privaten Netzwerken geöffnet.'),
    'Ouvrir Téléphone connecté': ('Open Connected phone', 'Abrir Teléfono conectado', 'Verbundenes Telefon öffnen'),
    'Hors de portée': ('Not reachable', 'Fuera de alcance', 'Nicht erreichbar'),
    'Batterie {level} %': ('Battery {level}%', 'Batería {level} %', 'Akku {level} %'),
    'Notifications du téléphone': ('Phone notifications', 'Notificaciones del teléfono', 'Telefonbenachrichtigungen'),
    'Affichées sur ce PC, avec réponse rapide.': ('Shown on this PC, with quick reply.', 'Se muestran en este PC, con respuesta rápida.', 'Auf diesem PC angezeigt, mit Schnellantwort.'),
    'Messages (SMS) et contacts': ('Text messages (SMS) and contacts', 'Mensajes (SMS) y contactos', 'Nachrichten (SMS) und Kontakte'),
    'Lire et envoyer des SMS depuis ce PC.': ('Read and send texts from this PC.', 'Leer y enviar SMS desde este PC.', 'SMS auf diesem PC lesen und senden.'),
    'Recevoir des fichiers': ('Receive files', 'Recibir archivos', 'Dateien empfangen'),
    'Enregistrés dans Téléchargements.': ('Saved to Downloads.', 'Se guardan en Descargas.', 'In Downloads gespeichert.'),
    'Faire sonner': ('Ring', 'Hacer sonar', 'Klingeln lassen'),
    'Dissocier': ('Unpair', 'Desvincular', 'Entkoppeln'),
    "Luminosité et couleur": ("Brightness & color", "Brillo y color", "Helligkeit und Farbe"),
    "Luminosité": ("Brightness", "Brillo", "Helligkeit"),
    "Luminosité de l’écran, en pourcentage": ("Screen brightness, as a percentage", "Brillo de la pantalla, en porcentaje",
                                              "Bildschirmhelligkeit in Prozent"),
    "Écran réglé par son câble (DDC/CI).": ("Monitor adjusted through its cable (DDC/CI).",
                                            "Pantalla ajustada por su cable (DDC/CI).", "Bildschirm über das Kabel geregelt (DDC/CI)."),
    "Cet écran n’a pas de rétroéclairage pilotable : Winlux assombrit l’image.": (
        "This screen has no adjustable backlight: Winlux dims the picture instead.",
        "Esta pantalla no tiene retroiluminación ajustable: Winlux oscurece la imagen.",
        "Dieser Bildschirm hat keine regelbare Hintergrundbeleuchtung: Winlux dunkelt das Bild ab."),
    "Disposition": ("Arrangement", "Disposición", "Anordnung"),
    "Écran": ("Display", "Pantalla", "Bildschirm"),
    "Plusieurs écrans": ("Multiple displays", "Varias pantallas", "Mehrere Bildschirme"),
    "Étendre ces écrans": ("Extend these displays", "Extender estas pantallas", "Diese Anzeigen erweitern"),
    "Dupliquer ces écrans": ("Duplicate these displays", "Duplicar estas pantallas", "Diese Anzeigen duplizieren"),
    "Afficher seulement sur {name}": ("Show only on {name}", "Mostrar solo en {name}", "Nur auf {name} anzeigen"),
    "Écran principal": ("Main display", "Pantalla principal", "Hauptanzeige"),
    "écran intégré": ("built-in display", "pantalla integrada", "integrierte Anzeige"),
    # #197 : écrans nommés en clair, le connecteur en détail.
    "Écran {number}": ("Display {number}", "Pantalla {number}", "Bildschirm {number}"),
    "Connecteur {name}": ("Connector {name}", "Conector {name}", "Anschluss {name}"),
    "Définition de l’écran": ("Display resolution", "Resolución de pantalla", "Bildschirmauflösung"),
    "Mise à l’échelle et disposition": ("Scale & layout", "Escala y diseño", "Skalierung und Anordnung"),
    "Fréquence d’actualisation": ("Refresh rate", "Frecuencia de actualización", "Bildwiederholfrequenz"),
    "Plus elle est élevée, plus les mouvements sont fluides (jeux, défilement).": ("The higher it is, the smoother motion looks (games, scrolling).", "Cuanto más alta, más fluidos son los movimientos (juegos, desplazamiento).", "Je höher, desto flüssiger wirken Bewegungen (Spiele, Bildlauf)."),
    "La nouvelle échelle s’applique complètement à la prochaine ouverture de session.": ("The new scale fully applies at the next sign-in.", "La nueva escala se aplica por completo en el próximo inicio de sesión.", "Die neue Skalierung gilt vollständig ab der nächsten Anmeldung."),
    # Clavier tactile et souris avancée
    "Icône du clavier tactile": ("Touch keyboard icon", "Icono del teclado táctil", "Symbol der Bildschirmtastatur"),
    "Dans la barre des tâches. « Sans clavier physique » la montre quand aucun clavier n’est branché.": ("On the taskbar. “Without a physical keyboard” shows it when no keyboard is connected.", "En la barra de tareas. «Sin teclado físico» lo muestra cuando no hay ningún teclado conectado.", "In der Taskleiste. „Ohne physische Tastatur“ zeigt es, wenn keine Tastatur angeschlossen ist."),
    "Sans clavier physique": ("Without a physical keyboard", "Sin teclado físico", "Ohne physische Tastatur"),
    "Toujours": ("Always", "Siempre", "Immer"),
    "Ouvrir le clavier tactile": ("Open the touch keyboard", "Abrir el teclado táctil", "Bildschirmtastatur öffnen"),
    "Bouton principal de la souris": ("Primary mouse button", "Botón principal del mouse", "Primäre Maustaste"),
    "Gauche": ("Left", "Izquierdo", "Links"),
    "Droit": ("Right", "Derecho", "Rechts"),
    "Améliorer la précision du pointeur": ("Enhance pointer precision", "Mejorar la precisión del puntero", "Zeigerbeschleunigung verbessern"),
    "Le pointeur va plus loin quand la souris bouge vite.": ("The pointer travels further when the mouse moves fast.", "El puntero llega más lejos cuando el mouse se mueve rápido.", "Der Zeiger bewegt sich weiter, wenn die Maus schnell bewegt wird."),
    "Défilement": ("Scrolling", "Desplazamiento", "Bildlauf"),
    "Lignes à faire défiler à chaque cran de la molette": ("Lines to scroll at a time", "Líneas que se desplazan cada vez", "Zeilen pro Bildlauf"),
    "Programmes Windows ; 3 par défaut.": ("Windows programs; 3 by default.", "Programas de Windows; 3 de forma predeterminada.", "Windows-Programme; standardmäßig 3."),
    "Sens de défilement inversé": ("Reverse scrolling direction", "Invertir la dirección de desplazamiento", "Bildlaufrichtung umkehren"),
    "Tourner la molette vers le bas fait monter le contenu.": ("Turning the wheel down moves the content up.", "Girar la rueda hacia abajo sube el contenido.", "Das Mausrad nach unten drehen bewegt den Inhalt nach oben."),
    "Double-clic": ("Double-click", "Doble clic", "Doppelklick"),
    "Vitesse du double-clic": ("Double-click speed", "Velocidad del doble clic", "Doppelklickgeschwindigkeit"),
    "Plus lente à gauche, plus rapide à droite.": ("Slower to the left, faster to the right.", "Más lenta a la izquierda, más rápida a la derecha.", "Links langsamer, rechts schneller."),
    "Double-cliquez sur le dossier pour tester.": ("Double-click the folder to test.", "Haga doble clic en la carpeta para probar.", "Doppelklicken Sie zum Testen auf den Ordner."),
    "Zone de test": ("Test area", "Área de prueba", "Testbereich"),
    "Double-cliquez sur le dossier : il s’ouvre ou se ferme si la vitesse vous convient.": ("Double-click the folder: it opens or closes if the speed suits you.", "Haga doble clic en la carpeta: se abre o se cierra si la velocidad le conviene.", "Doppelklicken Sie auf den Ordner: Er öffnet oder schließt sich, wenn die Geschwindigkeit passt."),
    "Pointeur": ("Pointer", "Puntero", "Zeiger"),
    "Couleur du pointeur": ("Pointer colour", "Color del puntero", "Zeigerfarbe"),
    "Thème du système": ("System theme", "Tema del sistema", "Systemdesign"),
    "Blanc": ("White", "Blanco", "Weiß"),
    "Noir": ("Black", "Negro", "Schwarz"),
    "Vert vif": ("Lime", "Verde lima", "Hellgrün"),
    "Traînée du pointeur": ("Pointer trails", "Rastro del puntero", "Mausspur"),
    "Des copies du pointeur le suivent quand il bouge : il se repère mieux sur un grand écran.": ("Copies of the pointer follow it as it moves, so it is easier to find on a large screen.", "Copias del puntero lo siguen al moverse: se localiza mejor en una pantalla grande.", "Kopien des Zeigers folgen ihm beim Bewegen, so findet man ihn auf großen Bildschirmen leichter."),
    "Aucune": ("None", "Ninguno", "Keine"),
    "Courte": ("Short", "Corto", "Kurz"),
    "Longue": ("Long", "Largo", "Lang"),
    'Comptes': ('Accounts', 'Cuentas', 'Konten'),
    'Votre compte': ('Your account', 'Su cuenta', 'Ihr Konto'),
    'Autres utilisateurs': ('Other users', 'Otros usuarios', 'Andere Benutzer'),
    'Administrateur': ('Administrator', 'Administrador', 'Administrator'),
    'Standard': ('Standard user', 'Estándar', 'Standardbenutzer'),
    'Comptes locaux sur ce PC. Chacun a son bureau, ses fichiers et ses réglages ; « Changer d’utilisateur » dans le menu Démarrer passe de l’un à l’autre sans rien fermer.': ('Local accounts on this PC. Each one has its own desktop, files and settings; “Switch user” in the Start menu moves between them without closing anything.', 'Cuentas locales en este equipo. Cada una tiene su escritorio, sus archivos y su configuración; «Cambiar de usuario» en el menú Inicio pasa de una a otra sin cerrar nada.', 'Lokale Konten auf diesem PC. Jedes hat seinen eigenen Desktop, seine Dateien und Einstellungen; „Benutzer wechseln“ im Startmenü wechselt zwischen ihnen, ohne etwas zu schließen.'),
    'Ajouter un compte': ('Add account', 'Agregar cuenta', 'Konto hinzufügen'),
    'Ajouter un autre utilisateur à ce PC': ('Add someone else to this PC', 'Agregar otro usuario a este equipo', 'Andere Person zu diesem PC hinzufügen'),
    'Changer le mot de passe': ('Change password', 'Cambiar la contraseña', 'Kennwort ändern'),
    'Changer le type de compte': ('Change account type', 'Cambiar el tipo de cuenta', 'Kontotyp ändern'),
    'Type de compte': ('Account type', 'Tipo de cuenta', 'Kontotyp'),
    'Utilisateur standard': ('Standard User', 'Usuario estándar', 'Standardbenutzer'),
    'OK': ('OK', 'Aceptar', 'OK'),
    'Nom du compte': ('User name', 'Nombre de usuario', 'Benutzername'),
    'Nom complet (facultatif)': ('Full name (optional)', 'Nombre completo (opcional)', 'Vollständiger Name (optional)'),
    'Confirmer le mot de passe': ('Confirm password', 'Confirmar la contraseña', 'Kennwort bestätigen'),
    'Administrateur de ce PC': ('Administrator of this PC', 'Administrador de este equipo', 'Administrator dieses PCs'),
    'Un administrateur installe des logiciels et change les réglages du système ; un compte standard en a besoin pour ces actions.': ('An administrator installs software and changes system settings; a standard account needs one for those actions.', 'Un administrador instala software y cambia la configuración del sistema; una cuenta estándar lo necesita para esas acciones.', 'Ein Administrator installiert Software und ändert Systemeinstellungen; ein Standardkonto braucht ihn für diese Aktionen.'),
    'Laissez vide pour un compte sans mot de passe.': ('Leave blank for an account without a password.', 'Déjelo en blanco para una cuenta sin contraseña.', 'Leer lassen für ein Konto ohne Kennwort.'),
    'Lettres minuscules, chiffres, - et _ (32 au plus), en commençant par une lettre.': ('Lowercase letters, digits, - and _ (32 at most), starting with a letter.', 'Letras minúsculas, cifras, - y _ (32 como máximo), empezando por una letra.', 'Kleinbuchstaben, Ziffern, - und _ (höchstens 32), beginnend mit einem Buchstaben.'),
    'Les deux mots de passe sont différents.': ('The two passwords don’t match.', 'Las dos contraseñas no coinciden.', 'Die beiden Kennwörter stimmen nicht überein.'),
    'Ce nom de compte existe déjà.': ('This user name already exists.', 'Este nombre de usuario ya existe.', 'Dieser Benutzername existiert bereits.'),
    'Nom du compte : entrez un nom.': ('Account name: enter a name.', 'Nombre de la cuenta: escriba un nombre.', 'Kontoname: Geben Sie einen Namen ein.'),
    'Nom du compte : pas de majuscules (« {suggestion} » convient).': ('Account name: no capital letters (“{suggestion}” works).', 'Nombre de la cuenta: sin mayúsculas («{suggestion}» sirve).', 'Kontoname: keine Großbuchstaben („{suggestion}“ geht).'),
    'Nom du compte : seulement des lettres minuscules, des chiffres, - et _ (32 au plus), en commençant par une lettre.': ('Account name: only lowercase letters, digits, - and _ (32 at most), starting with a letter.', 'Nombre de la cuenta: solo letras minúsculas, cifras, - y _ (32 como máximo), empezando por una letra.', 'Kontoname: nur Kleinbuchstaben, Ziffern, - und _ (höchstens 32), beginnend mit einem Buchstaben.'),
    'Nom du compte : « {name} » existe déjà sur ce PC.': ('Account name: “{name}” already exists on this PC.', 'Nombre de la cuenta: «{name}» ya existe en este equipo.', 'Kontoname: „{name}“ gibt es auf diesem PC schon.'),
    'Confirmer le mot de passe : les deux mots de passe sont différents.': ('Confirm password: the two passwords don’t match.', 'Confirmar la contraseña: las dos contraseñas no coinciden.', 'Kennwort bestätigen: Die beiden Kennwörter stimmen nicht überein.'),
    'Supprimer le compte {name} ?': ('Remove the account {name}?', '¿Quitar la cuenta {name}?', 'Konto {name} entfernen?'),
    'Effacer aussi ses fichiers (Bureau, Documents, Images…)': ('Also delete their files (Desktop, Documents, Pictures…)', 'Borrar también sus archivos (Escritorio, Documentos, Imágenes…)', 'Auch die Dateien löschen (Desktop, Dokumente, Bilder…)'),
    'Il faut garder au moins un compte administrateur.': ('At least one administrator account must remain.', 'Debe quedar al menos una cuenta de administrador.', 'Mindestens ein Administratorkonto muss bleiben.'),
    'Supprimer le compte': ('Remove account', 'Quitar la cuenta', 'Konto entfernen'),
    'Son bureau et ses réglages disparaissent de ce PC. Ses fichiers sont gardés, sauf si vous cochez la case ci-dessous.': ('Their desktop and settings are removed from this PC. Their files are kept unless you tick the box below.', 'Su escritorio y su configuración desaparecen de este equipo. Sus archivos se conservan, salvo si marca la casilla de abajo.', 'Desktop und Einstellungen werden von diesem PC entfernt. Die Dateien bleiben erhalten, außer Sie aktivieren das Kästchen unten.'),
    'Session ouverte': ('Signed in', 'Sesión iniciada', 'Angemeldet'),
    'Nouveau mot de passe pour {name}': ('New password for {name}', 'Nueva contraseña para {name}', 'Neues Kennwort für {name}'),
    'Changer votre mot de passe': ('Change your password', 'Cambiar su contraseña', 'Ihr Kennwort ändern'),
    'Nouveau mot de passe': ('New password', 'Nueva contraseña', 'Neues Kennwort'),
    'Le mot de passe actuel est incorrect.': ('The current password is incorrect.', 'La contraseña actual no es correcta.', 'Das aktuelle Kennwort ist falsch.'),
    'Annuler': ('Cancel', 'Cancelar', 'Abbrechen'),
    'Valider': ('OK', 'Aceptar', 'OK'),
    'Aucun autre compte sur ce PC.': ('No other account on this PC.', 'No hay otras cuentas en este equipo.', 'Keine anderen Konten auf diesem PC.'),
    # Jeux (application Jeux, temps de jeu, dossiers de jeux)
    'Bibliothèque de jeux': ('Game library', 'Biblioteca de juegos', 'Spielebibliothek'),
    'L’application Jeux rassemble vos jeux Windows installés : GOG, itch.io, dossiers de jeux et programmes 3D.': ('The Games app gathers your installed Windows games: GOG, itch.io, game folders and 3D programs.', 'La aplicación Juegos reúne sus juegos de Windows instalados: GOG, itch.io, carpetas de juegos y programas 3D.', 'Die App „Spiele“ sammelt Ihre installierten Windows-Spiele: GOG, itch.io, Spieleordner und 3D-Programme.'),
    'Ouvrir Jeux': ('Open Games', 'Abrir Juegos', 'Spiele öffnen'),
    'Rechercher les nouveaux jeux à l’ouverture': ('Look for new games when opening', 'Buscar juegos nuevos al abrir', 'Beim Öffnen nach neuen Spielen suchen'),
    'Compter le temps de jeu': ('Count play time', 'Contar el tiempo de juego', 'Spielzeit zählen'),
    'Enregistré sur ce PC uniquement, pour chaque jeu lancé.': ('Stored on this PC only, for each game started.', 'Se guarda solo en este equipo, para cada juego iniciado.', 'Nur auf diesem PC gespeichert, für jedes gestartete Spiel.'),
    'Effacer le temps de jeu': ('Clear play time', 'Borrar el tiempo de juego', 'Spielzeit löschen'),
    'Effacer le temps de jeu de tous les jeux ?': ('Clear the play time of every game?', '¿Borrar el tiempo de juego de todos los juegos?', 'Spielzeit aller Spiele löschen?'),
    'Dossiers de jeux': ('Game folders', 'Carpetas de juegos', 'Spieleordner'),
    'Toujours parcourus : C:\\Games, C:\\Jeux, C:\\GOG Games, Program Files et les jeux itch.io. Ajoutez ici un disque ou un dossier où vous rangez d’autres jeux.': ('Always searched: C:\\Games, C:\\Jeux, C:\\GOG Games, Program Files and itch.io games. Add a drive or folder here where you keep other games.', 'Siempre se buscan: C:\\Games, C:\\Jeux, C:\\GOG Games, Program Files y los juegos de itch.io. Agregue aquí un disco o una carpeta donde guarde otros juegos.', 'Immer durchsucht: C:\\Games, C:\\Jeux, C:\\GOG Games, Program Files und itch.io-Spiele. Fügen Sie hier ein Laufwerk oder einen Ordner mit weiteren Spielen hinzu.'),
    'Aucun dossier ajouté.': ('No folder added.', 'No se agregó ninguna carpeta.', 'Kein Ordner hinzugefügt.'),
    'Ajouter un dossier…': ('Add a folder…', 'Agregar una carpeta…', 'Ordner hinzufügen…'),
    'Retirer': ('Remove', 'Quitar', 'Entfernen'),
    'Télécharger': ('Download', 'Descargar', 'Herunterladen'),
    'Jeux retirés de la bibliothèque': ('Games removed from the library', 'Juegos quitados de la biblioteca', 'Aus der Bibliothek entfernte Spiele'),
    'Remettre': ('Restore', 'Restaurar', 'Wiederherstellen'),
    'Performances en jeu': ('In-game performance', 'Rendimiento en juego', 'Leistung im Spiel'),
    'Le mode jeu, le choix de la carte graphique et la superposition de performances s’appliquent tout seuls à chaque jeu.': ('Game mode, graphics card choice and the performance overlay apply automatically to every game.', 'El modo juego, la elección de la tarjeta gráfica y la superposición de rendimiento se aplican solos a cada juego.', 'Spielmodus, Grafikkartenwahl und Leistungs-Overlay gelten automatisch für jedes Spiel.'),
    'Mode jeu (Processeur)': ('Game mode (Processor)', 'Modo juego (Procesador)', 'Spielmodus (Prozessor)'),
    'Superposition et carte graphique (Graphismes)': ('Overlay and graphics card (Graphics)', 'Superposición y tarjeta gráfica (Gráficos)', 'Overlay und Grafikkarte (Grafik)'),
    # Refonte des Paramètres (catégories, réglages intégrés)
    'Aucun emplacement d’export pour l’instant : branchez une clé USB ou ouvrez Documents.': ('No export location yet: plug in a USB drive or open Documents.', 'Todavía no hay ubicación de exportación: conecte una memoria USB o abra Documentos.', 'Noch kein Exportziel: Schließen Sie einen USB-Stick an oder öffnen Sie Dokumente.'),
    'Priorité du processeur': ('Processor priority', 'Prioridad del procesador', 'Prozessorpriorität'),
    'Cœurs utilisés': ('Cores used', 'Núcleos usados', 'Verwendete Kerne'),
    'Basse': ('Low', 'Baja', 'Niedrig'),
    'Haute': ('High', 'Alta', 'Hoch'),
    'Temps réel': ('Realtime', 'Tiempo real', 'Echtzeit'),
    'Cœurs performants (P)': ('Performance cores (P)', 'Núcleos de rendimiento (P)', 'Leistungskerne (P)'),
    'Cœurs économes (E)': ('Efficient cores (E)', 'Núcleos eficientes (E)', 'Effizienzkerne (E)'),
    'Maj + F12': ('Shift + F12', 'Mayús + F12', 'Umschalt + F12'),
    'Ctrl + Maj + O': ('Ctrl + Shift + O', 'Ctrl + Mayús + O', 'Strg + Umschalt + O'),
    'Actualiser': ('Refresh', 'Actualizar', 'Aktualisieren'),
    'Adresse': ('Address', 'Dirección', 'Adresse'),
    'Affichage seul (sans souris ni clavier)': ('View only (no mouse or keyboard)', 'Solo ver (sin mouse ni teclado)', 'Nur anzeigen (ohne Maus und Tastatur)'),
    'Afficher au lancement d’un jeu': ('Show when a game starts', 'Mostrar al iniciar un juego', 'Beim Spielstart anzeigen'),
    'Afficher la superposition dans les jeux': ('Show the overlay in games', 'Mostrar la superposición en los juegos', 'Overlay in Spielen anzeigen'),
    'Ajoute l’icône sur le bureau ; un clic droit sur l’icône la retire.': ('Adds the icon to the desktop; right-click the icon to remove it.', 'Agrega el icono al escritorio; haga clic derecho en el icono para quitarlo.', 'Fügt das Symbol zum Desktop hinzu; ein Rechtsklick auf das Symbol entfernt es.'),
    'Ajouter': ('Add', 'Agregar', 'Hinzufügen'),
    'Ajouter une imprimante': ('Add a printer', 'Agregar una impresora', 'Drucker hinzufügen'),
    'Annuler le dernier import': ('Undo the last import', 'Deshacer la última importación', 'Letzten Import rückgängig machen'),
    'Annuler les impressions': ('Cancel print jobs', 'Cancelar las impresiones', 'Druckaufträge abbrechen'),
    'Applications par défaut': ('Default apps', 'Aplicaciones predeterminadas', 'Standard-Apps'),
    'Applications installées': ('Installed apps', 'Aplicaciones instaladas', 'Installierte Apps'),
    'Liste complète des applications Linux et des programmes Windows, avec leur taille et la désinstallation.': ('Full list of Linux apps and Windows programs, with their size and uninstall.', 'Lista completa de aplicaciones de Linux y programas de Windows, con su tamaño y la desinstalación.', 'Vollständige Liste der Linux-Apps und Windows-Programme, mit Größe und Deinstallation.'),
    'Voir les applications installées': ('See installed apps', 'Ver aplicaciones instaladas', 'Installierte Apps anzeigen'),
    'Arrêter le partage': ('Stop sharing', 'Dejar de compartir', 'Freigabe beenden'),
    'Aucun programme ne démarre avec la session.': ('No program starts with the session.', 'Ningún programa se inicia con la sesión.', 'Kein Programm startet mit der Sitzung.'),
    'Aucun réseau Wi-Fi visible pour l’instant.': ('No Wi-Fi network visible right now.', 'Ninguna red Wi-Fi visible por ahora.', 'Zurzeit ist kein WLAN sichtbar.'),
    'Réseaux Wi-Fi…': ('Wi-Fi networks…', 'Redes Wi-Fi…', 'WLAN-Netzwerke…'),
    'Choisir un réseau, entrer sa clé, WPS, réseaux cachés et mode avion.': ('Choose a network, enter its key, WPS, hidden networks and airplane mode.', 'Elegir una red, escribir su clave, WPS, redes ocultas y modo avión.', 'Netzwerk wählen, Schlüssel eingeben, WPS, verborgene Netzwerke und Flugzeugmodus.'),
    'Aucune imprimante pour l’instant.': ('No printer yet.', 'Todavía no hay impresoras.', 'Noch kein Drucker.'),
    'Recherche des imprimantes…': ('Looking for printers…', 'Buscando impresoras…', 'Drucker werden gesucht…'),
    'Le service d’impression a refusé la recherche :': ('The print service refused the search:', 'El servicio de impresión rechazó la búsqueda:', 'Der Druckdienst hat die Suche abgelehnt:'),
    'Recherche des imprimantes branchées…': ('Looking for connected printers…', 'Buscando impresoras conectadas…', 'Angeschlossene Drucker werden gesucht…'),
    'USB': ('USB', 'USB', 'USB'),
    'réseau': ('network', 'red', 'Netzwerk'),
    'Aucun pilote installé ne convient à « {name} ». La page Matériel et pilotes installe les pilotes d’imprimantes.': ('No installed driver fits “{name}”. The Hardware and drivers page installs printer drivers.', 'Ningún controlador instalado sirve para «{name}». La página Hardware y controladores instala los controladores de impresora.', 'Kein installierter Treiber passt zu „{name}“. Die Seite Hardware und Treiber installiert Druckertreiber.'),
    'Aucune imprimante trouvée. Vérifiez qu’elle est allumée et branchée.': ('No printer found. Check that it is on and connected.', 'No se encontró ninguna impresora. Compruebe que esté encendida y conectada.', 'Kein Drucker gefunden. Prüfen Sie, ob er eingeschaltet und verbunden ist.'),
    'Aucune version précédente conservée.': ('No previous version kept.', 'No se conserva ninguna versión anterior.', 'Keine vorherige Version gespeichert.'),
    'Automatique (recommandé)': ('Automatic (recommended)', 'Automático (recomendado)', 'Automatisch (empfohlen)'),
    'Bureau à distance': ('Remote Desktop', 'Escritorio remoto', 'Remotedesktop'),
    'Ce PC': ('This PC', 'Este equipo', 'Dieser PC'),
    'Choisir un dossier': ('Choose a folder', 'Elegir una carpeta', 'Ordner auswählen'),
    'Parcourir…': ('Browse…', 'Examinar…', 'Durchsuchen…'),
    'Choisissez « Winlux secours » au démarrage, ou démarrez sur la clé USB d’installation. Gardez une copie de vos documents sur un autre support.': ('Choose “Winlux recovery” at startup, or start from the installation USB drive. Keep a copy of your documents on another drive.', 'Elija «Winlux recuperación» al arrancar o inicie desde la memoria USB de instalación. Guarde una copia de sus documentos en otro soporte.', 'Wählen Sie beim Start „Winlux-Wiederherstellung“ oder starten Sie vom Installations-USB-Stick. Bewahren Sie eine Kopie Ihrer Dokumente auf einem anderen Datenträger auf.'),
    'Clic droit à deux doigts': ('Two-finger right-click', 'Clic derecho con dos dedos', 'Rechtsklick mit zwei Fingern'),
    'Compatibilité VNC classique': ('Classic VNC compatibility', 'Compatibilidad con VNC clásico', 'Klassische VNC-Kompatibilität'),
    'Comptes autorisés': ('Allowed accounts', 'Cuentas autorizadas', 'Zugelassene Konten'),
    'Conservée : le bouton Restaurer ci-dessus y revient.': ('Kept: the Restore button above goes back to it.', 'Conservada: el botón Restaurar de arriba vuelve a ella.', 'Gespeichert: Die Schaltfläche Wiederherstellen oben kehrt zu ihr zurück.'),
    'Corbeille': ('Recycle Bin', 'Papelera de reciclaje', 'Papierkorb'),
    'Courbe des ventilateurs': ('Fan curve', 'Curva de los ventiladores', 'Lüfterkurve'),
    'Cœurs performants et cœurs économes': ('Performance and efficient cores', 'Núcleos de rendimiento y núcleos eficientes', 'Leistungs- und Effizienzkerne'),
    'Dernier plantage': ('Last crash', 'Último bloqueo', 'Letzter Absturz'),
    'Documents': ('Documents', 'Documentos', 'Dokumente'),
    'Dossiers partagés': ('Shared folders', 'Carpetas compartidas', 'Freigegebene Ordner'),
    'Droits par compte : clic droit sur le dossier › « Partager ce dossier… ».': ('Per-account rights: right-click the folder › “Share this folder…”.', 'Permisos por cuenta: clic derecho en la carpeta › «Compartir esta carpeta…».', 'Rechte pro Konto: Rechtsklick auf den Ordner › „Diesen Ordner freigeben…“.'),
    'Défilement naturel': ('Natural scrolling', 'Desplazamiento natural', 'Natürliches Scrollen'),
    'Défiler avec deux doigts': ('Two-finger scrolling', 'Desplazar con dos dedos', 'Mit zwei Fingern scrollen'),
    'Démarrage': ('Startup', 'Inicio', 'Autostart'),
    'Désactiver pendant la frappe': ('Turn off while typing', 'Desactivar al escribir', 'Beim Tippen deaktivieren'),
    'Désinstaller': ('Uninstall', 'Desinstalar', 'Deinstallieren'),
    'Empreinte': ('Fingerprint', 'Huella', 'Fingerabdruck'),
    'En attente de connexion': ('Waiting for a connection', 'Esperando una conexión', 'Warten auf Verbindung'),
    'En bas à droite': ('Bottom right', 'Abajo a la derecha', 'Unten rechts'),
    'En bas à gauche': ('Bottom left', 'Abajo a la izquierda', 'Unten links'),
    'En haut à droite': ('Top right', 'Arriba a la derecha', 'Oben rechts'),
    'En haut à gauche': ('Top left', 'Arriba a la izquierda', 'Oben links'),
    'Enregistrer un fichier': ('Save a file', 'Guardar un archivo', 'Datei speichern'),
    'Envoi automatique des plantages': ('Automatic crash reports', 'Envío automático de bloqueos', 'Automatisches Senden von Abstürzen'),
    'Envoyer automatiquement les plantages': ('Send crashes automatically', 'Enviar los bloqueos automáticamente', 'Abstürze automatisch senden'),
    'Au démarrage suivant, en arrière-plan et sans fenêtre : rapport anonymisé (pas de noms de fichiers personnels, de mots de passe, de nom de réseau Wi-Fi ni d’adresses).': ('At the next startup, in the background and without any window: anonymised report (no personal file names, passwords, Wi-Fi network names or addresses).', 'En el siguiente arranque, en segundo plano y sin ventanas: informe anónimo (sin nombres de archivos personales, contraseñas, nombres de red Wi-Fi ni direcciones).', 'Beim nächsten Start, im Hintergrund und ohne Fenster: anonymisierter Bericht (keine persönlichen Dateinamen, Passwörter, WLAN-Namen oder Adressen).'),
    'Rapports en attente d’envoi': ('Reports waiting to be sent', 'Informes pendientes de envío', 'Noch nicht gesendete Berichte'),
    'Ils partiront au prochain démarrage connecté à Internet.': ('They will be sent at the next startup with an Internet connection.', 'Se enviarán en el próximo arranque con conexión a Internet.', 'Sie werden beim nächsten Start mit Internetverbindung gesendet.'),
    'Jeton GitHub…': ('GitHub token…', 'Token de GitHub…', 'GitHub-Token…'),
    'Décrivez ce qui s’est passé, ajoutez une capture si vous voulez : Winlux joint le journal et le matériel pour les développeurs.': ('Describe what happened and add a screenshot if you like: Winlux attaches the log and hardware details for the developers.', 'Describa lo que pasó y añada una captura si quiere: Winlux adjunta el registro y los datos del equipo para los desarrolladores.', 'Beschreiben Sie, was passiert ist, und fügen Sie bei Bedarf einen Screenshot hinzu: Winlux hängt Protokoll und Hardwaredaten für die Entwickler an.'),
    'Jeton GitHub': ('GitHub token', 'Token de GitHub', 'GitHub-Token'),
    'Options pour les développeurs': ('Developer options', 'Opciones para desarrolladores', 'Entwickleroptionen'),
    'Aucun service d’envoi n’est encore configuré : les rapports restent sur ce PC.': ('No sending service is set up yet: reports stay on this PC.', 'Aún no hay ningún servicio de envío configurado: los informes se quedan en este PC.', 'Noch ist kein Sendedienst eingerichtet: Berichte bleiben auf diesem PC.'),
    'Un jeton GitHub du système envoie les plantages sans compte. Inutile pour signaler un problème.': ('A system GitHub token sends crash reports without an account. Not needed to report a problem.', 'Un token de GitHub del sistema envía los fallos sin cuenta. No hace falta para informar de un problema.', 'Ein System-GitHub-Token sendet Absturzberichte ohne Konto. Zum Melden eines Problems nicht nötig.'),
    'Oublier le jeton': ('Forget the token', 'Olvidar el token', 'Token vergessen'),
    'Jeton « fine-grained » limité au dépôt Univers4craft/winlux, permission Issues en lecture et écriture.': ('Fine-grained token limited to the Univers4craft/winlux repository, Issues permission read and write.', 'Token «fine-grained» limitado al repositorio Univers4craft/winlux, permiso Issues de lectura y escritura.', '„Fine-grained“-Token, auf das Repository Univers4craft/winlux beschränkt, Berechtigung Issues Lesen und Schreiben.'),
    'Jeton refusé : vérifiez qu’il commence par github_pat_ et que l’administrateur a confirmé.': ('Token refused: check that it starts with github_pat_ and that the administrator confirmed.', 'Token rechazado: compruebe que empieza por github_pat_ y que el administrador lo ha confirmado.', 'Token abgelehnt: Prüfen Sie, dass es mit github_pat_ beginnt und der Administrator bestätigt hat.'),
    'Créer le jeton sur GitHub': ('Create the token on GitHub', 'Crear el token en GitHub', 'Token auf GitHub erstellen'),
    'Seul le système le lit : ni votre compte ni les programmes Windows n’y ont accès.': ('Only the system reads it: neither your account nor Windows programs can access it.', 'Solo el sistema lo lee: ni su cuenta ni los programas de Windows tienen acceso.', 'Nur das System liest es: Weder Ihr Konto noch Windows-Programme haben Zugriff.'),
    'Envoi du rapport': ('Sending the report', 'Envío del informe', 'Senden des Berichts'),
    'Exporter mes réglages': ('Export my settings', 'Exportar mi configuración', 'Meine Einstellungen exportieren'),
    'Exporter vers': ('Export to', 'Exportar a', 'Exportieren nach'),
    'Icônes du bureau': ('Desktop icons', 'Iconos del escritorio', 'Desktopsymbole'),
    'Identifiant Flatpak, par exemple org.videolan.VLC': ('Flatpak ID, for example org.videolan.VLC', 'Identificador Flatpak, por ejemplo org.videolan.VLC', 'Flatpak-ID, zum Beispiel org.videolan.VLC'),
    'Importer': ('Import', 'Importar', 'Importieren'),
    'Importer ces réglages ?': ('Import these settings?', '¿Importar esta configuración?', 'Diese Einstellungen importieren?'),
    'Imprimante par défaut': ('Default printer', 'Impresora predeterminada', 'Standarddrucker'),
    'Imprimantes du réseau et USB trouvées par CUPS (pilote sans installation).': ('Network and USB printers found by CUPS (driverless).', 'Impresoras de red y USB encontradas por CUPS (sin instalar controlador).', 'Von CUPS gefundene Netzwerk- und USB-Drucker (ohne Treiberinstallation).'),
    'Imprimantes installées': ('Installed printers', 'Impresoras instaladas', 'Installierte Drucker'),
    'Installer': ('Install', 'Instalar', 'Installieren'),
    'Installer {name} ?': ('Install {name}?', '¿Instalar {name}?', '{name} installieren?'),
    'Désinstaller {name} ?': ('Uninstall {name}?', '¿Desinstalar {name}?', '{name} deinstallieren?'),
    'Installer des applications Linux': ('Install Linux apps', 'Instalar aplicaciones de Linux', 'Linux-Apps installieren'),
    'Lancer aussi au démarrage': ('Also start at sign-in', 'Iniciar también al arrancar', 'Auch beim Start ausführen'),
    'Langue et fuseau horaire : Heure et langue.': ('Language and time zone: Time & language.', 'Idioma y zona horaria: Hora e idioma.', 'Sprache und Zeitzone: Zeit und Sprache.'),
    'Le contenu suit les doigts, comme sur un téléphone.': ('Content follows your fingers, like on a phone.', 'El contenido sigue a los dedos, como en un teléfono.', 'Inhalt folgt den Fingern wie beim Telefon.'),
    'Lente': ('Slow', 'Lenta', 'Langsam'),
    'Les applications zooment comme avec Ctrl + molette.': ('Apps zoom as with Ctrl + wheel.', 'Las aplicaciones hacen zoom como con Ctrl + rueda.', 'Apps zoomen wie mit Strg + Mausrad.'),
    'Les programmes Windows s’installent en ouvrant leur installateur .exe.': ('Windows programs install by opening their .exe installer.', 'Los programas de Windows se instalan abriendo su instalador .exe.', 'Windows-Programme werden durch Öffnen ihres .exe-Installationsprogramms installiert.'),
    'Masquer les informations personnelles': ('Hide personal information', 'Ocultar la información personal', 'Persönliche Informationen ausblenden'),
    'Mode': ('Mode', 'Modo', 'Modus'),
    'Mode du processeur': ('Processor mode', 'Modo del procesador', 'Prozessormodus'),
    'Mot de passe : {password}': ('Password: {password}', 'Contraseña: {password}', 'Kennwort: {password}'),
    'Nom du paquet Ubuntu, par exemple vlc': ('Ubuntu package name, for example vlc', 'Nombre del paquete de Ubuntu, por ejemplo vlc', 'Ubuntu-Paketname, zum Beispiel vlc'),
    'Nom d’utilisateur, adresses et chemins personnels sont remplacés dans le rapport.': ('User name, addresses and personal paths are replaced in the report.', 'El nombre de usuario, las direcciones y las rutas personales se sustituyen en el informe.', 'Benutzername, Adressen und persönliche Pfade werden im Bericht ersetzt.'),
    'Nom invalide : {name}': ('Invalid name: {name}', 'Nombre no válido: {name}', 'Ungültiger Name: {name}'),
    'Normale': ('Normal', 'Normal', 'Normal'),
    'Ouvert': ('Open', 'Abierta', 'Offen'),
    'Superposition de performances en jeu': ('In-game performance overlay', 'Superposición de rendimiento en juego', 'Leistungs-Overlay im Spiel'),
    'P-cores : {p} · E-cores : {e}': ('P-cores: {p} · E-cores: {e}', 'Núcleos P: {p} · Núcleos E: {e}', 'P-Kerne: {p} · E-Kerne: {e}'),
    'Page de test': ('Test page', 'Página de prueba', 'Testseite'),
    'Paquet Linux (APT)': ('Linux package (APT)', 'Paquete de Linux (APT)', 'Linux-Paket (APT)'),
    'Par défaut': ('Set as default', 'Predeterminada', 'Als Standard'),
    'Par le navigateur': ('Through the browser', 'Mediante el navegador', 'Über den Browser'),
    'Partage de fichiers': ('File sharing', 'Uso compartido de archivos', 'Dateifreigabe'),
    'Partager un dossier…': ('Share a folder…', 'Compartir una carpeta…', 'Ordner freigeben…'),
    'Pavé tactile': ('Touchpad', 'Panel táctil', 'Touchpad'),
    'Performances': ('Performance', 'Rendimiento', 'Leistung'),
    'Performances : vitesse maximale. Économie : moins de chaleur et de bruit.': ('Performance: top speed. Power saver: less heat and noise.', 'Rendimiento: velocidad máxima. Ahorro: menos calor y ruido.', 'Leistung: Höchstgeschwindigkeit. Energiesparen: weniger Wärme und Lärm.'),
    'Permet de prendre la main sur ce PC depuis un autre ordinateur du réseau.': ('Lets another computer on the network take control of this PC.', 'Permite controlar este equipo desde otro ordenador de la red.', 'Ermöglicht die Steuerung dieses PCs von einem anderen Computer im Netzwerk.'),
    'Pincer pour zoomer': ('Pinch to zoom', 'Pellizcar para ampliar', 'Zum Zoomen zusammenziehen'),
    'Placement des programmes Windows': ('Placement of Windows programs', 'Ubicación de los programas de Windows', 'Platzierung von Windows-Programmen'),
    'Position': ('Position', 'Posición', 'Position'),
    'Processeur': ('Processor', 'Procesador', 'Prozessor'),
    'Priorité et cœurs d’un programme précis : Applications › Programmes Windows.': ('Priority and cores for a specific program: Apps › Windows programs.', 'Prioridad y núcleos de un programa concreto: Aplicaciones › Programas de Windows.', 'Priorität und Kerne eines bestimmten Programms: Apps › Windows-Programme.'),
    'Programmes lancés à l’ouverture de session.': ('Programs started when you sign in.', 'Programas que se inician al iniciar sesión.', 'Programme, die bei der Anmeldung starten.'),
    'Programmes lourds sur les P-cores': ('Heavy programs on P-cores', 'Programas pesados en los núcleos P', 'Schwere Programme auf P-Kernen'),
    'Proposer un rapport après un plantage': ('Offer a report after a crash', 'Proponer un informe tras un bloqueo', 'Nach einem Absturz einen Bericht anbieten'),
    'Préférences': ('Preferences', 'Preferencias', 'Einstellungen'),
    'Raccourci clavier': ('Keyboard shortcut', 'Método abreviado de teclado', 'Tastenkombination'),
    'Rapide': ('Fast', 'Rápida', 'Schnell'),
    'Rapports enregistrés': ('Saved reports', 'Informes guardados', 'Gespeicherte Berichte'),
    'Rechercher': ('Search', 'Buscar', 'Suchen'),
    'Refroidissement maximal': ('Maximum cooling', 'Refrigeración máxima', 'Maximale Kühlung'),
    'Se connecter': ('Connect', 'Conectar', 'Verbinden'),
    'Secours et restauration': ('Recovery', 'Recuperación', 'Wiederherstellung'),
    'Réinitialiser ce PC et clé de secours': ('Reset this PC and recovery drive', 'Restablecer este PC y unidad de recuperación', 'Diesen PC zurücksetzen und Wiederherstellungslaufwerk'),
    'Service arrêté': ('Service stopped', 'Servicio detenido', 'Dienst angehalten'),
    'Si le bureau ne démarre plus': ('If the desktop no longer starts', 'Si el escritorio ya no se inicia', 'Wenn der Desktop nicht mehr startet'),
    'Signaler un problème': ('Report a problem', 'Informar de un problema', 'Problem melden'),
    'Compte GitHub': ('GitHub account', 'Cuenta de GitHub', 'GitHub-Konto'),
    'Mes signalements': ('My reports', 'Mis informes', 'Meine Meldungen'),
    'Envoyer avec mon compte GitHub…': ('Send with my GitHub account…', 'Enviar con mi cuenta de GitHub…', 'Mit meinem GitHub-Konto senden…'),
    'Connecté en tant que': ('Signed in as', 'Conectado como', 'Angemeldet als'),
    'Vos rapports partent directement sur GitHub, sous votre nom, quand vous cliquez « Envoyer ».':
        ('Your reports go straight to GitHub, under your name, when you click "Send".',
         'Sus informes van directamente a GitHub, con su nombre, cuando pulsa «Enviar».',
         'Ihre Berichte gehen direkt unter Ihrem Namen an GitHub, wenn Sie auf „Senden“ klicken.'),
    'Connectez votre compte GitHub pour envoyer vos rapports directement depuis Winlux. Sans compte, chaque rapport s’ouvre, prérempli, sur le site GitHub.':
        ('Connect your GitHub account to send your reports straight from Winlux. Without one, each report opens, prefilled, on the GitHub website.',
         'Conecte su cuenta de GitHub para enviar sus informes directamente desde Winlux. Sin cuenta, cada informe se abre, ya rellenado, en el sitio de GitHub.',
         'Verbinden Sie Ihr GitHub-Konto, um Berichte direkt aus Winlux zu senden. Ohne Konto öffnet sich jeder Bericht vorausgefüllt auf der GitHub-Website.'),
    'Se connecter avec GitHub': ('Sign in with GitHub', 'Iniciar sesión con GitHub', 'Mit GitHub anmelden'),
    'Changer de compte': ('Switch account', 'Cambiar de cuenta', 'Konto wechseln'),
    'Se déconnecter': ('Sign out', 'Cerrar sesión', 'Abmelden'),
    'Créer un compte GitHub gratuitement': ('Create a free GitHub account', 'Crear una cuenta de GitHub gratis', 'Kostenloses GitHub-Konto erstellen'),
    'Silencieux': ('Quiet', 'Silencioso', 'Leise'),
    'Sinon, appui dans le coin inférieur droit.': ('Otherwise, press the bottom-right corner.', 'Si no, pulse la esquina inferior derecha.', 'Sonst unten rechts drücken.'),
    'Sinon, défilement sur le bord du pavé.': ('Otherwise, scroll along the edge of the pad.', 'Si no, desplazamiento por el borde del panel.', 'Sonst Scrollen am Rand des Touchpads.'),
    'Taper pour cliquer': ('Tap to click', 'Tocar para hacer clic', 'Tippen zum Klicken'),
    'Toujours les E-cores': ('Always E-cores', 'Siempre los núcleos E', 'Immer E-Kerne'),
    'Toujours les P-cores': ('Always P-cores', 'Siempre los núcleos P', 'Immer P-Kerne'),
    'Tout mettre à jour': ('Update all', 'Actualizar todo', 'Alle aktualisieren'),
    'Transférer mes réglages': ('Transfer my settings', 'Transferir mi configuración', 'Meine Einstellungen übertragen'),
    'Un fichier .wlxprofile emporte vos réglages vers un autre PC Winlux.': ('A .wlxprofile file carries your settings to another Winlux PC.', 'Un archivo .wlxprofile lleva su configuración a otro equipo Winlux.', 'Eine .wlxprofile-Datei überträgt Ihre Einstellungen auf einen anderen Winlux-PC.'),
    'Une touche légère vaut un clic.': ('A light tap counts as a click.', 'Un toque ligero equivale a un clic.', 'Leichtes Tippen gilt als Klick.'),
    'Ventilateurs': ('Fans', 'Ventiladores', 'Lüfter'),
    'Version précédente': ('Previous version', 'Versión anterior', 'Vorherige Version'),
    'Type de profil réseau': ('Network profile type', 'Tipo de perfil de red', 'Netzwerkprofiltyp'),
    'Réseau privé': ('Private network', 'Red privada', 'Privates Netzwerk'),
    'Réseau public': ('Public network', 'Red pública', 'Öffentliches Netzwerk'),
    'Public : ce PC n’est pas visible des autres et ses dossiers partagés sont inaccessibles (café, gare, hôtel). Privé : réseau de confiance, à la maison ou au travail.': ('Public: this PC is hidden from others and its shared folders are unreachable (café, station, hotel). Private: a trusted network, at home or at work.', 'Pública: este equipo no es visible para los demás y sus carpetas compartidas no son accesibles (cafetería, estación, hotel). Privada: una red de confianza, en casa o en el trabajo.', 'Öffentlich: Dieser PC ist für andere unsichtbar und seine freigegebenen Ordner sind nicht erreichbar (Café, Bahnhof, Hotel). Privat: ein vertrauenswürdiges Netzwerk, zu Hause oder bei der Arbeit.'),
    'Ce PC est sur un réseau public : vos dossiers partagés ne sont pas accessibles depuis les autres PC.': ('This PC is on a public network: your shared folders cannot be reached from other PCs.', 'Este equipo está en una red pública: sus carpetas compartidas no son accesibles desde otros equipos.', 'Dieser PC ist in einem öffentlichen Netzwerk: Ihre freigegebenen Ordner sind von anderen PCs aus nicht erreichbar.'),
    'Passer en réseau privé': ('Switch to private network', 'Cambiar a red privada', 'Zu privatem Netzwerk wechseln'),
    'Visibles des autres PC (Windows, Mac, Linux) du réseau privé.': ('Visible to other PCs (Windows, Mac, Linux) on the private network.', 'Visibles para los demás equipos (Windows, Mac, Linux) de la red privada.', 'Für andere PCs (Windows, Mac, Linux) im privaten Netzwerk sichtbar.'),
    'Vitesse du curseur': ('Cursor speed', 'Velocidad del cursor', 'Cursorgeschwindigkeit'),
    'Vitesse du pointeur': ('Pointer speed', 'Velocidad del puntero', 'Zeigergeschwindigkeit'),
    'Wi-Fi': ('Wi-Fi', 'Wi-Fi', 'WLAN'),
    'ce PC': ('this PC', 'este equipo', 'dieser PC'),
    'jusqu’à {mhz} MHz': ('up to {mhz} MHz', 'hasta {mhz} MHz', 'bis zu {mhz} MHz'),
    '{count} connexion(s) en cours': ('{count} active connection(s)', '{count} conexión(es) activa(s)', '{count} aktive Verbindung(en)'),
    '{count} processeurs logiques': ('{count} logical processors', '{count} procesadores lógicos', '{count} logische Prozessoren'),
    '{rpm} tr/min': ('{rpm} RPM', '{rpm} RPM', '{rpm} U/min'),
    'Économie d’énergie': ('Power saver', 'Ahorro de energía', 'Energiesparmodus'),
    'Équilibré': ('Balanced', 'Equilibrado', 'Ausbalanciert'),
    'Évite les clics involontaires avec la paume.': ('Avoids accidental clicks with your palm.', 'Evita clics involuntarios con la palma.', 'Verhindert versehentliche Klicks mit dem Handballen.'),
    # Commun
    "Activé": ("On", "Activado", "Ein"),
    "Désactivé": ("Off", "Desactivado", "Aus"),
    "Appliquer": ("Apply", "Aplicar", "Übernehmen"),
    "L’opération a échoué": ("The operation failed", "La operación ha fallado", "Der Vorgang ist fehlgeschlagen"),
    "Supprimer": ("Remove", "Eliminar", "Entfernen"),
    # Bluetooth et appareils
    "Bluetooth": ("Bluetooth", "Bluetooth", "Bluetooth"),
    "Recherche d’appareils en cours…": ("Searching for devices…", "Buscando dispositivos…", "Geräte werden gesucht…"),
    "Activé, nom du PC : « {name} »": ("On, this PC's name: “{name}”", "Activado, nombre del PC: «{name}»", "Ein, Name des PCs: „{name}“"),
    "Visible pour les appareils à proximité": ("Visible to nearby devices", "Visible para dispositivos cercanos", "Für Geräte in der Nähe sichtbar"),
    "Ajouter un appareil": ("Add a device", "Agregar un dispositivo", "Gerät hinzufügen"),
    "Mettez l’appareil en mode appairage, puis lancez la recherche.": ("Put the device in pairing mode, then start the search.", "Ponga el dispositivo en modo de emparejamiento y luego inicie la búsqueda.", "Versetzen Sie das Gerät in den Kopplungsmodus und starten Sie dann die Suche."),
    "Appairer": ("Pair", "Emparejar", "Koppeln"),
    "Connecter": ("Connect", "Conectar", "Verbinden"),
    "Déconnecter": ("Disconnect", "Desconectar", "Trennen"),
    "Oublier": ("Forget", "Olvidar", "Entfernen"),
    "Connecté": ("Connected", "Conectado", "Verbunden"),
    "Appairé": ("Paired", "Emparejado", "Gekoppelt"),
    "Disponible": ("Available", "Disponible", "Verfügbar"),
    "Audio": ("Audio", "Audio", "Audio"),
    "Clavier": ("Keyboard", "Teclado", "Tastatur"),
    "Souris": ("Mouse", "Mouse", "Maus"),
    "Manette": ("Gamepad", "Mando", "Gamepad"),
    "Téléphone": ("Phone", "Teléfono", "Telefon"),
    "Ordinateur": ("Computer", "Equipo", "Computer"),
    "Appareil": ("Device", "Dispositivo", "Gerät"),
    "Options Bluetooth avancées": ("More Bluetooth options", "Más opciones de Bluetooth", "Weitere Bluetooth-Optionen"),
    "Bluetooth n’est pas disponible sur ce PC : aucun adaptateur Bluetooth n’a été trouvé.": (
        "Bluetooth isn’t available on this PC: no Bluetooth adapter was found.",
        "Bluetooth no está disponible en este equipo: no se encontró ningún adaptador Bluetooth.",
        "Bluetooth ist auf diesem PC nicht verfügbar: Es wurde kein Bluetooth-Adapter gefunden."),
    "Appareils connectés à ce PC": ("Devices connected to this PC", "Dispositivos conectados a este equipo", "Mit diesem PC verbundene Geräte"),
    "Manettes de jeu": ("Game controllers", "Mandos de juego", "Gamecontroller"),
    "Webcams": ("Webcams", "Cámaras web", "Webcams"),
    "Micro par défaut": ("Default microphone", "Micrófono predeterminado", "Standardmikrofon"),
    "Aucun micro détecté": ("No microphone detected", "No se detectó ningún micrófono", "Kein Mikrofon erkannt"),
    "Périphériques d’entrée": ("Input devices", "Dispositivos de entrada", "Eingabegeräte"),
    "Les programmes Windows (.exe) utilisent ces appareils directement.": ("Windows programs (.exe) use these devices directly.", "Los programas de Windows (.exe) usan estos dispositivos directamente.", "Windows-Programme (.exe) verwenden diese Geräte direkt."),
    # Personnalisation du bureau
    "Arrière-plan": ("Background", "Fondo", "Hintergrund"),
    "Winlux Aurore": ("Winlux Aurora", "Winlux Aurora", "Winlux Polarlicht"),
    "Winlux Aurore claire": ("Winlux Aurora light", "Winlux Aurora clara", "Winlux Polarlicht hell"),
    "Animer le fond Winlux Aurore": ("Animate the Winlux Aurora background", "Animar el fondo Winlux Aurora", "Hintergrund Winlux Polarlicht animieren"),
    "Les étoiles de Winlux Aurore scintillent et une étoile filante passe de temps en temps. L’animation s’arrête d’elle-même en plein écran, fenêtre agrandie, écran éteint ou batterie faible. Elle coûte environ 2 % d’un cœur du processeur tant que le fond est visible, rien quand il est caché.": ("The stars of Winlux Aurora twinkle and a shooting star passes now and then. The animation stops by itself in full screen, with a maximized window, when the screen is off or the battery is low. It costs about 2% of one processor core while the background is visible, nothing when it is hidden.", "Las estrellas de Winlux Aurora titilan y de vez en cuando pasa una estrella fugaz. La animación se detiene sola en pantalla completa, con una ventana maximizada, con la pantalla apagada o con la batería baja. Cuesta alrededor del 2 % de un núcleo del procesador mientras el fondo está visible, nada cuando está oculto.", "Die Sterne von Winlux Polarlicht funkeln, und ab und zu zieht eine Sternschnuppe vorbei. Die Animation hält von selbst an: im Vollbild, bei maximiertem Fenster, bei ausgeschaltetem Bildschirm oder schwachem Akku. Sie kostet etwa 2 % eines Prozessorkerns, solange der Hintergrund sichtbar ist, und nichts, wenn er verdeckt ist."),
    "Choisissez le fond Winlux Aurore pour voir l’animation.": ("Choose the Winlux Aurora background to see the animation.", "Elija el fondo Winlux Aurora para ver la animación.", "Wählen Sie den Hintergrund Winlux Polarlicht, um die Animation zu sehen."),
    "Indisponible sans les effets visuels du bureau.": ("Unavailable without the desktop visual effects.", "No disponible sin los efectos visuales del escritorio.", "Ohne die visuellen Effekte des Desktops nicht verfügbar."),
    "Winlux Nuit": ("Winlux Night", "Winlux Noche", "Winlux Nacht"),
    "Winlux Aube": ("Winlux Dawn", "Winlux Amanecer", "Winlux Morgenröte"),
    "Classique": ("Classic", "Clásico", "Klassisch"),
    "Choisir une photo…": ("Browse photos…", "Elegir una foto…", "Foto auswählen…"),
    "Choisir automatiquement une couleur d’accentuation d’après mon arrière-plan": ("Automatically pick an accent colour from my background", "Elegir automáticamente un color de énfasis según mi fondo", "Akzentfarbe automatisch aus meinem Hintergrund wählen"),
    "Afficher la couleur d’accentuation sur Démarrer et la barre des tâches": ("Show accent colour on Start and taskbar", "Mostrar el color de énfasis en Inicio y en la barra de tareas", "Akzentfarbe auf Start und Taskleiste anzeigen"),
    "Définir pour tous les écrans": ("Set for all screens", "Establecer para todas las pantallas", "Für alle Bildschirme festlegen"),
    "Définir pour l’écran {n}": ("Set for screen {n}", "Establecer para la pantalla {n}", "Für Bildschirm {n} festlegen"),
    "Ajustement de l’image": ("Choose a fit for your desktop image", "Ajuste de la imagen", "Bildanpassung"),
    "Remplir": ("Fill", "Rellenar", "Füllen"),
    "Ajuster": ("Fit", "Ajustar", "Anpassen"),
    "Étirer": ("Stretch", "Expandir", "Strecken"),
    "Mosaïque": ("Tile", "Mosaico", "Kacheln"),
    "Centrer": ("Centre", "Centrar", "Zentrieren"),
    "Mode de couleur": ("Color mode", "Modo de color", "Farbmodus"),
    "Sombre": ("Dark", "Oscuro", "Dunkel"),
    "Clair": ("Light", "Claro", "Hell"),
    "Couleur d’accentuation": ("Accent color", "Color de énfasis", "Akzentfarbe"),
    "Personnalisée…": ("Custom…", "Personalizado…", "Benutzerdefiniert…"),
    "Explorateur": ("File Explorer", "Explorador de archivos", "Explorer"),
    "Barre des tâches": ("Taskbar", "Barra de tareas", "Taskleiste"),
    "Ce PC (système de fichiers)": ("This PC (file system)", "Este equipo (sistema de archivos)", "Dieser PC (Dateisystem)"),
    "Dossier de l’utilisateur": ("User's files", "Archivos del usuario", "Benutzerdateien"),
    "Lecteurs amovibles et réseau": ("Removable and network drives", "Unidades extraíbles y de red", "Wechsel- und Netzlaufwerke"),
    "Réorganiser les icônes": ("Arrange icons", "Organizar iconos", "Symbole anordnen"),
    "Les raccourcis ajoutés se retirent d’un clic droit. Un clic droit sur une application du menu Démarrer crée aussi son raccourci.": (
        "Added shortcuts are removed with a right-click. Right-clicking an app in the Start menu also creates its shortcut.",
        "Los accesos directos añadidos se quitan con un clic derecho. Un clic derecho en una aplicación del menú Inicio también crea su acceso directo.",
        "Hinzugefügte Verknüpfungen werden per Rechtsklick entfernt. Ein Rechtsklick auf eine App im Startmenü erstellt ebenfalls ihre Verknüpfung."),
    "Taille": ("Size", "Tamaño", "Größe"),
    "Petite": ("Small", "Pequeña", "Klein"),
    "Moyenne": ("Medium", "Mediana", "Mittel"),
    "Grande": ("Large", "Grande", "Groß"),
    "Très grande": ("Extra large", "Muy grande", "Sehr groß"),
    "Alignement": ("Alignment", "Alineación", "Ausrichtung"),
    "Centré": ("Center", "Centrado", "Zentriert"),
    "Style": ("Style", "Estilo", "Stil"),
    "Classique, sur toute la largeur": ("Classic, full width", "Clásica, a lo ancho", "Klassisch, volle Breite"),
    "Flottante, au plus juste": ("Floating, fitted", "Flotante, ajustada", "Schwebend, angepasst"),
    "Barre d’état en haut, dock en bas": ("Status bar at the top, dock at the bottom", "Barra de estado arriba, dock abajo", "Statusleiste oben, Dock unten"),
    "En haut : l’heure, l’état et les notifications ; en bas : Démarrer, la recherche et les fenêtres.": (
        "Top: clock, status and notifications. Bottom: Start, search and windows.",
        "Arriba: la hora, el estado y las notificaciones; abajo: Inicio, la búsqueda y las ventanas.",
        "Oben: Uhr, Status und Benachrichtigungen; unten: Start, Suche und Fenster."),
    "Masquer automatiquement la barre des tâches": ("Automatically hide the taskbar", "Ocultar automáticamente la barra de tareas", "Taskleiste automatisch ausblenden"),
    "Elle revient quand le pointeur touche le bord de l’écran.": ("It comes back when the pointer touches the screen edge.",
        "Vuelve cuando el puntero toca el borde de la pantalla.", "Sie erscheint wieder, wenn der Zeiger den Bildschirmrand berührt."),
    "Afficher le nom des fenêtres": ("Show window names", "Mostrar el nombre de las ventanas", "Fensternamen anzeigen"),
    "Le titre de chaque fenêtre ouverte à côté de son icône.": ("Each open window’s title next to its icon.",
        "El título de cada ventana abierta junto a su icono.", "Der Titel jedes offenen Fensters neben seinem Symbol."),
    "Flottante : la barre prend la largeur de ses boutons, coins arrondis, au centre ou à gauche selon l’alignement.": ("Floating: the taskbar is as wide as its buttons, with rounded corners, centered or on the left depending on the alignment.", "Flotante: la barra ocupa el ancho de sus botones, con esquinas redondeadas, en el centro o a la izquierda según la alineación.", "Schwebend: Die Taskleiste ist so breit wie ihre Schaltflächen, mit abgerundeten Ecken, mittig oder links je nach Ausrichtung."),
    "Recherche": ("Search", "Búsqueda", "Suche"),
    "Zone de recherche": ("Search box", "Cuadro de búsqueda", "Suchfeld"),
    "Icône seule": ("Icon only", "Solo icono", "Nur Symbol"),
    "Masquée": ("Hidden", "Oculta", "Ausgeblendet"),
    "Windows + S ouvre toujours la recherche, même masquée.": ("Windows + S always opens search, even when hidden.", "Windows + S siempre abre la búsqueda, aunque esté oculta.", "Windows + S öffnet die Suche immer, auch wenn sie ausgeblendet ist."),
    "À gauche": ("Left", "A la izquierda", "Links"),
    "À gauche de l’écran": ("Left of the screen", "Izquierda de la pantalla", "Links am Bildschirm"),
    "À droite de l’écran": ("Right of the screen", "Derecha de la pantalla", "Rechts am Bildschirm"),
    "Barre verticale : toujours classique. « Centré » place ses boutons au milieu de la hauteur, « À gauche » en haut.": ("Vertical taskbar: always classic. “Centered” puts its buttons in the middle of its height, “Left” at the top.", "Barra vertical: siempre clásica. «Centrada» coloca sus botones a media altura; «A la izquierda», arriba.", "Senkrechte Taskleiste: immer klassisch. „Zentriert“ setzt die Schaltflächen in die Mitte der Höhe, „Links“ nach oben."),
    "Icône du menu Démarrer": ("Start menu icon", "Icono del menú Inicio", "Startmenü-Symbol"),
    "Choisir une image…": ("Choose an image…", "Elegir una imagen…", "Bild auswählen…"),
    "Icône Winlux": ("Winlux icon", "Icono de Winlux", "Winlux-Symbol"),
    "Rétablir l’apparence par défaut": ("Restore the default look", "Restablecer la apariencia predeterminada", "Standarddarstellung wiederherstellen"),
    "Images": ("Images", "Imágenes", "Bilder"),
    # Lecteurs réseau
    "Lecteurs connectés": ("Connected drives", "Unidades conectadas", "Verbundene Laufwerke"),
    "Aucun lecteur réseau pour l’instant.": ("No network drive yet.", "Todavía no hay unidades de red.", "Noch kein Netzlaufwerk."),
    "En ligne": ("Online", "En línea", "Online"),
    "Hors ligne": ("Offline", "Sin conexión", "Offline"),
    "Connexion…": ("Connecting…", "Conectando…", "Verbindung wird hergestellt…"),
    "Mot de passe requis": ("Password required", "Contraseña requerida", "Kennwort erforderlich"),
    "Libre : {free}": ("Free: {free}", "Libre: {free}", "Frei: {free}"),
    "Connecter un lecteur réseau": ("Map a network drive", "Conectar a una unidad de red", "Netzlaufwerk verbinden"),
    "Type de connexion": ("Connection type", "Tipo de conexión", "Verbindungstyp"),
    "Serveur": ("Server", "Servidor", "Server"),
    "Port (facultatif)": ("Port (optional)", "Puerto (opcional)", "Port (optional)"),
    "Nom d’utilisateur": ("User name", "Nombre de usuario", "Benutzername"),
    "Mot de passe": ("Password", "Contraseña", "Kennwort"),
    "Dossier distant": ("Remote folder", "Carpeta remota", "Remoteordner"),
    "Nom affiché": ("Display name", "Nombre para mostrar", "Anzeigename"),
    "Lettre": ("Letter", "Letra", "Buchstabe"),
    "Se reconnecter à l’ouverture de session": ("Reconnect at sign-in", "Volver a conectar al iniciar sesión", "Bei der Anmeldung erneut verbinden"),
    "Mémoriser le mot de passe": ("Remember the password", "Recordar la contraseña", "Kennwort speichern"),
    "Tester": ("Test", "Probar", "Testen"),
    "Indiquez l’adresse du serveur.": ("Enter the server address.", "Indique la dirección del servidor.", "Geben Sie die Serveradresse ein."),
    "Le mot de passe est chiffré et ne quitte jamais cet ordinateur.": ("The password is encrypted and never leaves this computer.", "La contraseña se cifra y nunca sale de este equipo.", "Das Kennwort wird verschlüsselt und verlässt diesen Computer nie."),
    "Supprimer le lecteur {letter}: ?": ("Remove drive {letter}:?", "¿Eliminar la unidad {letter}:?", "Laufwerk {letter}: entfernen?"),
    # Mises à jour système
    "Logiciels et pilotes Linux": ("Linux software and drivers", "Software y controladores de Linux", "Linux-Software und Treiber"),
    "Installation des mises à jour": ("Installing updates", "Instalación de actualizaciones", "Installation von Updates"),
    "Automatique": ("Automatic", "Automática", "Automatisch"),
    "Manuelle (je choisis quand)": ("Manual (I choose when)", "Manual (yo elijo cuándo)", "Manuell (ich entscheide wann)"),
    "Planifiée": ("Scheduled", "Programada", "Geplant"),
    "Chaque jour à {hour} h": ("Every day at {hour}:00", "Todos los días a las {hour}:00", "Täglich um {hour}:00 Uhr"),
    "Chaque {day} à {hour} h": ("Every {day} at {hour}:00", "Cada {day} a las {hour}:00", "Jeden {day} um {hour}:00 Uhr"),
    "Heure −": ("Hour −", "Hora −", "Stunde −"),
    "Heure +": ("Hour +", "Hora +", "Stunde +"),
    "Changer de jour": ("Change day", "Cambiar de día", "Tag ändern"),
    "lundi": ("Monday", "lunes", "Montag"), "mardi": ("Tuesday", "martes", "Dienstag"),
    "mercredi": ("Wednesday", "miércoles", "Mittwoch"), "jeudi": ("Thursday", "jueves", "Donnerstag"),
    "vendredi": ("Friday", "viernes", "Freitag"), "samedi": ("Saturday", "sábado", "Samstag"),
    "dimanche": ("Sunday", "domingo", "Sonntag"),
    "Dernière recherche : {date}": ("Last checked: {date}", "Última búsqueda: {date}", "Zuletzt gesucht: {date}"),
    "jamais": ("never", "nunca", "nie"),
    "Aucune recherche pour l’instant.": ("Not checked yet.", "Todavía no se ha buscado.", "Noch nicht gesucht."),
    "Votre système est à jour.": ("Your system is up to date.", "El sistema está actualizado.", "Ihr System ist auf dem neuesten Stand."),
    # #1324 : accord du nombre et liste lisible, repliée.
    "1 mise à jour disponible": ("1 update available", "1 actualización disponible", "1 Update verfügbar"),
    "{count} mises à jour disponibles": ("{count} updates available", "{count} actualizaciones disponibles", "{count} Updates verfügbar"),
    "Programmes et bibliothèques du système, installés ensemble par « Tout installer ».": ("System programs and libraries, installed together by “Install all”.", "Programas y bibliotecas del sistema, instalados juntos con «Instalar todo».", "Systemprogramme und -bibliotheken, die „Alle installieren“ gemeinsam installiert."),
    "Voir les paquets ({count})": ("Show packages ({count})", "Ver los paquetes ({count})", "Pakete anzeigen ({count})"),
    "Rechercher des mises à jour": ("Check for updates", "Buscar actualizaciones", "Nach Updates suchen"),
    "Tout installer": ("Install all", "Instalar todo", "Alle installieren"),
    "Recherche ou installation en cours…": ("Checking or installing…", "Buscando o instalando…", "Suche oder Installation läuft…"),
    "Journal": ("Log", "Registro", "Protokoll"),
    "Les mises à jour de Winlux lui-même sont dans « Mise à jour OS ».": ("Updates to Winlux itself are under “OS update”.", "Las actualizaciones del propio Winlux están en «Actualización del SO».", "Updates von Winlux selbst finden Sie unter „OS-Update“."),
    # Son avancé
    "Sortie": ("Output", "Salida", "Ausgabe"),
    "Matériel et pilotes": ("Hardware and drivers", "Hardware y controladores", "Hardware und Treiber"),
    "Aucun haut-parleur, casque ni micro n’est reconnu sur ce PC. Si l’ordinateur en a, son pilote ou son micrologiciel audio manque : la page Matériel et pilotes l’installe.": (
        "No speakers, headphones or microphone are recognized on this PC. If the computer has them, its audio driver or firmware is missing: the Hardware and drivers page installs it.",
        "No se reconoce ningún altavoz, auricular ni micrófono en este PC. Si el equipo los tiene, falta su controlador o firmware de audio: la página Hardware y controladores lo instala.",
        "Auf diesem PC werden keine Lautsprecher, Kopfhörer oder Mikrofone erkannt. Wenn der Computer welche hat, fehlt der Audiotreiber oder die Firmware: Die Seite Hardware und Treiber installiert sie."),
    "Entrée": ("Input", "Entrada", "Eingabe"),
    "Haut-parleurs ou casque": ("Speakers or headphones", "Altavoces o auriculares", "Lautsprecher oder Kopfhörer"),
    "Micro": ("Microphone", "Micrófono", "Mikrofon"),
    "Volume": ("Volume", "Volumen", "Lautstärke"),
    "Muet": ("Mute", "Silencio", "Stumm"),
    "Mélangeur de volume": ("Volume mixer", "Mezclador de volumen", "Lautstärkemixer"),
    "Son de démarrage": ("Startup sound", "Sonido de inicio", "Startsound"),
    "Jouer un son à l’ouverture de session": ("Play a sound when you sign in", "Reproducir un sonido al iniciar sesión", "Beim Anmelden einen Ton abspielen"),
    "Un son court et doux, une fois par session.": ("A short, soft sound, once per session.", "Un sonido corto y suave, una vez por sesión.", "Ein kurzer, sanfter Ton, einmal pro Sitzung."),
    "Son": ("Sound", "Sonido", "Sound"),
    "Écouter": ("Listen", "Escuchar", "Anhören"),
    "Aucune application ne joue de son pour l’instant.": ("No app is playing sound right now.", "Ninguna aplicación reproduce sonido ahora.", "Zurzeit gibt keine App Ton wieder."),
    # Gestionnaire de fichiers
    "Explorateur de fichiers": ("File Explorer", "Explorador de archivos", "Datei-Explorer"),
    "Afficher les fichiers et dossiers cachés": ("Show hidden files and folders", "Mostrar archivos y carpetas ocultos", "Ausgeblendete Dateien und Ordner anzeigen"),
    "Afficher les extensions des noms de fichiers": ("Show file name extensions", "Mostrar extensiones de nombre de archivo", "Dateinamenerweiterungen anzeigen"),
    "Affichage par défaut": ("Default view", "Vista predeterminada", "Standardansicht"),
    "Très grandes icônes": ("Extra large icons", "Iconos muy grandes", "Extra große Symbole"),
    "Grandes icônes": ("Large icons", "Iconos grandes", "Große Symbole"),
    "Icônes moyennes": ("Medium icons", "Iconos medianos", "Mittelgroße Symbole"),
    "Petites icônes": ("Small icons", "Iconos pequeños", "Kleine Symbole"),
    "Liste": ("List", "Lista", "Liste"),
    "Détails": ("Details", "Detalles", "Details"),
    "Mosaïques": ("Tiles", "Mosaicos", "Kacheln"),
    "S’applique aux prochaines fenêtres de l’Explorateur et aux programmes Windows.": ("Applies to new File Explorer windows and to Windows programs.", "Se aplica a las nuevas ventanas del Explorador y a los programas de Windows.", "Gilt für neue Explorer-Fenster und für Windows-Programme."),
    "Ouvrir l’Explorateur": ("Open File Explorer", "Abrir el Explorador", "Explorer öffnen"),
    # Localisation
    "Langue de l’interface": ("Display language", "Idioma de la interfaz", "Anzeigesprache"),
    "La langue s’applique à tout le bureau à la prochaine ouverture de session.": ("The language applies to the whole desktop at the next sign-in.", "El idioma se aplica a todo el escritorio en el próximo inicio de sesión.", "Die Sprache gilt ab der nächsten Anmeldung für den ganzen Desktop."),
    "Disposition du clavier": ("Keyboard layout", "Distribución del teclado", "Tastaturlayout"),
    "Fuseau horaire": ("Time zone", "Zona horaria", "Zeitzone"),
    "Fuseau horaire inconnu : choisissez-le dans la liste.": ("Unknown time zone: choose it from the list.", "Zona horaria desconocida: elíjala de la lista.", "Unbekannte Zeitzone: Wählen Sie sie aus der Liste."),
    "Date et heure actuelles : {now}": ("Current date and time: {now}", "Fecha y hora actuales: {now}", "Aktuelles Datum und Uhrzeit: {now}"),
    "Français (France)": ("French (France)", "Francés (Francia)", "Französisch (Frankreich)"),
    "Français (AZERTY)": ("French (AZERTY)", "Francés (AZERTY)", "Französisch (AZERTY)"),
    "Anglais (États-Unis, QWERTY)": ("English (US, QWERTY)", "Inglés (EE. UU., QWERTY)", "Englisch (USA, QWERTY)"),
    "Anglais (Royaume-Uni)": ("English (UK)", "Inglés (Reino Unido)", "Englisch (Vereinigtes Königreich)"),
    "Allemand (QWERTZ)": ("German (QWERTZ)", "Alemán (QWERTZ)", "Deutsch (QWERTZ)"),
    "Espagnol": ("Spanish", "Español", "Spanisch"),
    "Italien": ("Italian", "Italiano", "Italienisch"),
    "Portugais": ("Portuguese", "Portugués", "Portugiesisch"),
    "Belge (AZERTY)": ("Belgian (AZERTY)", "Belga (AZERTY)", "Belgisch (AZERTY)"),
    "Suisse (QWERTZ)": ("Swiss (QWERTZ)", "Suizo (QWERTZ)", "Schweiz (QWERTZ)"),
    "Français (Canada)": ("French (Canada)", "Francés (Canadá)", "Französisch (Kanada)"),
    "Portugais (Brésil)": ("Portuguese (Brazil)", "Portugués (Brasil)", "Portugiesisch (Brasilien)"),
    # Accessibilité
    "Vision": ("Vision", "Visión", "Sehen"),
    "Thème de contraste": ("Contrast theme", "Tema de contraste", "Kontrastdesign"),
    "Aucun": ("None", "Ninguno", "Keins"),
    "Aquatique": ("Aquatic", "Acuático", "Aquatisch"),
    "Désert": ("Desert", "Desierto", "Wüste"),
    "Crépuscule": ("Dusk", "Crepúsculo", "Dämmerung"),
    "Ciel nocturne": ("Night sky", "Cielo nocturno", "Nachthimmel"),
    "Taille du pointeur": ("Mouse pointer size", "Tamaño del puntero", "Zeigergröße"),
    "Effets d’animation": ("Animation effects", "Efectos de animación", "Animationseffekte"),
    "Interaction": ("Interaction", "Interacción", "Interaktion"),
    "Touches rémanentes": ("Sticky keys", "Teclas especiales", "Einrastfunktion"),
    "Appuyez sur Ctrl, Maj ou Alt l’une après l’autre au lieu de les maintenir.": ("Press Ctrl, Shift or Alt one at a time instead of holding them.", "Pulse Ctrl, Mayús o Alt de una en una en lugar de mantenerlas.", "Strg, Umschalt oder Alt nacheinander drücken statt gedrückt zu halten."),
    "Touches filtres": ("Filter keys", "Teclas filtro", "Anschlagverzögerung"),
    "Ignore les frappes trop brèves ou répétées.": ("Ignores brief or repeated keystrokes.", "Omite las pulsaciones breves o repetidas.", "Ignoriert kurze oder wiederholte Tastenanschläge."),
    "Narrateur (Orca)": ("Narrator (Orca)", "Narrador (Orca)", "Sprachausgabe (Orca)"),
    "Lit à voix haute ce qui est à l’écran.": ("Reads aloud what is on the screen.", "Lee en voz alta lo que aparece en pantalla.", "Liest vor, was auf dem Bildschirm steht."),
    "Le contraste et le pointeur s’appliquent aussi aux programmes Windows.": ("Contrast and pointer also apply to Windows programs.", "El contraste y el puntero también se aplican a los programas de Windows.", "Kontrast und Zeiger gelten auch für Windows-Programme."),
    # Effets visuels
    "Animer l’ouverture et la réduction des fenêtres et des menus.": ("Animate windows and menus opening and minimizing.", "Animar la apertura y minimización de ventanas y menús.", "Öffnen und Minimieren von Fenstern und Menüs animieren."),
    "Afficher le contenu des fenêtres pendant le redimensionnement": ("Show window contents while resizing", "Mostrar el contenido de las ventanas al cambiar el tamaño", "Fensterinhalt beim Ändern der Größe anzeigen"),
    "Lisser les polices de l’écran": ("Smooth edges of screen fonts", "Suavizar las fuentes de la pantalla", "Bildschirmschriftarten glätten"),
    "Rendu des polices": ("Font rendering", "Representación de fuentes", "Schriftdarstellung"),
    "Lissage léger": ("Slight hinting", "Suavizado ligero", "Leichte Glättung"),
    "Lissage complet": ("Full hinting", "Suavizado completo", "Volle Glättung"),
    "Sans ajustement": ("No hinting", "Sin ajuste", "Ohne Hinting"),
    # Programmes Windows
    "Programmes installés": ("Installed programs", "Programas instalados", "Installierte Programme"),
    "Aucun programme Windows installé pour l’instant. Double-cliquez sur un installateur .exe pour en ajouter un.": ("No Windows program installed yet. Double-click an .exe installer to add one.", "Todavía no hay ningún programa de Windows instalado. Haga doble clic en un instalador .exe para añadir uno.", "Noch kein Windows-Programm installiert. Doppelklicken Sie auf ein .exe-Installationsprogramm, um eines hinzuzufügen."),
    "Réglages d’un autre programme…": ("Settings for another program…", "Ajustes de otro programa…", "Einstellungen eines anderen Programms…"),
    "Programmes Windows (.exe)": ("Windows programs (.exe)", "Programas de Windows (.exe)", "Windows-Programme (.exe)"),
    "Échelle": ("Scale", "Escala", "Skalierung"),
    "Affichage": ("Display", "Pantalla", "Anzeige"),
    "Conserver": ("Keep", "Conservar", "Beibehalten"),
    "Rétablir": ("Revert", "Revertir", "Zurücksetzen"),
    "Conserver ce réglage d’affichage ? Retour au précédent dans {n} s.": ("Keep this display setting? Going back to the previous one in {n} s.", "¿Conservar este ajuste de pantalla? Se vuelve al anterior en {n} s.", "Diese Anzeigeeinstellung beibehalten? Rückkehr zur vorherigen in {n} s."),
    "Automatique (comme l’écran)": ("Automatic (same as screen)", "Automática (igual que la pantalla)", "Automatisch (wie Bildschirm)"),
    "Carte graphique": ("Graphics card", "Tarjeta gráfica", "Grafikkarte"),
    "GPU économie d’énergie": ("Power-saving GPU", "GPU de ahorro de energía", "Energiespar-GPU"),
    "GPU hautes performances": ("High-performance GPU", "GPU de alto rendimiento", "Hochleistungs-GPU"),
    "Journal de diagnostic": ("Diagnostic log", "Registro de diagnóstico", "Diagnoseprotokoll"),
    "Lancer": ("Run", "Ejecutar", "Starten"),
    "Ouvrir l’emplacement": ("Open file location", "Abrir ubicación", "Dateipfad öffnen"),
    "Installer ou désinstaller des programmes": ("Install or uninstall programs", "Instalar o desinstalar programas", "Programme installieren oder deinstallieren"),
    "Enregistrement impossible : le dossier du programme doit être accessible en écriture.": ("Unable to save: the program folder must be writable.", "No se puede guardar: la carpeta del programa debe admitir escritura.", "Speichern nicht möglich: Der Programmordner muss beschreibbar sein."),
    "Les réglages s’appliquent au prochain lancement du programme.": ("Settings apply the next time the program starts.", "Los ajustes se aplican la próxima vez que se inicie el programa.", "Die Einstellungen gelten beim nächsten Programmstart."),
    # Presse-papiers
    'Historique du presse-papiers': ('Clipboard history', 'Historial del portapapeles', 'Zwischenablageverlauf'),
    'Notifications': ('Notifications', 'Notificaciones', 'Benachrichtigungen'),
    'Recevoir les notifications des applications': ('Get notifications from apps', 'Recibir notificaciones de las aplicaciones', 'Benachrichtigungen von Apps erhalten'),
    'Coupées : rien ne s’affiche et rien n’est gardé dans le centre de notifications.': ('Off: nothing is shown and nothing is kept in the notification centre.', 'Desactivadas: no se muestra nada y no se guarda nada en el centro de notificaciones.', 'Aus: Es wird nichts angezeigt und nichts in der Mitteilungszentrale behalten.'),
    'Ne pas déranger': ('Do not disturb', 'No molestar', 'Nicht stören'),
    'Les notifications restent dans le centre, sans bulle ni son.': ('Notifications stay in the centre, with no banner or sound.', 'Las notificaciones se quedan en el centro, sin aviso ni sonido.', 'Benachrichtigungen bleiben in der Zentrale, ohne Banner und Ton.'),
    'Notifications des applications': ('Notifications from apps', 'Notificaciones de las aplicaciones', 'Benachrichtigungen von Apps'),
    'Les applications apparaissent ici après leur première notification.': ('Apps appear here after their first notification.', 'Las aplicaciones aparecen aquí tras su primera notificación.', 'Apps erscheinen hier nach ihrer ersten Benachrichtigung.'),
    'Afficher les bulles': ('Show banners', 'Mostrar avisos', 'Banner anzeigen'),
    'Jouer un son': ('Play a sound', 'Reproducir un sonido', 'Ton wiedergeben'),
    'Gardez plusieurs éléments copiés et retrouvez-les avec Windows + V.': ('Keep several copied items and find them with Windows + V.', 'Guarde varios elementos copiados y encuéntrelos con Windows + V.', 'Behalten Sie mehrere kopierte Elemente und finden Sie sie mit Windows + V.'),
    'Copier le texte d’une image': ('Copy text from an image', 'Copiar el texto de una imagen', 'Text aus einem Bild kopieren'),
    'Windows + Maj + T encadre une zone de l’écran et copie son texte ; la visionneuse d’images et le clic droit sur une image le proposent aussi.': (
        'Windows + Shift + T lets you draw a box on the screen and copies its text; the image viewer and right-clicking an image offer it too.',
        'Windows + Mayús + T enmarca una zona de la pantalla y copia su texto; el visor de imágenes y el clic derecho en una imagen también lo ofrecen.',
        'Windows + Umschalt + T markiert einen Bildschirmbereich und kopiert seinen Text; die Bildanzeige und der Rechtsklick auf ein Bild bieten es ebenfalls an.'),
    'Reconnaissance de texte installée': ('Text recognition installed', 'Reconocimiento de texto instalado', 'Texterkennung installiert'),
    'Reconnaissance de texte': ('Text recognition', 'Reconocimiento de texto', 'Texterkennung'),
    'Téléchargée à la première utilisation (environ 15 Mo), en français, anglais, espagnol et allemand.': (
        'Downloaded on first use (about 15 MB), in French, English, Spanish and German.',
        'Se descarga en el primer uso (unos 15 MB), en francés, inglés, español y alemán.',
        'Wird bei der ersten Verwendung heruntergeladen (etwa 15 MB), auf Französisch, Englisch, Spanisch und Deutsch.'),
    'français': ('French', 'francés', 'Französisch'),
    'anglais': ('English', 'inglés', 'Englisch'),
    'espagnol': ('Spanish', 'español', 'Spanisch'),
    'allemand': ('German', 'alemán', 'Deutsch'),
    'Automatique : clair le jour, sombre le soir': ('Automatic: light by day, dark in the evening', 'Automático: claro de día, oscuro por la noche', 'Automatisch: tagsüber hell, abends dunkel'),
    'Lever et coucher du soleil calculés pour votre fuseau horaire.': ('Sunrise and sunset calculated for your time zone.', 'Amanecer y atardecer calculados para su zona horaria.', 'Sonnenauf- und -untergang für Ihre Zeitzone berechnet.'),
    'Personnaliser l’arrière-plan': ('Personalize your background', 'Personalizar el fondo', 'Hintergrund anpassen'),
    'Image': ('Picture', 'Imagen', 'Bild'),
    'Diaporama': ('Slideshow', 'Presentación', 'Diashow'),
    'Winlux Aube le jour, Winlux Nuit le soir': ('Winlux Dawn by day, Winlux Night in the evening', 'Winlux Amanecer de día, Winlux Noche por la noche', 'Winlux Morgen tagsüber, Winlux Nacht am Abend'),
    'Dossier des images': ('Picture folder', 'Carpeta de imágenes', 'Bildordner'),
    'Aucun dossier choisi.': ('No folder chosen.', 'No se eligió ninguna carpeta.', 'Kein Ordner ausgewählt.'),
    'Changer d’image toutes les': ('Change picture every', 'Cambiar de imagen cada', 'Bild wechseln alle'),
    '10 secondes': ('10 seconds', '10 segundos', '10 Sekunden'),
    '20 secondes': ('20 seconds', '20 segundos', '20 Sekunden'),
    '30 secondes': ('30 seconds', '30 segundos', '30 Sekunden'),
    '1 minute': ('1 minute', '1 minuto', '1 Minute'),
    '10 minutes': ('10 minutes', '10 minutos', '10 Minuten'),
    '30 minutes': ('30 minutes', '30 minutos', '30 Minuten'),
    '1 heure': ('1 hour', '1 hora', '1 Stunde'),
    '6 heures': ('6 hours', '6 horas', '6 Stunden'),
    '1 jour': ('1 day', '1 día', '1 Tag'),
    'Ordre aléatoire': ('Shuffle the picture order', 'Orden aleatorio', 'Zufällige Reihenfolge'),
    'Image suivante': ('Next picture', 'Imagen siguiente', 'Nächstes Bild'),
    'Thèmes': ('Themes', 'Temas', 'Designs'),
    'Enregistrez votre fond, votre couleur d’accentuation, la taille de la barre et les sons en un fichier à partager.': (
        'Save your background, accent color, taskbar size and sounds in one file to share.',
        'Guarde su fondo, su color de énfasis, el tamaño de la barra y los sonidos en un archivo para compartir.',
        'Speichern Sie Hintergrund, Akzentfarbe, Taskleistengröße und Sounds in einer Datei zum Teilen.'),
    'Thèmes Winlux': ('Winlux themes', 'Temas de Winlux', 'Winlux-Designs'),
    'Enregistrer le thème': ('Save theme', 'Guardar tema', 'Design speichern'),
    'Enregistrer le thème…': ('Save theme…', 'Guardar tema…', 'Design speichern…'),
    'Appliquer un thème': ('Apply a theme', 'Aplicar un tema', 'Design anwenden'),
    'Appliquer un thème…': ('Apply a theme…', 'Aplicar un tema…', 'Design anwenden…'),
    'Mon thème': ('My theme', 'Mi tema', 'Mein Design'),
    'Effacer les données du presse-papiers': ('Clear clipboard data', 'Borrar los datos del portapapeles', 'Zwischenablagedaten löschen'),
    'Efface tout l’historique, sauf les éléments épinglés.': ('Clears the whole history except pinned items.', 'Borra todo el historial excepto los elementos anclados.', 'Löscht den gesamten Verlauf außer angehefteten Elementen.'),
    'Effacer': ('Clear', 'Borrar', 'Löschen'),
    # Éclairage nocturne (Écran)
    'Éclairage nocturne': ('Night light', 'Luz nocturna', 'Nachtmodus'),
    'Des couleurs plus chaudes le soir reposent les yeux et aident à s’endormir.': ('Warmer colours in the evening rest your eyes and help you fall asleep.', 'Los colores más cálidos por la noche descansan la vista y ayudan a dormir.', 'Wärmere Farben am Abend schonen die Augen und helfen beim Einschlafen.'),
    'Activer maintenant': ('Turn on now', 'Activar ahora', 'Jetzt einschalten'),
    'Intensité': ('Strength', 'Intensidad', 'Stärke'),
    'Planifier l’éclairage nocturne': ('Schedule night light', 'Programar la luz nocturna', 'Nachtmodus planen'),
    'Jamais': ('Never', 'Nunca', 'Nie'),
    'Du coucher au lever du soleil ({sunset} – {sunrise})': ('Sunset to sunrise ({sunset} – {sunrise})', 'Del atardecer al amanecer ({sunset} – {sunrise})', 'Sonnenuntergang bis Sonnenaufgang ({sunset} – {sunrise})'),
    'Définir les heures': ('Set hours', 'Establecer horas', 'Uhrzeiten festlegen'),
    'Activer à': ('Turn on at', 'Activar a las', 'Einschalten um'),
    'Désactiver à': ('Turn off at', 'Desactivar a las', 'Ausschalten um'),
    'Heures calculées pour votre fuseau horaire, sans connexion à Internet.': ('Times calculated for your time zone, without an Internet connection.', 'Horas calculadas para su zona horaria, sin conexión a Internet.', 'Zeiten für Ihre Zeitzone berechnet, ohne Internetverbindung.'),
    'Fuseau horaire sans coordonnées : 20:00 – 07:00 par défaut.': ('Time zone without coordinates: 20:00 – 07:00 by default.', 'Zona horaria sin coordenadas: 20:00 – 07:00 por defecto.', 'Zeitzone ohne Koordinaten: standardmäßig 20:00 – 07:00.'),
    # Widgets (Windows + W)
    'Widgets': ('Widgets', 'Widgets', 'Widgets'),
    'Windows + W ouvre le volet : météo, agenda, état du PC, pense-bête, photos et minuteur.': ('Windows + W opens the panel: weather, agenda, PC status, sticky note, photos and timer.', 'Windows + W abre el panel: tiempo, agenda, estado del equipo, nota adhesiva, fotos y temporizador.', 'Windows + W öffnet den Bereich: Wetter, Termine, PC-Status, Notizzettel, Fotos und Timer.'),
    'Autres icônes de la barre d’état système': ('Other system tray icons', 'Otros iconos de la bandeja del sistema', 'Weitere Symbole im Infobereich'),
    'Aucune pour l’instant : chaque programme qui affiche une icône près de l’heure apparaît ici.': ('None yet: every program that shows an icon next to the clock appears here.', 'Ninguno por ahora: cada programa que muestra un icono junto a la hora aparece aquí.', 'Noch keine: Jedes Programm, das ein Symbol neben der Uhr anzeigt, erscheint hier.'),
    'Désactivée, l’icône se range derrière la flèche, à côté du réseau. Un clic sur la flèche la montre.': ('When off, the icon goes behind the arrow next to the network icon. Click the arrow to show it.', 'Desactivado, el icono se guarda tras la flecha, junto a la red. Un clic en la flecha lo muestra.', 'Ausgeschaltet wandert das Symbol hinter den Pfeil neben dem Netzwerksymbol. Ein Klick auf den Pfeil zeigt es.'),
    'Bouton Widgets dans la barre des tâches': ('Widgets button on the taskbar', 'Botón Widgets en la barra de tareas', 'Widgets-Schaltfläche in der Taskleiste'),
    'Affiche la météo ; un clic ouvre les widgets.': ('Shows the weather; a click opens the widgets.', 'Muestra el tiempo; un clic abre los widgets.', 'Zeigt das Wetter; ein Klick öffnet die Widgets.'),
    'Lieu de la météo': ('Weather location', 'Ubicación del tiempo', 'Wetterort'),
    'Vide : d’après la connexion Internet. Données de wttr.in.': ('Empty: based on the Internet connection. Data from wttr.in.', 'Vacío: según la conexión a Internet. Datos de wttr.in.', 'Leer: anhand der Internetverbindung. Daten von wttr.in.'),
    'Météo en ligne': ('Online weather', 'Tiempo en línea', 'Onlinewetter'),
    'Désactivée par défaut. Activée, le service wttr.in reçoit votre adresse IP et le lieu.': ('Off by default. When on, the wttr.in service receives your IP address and the place.', 'Desactivado de forma predeterminada. Activado, el servicio wttr.in recibe su dirección IP y el lugar.', 'Standardmäßig aus. Eingeschaltet erhält der Dienst wttr.in Ihre IP-Adresse und den Ort.'),
    'Unité de température': ('Temperature unit', 'Unidad de temperatura', 'Temperatureinheit'),
    'Celsius (°C)': ('Celsius (°C)', 'Celsius (°C)', 'Celsius (°C)'),
    'Fahrenheit (°F)': ('Fahrenheit (°F)', 'Fahrenheit (°F)', 'Fahrenheit (°F)'),
    'Dossier des photos': ('Photos folder', 'Carpeta de fotos', 'Fotoordner'),
    'Choisir un dossier…': ('Choose a folder…', 'Elegir una carpeta…', 'Ordner auswählen…'),
    'Images du compte': ('Account pictures', 'Imágenes de la cuenta', 'Bilder des Kontos'),
    'Ouvrir les widgets': ('Open widgets', 'Abrir widgets', 'Widgets öffnen'),
    'Rétablir les widgets par défaut': ('Restore default widgets', 'Restablecer los widgets predeterminados', 'Standard-Widgets wiederherstellen'),
    # Assistant IA (#286) : Claude, ChatGPT, IA locale
    'Un bouton dans la barre des tâches, et Windows+C, pour poser une question sur Winlux. Activez un ou plusieurs assistants ; s’il y en a plusieurs, on choisit dans le panneau.': ('A button on the taskbar, and Windows+C, to ask a question about Winlux. Turn on one or more assistants; with several, you choose in the panel.', 'Un botón en la barra de tareas, y Windows+C, para preguntar sobre Winlux. Active uno o varios asistentes; si hay varios, se elige en el panel.', 'Eine Schaltfläche in der Taskleiste und Windows+C, um Fragen zu Winlux zu stellen. Aktivieren Sie einen oder mehrere Assistenten; bei mehreren wählen Sie im Fenster.'),
    'Claude': ('Claude', 'Claude', 'Claude'),
    'ChatGPT': ('ChatGPT', 'ChatGPT', 'ChatGPT'),
    'IA locale': ('Local AI', 'IA local', 'Lokale KI'),
    'Le modèle d’Anthropic, avec votre compte Claude. Le plus fin pour expliquer pourquoi un programme .exe ne s’ouvre pas.': ('Anthropic’s model, with your Claude account. The sharpest at explaining why an .exe program won’t open.', 'El modelo de Anthropic, con su cuenta de Claude. El más preciso para explicar por qué no se abre un programa .exe.', 'Das Modell von Anthropic mit Ihrem Claude-Konto. Erklärt am genauesten, warum ein .exe-Programm nicht startet.'),
    'Le modèle d’OpenAI, avec votre compte ChatGPT.': ('OpenAI’s model, with your ChatGPT account.', 'El modelo de OpenAI, con su cuenta de ChatGPT.', 'Das Modell von OpenAI mit Ihrem ChatGPT-Konto.'),
    'Une petite IA qui tourne sur ce PC, sans compte ni Internet. Trois agents : retrouver un fichier et l’ouvrir dans l’Explorateur, changer un réglage, aider sur un programme.': ('A small AI that runs on this PC, with no account or Internet. Three agents: find a file and open it in File Explorer, change a setting, help with a program.', 'Una pequeña IA que funciona en este equipo, sin cuenta ni Internet. Tres agentes: encontrar un archivo y abrirlo en el Explorador, cambiar un ajuste, ayudar con un programa.', 'Eine kleine KI, die auf diesem PC läuft, ohne Konto und ohne Internet. Drei Agenten: eine Datei finden und im Explorer öffnen, eine Einstellung ändern, bei einem Programm helfen.'),
    'À l’activation, Claude Code est téléchargé s’il manque (environ 300 Mo), puis vous vous connectez à votre compte Claude (Google, e-mail…).': ('When you turn it on, Claude Code is downloaded if needed (about 300 MB), then you sign in to your Claude account (Google, email…).', 'Al activarlo, se descarga Claude Code si falta (unos 300 MB) y luego inicia sesión en su cuenta de Claude (Google, correo…).', 'Beim Aktivieren wird Claude Code bei Bedarf heruntergeladen (etwa 300 MB), dann melden Sie sich bei Ihrem Claude-Konto an (Google, E-Mail…).'),
    'À l’activation, Codex, l’outil officiel d’OpenAI, est téléchargé (environ 170 Mo), puis vous vous connectez à votre compte ChatGPT (Google, e-mail…).': ('When you turn it on, Codex, OpenAI’s official tool, is downloaded (about 170 MB), then you sign in to your ChatGPT account (Google, email…).', 'Al activarlo, se descarga Codex, la herramienta oficial de OpenAI (unos 170 MB), y luego inicia sesión en su cuenta de ChatGPT (Google, correo…).', 'Beim Aktivieren wird Codex, das offizielle Werkzeug von OpenAI, heruntergeladen (etwa 170 MB), dann melden Sie sich bei Ihrem ChatGPT-Konto an (Google, E-Mail…).'),
    'Compte {name}': ('{name} account', 'Cuenta de {name}', '{name}-Konto'),
    'Modèle': ('Model', 'Modelo', 'Modell'),
    'Supprimer l’IA locale': ('Remove the local AI', 'Eliminar la IA local', 'Lokale KI entfernen'),
    'Pas encore téléchargé': ('Not downloaded yet', 'Aún no descargado', 'Noch nicht heruntergeladen'),
    'Terminer l’installation': ('Finish installing', 'Terminar la instalación', 'Installation abschließen'),
    'Vérification de la connexion…': ('Checking the sign-in…', 'Comprobando el inicio de sesión…', 'Anmeldung wird geprüft…'),
    'Connecté au compte': ('Signed in', 'Sesión iniciada', 'Angemeldet'),
    'Connecté : {account}': ('Signed in: {account}', 'Sesión iniciada: {account}', 'Angemeldet: {account}'),
    'Non connecté': ('Not signed in', 'Sin iniciar sesión', 'Nicht angemeldet'),
    'Activation en cours dans sa fenêtre.': ('Turning on in its own window.', 'Activación en curso en su ventana.', 'Wird in seinem eigenen Fenster aktiviert.'),
    'Afficher la fenêtre d’activation': ('Show the setup window', 'Mostrar la ventana de activación', 'Aktivierungsfenster anzeigen'),
    'Ouvrir l’assistant': ('Open the assistant', 'Abrir el asistente', 'Assistent öffnen'),
    'Se connecter au compte': ('Sign in', 'Iniciar sesión', 'Anmelden'),
    'Ce qui est envoyé': ('What is sent', 'Qué se envía', 'Was gesendet wird'),
    'Claude et ChatGPT : seuls votre question et la conversation en cours partent vers Anthropic ou OpenAI. Rien n’est gardé sur ce PC une fois la fenêtre fermée.': ('Claude and ChatGPT: only your question and the current conversation go to Anthropic or OpenAI. Nothing is kept on this PC once the window is closed.', 'Claude y ChatGPT: solo su pregunta y la conversación actual se envían a Anthropic u OpenAI. No se guarda nada en este equipo al cerrar la ventana.', 'Claude und ChatGPT: Nur Ihre Frage und das aktuelle Gespräch gehen an Anthropic oder OpenAI. Nach dem Schließen des Fensters bleibt nichts auf diesem PC gespeichert.'),
    'Ils ne lisent rien et ne changent rien tout seuls : chaque lecture (journal d’un programme, recherche de fichier) vous montre le texte exact avant l’envoi.': ('They read and change nothing on their own: each read (a program’s log, a file search) shows you the exact text before it is sent.', 'No leen ni cambian nada por sí solos: cada lectura (registro de un programa, búsqueda de archivos) le muestra el texto exacto antes del envío.', 'Sie lesen und ändern nichts von selbst: Jeder Lesezugriff (Protokoll eines Programms, Dateisuche) zeigt Ihnen vor dem Senden den genauen Text.'),
    'IA locale : rien ne quitte ce PC. Ce qu’elle lit (recherche de fichier, journal) vous est montré.': ('Local AI: nothing leaves this PC. What it reads (file search, log) is shown to you.', 'IA local: nada sale de este equipo. Lo que lee (búsqueda de archivos, registro) se le muestra.', 'Lokale KI: Nichts verlässt diesen PC. Was sie liest (Dateisuche, Protokoll), wird Ihnen angezeigt.'),
    'Pour les trois, chaque action (réglage, dossier, page des Paramètres) attend votre clic sur « Faire ».': ('For all three, each action (setting, folder, Settings page) waits for your click on “Do it”.', 'Para los tres, cada acción (ajuste, carpeta, página de Configuración) espera su clic en «Hacerlo».', 'Bei allen dreien wartet jede Aktion (Einstellung, Ordner, Einstellungsseite) auf Ihren Klick auf „Ausführen“.'),
    'Les connexions à vos comptes sont gardées dans votre dossier personnel, lisibles par vous seul.': ('The sign-ins to your accounts are kept in your home folder, readable only by you.', 'Los inicios de sesión de sus cuentas se guardan en su carpeta personal, legibles solo por usted.', 'Die Anmeldungen bei Ihren Konten werden in Ihrem persönlichen Ordner gespeichert, nur für Sie lesbar.'),
    'Boutiques de logiciels': ('Software stores', 'Tiendas de programas', 'Software-Stores'),
    'Winlux ne fournit ni n’impose aucune boutique. Celles que vous activez s’ajoutent au Store : le nécessaire est téléchargé chez l’éditeur et vérifié, puis la boutique apparaît dans le menu Démarrer. Sans connexion, elle est ajoutée au démarrage suivant.': ('Winlux neither ships nor imposes any store. The ones you turn on are added to the Store: what they need is downloaded from the publisher and checked, then the store appears in the Start menu. Without a connection, it is added at the next startup.', 'Winlux no incluye ni impone ninguna tienda. Las que active se añaden a la Tienda: lo necesario se descarga del editor y se comprueba, y la tienda aparece en el menú Inicio. Sin conexión, se añade en el siguiente arranque.', 'Winlux liefert und erzwingt keinen Store. Die von Ihnen aktivierten werden dem Store hinzugefügt: Das Nötige wird beim Herausgeber heruntergeladen und geprüft, dann erscheint der Store im Startmenü. Ohne Verbindung wird er beim nächsten Start hinzugefügt.'),
    'Mises à jour du Store': ('Store updates', 'Actualizaciones de la Tienda', 'Store-Updates'),
    'Le Store peut se mettre à jour depuis GitHub, dans votre compte et sans mot de passe. Chaque version est signée par Winlux et vérifiée avant d’être utilisée ; sinon, le Store livré avec le système reste utilisé.': ('The Store can update itself from GitHub, in your account and without a password. Each version is signed by Winlux and checked before it is used; otherwise the Store shipped with the system stays in use.', 'La Tienda puede actualizarse desde GitHub, en su cuenta y sin contraseña. Cada versión está firmada por Winlux y se comprueba antes de usarla; si no, se sigue usando la Tienda incluida en el sistema.', 'Der Store kann sich aus GitHub aktualisieren, in Ihrem Konto und ohne Passwort. Jede Version ist von Winlux signiert und wird vor der Verwendung geprüft; andernfalls bleibt der mit dem System gelieferte Store in Gebrauch.'),
    'Version {n} téléchargée depuis GitHub': ('Version {n} downloaded from GitHub', 'Versión {n} descargada de GitHub', 'Version {n}, von GitHub heruntergeladen'),
    'Version livrée avec le système': ('Version shipped with the system', 'Versión incluida en el sistema', 'Mit dem System gelieferte Version'),
    'Version utilisée': ('Version in use', 'Versión en uso', 'Verwendete Version'),
    'La version {n} n’a pas démarré : le Store livré est utilisé à sa place.': ('Version {n} did not start: the shipped Store is used instead.', 'La versión {n} no se inició: se usa en su lugar la Tienda incluida.', 'Version {n} ist nicht gestartet: Stattdessen wird der gelieferte Store verwendet.'),
    'Rechercher au lancement du Store': ('Check when the Store opens', 'Buscar al abrir la Tienda', 'Beim Öffnen des Stores suchen'),
    'Au plus une fois toutes les 6 heures. Seule la description signée est lue ; une bulle signale une nouvelle version, rien n’est installé sans votre accord.': ('At most once every 6 hours. Only the signed description is read; a notification announces a new version, nothing is installed without your consent.', 'Como máximo una vez cada 6 horas. Solo se lee la descripción firmada; una notificación anuncia una nueva versión, no se instala nada sin su permiso.', 'Höchstens alle 6 Stunden. Nur die signierte Beschreibung wird gelesen; eine Benachrichtigung meldet eine neue Version, nichts wird ohne Ihre Zustimmung installiert.'),
    'Rechercher maintenant': ('Check now', 'Buscar ahora', 'Jetzt suchen'),
    'Installer la mise à jour': ('Install the update', 'Instalar la actualización', 'Update installieren'),
    'Revenir à la version précédente': ('Go back to the previous version', 'Volver a la versión anterior', 'Zur vorherigen Version zurückkehren'),
    'Revenir à la version livrée': ('Go back to the shipped version', 'Volver a la versión incluida', 'Zur gelieferten Version zurückkehren'),
    'Le Store est à jour.': ('The Store is up to date.', 'La Tienda está actualizada.', 'Der Store ist aktuell.'),
    'La version {n} du Store est disponible. Cliquez sur « Installer la mise à jour » pour voir sa source et son empreinte avant de l’installer.': ('Store version {n} is available. Click “Install the update” to see its source and fingerprint before installing it.', 'La versión {n} de la Tienda está disponible. Haga clic en «Instalar la actualización» para ver su origen y su huella antes de instalarla.', 'Store-Version {n} ist verfügbar. Klicken Sie auf „Update installieren“, um Quelle und Fingerabdruck vor der Installation zu sehen.'),
    'La version {n} du Store est installée. Elle sera utilisée à la prochaine ouverture du Store.': ('Store version {n} is installed. It will be used the next time the Store opens.', 'La versión {n} de la Tienda está instalada. Se usará la próxima vez que se abra la Tienda.', 'Store-Version {n} ist installiert. Sie wird beim nächsten Öffnen des Stores verwendet.'),
    'C’est fait. Le changement sera visible à la prochaine ouverture du Store.': ('Done. The change will show the next time the Store opens.', 'Hecho. El cambio se verá la próxima vez que se abra la Tienda.', 'Erledigt. Die Änderung ist beim nächsten Öffnen des Stores sichtbar.'),
    'GitHub ne répond pas ou vous n’êtes pas connecté. Le Store actuel est gardé.': ('GitHub is not responding or you are offline. The current Store is kept.', 'GitHub no responde o no tiene conexión. Se conserva la Tienda actual.', 'GitHub antwortet nicht oder Sie sind offline. Der aktuelle Store bleibt erhalten.'),
    'La signature de la version publiée ne correspond pas à la clé de Winlux : rien n’a été installé.': ('The signature of the published version does not match the Winlux key: nothing was installed.', 'La firma de la versión publicada no coincide con la clave de Winlux: no se instaló nada.', 'Die Signatur der veröffentlichten Version passt nicht zum Winlux-Schlüssel: Es wurde nichts installiert.'),
    'Un fichier téléchargé ne correspond pas à son empreinte SHA-256 : rien n’a été installé.': ('A downloaded file does not match its SHA-256 fingerprint: nothing was installed.', 'Un archivo descargado no coincide con su huella SHA-256: no se instaló nada.', 'Eine heruntergeladene Datei passt nicht zu ihrem SHA-256-Fingerabdruck: Es wurde nichts installiert.'),
    'La description publiée est illisible : rien n’a été installé.': ('The published description is unreadable: nothing was installed.', 'La descripción publicada es ilegible: no se instaló nada.', 'Die veröffentlichte Beschreibung ist unlesbar: Es wurde nichts installiert.'),
    'La version publiée est plus ancienne que celle utilisée : rien n’a été installé.': ('The published version is older than the one in use: nothing was installed.', 'La versión publicada es más antigua que la que está en uso: no se instaló nada.', 'Die veröffentlichte Version ist älter als die verwendete: Es wurde nichts installiert.'),
    'La clé de vérification du Store manque sur ce PC : les mises à jour depuis GitHub sont impossibles.': ('The Store verification key is missing on this PC: updates from GitHub are not possible.', 'Falta en este equipo la clave de verificación de la Tienda: no es posible actualizar desde GitHub.', 'Der Prüfschlüssel des Stores fehlt auf diesem PC: Updates von GitHub sind nicht möglich.'),
    'Aucune version précédente n’est gardée.': ('No previous version is kept.', 'No se conserva ninguna versión anterior.', 'Es wird keine vorherige Version aufbewahrt.'),
    'Mise à jour du Store refusée': ('Store update refused', 'Actualización de la Tienda rechazada', 'Store-Update abgelehnt'),
    'Source : {source}': ('Source: {source}', 'Origen: {source}', 'Quelle: {source}'),
    'Logiciels Windows': ('Windows software', 'Programas de Windows', 'Windows-Programme'),
    'Logiciels Linux': ('Linux software', 'Programas de Linux', 'Linux-Programme'),
    'En attente du réseau : ajoutée au prochain démarrage.': ('Waiting for the network: added at the next startup.', 'Esperando la red: se añadirá en el próximo arranque.', 'Wartet auf das Netzwerk: wird beim nächsten Start hinzugefügt.'),
    'Ouvrir le Store': ('Open the Store', 'Abrir la Tienda', 'Store öffnen'),
    'Désactivé, un assistant n’apparaît nulle part et rien ne tourne.': ('When off, an assistant appears nowhere and nothing runs.', 'Desactivado, un asistente no aparece en ningún sitio y nada se ejecuta.', 'Ausgeschaltet erscheint ein Assistent nirgends und nichts läuft.'),
    # Sauvegarde (page 38)
    '1 an': ('1 year', '1 año', '1 Jahr'),
    '1 mois': ('1 month', '1 mes', '1 Monat'),
    '1 semaine': ('1 week', '1 semana', '1 Woche'),
    '2 ans': ('2 years', '2 años', '2 Jahre'),
    '3 mois': ('3 months', '3 meses', '3 Monate'),
    '6 mois': ('6 months', '6 meses', '6 Monate'),
    'Adresse attendue : smb://serveur/partage ou serveur:/chemin.': ('Expected address: smb://server/share or server:/path.', 'Dirección esperada: smb://servidor/recurso o servidor:/ruta.', 'Erwartete Adresse: smb://server/freigabe oder server:/pfad.'),
    'Adresse du partage': ('Share address', 'Dirección del recurso compartido', 'Adresse der Freigabe'),
    'Arrêter de sauvegarder sur cette destination ? Les sauvegardes déjà faites y restent.': ('Stop backing up to this destination? The backups already made stay there.', '¿Dejar de hacer copias en este destino? Las copias ya hechas se quedan allí.', 'Nicht mehr auf diesem Ziel sichern? Die bereits erstellten Sicherungen bleiben dort.'),
    'Attention : cette destination est sur le même disque que vos fichiers ; elle ne les protège pas d’une panne de ce disque.': ('Warning: this destination is on the same disk as your files; it does not protect them if that disk fails.', 'Atención: este destino está en el mismo disco que sus archivos; no los protege de una avería de ese disco.', 'Achtung: Dieses Ziel liegt auf demselben Datenträger wie Ihre Dateien; es schützt sie nicht bei einem Ausfall dieses Datenträgers.'),
    'Aucun disque externe détecté. Branchez un disque ou une clé USB : il apparaîtra ici.': ('No external drive detected. Plug in a drive or a USB stick: it will appear here.', 'No se ha detectado ningún disco externo. Conecte un disco o una memoria USB: aparecerá aquí.', 'Kein externes Laufwerk erkannt. Schließen Sie ein Laufwerk oder einen USB-Stick an: Es erscheint hier.'),
    'Aucune sauvegarde pour l’instant': ('No backup yet', 'Todavía no hay ninguna copia de seguridad', 'Noch keine Sicherung'),
    'Aucune sauvegarde sur cette destination pour l’instant.': ('No backup on this destination yet.', 'Todavía no hay ninguna copia de seguridad en este destino.', 'Noch keine Sicherung auf diesem Ziel.'),
    'Compte (facultatif)': ('Account (optional)', 'Cuenta (opcional)', 'Konto (optional)'),
    'Conserver les deux (recommandé)': ('Keep both (recommended)', 'Conservar ambos (recomendado)', 'Beide behalten (empfohlen)'),
    'Conserver les sauvegardes': ('Keep backups', 'Conservar las copias de seguridad', 'Sicherungen aufbewahren'),
    'Copie vos dossiers sur un disque externe ou un partage réseau. Chaque sauvegarde est complète, mais seuls les fichiers modifiés prennent de la place.': ('Copies your folders to an external drive or a network share. Each backup is complete, but only changed files take up space.', 'Copia sus carpetas en un disco externo o un recurso compartido de red. Cada copia está completa, pero solo los archivos modificados ocupan espacio.', 'Kopiert Ihre Ordner auf ein externes Laufwerk oder eine Netzwerkfreigabe. Jede Sicherung ist vollständig, aber nur geänderte Dateien belegen Platz.'),
    'Dernière sauvegarde': ('Last backup', 'Última copia de seguridad', 'Letzte Sicherung'),
    'Destination': ('Destination', 'Destino', 'Ziel'),
    'Destination indisponible : branchez le disque ou vérifiez le partage.': ('Destination unavailable: plug in the drive or check the share.', 'Destino no disponible: conecte el disco o compruebe el recurso compartido.', 'Ziel nicht verfügbar: Schließen Sie das Laufwerk an oder prüfen Sie die Freigabe.'),
    'Dossiers sauvegardés': ('Backed-up folders', 'Carpetas incluidas en la copia', 'Gesicherte Ordner'),
    'Fichiers déjà présents :': ('Files already there:', 'Archivos ya presentes:', 'Bereits vorhandene Dateien:'),
    'Fréquence': ('Frequency', 'Frecuencia', 'Häufigkeit'),
    'Historique et restauration': ('History and restore', 'Historial y restauración', 'Verlauf und Wiederherstellung'),
    'Jamais pendant une mise à jour ni pendant une partie (mode jeu).': ('Never during an update or a game (game mode).', 'Nunca durante una actualización ni durante una partida (modo juego).', 'Nie während eines Updates oder eines Spiels (Spielmodus).'),
    'La sauvegarde la plus récente est toujours gardée.': ('The most recent backup is always kept.', 'La copia más reciente siempre se conserva.', 'Die neueste Sicherung wird immer behalten.'),
    'Avant chaque mise à jour, Winlux garde un point de restauration et la version précédente : « Revenir en arrière » apparaît alors dans Système › Récupération. La sauvegarde, elle, protège vos fichiers.': ('Before each update, Winlux keeps a restore point and the previous version: “Go back” then appears in System › Recovery. Backup protects your files.', 'Antes de cada actualización, Winlux guarda un punto de restauración y la versión anterior: «Volver» aparece entonces en Sistema › Recuperación. La copia de seguridad protege sus archivos.', 'Vor jedem Update behält Winlux einen Wiederherstellungspunkt und die vorherige Version: „Zurück“ erscheint dann unter System › Wiederherstellung. Die Sicherung schützt Ihre Dateien.'),
    'Libre sur la destination : {size}': ('Free on the destination: {size}', 'Libre en el destino: {size}', 'Frei auf dem Ziel: {size}'),
    'Ne plus utiliser cette destination': ('Stop using this destination', 'Dejar de usar este destino', 'Dieses Ziel nicht mehr verwenden'),
    'Nom de compte invalide.': ('Invalid account name.', 'Nombre de cuenta no válido.', 'Ungültiger Kontoname.'),
    'Partage Windows ou NAS : smb://serveur/partage. Partage NFS : serveur:/chemin. Le mot de passe est gardé par le système, lisible par root seul.': ('Windows share or NAS: smb://server/share. NFS share: server:/path. The password is kept by the system, readable by root only.', 'Recurso de Windows o NAS: smb://servidor/recurso. Recurso NFS: servidor:/ruta. La contraseña la guarda el sistema, legible solo por root.', 'Windows-Freigabe oder NAS: smb://server/freigabe. NFS-Freigabe: server:/pfad. Das Kennwort wird vom System gespeichert und ist nur für root lesbar.'),
    'Partage réseau': ('Network share', 'Recurso compartido de red', 'Netzwerkfreigabe'),
    'Partage réseau…': ('Network share…', 'Recurso compartido de red…', 'Netzwerkfreigabe…'),
    'Place utilisée : {size}': ('Space used: {size}', 'Espacio usado: {size}', 'Belegter Platz: {size}'),
    'Planification': ('Schedule', 'Programación', 'Zeitplan'),
    'Que restaurer ?': ('What to restore?', '¿Qué restaurar?', 'Was wiederherstellen?'),
    'Remplacer par la version sauvegardée': ('Replace with the backed-up version', 'Reemplazar por la versión guardada', 'Durch die gesicherte Version ersetzen'),
    'Remplacer vos fichiers actuels par ceux de la sauvegarde ? Les fichiers modifiés depuis seront écrasés.': ('Replace your current files with those from the backup? Files changed since will be overwritten.', '¿Reemplazar sus archivos actuales por los de la copia? Los archivos modificados desde entonces se sobrescribirán.', 'Ihre aktuellen Dateien durch die der Sicherung ersetzen? Seitdem geänderte Dateien werden überschrieben.'),
    'Restauration lancée': ('Restore started', 'Restauración iniciada', 'Wiederherstellung gestartet'),
    'Restaurer': ('Restore', 'Restaurar', 'Wiederherstellen'),
    'Restaurer dans un autre dossier…': ('Restore to another folder…', 'Restaurar en otra carpeta…', 'In einem anderen Ordner wiederherstellen…'),
    'Restaurer la sauvegarde du {date}': ('Restore the backup of {date}', 'Restaurar la copia del {date}', 'Sicherung vom {date} wiederherstellen'),
    'Restaurer ne supprime aucun fichier récent. Par défaut, un fichier modifié depuis garde sa version actuelle et la version sauvegardée est ajoutée à côté.': ('Restoring never deletes a recent file. By default, a file changed since keeps its current version and the backed-up version is added next to it.', 'Restaurar no elimina ningún archivo reciente. Por defecto, un archivo modificado desde entonces conserva su versión actual y la versión guardada se añade al lado.', 'Beim Wiederherstellen wird keine neuere Datei gelöscht. Standardmäßig behält eine seitdem geänderte Datei ihre aktuelle Version, und die gesicherte Version wird daneben abgelegt.'),
    'Restaurer…': ('Restore…', 'Restaurar…', 'Wiederherstellen…'),
    'Sauvegarde de mes fichiers': ('Back up my files', 'Copia de seguridad de mis archivos', 'Meine Dateien sichern'),
    'Sauvegarde en cours…': ('Backup in progress…', 'Copia de seguridad en curso…', 'Sicherung läuft…'),
    'Sauvegarder automatiquement': ('Back up automatically', 'Hacer copias automáticamente', 'Automatisch sichern'),
    'Sauvegarder maintenant': ('Back up now', 'Hacer una copia ahora', 'Jetzt sichern'),
    'Sauvegarder sur': ('Back up to', 'Guardar en', 'Sichern auf'),
    'Tous les dossiers sauvegardés': ('All backed-up folders', 'Todas las carpetas incluidas', 'Alle gesicherten Ordner'),
    'Toutes les 10 minutes': ('Every 10 minutes', 'Cada 10 minutos', 'Alle 10 Minuten'),
    'Toutes les 12 heures': ('Every 12 hours', 'Cada 12 horas', 'Alle 12 Stunden'),
    'Toutes les 15 minutes': ('Every 15 minutes', 'Cada 15 minutos', 'Alle 15 Minuten'),
    'Toutes les 3 heures': ('Every 3 hours', 'Cada 3 horas', 'Alle 3 Stunden'),
    'Toutes les 30 minutes': ('Every 30 minutes', 'Cada 30 minutos', 'Alle 30 Minuten'),
    'Toutes les 6 heures': ('Every 6 hours', 'Cada 6 horas', 'Alle 6 Stunden'),
    'Toutes les heures': ('Every hour', 'Cada hora', 'Stündlich'),
    'Un dossier WinluxFileHistory y est créé ; rien d’autre n’est touché.': ('A WinluxFileHistory folder is created there; nothing else is touched.', 'Allí se crea una carpeta WinluxFileHistory; no se toca nada más.', 'Dort wird ein Ordner WinluxFileHistory angelegt; sonst wird nichts verändert.'),
    'Une fois par jour': ('Once a day', 'Una vez al día', 'Einmal täglich'),
    'Vos fichiers sont remis en place en arrière-plan. Les fichiers créés depuis la sauvegarde ne sont pas touchés.': ('Your files are being put back in the background. Files created since the backup are not touched.', 'Sus archivos se restauran en segundo plano. Los archivos creados después de la copia no se tocan.', 'Ihre Dateien werden im Hintergrund zurückgelegt. Nach der Sicherung erstellte Dateien bleiben unberührt.'),
    '{count} fichiers': ('{count} files', '{count} archivos', '{count} Dateien'),
    '{count} sauvegardes plus anciennes sont gardées sur la destination.': ('{count} older backups are kept on the destination.', 'Se conservan {count} copias más antiguas en el destino.', '{count} ältere Sicherungen werden auf dem Ziel aufbewahrt.'),
    '{name} (non branché)': ('{name} (not plugged in)', '{name} (no conectado)', '{name} (nicht angeschlossen)'),
    '{path} (dossier absent, ignoré)': ('{path} (folder missing, skipped)', '{path} (carpeta ausente, omitida)', '{path} (Ordner fehlt, übersprungen)'),
    '{size} libres': ('{size} free', '{size} libres', '{size} frei'),
    # Menu Démarrer à deux volets (#685).
    'Menu Démarrer': ('Start menu', 'Menú Inicio', 'Startmenü'),
    'Afficher le volet « Pour vous »': ('Show the “For you” pane', 'Mostrar el panel «Para ti»', 'Bereich „Für Sie“ anzeigen'),
    'Fichiers récents, applications habituelles à cette heure et petites choses à faire, calculés sur ce PC sans rien envoyer. Coupé, le menu n’a plus qu’un volet.': ('Recent files, apps you usually open at this time and small to-dos, worked out on this PC without sending anything. When off, the menu has a single pane.', 'Archivos recientes, aplicaciones habituales a esta hora y pequeñas tareas, calculados en este PC sin enviar nada. Desactivado, el menú tiene un solo panel.', 'Zuletzt verwendete Dateien, um diese Uhrzeit übliche Apps und kleine Aufgaben, auf diesem PC berechnet, ohne etwas zu senden. Ausgeschaltet hat das Menü nur noch einen Bereich.'),
    'Effacer l’historique d’utilisation': ('Clear usage history', 'Borrar el historial de uso', 'Nutzungsverlauf löschen'),
    '« Conserver les deux » : un fichier modifié depuis la sauvegarde garde sa version actuelle, l’ancienne arrive à côté avec « (restauré …) » dans son nom.': ('“Keep both”: a file changed since the backup keeps its current version; the old one is placed next to it with “(restauré …)” in its name.', '«Conservar ambos»: un archivo modificado después de la copia conserva su versión actual; la antigua se coloca al lado con «(restauré …)» en su nombre.', '„Beide behalten“: Eine seit der Sicherung geänderte Datei behält ihre aktuelle Version; die alte wird mit „(restauré …)“ im Namen daneben abgelegt.'),
}


def _t(text):
    row = _TR.get(text)
    return row[_COL[_LANG]] if row and _LANG in _COL else text


def updates_available_text(count):
    """« 1 mise à jour disponible », « 18 mises à jour disponibles » (#1324)."""
    if count == 1:
        return _t("1 mise à jour disponible")
    return _t("{count} mises à jour disponibles").format(count=count)


def package_update_line(line):
    """« libfoo1 1.0-1 -> 1.0-2 » (winlux-sysupdate.sh) → « libfoo1 (1.0-1 → 1.0-2) »."""
    parts = line.split()
    if len(parts) == 4 and parts[2] == "->":
        return f"{parts[0]} ({parts[1]} → {parts[3]})"
    return line.strip()


HOME = Path.home()
START_STATE = HOME / ".config/winlux/start.json"

def write_private_text(path, text):
    """Fichier né en 0600 (#3082), jamais lisible par un autre compte, puis
    substitué d'un bloc."""
    path = Path(path)
    tmp = path.with_name(f".{path.name}.{os.getpid()}.tmp")
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC | os.O_NOFOLLOW, 0o600)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as out: out.write(text)
        os.replace(tmp, path)
    except BaseException:
        try: tmp.unlink()
        except OSError: pass
        raise



def taskbar_preferences():
    """STYLE (classic|floating|statusbar), SEARCH (box|icon|hidden), POSITION
    (bottom|top|left|right, #110), AUTOHIDE et LABELS (off|on) de la barre (#703)."""
    values = {"STYLE": "classic", "SEARCH": "box", "POSITION": "bottom", "AUTOHIDE": "off", "LABELS": "off"}
    path = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "winlux/taskbar.conf"
    try:
        for line in path.read_text(encoding="utf-8").splitlines():
            key, _, value = line.partition("=")
            if (key, value) in (("STYLE", "classic"), ("STYLE", "floating"), ("STYLE", "statusbar"), ("AUTOHIDE", "off"),
                                ("AUTOHIDE", "on"), ("LABELS", "off"), ("LABELS", "on"), ("SEARCH", "box"), ("SEARCH", "icon"), ("SEARCH", "hidden"),
                                ("POSITION", "bottom"), ("POSITION", "top"), ("POSITION", "left"), ("POSITION", "right")):
                values[key] = value
    except (OSError, UnicodeDecodeError):
        pass
    return values


def start_menu_state():
    try:
        state = json.loads(START_STATE.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return state if isinstance(state, dict) else {}


def update_start_menu_state(**changes):
    """Change quelques clés de start.json sans toucher aux épingles."""
    state = start_menu_state()
    state.update(changes)
    START_STATE.parent.mkdir(parents=True, exist_ok=True)
    write_private_text(START_STATE, json.dumps(state, ensure_ascii=False))
RUN = Path(os.environ.get("WINLUX_RUN_DIR", "/run/winlux"))


def firewall_profile():
    """Profil du réseau (« private » ou « public », #1103) : profile= de
    /etc/winlux/firewall.conf, sinon le relevé du partage, sinon privé."""
    for line in read(Path(os.environ.get("WINLUX_FIREWALL_CONF", "/etc/winlux/firewall.conf"))).splitlines():
        if line.startswith("profile=") and line[8:].strip() in ("private", "public", "domain"):
            profile = line[8:].strip()
            return "private" if profile == "domain" else profile
    return "public" if keyvals(read(RUN / "shares.txt")).get("firewall_profile") == "public" else "private"


def run_file(name):
    """Message ou journal d'une action de winlux-control : celui du compte
    (/run/winlux/control-<uid>, /run/winlux étant collant), sinon le partagé."""
    mine = RUN / f"control-{os.getuid()}" / name
    return mine if mine.exists() else RUN / name
def status_file():
    """Relevé d'état de winlux-control (#74) : celui du compte ; root
    (session live) garde le fichier unique."""
    uid = os.getuid()
    return RUN / f"control-{uid}" / "control.txt" if uid else RUN / "control.txt"
A11Y_FILE = HOME / ".local/share/winlux/accessibility.ini"
APPEARANCE = HOME / ".config/winlux/appearance.json"
WALLPAPERS = Path(os.environ.get("WINLUX_WALLPAPERS", "/usr/share/winlux"))
EXPLORER_ADVANCED = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"
EXPLORER_WINLUX = r"HKCU\Software\Winlux\Explorer"

PAGE_PROGRAMS, PAGE_ACCESSIBILITY, PAGE_EFFECTS, PAGE_LOCALE, PAGE_FILES = 10, 12, 13, 14, 15
PAGE_SOUND, PAGE_SYSUPDATE, PAGE_NETDRIVES, PAGE_DESKTOP, PAGE_BLUETOOTH = 16, 17, 20, 21, 22
PAGE_APPS, PAGE_INPUT, PAGE_REPORT, PAGE_PRINTERS, PAGE_REMOTE, PAGE_SHARING = 1, 4, 25, 26, 27, 28
PAGE_GAMES = 29
PAGE_ASSISTANT = 30
PAGE_RECOVERY = 31
PAGE_CLIPBOARD = 32
PAGE_HARDWARE = 34
PAGE_ACCOUNTS = 33
PAGE_WIFI = 35
PAGE_CERTS = 36
PAGE_PHONE = 37
PAGE_BACKUP = 38
PAGE_INSTALLED = 39
PAGE_VPN = 40
PAGE_HOTSPOT = 41
PAGE_PARENTAL = 42
PAGE_NOTIFICATIONS = 43
PAGE_STORAGE = 44
PHONE_CONFIG = Path(os.environ.get("WINLUX_PHONE_CONFIG", Path.home() / ".config/winlux/phone"))
PHONE_RUNTIME = Path(os.environ.get("WINLUX_PHONE_RUNTIME") or (Path(os.environ["XDG_RUNTIME_DIR"]) / "winlux-phone" if os.environ.get("XDG_RUNTIME_DIR") else Path.home() / ".cache/winlux/phone"))

# Mêmes valeurs que la page PE (contraste, pointeur) : accessibility.ini est lu
# par le runtime pour les programmes Windows.
CONTRASTS = ("Aucun", "Aquatique", "Désert", "Crépuscule", "Ciel nocturne")
# Désert est clair, les trois autres thèmes sont sombres.
CONTRAST_GTK = (None, "HighContrastInverse", "HighContrast", "HighContrastInverse", "HighContrastInverse")
POINTER_SIZES = (24, 32, 48, 64, 96)
# Mêmes codes que l'installeur (KEYBOARDS de winlux-installer.py) et que
# winlux-control keyboard-* : un clavier choisi à l'installation se retrouve
# ici (#480). test-keyboard-layouts.py le vérifie.
LAYOUTS = (("fr", "Français (AZERTY)"), ("be", "Belge (AZERTY)"), ("ch", "Suisse (QWERTZ)"),
           ("ca", "Français (Canada)"), ("us", "Anglais (États-Unis, QWERTY)"),
           ("gb", "Anglais (Royaume-Uni)"), ("de", "Allemand (QWERTZ)"), ("es", "Espagnol"),
           ("it", "Italien"), ("pt", "Portugais"), ("br", "Portugais (Brésil)"))
LANGUAGES = (("fr", "Français"), ("en", "English"), ("es", "Español"), ("de", "Deutsch"))
VIEWS = ("Très grandes icônes", "Grandes icônes", "Icônes moyennes", "Petites icônes", "Liste", "Détails", "Mosaïques")
DAYS = {"mon": "lundi", "tue": "mardi", "wed": "mercredi", "thu": "jeudi", "fri": "vendredi", "sat": "samedi", "sun": "dimanche"}
PROTOCOLS = {"ftp": "FTP", "ftps": "FTPS", "sftp": "SFTP (SSH)", "webdav": "WebDAV", "webdavs": "WebDAV TLS",
             "smb": "SMB", "nfs": "NFS", "s3": "S3"}
DRIVE_STATES = {"ok": "En ligne", "offline": "Hors ligne", "connecting": "Connexion…", "password": "Mot de passe requis",
                "disconnected": "Hors ligne"}
BT_KINDS = {"audio": "Audio", "clavier": "Clavier", "souris": "Souris", "manette": "Manette",
            "telephone": "Téléphone", "ordinateur": "Ordinateur"}
ACCENTS = ("#6a3df0", "#0078d4", "#0099bc", "#00b294", "#10893e", "#ca5010", "#e81123", "#c239b3")


# ── Contraste du texte (WCAG) : couleurs calculées plutôt que figées ─────────

def _rgb(color):
    color = color.lstrip("#")
    return tuple(int(color[i:i + 2], 16) for i in (0, 2, 4))


def luminance(color):
    def channel(value):
        value /= 255
        return value / 12.92 if value <= 0.03928 else ((value + 0.055) / 1.055) ** 2.4
    r, g, b = _rgb(color)
    return 0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)


def contrast(first, second):
    lighter, darker = sorted((luminance(first), luminance(second)), reverse=True)
    return (lighter + 0.05) / (darker + 0.05)


def mix(first, second, amount):
    """Mélange first → second (amount de 0 à 1)."""
    return "#%02x%02x%02x" % tuple(round(a + (b - a) * amount) for a, b in zip(_rgb(first), _rgb(second)))


def text_on(background):
    """Texte noir ou blanc, celui qui se lit le mieux sur ce fond."""
    return "#000000" if contrast("#000000", background) >= contrast("#ffffff", background) else "#ffffff"


def readable(color, background, minimum=4.5):
    """color assombrie ou éclaircie juste assez pour atteindre minimum:1 sur background."""
    target = text_on(background)
    step = 0
    while contrast(color, background) < minimum and step < 20:
        step += 1
        color = mix(color, target, 0.1)
    return color if contrast(color, background) >= minimum else target


# Pictogrammes Prisme (trait, grille 24) pour les cartes d'en-tête et les lignes de navigation.
GLYPHS = {
    "ethernet": '<rect x="5" y="4" width="14" height="11" rx="1.5"/><path d="M9 15v3h6v-3M12 18v3M8.5 8h7"/>',
    "wifi": '<path d="M3 9.5a13 13 0 0 1 18 0M6 13a8.5 8.5 0 0 1 12 0M9 16.5a4 4 0 0 1 6 0"/><circle cx="12" cy="19.5" r=".6"/>',
    "offline": '<path d="M3 9.5a13 13 0 0 1 18 0M6 13a8.5 8.5 0 0 1 12 0"/><path d="M4 4l16 16"/>',
    "vpn": '<path d="M12 3l7 3v5c0 5-3 8-7 10-4-2-7-5-7-10V6z"/><path d="M9 12l2 2 4-4"/>',
    "hotspot": '<circle cx="12" cy="12" r="1.8"/><path d="M8.5 8.5a5 5 0 0 0 0 7M15.5 8.5a5 5 0 0 1 0 7M5.5 5.5a9.5 9.5 0 0 0 0 13M18.5 5.5a9.5 9.5 0 0 1 0 13"/>',
    "drive": '<rect x="3" y="12" width="18" height="7" rx="1.5"/><path d="M6 12l2-7h8l2 7M7 15.5h2"/>',
    "share": '<circle cx="6" cy="12" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="18" cy="18" r="2.5"/><path d="M8.2 11l7.6-4M8.2 13l7.6 4"/>',
    "user": '<circle cx="12" cy="8" r="4"/><path d="M4.5 20c1.5-4 4.3-6 7.5-6s6 2 7.5 6"/>',
    "users": '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 19c1.2-3.5 3.6-5.2 6.5-5.2s5.3 1.7 6.5 5.2"/><path d="M15 4.8a3.5 3.5 0 0 1 0 6.4M17.5 14c2 .7 3.3 2.4 4 5"/>',
    "key": '<circle cx="8" cy="15" r="4"/><path d="M11 12l8-8M16 7l2 2M14 9l2 2"/>',
    "backup": '<path d="M4 12a8 8 0 1 0 3-6.2"/><path d="M4 4v4h4"/><path d="M12 8v4l3 2"/>',
    # À propos de ce PC (#3053) : PC portable, puce, barrette de mémoire, carte graphique.
    "pc": '<rect x="4" y="5" width="16" height="11" rx="1.5"/><path d="M2.5 19h19M10 19l.5-3h3l.5 3"/>',
    "cpu": '<rect x="6.5" y="6.5" width="11" height="11" rx="1.5"/><rect x="9.5" y="9.5" width="5" height="5" rx=".5"/><path d="M9.5 3v3.5M14.5 3v3.5M9.5 17.5V21M14.5 17.5V21M3 9.5h3.5M3 14.5h3.5M17.5 9.5H21M17.5 14.5H21"/>',
    "memory": '<rect x="3" y="7" width="18" height="9" rx="1"/><path d="M6.5 10v3M10 10v3M14 10v3M17.5 10v3M5 16v2.5M19 16v2.5M12 16v2.5"/>',
    "gpu": '<rect x="3" y="6" width="18" height="11" rx="1.5"/><circle cx="9" cy="11.5" r="3"/><path d="M15 9.5h3M15 13.5h3M6 17v2.5M10 17v2.5"/>',
    "palette": '<path d="M12 3a9 9 0 1 0 0 18c1.2 0 1.8-.8 1.8-1.8 0-1.3-1-1.6-1-2.7 0-1 .8-1.6 1.8-1.6H17a4 4 0 0 0 4-4C21 6.6 17 3 12 3z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10" cy="7" r="1"/><circle cx="15" cy="7" r="1"/>',
}


def line_svg(glyph, color):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="{color}" '
            f'stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">{GLYPHS[glyph]}</svg>')


def tile_svg(glyph, top, bottom):
    return ('<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><defs>'
            f'<linearGradient id="t" x1="0" y1="0" x2="0" y2="1"><stop stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>'
            '<linearGradient id="h" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#fff" stop-opacity=".28"/><stop offset=".5" stop-color="#fff" stop-opacity="0"/></linearGradient></defs>'
            '<rect x="7" y="10" width="50" height="50" rx="12" fill="#000" opacity=".16"/>'
            '<rect x="6" y="6" width="52" height="52" rx="12" fill="url(#t)"/><rect x="6" y="6" width="52" height="52" rx="12" fill="url(#h)"/>'
            '<g transform="translate(14 14) scale(1.5)" fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" '
            f'stroke-linejoin="round">{GLYPHS[glyph]}</g></svg>')


def svg_pixbuf(svg, size):
    loader = GdkPixbuf.PixbufLoader.new_with_type("svg")
    loader.set_size(size, size)
    loader.write(svg.encode())
    loader.close()
    return loader.get_pixbuf()


def svg_image(svg, size):
    return Gtk.Image.new_from_pixbuf(svg_pixbuf(svg, size))


def network_summary(status, net=Path("/sys/class/net")):
    """(titre, phrase, pictogramme) de la connexion, sans nom d'interface brut
    (« enp0s3 10.0.2.15/24 » s'affichait tel quel, #898)."""
    words = (status.get("network") or "").split()
    if status.get("network_connected") != "1" or not words:
        return (_t("Hors ligne"), _t("Aucune connexion. Branchez un câble réseau ou choisissez un réseau Wi-Fi."), "offline")
    iface = words[0]
    address = words[1].split("/")[0] if len(words) > 1 else ""
    wifi = iface.startswith("wl") or (net / iface / "wireless").exists()
    title = _t("Wi-Fi") if wifi else _t("Ethernet")
    subtitle = _t("Connecté") + (" · " + _t("adresse {address}").format(address=address) if address else "")
    return title, subtitle, "wifi" if wifi else "ethernet"


def settings_palette(dark, accent="#6a3df0"):
    """Couleurs de Paramètres (thème clair ou sombre), texte toujours à 4,5:1 au moins."""
    if dark:
        p = {"bg": "#181b24", "fg": "#ecedf5", "side": "#202430", "hover": "#30374a", "card": "#242a38",
             "card_hover": "#2c3344", "entry": "#171b25", "border": "#48536b", "button": "#30384b",
             "button_hover": "#414b64", "disabled_fg": "#858da0", "disabled_bg": "#252a36", "dim": "#adb6c9"}
    else:
        p = {"bg": "#f3f5fa", "fg": "#1f2330", "side": "#e9ecf4", "hover": "#dce1ec", "card": "#ffffff",
             "card_hover": "#eef1f7", "entry": "#ffffff", "border": "#b9c0d1", "button": "#ffffff",
             "button_hover": "#e6eaf3", "disabled_fg": "#7d8496", "disabled_bg": "#eceef3", "dim": "#4f566b"}
    p["accent"] = accent
    # Bord discret des cartes, à mi-chemin entre la carte et le contour des champs.
    p["card_border"] = mix(p["card"], p["border"], 0.5)
    # Ligne sélectionnée teintée par l'accent, texte noir ou blanc selon le fond obtenu.
    p["selected"] = mix(p["side"], accent, 0.45)
    p["selected_fg"] = text_on(p["selected"])
    p["selected_dim"] = p["selected_fg"]
    for key in ("dim",):
        for surface in ("bg", "side", "card", "hover"):
            p[key] = readable(p[key], p[surface])
    return p
EXE_SCALES = (("auto", "Automatique (comme l’écran)"), ("1", "100 %"), ("1.25", "125 %"), ("1.5", "150 %"), ("2", "200 %"))
# Pavé tactile : (clé touchpad_*, titre, explication), comme la page PE.
TOUCHPAD = (("tap", "Taper pour cliquer", "Une touche légère vaut un clic."),
            ("twofinger", "Défiler avec deux doigts", "Sinon, défilement sur le bord du pavé."),
            ("clickfinger", "Clic droit à deux doigts", "Sinon, appui dans le coin inférieur droit."),
            ("natural", "Défilement naturel", "Le contenu suit les doigts, comme sur un téléphone."),
            ("dwt", "Désactiver pendant la frappe", "Évite les clics involontaires avec la paume."))
OSK_ICON = (("auto", "Sans clavier physique"), ("always", "Toujours"), ("never", "Jamais"))
POINTER_COLORS = (("default", "Thème du système"), ("white", "Blanc"), ("black", "Noir"), ("lime", "Vert vif"))
POINTER_TRAILS = (("0", "Aucune"), ("3", "Courte"), ("5", "Moyenne"), ("7", "Longue"))
CPU_PROFILES = {"performance": "Performances", "balanced": "Équilibré", "powersave": "Économie d’énergie"}
CPU_HYBRID = (("auto", "Automatique (recommandé)"), ("heavy", "Programmes lourds sur les P-cores"),
              ("performance", "Toujours les P-cores"), ("efficiency", "Toujours les E-cores"))
CPU_FANS = (("auto", "Automatique"), ("quiet", "Silencieux"), ("balanced", "Équilibré"), ("performance", "Refroidissement maximal"))
OVERLAY_KEYS = (("shift-f12", "Maj + F12"), ("ctrl-shift-o", "Ctrl + Maj + O"), ("alt-f12", "Alt + F12"))
OVERLAY_POSITIONS = (("top-left", "En haut à gauche"), ("top-right", "En haut à droite"),
                     ("bottom-left", "En bas à gauche"), ("bottom-right", "En bas à droite"))
def report_token_file():
    return Path(os.environ.get("WINLUX_REPORT_TOKEN", "/etc/winlux/report-token"))


# Création guidée du jeton : nom, description et permission préremplis ; le
# dépôt Univers4craft/winlux reste à choisir (« Only select repositories »).
REPORT_TOKEN_URL = ("https://github.com/settings/personal-access-tokens/new?name=winlux-plantages"
                    "&description=Envoi%20automatique%20des%20plantages%20Winlux&target_name=Univers4craft"
                    "&expires_in=365&issues=write")


GITHUB_SIGNUP_URL = "https://github.com/signup"


def report_account():
    """Nom du compte GitHub connecté pour les rapports (#725), ou « »."""
    path = Path(os.environ.get("WINLUX_REPORT_ACCOUNT")
                or Path(os.environ.get("XDG_CONFIG_HOME", HOME / ".config")) / "winlux/github-account.json")
    try:
        login = json.loads(path.read_text()).get("login", "")
    except (OSError, ValueError, AttributeError):
        return ""
    return login if isinstance(login, str) and re.fullmatch(r"[A-Za-z0-9-]{1,39}", login) else ""


def report_queue_size():
    state = Path(os.environ.get("XDG_STATE_HOME", HOME / ".local/state"))
    try:
        return len(list((state / "winlux/auto-report/queue").glob("*.json")))
    except OSError:
        return 0


REPORT_MODES = (("auto", "Automatique"), ("browser", "Par le navigateur"), ("file", "Enregistrer un fichier"))
EXE_PRIORITIES = (("auto", "Automatique"), ("low", "Basse"), ("normal", "Normale"), ("high", "Haute"), ("realtime", "Temps réel"))
EXE_CORES = (("auto", "Automatique"), ("performance", "Cœurs performants (P)"), ("efficiency", "Cœurs économes (E)"))
EXE_GPUS = (("auto", "Automatique"), ("integrated", "GPU économie d’énergie"), ("dedicated", "GPU hautes performances"))


PREVIOUS_LINE = "Version précédente conservée : "


def recovery_text(saved):
    return _t("Conservée : le bouton Restaurer ci-dessus y revient.") if saved else _t("Aucune version précédente conservée.")


def previous_version_kept(updates=None):
    """Version précédente conservée (« v0.2.19 »), « ? » si conservée sans
    numéro lisible, "" sinon. Un seul avis pour l'encadré du haut de Mises à
    jour, le bouton Restaurer et « Secours et restauration » (#636) : avec APT,
    c'est la liste publiée par winlux-update (lancé en root, il voit toujours
    /var/cache/winlux) qui fait foi ; le compte ne regarde lui-même le paquet
    que si cette liste n'existe pas encore."""
    if read("/usr/share/winlux/update-backend").strip() == "apt":
        text = read("/run/winlux/updates.txt") if updates is None else updates
        if text.strip():
            line = next((line for line in text.splitlines() if line.startswith(PREVIOUS_LINE)), "")
            return (line[len(PREVIOUS_LINE):].strip() or "?") if line else ""
        try: return "?" if os.path.isfile("/var/cache/winlux/previous.deb") else ""
        except OSError: return ""
    name = read("/var/lib/winlux/rollback-current").strip()
    try:
        kept = bool(re.fullmatch(r"update-backup\.[A-Za-z0-9._+-]+", name)) and (Path("/var/lib/winlux") / name / "restore.list").is_file()
    except OSError:
        kept = False
    return "?" if kept else ""


def read(path):
    try: return Path(path).read_text(errors="replace")
    except OSError: return ""


def keyvals(text):
    return dict(line.split("=", 1) for line in text.splitlines() if "=" in line)


def have(command):
    return shutil.which(command) is not None


# Icônes spéciales du bureau : clé, libellé, présence par défaut. Le bureau de
# Winlux (#799) les lit dans ~/.config/winlux/desktop.json (« icons ») et suit
# le fichier.
DESKTOP_ICONS = [("trash", "Corbeille"), ("filesystem", "Ce PC (système de fichiers)"),
                 ("home", "Dossier de l’utilisateur"), ("removable", "Lecteurs amovibles et réseau")]
DESKTOP_ICON_DEFAULTS = {"trash": True, "filesystem": False, "home": False, "removable": False}


DESKTOP_STORE = HOME / ".config/winlux/desktop.json"


def _desktop_store():
    try:
        data = json.loads(DESKTOP_STORE.read_text(encoding="utf-8"))
        return data if isinstance(data, dict) else {}
    except (OSError, ValueError):
        return {}


def desktop_icon_shown(key):
    value = (_desktop_store().get("icons") or {}).get(key)
    return DESKTOP_ICON_DEFAULTS[key] if not isinstance(value, bool) else value


def desktop_icon_set(key, shown):
    data = _desktop_store()
    icons = data.get("icons") if isinstance(data.get("icons"), dict) else {}
    icons[key] = bool(shown)
    data["icons"] = icons
    try:
        DESKTOP_STORE.parent.mkdir(parents=True, exist_ok=True)
        temporary = DESKTOP_STORE.with_name(DESKTOP_STORE.name + f".{os.getpid()}")
        temporary.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
        temporary.replace(DESKTOP_STORE)
        return True
    except OSError:
        return False


def ambiance_tool():
    """winlux-ambiance installé, ou le script du dépôt à côté de celui-ci."""
    if have("winlux-ambiance"): return ["winlux-ambiance"]
    script = Path(__file__).resolve().with_name("winlux-ambiance.py")
    return ["/usr/bin/python3", str(script)] if script.is_file() else None


def brightness_tool():
    """winlux-brightness installé, ou le script du dépôt à côté de celui-ci."""
    if have("winlux-brightness"): return ["winlux-brightness"]
    script = Path(__file__).resolve().with_name("winlux-brightness.py")
    return ["/usr/bin/python3", str(script)] if script.is_file() else None


def brightness_state(tool=None):
    tool = tool or brightness_tool()
    if tool is None: return {}
    result = run(tool + ["get"], timeout=10)
    try: return json.loads((result.stdout if result else "").strip().splitlines()[-1])
    except (IndexError, ValueError): return {}


def clipboard_tool():
    if have("winlux-clipboard"): return ["winlux-clipboard"]
    script = Path(__file__).resolve().with_name("winlux-clipboard.py")
    return ["/usr/bin/python3", str(script)] if script.is_file() else None


DISPLAY_SCALES = ("1", "1.25", "1.5", "1.75", "2", "2.5", "3")


def display_signature(status):
    """Ce qui fait la page Écran : écrans branchés, disposition, principal,
    définitions… Change au branchement ou au débranchement d’un écran, et la
    page se reconstruit seule (#1442)."""
    return tuple(sorted((k, v) for k, v in status.items() if k.startswith("display_")))


DRM_ROOT = "/sys/class/drm"


def drm_connector_name(drm):
    """« card0-HDMI-A-1 » → « HDMI-1 », le nom que lui donne xrandr
    (pilote modesetting) ; « card0-eDP-1 » → « eDP-1 »."""
    name = drm.split("-", 1)[1] if drm.startswith("card") and "-" in drm else drm
    return name.replace("HDMI-A-", "HDMI-").replace("HDMI-B-", "HDMI-")


def edid_monitor_name(data):
    """Nom du modèle dans un EDID (descripteur 0xFC), sinon le code du
    fabricant (trois lettres des octets 8-9) ; chaîne vide si illisible."""
    if len(data) < 128 or data[:8] != b"\x00\xff\xff\xff\xff\xff\xff\x00":
        return ""
    for offset in (54, 72, 90, 108):
        block = data[offset:offset + 18]
        if block[:3] == b"\x00\x00\x00" and block[3] == 0xFC:
            text = block[5:18].split(b"\x0a", 1)[0].decode("cp437", "replace").strip()
            if text:
                return text
    code = (data[8] << 8) | data[9]
    letters = "".join(chr(64 + ((code >> shift) & 31)) for shift in (10, 5, 0))
    return letters if letters.isalpha() and letters.isupper() else ""


def display_models(root=None):
    """Connecteur xrandr → nom du modèle lu dans l'EDID du noyau (#197).
    Lisible par tous dans /sys ; rien si /sys est absent ou illisible."""
    models = {}
    root = root or DRM_ROOT
    try:
        entries = sorted(os.listdir(root))
    except OSError:
        return models
    for entry in entries:
        try:
            with open(os.path.join(root, entry, "edid"), "rb") as source:
                name = edid_monitor_name(source.read(256))
        except OSError:
            continue
        if name:
            models[drm_connector_name(entry)] = name
    return models


def screen_label(number, connector, internal, model=""):
    """« Écran 1 · écran intégré », « Écran 2 · DELL U2419H » : le nom
    affiché ; le connecteur (Virtual-2, HDMI-1) n'est plus qu'un détail."""
    parts = [_t("Écran {number}").format(number=number)]
    if internal:
        parts.append(_t("écran intégré"))
    if model:
        parts.append(model)
    return " · ".join(parts)


def rate_label(rate):
    """« 143.97 » → « 144 Hz », comme Windows."""
    try: return f"{round(float(rate))} Hz"
    except ValueError: return rate


def osk_tool():
    if have("winlux-osk"): return ["winlux-osk"]
    script = Path(__file__).resolve().with_name("winlux-osk.py")
    return ["/usr/bin/python3", str(script)] if script.is_file() else None


def mouse_tool():
    if have("winlux-mouse"): return ["winlux-mouse"]
    script = Path(__file__).resolve().with_name("winlux-mouse.py")
    return ["/usr/bin/python3", str(script)] if script.is_file() else None


def speech_tool():
    if have("winlux-speech"): return ["winlux-speech"]
    script = Path(__file__).resolve().with_name("winlux-speech.py")
    return ["/usr/bin/python3", str(script)] if script.is_file() else None


def startup_sound_tool():
    if have("winlux-startup-sound"): return ["winlux-startup-sound"]
    script = Path(__file__).resolve().with_name("winlux-startup-sound.py")
    return ["/usr/bin/python3", str(script)] if script.is_file() else None


# Noms affichés des sons de démarrage (#605) : noms propres, comme « Prisme ».
STARTUP_SOUND_NAMES = {"eveil": "Éveil"}
def captions_running():
    """Bande des sous-titres ouverte pour ce compte : même fichier d'état que
    winlux-speech (runtime_dir, speech-captions.pid), sans lancer l'outil (#907)."""
    base = os.environ.get("XDG_RUNTIME_DIR")
    folder = Path(base) / "winlux" if base and os.access(base, os.W_OK) else Path.home() / ".cache/winlux"
    try:
        pid = int((folder / "speech-captions.pid").read_text().strip())
        os.kill(pid, 0)
        return b"speech" in Path(f"/proc/{pid}/cmdline").read_bytes()
    except (OSError, ValueError):
        return False


def ocr_tool():
    if have("winlux-ocr"): return ["winlux-ocr"]
    script = Path(__file__).resolve().with_name("winlux-ocr.py")
    return ["/usr/bin/python3", str(script)] if script.is_file() else None


def ambiance_status():
    tool = ambiance_tool()
    result = run(tool + ["status"]) if tool else None
    return keyvals(result.stdout) if result else {}


def run(args, timeout=5, env=None):
    """Commande courte et silencieuse ; None si elle est absente ou échoue."""
    try:
        result = subprocess.run(args, capture_output=True, text=True, timeout=timeout, env=env)
    except (OSError, subprocess.SubprocessError):
        return None
    return result if result.returncode == 0 else None


# ── xsettings (winlux-xsettings) et Openbox ──────────────────────────────────────

def xsettings_get(prop):
    """Réglage XSETTINGS du compte, servi par xsettingsd (winlux-xsettings)."""
    result = run(["winlux-xsettings", "get", prop], timeout=5) if have("winlux-xsettings") else None
    return result.stdout.strip() if result else None


def xsettings_set(prop, kind, value):
    if not have("winlux-xsettings"): return False
    return run(["winlux-xsettings", "set", prop, kind, str(value)], timeout=10) is not None


OPENBOX_NS = "http://openbox.org/3.4/rc"
OPENBOX_RC = HOME / ".config/openbox/rc.xml"


def openbox_get(section, option):
    try: root = ET.parse(OPENBOX_RC).getroot()
    except (OSError, ET.ParseError): return None
    node = root.find(f"{{{OPENBOX_NS}}}{section}/{{{OPENBOX_NS}}}{option}")
    return None if node is None else (node.text or "").strip()


def openbox_set(section, option, value):
    """Réglage <section><option> de rc.xml puis rechargement d’Openbox."""
    ET.register_namespace("", OPENBOX_NS)
    try: tree = ET.parse(OPENBOX_RC)
    except (OSError, ET.ParseError): return False
    parent = tree.getroot().find(f"{{{OPENBOX_NS}}}{section}")
    if parent is None: parent = ET.SubElement(tree.getroot(), f"{{{OPENBOX_NS}}}{section}")
    node = parent.find(f"{{{OPENBOX_NS}}}{option}")
    if node is None: node = ET.SubElement(parent, f"{{{OPENBOX_NS}}}{option}")
    node.text = value
    temporary = OPENBOX_RC.with_suffix(".xml.tmp")
    try:
        tree.write(temporary, encoding="utf-8", xml_declaration=True)
        temporary.replace(OPENBOX_RC)
    except OSError: return False
    if have("openbox"): run(["openbox", "--reconfigure"], timeout=3)
    return True


# ── Accessibilité partagée avec les programmes Windows ──────────────────────

def a11y_text():
    """Octets du fichier conservés tels quels (le bureau PE l’écrit en Windows-1252)."""
    try: return A11Y_FILE.read_text(encoding="latin-1")
    except OSError: return ""


def a11y_read():
    values = {}
    for line in a11y_text().splitlines():
        key, sep, value = line.partition("=")
        if sep and value.strip().isdigit(): values[key.strip()] = int(value.strip())
    return values


def a11y_write(**changes):
    """Met à jour accessibility.ini sans toucher aux autres réglages (loupe, narrateur…)."""
    lines = a11y_text().splitlines() or ["# Winlux - Param\xe8tres > Accessibilit\xe9"]
    done = set()
    for index, line in enumerate(lines):
        key = line.partition("=")[0].strip()
        if key in changes:
            lines[index] = f"{key}={int(changes[key])}"
            done.add(key)
    lines += [f"{key}={int(value)}" for key, value in changes.items() if key not in done]
    try:
        A11Y_FILE.parent.mkdir(parents=True, exist_ok=True)
        temporary = A11Y_FILE.with_suffix(".tmp")
        temporary.write_text("\n".join(lines) + "\n", encoding="latin-1", errors="replace")
        temporary.replace(A11Y_FILE)
    except OSError: return False
    return True


def appearance():
    try: return json.loads(APPEARANCE.read_text())
    except (OSError, ValueError): return {"theme": "dark", "accent": "#6a3df0"}


# ── Registre Windows (reg.exe intégré au runtime) ───────────────────────────

def reg_tool():
    if have("winlux"): return ["winlux", "--reg"]
    return None


def reg_dword(key, name):
    tool = reg_tool()
    result = run(tool + ["query", key, "/v", name], timeout=3) if tool else None
    if not result: return None
    for line in result.stdout.splitlines():
        parts = line.split()
        if len(parts) >= 3 and parts[0].lower() == name.lower() and parts[1] == "REG_DWORD":
            try: return int(parts[2], 0)
            except ValueError: return None
    return None


def reg_set_dword(key, name, value):
    tool = reg_tool()
    return bool(tool) and run(tool + ["add", key, "/v", name, "/t", "REG_DWORD", "/d", str(int(value)), "/f"], timeout=3) is not None


# ── Son (PipeWire via pactl) ────────────────────────────────────────────────

def pactl_env():
    """pactl en locale C : en français, son JSON écrivait les nombres à virgule
    (« "balance":0,00 »), JSON invalide, et ses libellés changent de forme."""
    return dict(os.environ, LC_ALL="C", LANG="C")


def pactl_list(kind):
    result = run(["pactl", "-f", "json", "list", kind], timeout=2, env=pactl_env()) if have("pactl") else None
    if not result: return []
    try: items = json.loads(result.stdout or "[]")
    except ValueError: return []
    return [item for item in items if isinstance(item, dict)]


def pactl_default(kind):
    result = run(["pactl", f"get-default-{kind}"], timeout=2, env=pactl_env()) if have("pactl") else None
    return result.stdout.strip() if result else ""


def volume_percent(item):
    values = []
    for channel in (item.get("volume") or {}).values():
        try: values.append(int(str(channel.get("value_percent", "0")).rstrip("%")))
        except (AttributeError, ValueError): pass
    return max(values) if values else 0


def device_label(device):
    """Nom lisible d'une sortie ou d'une entrée, jamais « (null) »."""
    props = device.get("properties") or {}
    for value in (device.get("description"), props.get("device.description"), props.get("node.description"),
                  props.get("node.nick"), props.get("alsa.card_name")):
        if isinstance(value, str) and value.strip() and value.strip() not in ("(null)", "null"):
            return value.strip()
    return str(device.get("name") or "?")


def distinct_labels(devices, label=None):
    """Noms affichés d'une liste de sorties ou d'entrées : deux cartes PCI
    s'appellent toutes deux « Audio interne » chez WirePlumber (#3484). Un nom
    en double reçoit le nom de sa carte, puis un numéro s'il le faut."""
    label = label or device_label
    names = [label(d) for d in devices]
    original = list(names)
    for i, device in enumerate(devices):
        if original.count(original[i]) < 2 or not names[i]:
            continue
        props = device.get("properties") or {}
        for key in ("alsa.card_name", "device.product.name", "alsa.long_card_name"):
            extra = str(props.get(key) or "").strip()
            if extra and extra.lower() not in names[i].lower():
                names[i] = f"{names[i]} ({extra})"
                break
    seen = {}
    for i, name in enumerate(names):
        seen[name] = seen.get(name, 0) + 1
        if seen[name] > 1:
            names[i] = f"{name} {seen[name]}"
    return names


def placeholder_device(device):
    """Sortie ou entrée factice de PipeWire (« auto_null », « Dummy Output ») :
    elle n'existe que quand aucune carte son n'est reliée."""
    props = device.get("properties") or {}
    name = str(device.get("name", ""))
    if name in ("auto_null", "auto_null.monitor") or name.startswith("null"):
        return True
    return props.get("factory.name") == "support.null-audio-sink" and not props.get("device.api")


def audio_devices():
    sinks = [s for s in pactl_list("sinks") if not placeholder_device(s)]
    sources = [s for s in pactl_list("sources")
               if not str(s.get("name", "")).endswith(".monitor") and s.get("monitor_of_sink") in (None, "", "n/a")
               and not placeholder_device(s)]
    return sinks, sources


def audio_server_running():
    return have("pactl") and run(["pactl", "info"], timeout=2) is not None


# ── Lecteurs réseau (winlux-drives) ─────────────────────────────────────────

def drives_tool():
    if have("winlux-drives"): return ["winlux-drives"]
    if have("winlux"): return ["winlux", "--drives"]
    return None


def drives_dir():
    """Même dossier d’état que le runtime (mounts::state_dir)."""
    if os.environ.get("WINLUX_STATE_DIR"): return Path(os.environ["WINLUX_STATE_DIR"])
    if os.access(RUN, os.W_OK): return RUN
    if os.environ.get("XDG_RUNTIME_DIR"): return Path(os.environ["XDG_RUNTIME_DIR"]) / "winlux"
    return RUN


def drives_status(refresh=False):
    tool = drives_tool()
    if tool and (refresh or not (drives_dir() / "netdrives.txt").is_file()):
        run(tool + ["status"], timeout=4)
    return keyvals(read(drives_dir() / "netdrives.txt"))


# ── Programmes Windows ──────────────────────────────────────────────────────

def catalogue():
    """winlux-applications (registre Uninstall, raccourcis .lnk, icônes PE)."""
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve().parent
    for candidate in [os.environ.get("WINLUX_APPLICATIONS", ""), "/usr/bin/winlux-applications",
                      str(here / "winlux-applications.py")]:
        if candidate and Path(candidate).is_file():
            try:
                loader = SourceFileLoader("winlux_applications", candidate)
                spec = importlib.util.spec_from_loader("winlux_applications", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                return module
            except Exception:  # catalogue facultatif : la page reste utilisable
                return None
    return None


def installed_programs(module):
    if module is None: return []
    found = {}
    try: entries = list(module.installed_registry(HOME)) + [(t, n) for t, n, _ in module.shortcuts(HOME)]
    except Exception: entries = []
    for target, name in entries:
        try: key = str(Path(target).resolve())
        except OSError: continue
        found.setdefault(key, (Path(target), name))
    return sorted(found.values(), key=lambda item: item[1].casefold())


def profile_path(exe):
    return Path(str(exe) + ".winlux.ini")


def profile_read(exe):
    return keyvals(read(profile_path(exe)))


def profile_write(exe, **changes):
    """Réglages propres au .exe, en gardant ceux d’autres pages (processeur…)."""
    path = profile_path(exe)
    lines = [line for line in read(path).splitlines() if line.partition("=")[0] not in changes]
    for key, value in changes.items():
        if value not in (None, ""): lines.append(f"{key}={value}")
    try:
        if lines: path.write_text("\n".join(lines) + "\n")
        elif path.exists(): path.unlink()
    except OSError: return False
    return True


def gpu_hybrid():
    result = run(["winlux", "--gpu-status"], timeout=3) if have("winlux") else None
    return bool(result) and keyvals(result.stdout).get("gpu_hybrid") == "1"


def pixbuf_file(path, width, height):
    try: return GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path), width, height, True)
    except GLib.Error: return None


def pe_pixbuf(module, exe, size=32):
    if module is None: return None
    try:
        data = module.pe_icon(exe)
        if not data: return None
        loader = GdkPixbuf.PixbufLoader.new_with_type("ico")
        loader.write(data)
        loader.close()
        pixbuf = loader.get_pixbuf()
        return pixbuf.scale_simple(size, size, GdkPixbuf.InterpType.BILINEAR) if pixbuf else None
    except Exception:
        return None


def screen_height():
    """Plus grande hauteur d'écran en pixels réels, 1080 si inconnue."""
    try:
        gi.require_version("Gdk", "3.0")
        from gi.repository import Gdk
        display = Gdk.Display.get_default()
        heights = [display.get_monitor(i).get_geometry().height * display.get_monitor(i).get_scale_factor()
                   for i in range(display.get_n_monitors())]
        return max(heights) if heights else 1080
    except Exception:
        return 1080


def desktop_wallpaper():
    """Fond affiché par le bureau de Winlux : celui de wallpaper.json (commun,
    puis premier écran), que le bureau lit (#799). Un compte neuf n'en a pas :
    appearance.json ne nomme pas non plus le fond tant qu'on n'en a pas
    choisi, et la page annonçait alors « Couleur unie » (#101) ; c'est alors
    le fond par défaut du bureau."""
    path = Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config") / "winlux/wallpaper.json"
    try: stored = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError): stored = {}
    outputs = stored.get("outputs") if isinstance(stored, dict) and isinstance(stored.get("outputs"), dict) else {}
    candidates = [stored.get("default") if isinstance(stored, dict) else None] + [outputs[k] for k in sorted(outputs)]
    for value in candidates:
        if isinstance(value, str) and Path(value).is_file(): return value
    share = Path(os.environ.get("WINLUX_SHARE", "/usr/share/winlux"))
    for candidate in (share / "wallpapers/winlux-prisme-aurore.png", share / "wallpapers/winlux-prisme-nuit.png"):
        if candidate.is_file(): return str(candidate)
    return ""


WALLPAPER_FITS = (("fill", "Remplir"), ("fit", "Ajuster"), ("stretch", "Étirer"), ("tile", "Mosaïque"), ("center", "Centrer"))


def wallpaper_fit():
    """Ajustement du fond (#1292) : clé « fit » de wallpaper.json, « fill » sinon."""
    path = Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config") / "winlux/wallpaper.json"
    try: stored = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError): stored = {}
    fit = stored.get("fit") if isinstance(stored, dict) else None
    return fit if fit in dict(WALLPAPER_FITS) else "fill"


def connected_screens(status):
    """Noms des écrans branchés (display_N_name du statut), dans l'ordre de la
    page Écran : la clé de chaque fond dans « outputs » (#1297)."""
    try: count = min(8, int(status.get("display_count", "0")))
    except (TypeError, ValueError): count = 0
    names = [status.get(f"display_{n}_name", "") for n in range(1, count + 1)]
    return [name for name in names if isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9._-]{1,32}", name)]


# Couleurs unies proposées pour le fond (#1293), choisies pour Winlux.
BACKGROUND_COLORS = ("#1e1e2e", "#2b2d42", "#0f4c5c", "#1b4332", "#5f0f40", "#6a3df0", "#c9ada7", "#f2e9e4")


def wallpaper_solid_color():
    """Couleur unie du fond (#1293) : « color » de wallpaper.json, sinon None."""
    path = Path(os.environ.get("XDG_CONFIG_HOME") or HOME / ".config") / "winlux/wallpaper.json"
    try: stored = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError): stored = {}
    value = stored.get("color") if isinstance(stored, dict) else None
    return value.lower() if isinstance(value, str) and re.fullmatch(r"#[0-9a-fA-F]{6}", value) else None


def wallpaper_variant(path, height=None):
    """Fond « Aurore » (#596) : définition 1440p ou 4K quand l'écran la vaut
    et qu'elle est installée, sinon le 1080p au nom court."""
    height = screen_height() if height is None else height
    for minimum, suffix in ((1800, "-3840x2160"), (1260, "-2560x1440")):
        candidate = path.with_name(path.stem + suffix + path.suffix)
        if height >= minimum and candidate.is_file():
            return candidate
    return path


def _rgba(color, alpha=255):
    r, g, b = _rgb(color)
    return (r << 24) | (g << 16) | (b << 8) | alpha


def desktop_preview(path, dark, accent, width=240, height=135, align="center"):
    """Aperçu du bureau (#898) : le fond choisi, une fenêtre et la barre des
    tâches aux couleurs du mode et de l'accentuation, ses icônes au centre ou
    à gauche comme la vraie barre (#1276)."""
    base = pixbuf_file(path, width * 2, height * 2) if path else None
    if base is not None:
        base = base.scale_simple(width, height, GdkPixbuf.InterpType.BILINEAR)
    else:
        base = GdkPixbuf.Pixbuf.new(GdkPixbuf.Colorspace.RGB, True, 8, width, height)
        base.fill(_rgba(mix(accent, "#000000", 0.45)))
    surface, title = ("#2b2b33", "#202027") if dark else ("#fbfbfd", "#eceef3")
    window = base.new_subpixbuf(width // 4, height // 6, width // 2, height // 2)
    window.fill(_rgba(surface))
    window.new_subpixbuf(0, 0, width // 2, 10).fill(_rgba(title))
    window.new_subpixbuf(10, 18, width // 5, 6).fill(_rgba(accent))
    taskbar = base.new_subpixbuf(0, height - 14, width, 14)
    taskbar.fill(_rgba(title))
    first = 6 if align == "left" else width // 2 - 30
    for n in range(4):
        icon = base.new_subpixbuf(first + n * 16, height - 11, 9, 8)
        icon.fill(_rgba(accent if n == 0 else mix(title, "#888888", 0.6)))
    return base


def wallpapers():
    found = []
    for name, title in (("wallpapers/winlux-prisme-aurore.png", "Winlux Aurore"),
                        ("wallpapers/winlux-prisme-aurore-clair.png", "Winlux Aurore claire"),
                        ("wallpapers/winlux-prisme-nuit.png", "Winlux Nuit"),
                        ("wallpapers/winlux-prisme-aube.png", "Winlux Aube")):
        path = WALLPAPERS / name
        if path.is_file(): found.append((wallpaper_variant(path), title))
    return found


# ── Disponibilité : une page sans contenu possible n’apparaît pas ───────────

def page_available(page, status=None):
    status = keyvals(read(status_file())) if status is None else status
    if page == PAGE_SOUND:
        # Serveur son en marche : la page s'affiche, même sans carte reconnue,
        # pour le dire clairement au lieu d'une « Sortie factice ».
        sinks, sources = audio_devices()
        return bool(sinks or sources) or audio_server_running()
    if page == PAGE_SYSUPDATE:
        if status.get("sysupdate_apt") == "0": return False
        return have("winlux-sysupdate") and have("apt-get")
    if page == PAGE_NETDRIVES:
        return drives_tool() is not None and bool(drives_status().get("protocols"))
    if page == PAGE_FILES:
        return reg_tool() is not None
    if page == PAGE_BLUETOOTH:
        return keyvals(read(RUN / "bluetooth.txt")).get("present") == "1" or any(
            status.get(key) for key in ("gamepads", "cameras", "microphone", "input_devices"))
    if page == PAGE_DESKTOP:
        return have("winlux-personalize")
    if page == PAGE_REPORT:
        return have("winlux-report")
    if page == PAGE_PRINTERS:
        return have("lpstat")
    if page == PAGE_REMOTE:
        return have("winlux-remote-config") or (RUN / "remote.txt").is_file()
    if page == PAGE_CLIPBOARD:
        return clipboard_tool() is not None
    if page == PAGE_ACCOUNTS:
        # Session Live : comptes éphémères, page cachée.
        return accounts_module() is not None and not Path(os.environ.get(
            "WINLUX_LIVE_FLAG", "/etc/winlux/live-session")).exists()
    if page == PAGE_SHARING:
        return (have("winlux-share") or have("winlux-transfer") or (RUN / "shares.txt").is_file()
                or (nearby_page() is not None and nearby_page().available()))
    if page == PAGE_GAMES:
        return games_module() is not None
    if page == PAGE_ASSISTANT:
        return assistant_module() is not None
    if page == PAGE_RECOVERY:
        module = reset_page()
        return module is not None and module.available()
    if page == PAGE_HARDWARE:
        module = hardware_page()
        return module is not None and module.available()
    if page == PAGE_WIFI:
        module = wifi_page()
        return module is not None and module.available()
    if page == PAGE_CERTS:
        module = certificates_page()
        return module is not None and module.available()
    if page == PAGE_BACKUP:
        return have("winlux-backup") or BACKUP_RUN.is_dir()
    if page == PAGE_INSTALLED:
        return installed_apps_module() is not None
    if page == PAGE_VPN:
        # NetworkManager et WireGuard (module du noyau) ou le greffon OpenVPN.
        module = vpn_page()
        return module is not None and module.available()
    if page == PAGE_PARENTAL:
        module = parental_module()
        return module is not None and module.available()
    if page == PAGE_HOTSPOT:
        # Carte Wi-Fi capable de point d’accès (mode AP), dnsmasq : sinon pas de page.
        module = hotspot_page()
        return module is not None and module.available()
    if page == PAGE_STORAGE:
        return storage_page() is not None
    if page == PAGE_PHONE:
        # Rien d’associé : pas de page (l’application Téléphone connecté associe).
        return bool(phone_devices())
    return True


# ── Sauvegarde (winlux-backup) ──────────────────────────────────────────────

BACKUP_SHARE = re.compile(r"^(smb://[^\s/|]+/[^\n|]+|//[^\s/|]+/[^\n|]+|nfs://[^\s/|]+/[^\n|]*|[A-Za-z0-9._-]+:/(?!/)[^\n|]*)\Z")
BACKUP_RUN = RUN / "backup"


def backup_user():
    if os.environ.get("WINLUX_BACKUP_USER"): return os.environ["WINLUX_BACKUP_USER"]
    import pwd
    return pwd.getpwuid(os.getuid()).pw_name


def backup_refresh(action, *args, timeout=8):
    """Relevé synchrone (sans le relevé général de winlux-control, lent)."""
    if not have("winlux-control"): return
    run(["winlux-control", action, *args], timeout=timeout, env={**os.environ, "WINLUX_CONTROL_NO_STATUS": "1"})


def backup_state(user):
    backup_refresh("backup-status", user)
    text = read(BACKUP_RUN / user / "status.txt")
    return keyvals(text), text


def backup_drives():
    """Disques montés (clés et disques USB, autres disques) : (chemin, libre)."""
    backup_refresh("backup-drives")
    drives = []
    for line in read(BACKUP_RUN / "drives.txt").splitlines():
        if line.startswith("drive="):
            path, _, free = line[6:].partition("|")
            drives.append((path, free))
    return drives


def backup_drive_name(path):
    return Path(path).name or path


def backup_snapshots(user):
    """Sauvegardes de la destination, de la plus récente à la plus ancienne."""
    backup_refresh("backup-list", user, timeout=20)
    found = []
    for line in read(BACKUP_RUN / user / "snapshots.txt").splitlines():
        parts = line.split("|")
        if len(parts) >= 3 and re.fullmatch(r"[0-9]{8}-[0-9]{6}", parts[0]):
            found.append((parts[0], parts[2] or "0"))
    return sorted(found, reverse=True)


def backup_snapshot_date(name):
    """20261105-103118 → date lisible dans la langue de l’interface."""
    match = re.fullmatch(r"([0-9]{4})([0-9]{2})([0-9]{2})-([0-9]{2})([0-9]{2})[0-9]{2}", name)
    if not match: return name
    year, month, day, hour, minute = match.groups()
    if _LANG == "en": return f"{year}-{month}-{day} {hour}:{minute}"
    if _LANG == "de": return f"{day}.{month}.{year} {hour}:{minute}"
    return f"{day}/{month}/{year} {hour}:{minute}"


GAMES_APP = Path(os.environ.get("WINLUX_GAMES_APP", "/usr/share/winlux/native/jeux/winlux-games.py"))


def games_module():
    """Application Jeux (integration/native/jeux), installée à côté ou dans le dépôt."""
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    for candidate in (GAMES_APP, here.parent.parent / "integration/native/jeux/winlux-games.py"):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_games", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_games", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                module.APP_PATH = candidate
                return module
            except Exception:
                return None
    return None


_ACCOUNTS = []

def account_label(account):
    """« Nom complet (identifiant) », ou l’identifiant seul : le même nom dans
    la liste « Autres utilisateurs » et dans la boîte de suppression (#867)."""
    fullname = account.get("fullname") or ""
    return f"{fullname} ({account['name']})" if fullname and fullname != account["name"] else account["name"]


def own_password(current, new):
    """Relais root, op « own-password » (#763) : change le mot de passe du
    compte qui appelle après vérification de l'actuel. Réponse du relais."""
    import socket
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as client:
            client.settimeout(150)
            client.connect(os.environ.get("WINLUX_ROOT_SOCKET", "/run/winlux-root.sock"))
            client.sendall((json.dumps({"op": "own-password", "current": current, "password": new}) + "\n").encode())
            answer = json.loads(client.makefile("r", encoding="utf-8").readline() or "{}")
        return answer if isinstance(answer, dict) else {}
    except (OSError, ValueError):
        return {}


def accounts_module():
    """winlux-accounts (installé à côté, ou scripts/ du dépôt), chargé une fois."""
    if _ACCOUNTS: return _ACCOUNTS[0]
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    module = None
    for candidate in (here.with_name("winlux-accounts.py"), here.with_name("winlux-accounts")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_accounts", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_accounts", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                break
            except Exception:
                module = None
    _ACCOUNTS.append(module)
    return module


_SIGNIN = []


def signin_module():
    """winlux-signin (code PIN, empreinte), installé à côté ou dans scripts/."""
    if _SIGNIN: return _SIGNIN[0]
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    module = None
    for candidate in (here.with_name("winlux-signin.py"), here.with_name("winlux-signin")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_signin", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_signin", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                break
            except Exception:
                module = None
    _SIGNIN.append(module)
    return module


ACCOUNT_NAME = re.compile(r"^[a-z_][a-z0-9_-]{0,31}$")


def account_form_problem(values, existing, name_field=True):
    """(champ, message) du premier défaut de « Ajouter un compte » /
    « Changer le mot de passe », ou None (#866) : le message nomme le champ
    et dit ce qui ne va pas, au lieu de répéter l’aide sous le nom."""
    if name_field:
        name = values.get("name", "")
        if not name:
            return "name", _t("Nom du compte : entrez un nom.")
        if not ACCOUNT_NAME.match(name):
            if name != name.lower() and ACCOUNT_NAME.match(name.lower()) and name.lower() not in existing:
                return "name", _t("Nom du compte : pas de majuscules (« {suggestion} » convient).").format(suggestion=name.lower())
            return "name", _t("Nom du compte : seulement des lettres minuscules, des chiffres, - et _ (32 au plus), en commençant par une lettre.")
        if name in existing:
            return "name", _t("Nom du compte : « {name} » existe déjà sur ce PC.").format(name=name)
    if values.get("password", "") != values.get("confirm", ""):
        return "confirm", _t("Confirmer le mot de passe : les deux mots de passe sont différents.")
    return None


_ASSISTANT = []


def assistant_module():
    """winlux-assistant (installé à côté, ou scripts/ du dépôt), chargé une fois."""
    if _ASSISTANT: return _ASSISTANT[0]
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    module = None
    for candidate in (here.with_name("winlux-assistant.py"), here.with_name("winlux-assistant")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_assistant", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_assistant", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                break
            except Exception:
                module = None
    _ASSISTANT.append(module)
    return module
def reset_page():
    """Page Récupération (winlux-reset-page, installée à côté), None si absente."""
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    for candidate in (here.with_name("winlux-reset-page.py"), here.with_name("winlux-reset-page")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_reset_page", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_reset_page", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                return module
            except Exception:
                return None
    return None


_HARDWARE = []
_WIFI = []


def hardware_page():
    """Matériel et pilotes (winlux-hardware-page, installé à côté), None si absent."""
    if _HARDWARE: return _HARDWARE[0]
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    module = None
    for candidate in (here.with_name("winlux-hardware-page.py"), here.with_name("winlux-hardware-page")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_hardware_page", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_hardware_page", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                break
            except Exception:
                module = None
    _HARDWARE.append(module)
    return module


def wifi_page():
    """Page Wi-Fi (winlux-wifi, installé à côté), None si absente."""
    if _WIFI: return _WIFI[0]
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    module = None
    for candidate in (here.with_name("winlux-wifi.py"), here.with_name("winlux-wifi")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_wifi_page", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_wifi_page", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                break
            except Exception:
                module = None
    _WIFI.append(module)
    return module


def _side_module(cache, name, label):
    """Page livrée à part (winlux-vpn, winlux-hotspot), installée à côté ; None si absente."""
    if cache: return cache[0]
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    module = None
    for candidate in (here.with_name(name + ".py"), here.with_name(name)):
        if candidate.is_file():
            try:
                loader = SourceFileLoader(label, str(candidate))
                spec = importlib.util.spec_from_loader(label, loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                break
            except Exception:
                module = None
    cache.append(module)
    return module


_VPN, _HOTSPOT = [], []


def vpn_page():
    return _side_module(_VPN, "winlux-vpn", "winlux_vpn_page")


def hotspot_page():
    return _side_module(_HOTSPOT, "winlux-hotspot", "winlux_hotspot_page")


_STORAGE, _NEARBY = [], []


def nearby_page():
    """Partage de proximité (winlux-nearby, #1328) : section de la page Partage et transfert."""
    return _side_module(_NEARBY, "winlux-nearby", "winlux_nearby_page")


def storage_page():
    """Page Stockage et nettoyage automatique (winlux-storage, #1327)."""
    return _side_module(_STORAGE, "winlux-storage", "winlux_storage_page")


_CERTS = []


def certificates_page():
    """Page Certificats (winlux-certificates, installé à côté), None si absente."""
    if _CERTS: return _CERTS[0]
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    module = None
    for candidate in (here.with_name("winlux-certificates.py"), here.with_name("winlux-certificates")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_certificates_page", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_certificates_page", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                break
            except Exception:
                module = None
    _CERTS.append(module)
    return module


def store_catalogs():
    """Lignes de « winlux-store-catalogs --list » : id, état, plateforme, nom, résumé, site."""
    if not have("winlux-store-catalogs"): return []
    try:
        out = subprocess.run(["winlux-store-catalogs", "--list"], capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.SubprocessError):
        return []
    return [parts for parts in (line.split("|") for line in out.splitlines()) if len(parts) == 6]
def phone_devices():
    """Téléphones associés (winlux-phone, ~/.config/winlux/phone/devices.json)."""
    try:
        devices = json.loads((PHONE_CONFIG / "devices.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}
    return {key: value for key, value in devices.items() if isinstance(value, dict) and value.get("cert")} \
        if isinstance(devices, dict) else {}




def installed_apps_module():
    """winlux-installed-apps (#722), installé à côté ou dans scripts/ du dépôt."""
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    for candidate in (here.with_name("winlux-installed-apps.py"), here.with_name("winlux-installed-apps")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_installed_apps", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_installed_apps", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                return module
            except Exception:
                return None
    return None


def store_launcher_module():
    """Lanceur du Store (#3133) : ses propres règles disent quelle copie tourne."""
    from importlib.machinery import SourceFileLoader
    import importlib.util
    candidate = os.environ.get("WINLUX_STORE_LANCEUR", "/usr/bin/winlux-store")
    try:
        loader = SourceFileLoader("winlux_store_lanceur", candidate)
        spec = importlib.util.spec_from_loader("winlux_store_lanceur", loader)
        module = importlib.util.module_from_spec(spec)
        loader.exec_module(module)
    except Exception:
        return None
    return module if hasattr(module, "copie_du_compte") else None


def store_update_tool():
    tool = os.environ.get("WINLUX_BOUTIQUE_MAJ", "/usr/lib/winlux/winlux-boutique-maj")
    return tool if os.access(tool, os.X_OK) else None


_PARENTAL = []


def parental_module():
    """winlux-parental (#661), installé à côté ou dans scripts/ du dépôt."""
    if _PARENTAL: return _PARENTAL[0]
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    module = None
    for candidate in (here.with_name("winlux-parental.py"), here.with_name("winlux-parental")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_parental_page", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_parental_page", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                break
            except Exception:
                module = None
    _PARENTAL.append(module)
    return module


def default_apps_panel(window):
    """Applications par défaut (winlux-default-apps, installé à côté) dans la page."""
    from importlib.machinery import SourceFileLoader
    import importlib.util
    here = Path(__file__).resolve()
    for candidate in (here.with_name("winlux-default-apps.py"), here.with_name("winlux-default-apps")):
        if candidate.is_file():
            try:
                loader = SourceFileLoader("winlux_default_apps", str(candidate))
                spec = importlib.util.spec_from_loader("winlux_default_apps", loader)
                module = importlib.util.module_from_spec(spec)
                loader.exec_module(module)
                return module.DefaultAppsPanel(window)
            except Exception:
                return None
    return None


class ExtraPages:
    """Mélangé à la fenêtre Settings : self.body, self.execute, self.show_error."""

    EXTRA_PAGES = {PAGE_PROGRAMS: "page_programs", PAGE_ACCESSIBILITY: "page_accessibility",
                   PAGE_EFFECTS: "page_effects", PAGE_LOCALE: "page_locale", PAGE_FILES: "page_files",
                   PAGE_SOUND: "page_sound", PAGE_SYSUPDATE: "page_sysupdate", PAGE_NETDRIVES: "page_netdrives",
                   PAGE_DESKTOP: "page_desktop", PAGE_BLUETOOTH: "page_bluetooth", PAGE_APPS: "page_apps",
                   PAGE_INPUT: "page_input", PAGE_REPORT: "page_report", PAGE_PRINTERS: "page_printers",
                   PAGE_REMOTE: "page_remote", PAGE_SHARING: "page_sharing",
                   PAGE_GAMES: "page_games",
                   PAGE_ASSISTANT: "page_assistant", PAGE_RECOVERY: "page_recovery",
                   PAGE_CLIPBOARD: "page_clipboard", PAGE_ACCOUNTS: "page_accounts",
                   PAGE_HARDWARE: "page_hardware", PAGE_WIFI: "page_wifi",
                   PAGE_CERTS: "page_certificates", PAGE_PHONE: "page_phone",
                   PAGE_BACKUP: "page_backup", PAGE_INSTALLED: "page_installed",
                   PAGE_VPN: "page_vpn", PAGE_HOTSPOT: "page_hotspot",
                   PAGE_PARENTAL: "page_parental", PAGE_NOTIFICATIONS: "page_notifications",
                   PAGE_STORAGE: "page_storage"}
    # Pages gardant leur cadre d’état, complétées par des réglages en dessous.
    EXTRA_SECTIONS = {9: "sections_about", 8: "sections_display", 2: "sections_network", 7: "sections_recovery", 19: "sections_cpu", 24: "sections_graphics"}

    def extra_page(self, page):
        """Construit la page ; False si elle n’est pas gérée ici."""
        name = self.EXTRA_PAGES.get(page)
        if not name: return False
        self.status = keyvals(read(status_file()))
        getattr(self, name)()
        return True

    def extra_refresh(self):
        """Reconstruit la page après une action (état relu)."""
        if self.page in self.EXTRA_PAGES and not getattr(self, "_rebuilding", False):
            self._rebuilding = True
            try: self.select(self.nav, self.nav.get_selected_row())
            finally: self._rebuilding = False
        return False

    def status_later(self, key, work, shown=None):
        """État lent à obtenir (CUPS, relais root…) demandé hors du fil GTK
        (#3021) : la page s'affiche aussitôt avec l'état connu (`shown`, ou
        le dernier résultat de `work`, None au tout premier affichage), puis
        se reconstruit si la réponse diffère. Une demande à la fois par clé ;
        une reconstruction due à une réponse n'en relance aucune."""
        import threading
        later = self.__dict__.setdefault("_later", {"running": set(), "known": {}, "answering": False})
        known = shown if shown is not None else later["known"].get(key)
        if later["answering"] or key in later["running"]: return known
        later["running"].add(key)
        page = self.page

        def finish(value):
            later["running"].discard(key)
            later["known"][key] = value
            if value != known and self.page == page:
                later["answering"] = True
                try: self.extra_refresh()
                finally: later["answering"] = False
            return False

        def work_then_finish():
            try: value = work()
            except Exception: value = None
            GLib.idle_add(finish, value)
        threading.Thread(target=work_then_finish, daemon=True).start()
        return known

    def control_status(self, action, path):
        """Rafraîchit un fichier d'état par winlux-control sans la tournée
        `status` complète qui suit chaque action (#3021) : la page ne lit que
        ce fichier ; l'init relit l'état général toutes les 3 s."""
        run(["winlux-control", action], timeout=5, env=dict(os.environ, WINLUX_CONTROL_NO_STATUS="1"))
        return read(path)

    # ── Briques communes ──

    def section(self, title, text=None):
        label = Gtk.Label(label=title, xalign=0)
        label.get_style_context().add_class("section")
        self.body.pack_start(label, False, False, 0)
        if text: self.hint(text)
        return label

    def hint(self, text, parent=None):
        label = Gtk.Label(label=text, xalign=0, wrap=True)
        label.get_style_context().add_class("subtitle")
        (parent or self.body).pack_start(label, False, False, 0)
        return label

    def card(self):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=10)
        box.get_style_context().add_class("card")
        self.body.pack_start(box, False, False, 0)
        return box

    def row(self, parent, title, widget, subtitle=None):
        line = Gtk.Box(spacing=12)
        texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, valign=Gtk.Align.CENTER)
        texts.pack_start(Gtk.Label(label=title, xalign=0, wrap=True), False, False, 0)
        if subtitle: self.hint(subtitle, texts)
        line.pack_start(texts, True, True, 0)
        if widget is not None:
            widget.set_valign(Gtk.Align.CENTER)
            line.pack_start(widget, False, False, 0)
        parent.pack_start(line, False, False, 0)
        return line

    def switch(self, parent, title, active, changed, subtitle=None):
        widget = Gtk.Switch(active=bool(active))
        widget.connect("notify::active", lambda w, _: changed(w.get_active()))
        self.row(parent, title, widget, subtitle)
        return widget

    def combo(self, parent, title, items, active, changed, subtitle=None):
        widget = Gtk.ComboBoxText()
        for key, label in items: widget.append(str(key), label)
        if active is not None: widget.set_active_id(str(active))
        widget.connect("changed", lambda w: w.get_active_id() is not None and changed(w.get_active_id()))
        self.row(parent, title, widget, subtitle)
        return widget

    def tile_image(self, glyph, size=64):
        """Tuile Prisme : dégradé de la couleur d'accentuation, pictogramme blanc."""
        accent = appearance().get("accent", "#6a3df0")
        return svg_image(tile_svg(glyph, mix(accent, "#ffffff", 0.3), accent), size)

    def hero(self, glyph, title, subtitle, buttons=()):
        """Carte d'en-tête : tuile, titre, phrase d'état et un ou deux boutons."""
        box = Gtk.Box(spacing=18)
        box.get_style_context().add_class("card")
        box.get_style_context().add_class("hero")
        box.pack_start(self.tile_image(glyph), False, False, 0)
        texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4, valign=Gtk.Align.CENTER)
        heading = Gtk.Label(label=title, xalign=0, wrap=True)
        heading.get_style_context().add_class("hero-title")
        texts.pack_start(heading, False, False, 0)
        line = Gtk.Label(label=subtitle, xalign=0, wrap=True)
        line.get_style_context().add_class("subtitle")
        texts.pack_start(line, False, False, 0)
        box.pack_start(texts, True, True, 0)
        if buttons:
            actions = self.actions(box, buttons)
            actions.set_valign(Gtk.Align.CENTER)
        self.body.pack_start(box, False, False, 0)
        return box, (heading, line)

    def nav_row(self, parent, glyph, title, subtitle, page):
        """Ligne cliquable vers une autre page : pictogramme, titre, phrase, chevron."""
        button = Gtk.Button(relief=Gtk.ReliefStyle.NONE)
        button.get_style_context().add_class("nav-row")
        line = Gtk.Box(spacing=14)
        icon = Gtk.Image.new_from_pixbuf(svg_pixbuf(line_svg(glyph, appearance().get("accent", "#6a3df0")), 24))
        line.pack_start(icon, False, False, 0)
        texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2, valign=Gtk.Align.CENTER)
        texts.pack_start(Gtk.Label(label=title, xalign=0), False, False, 0)
        hint = Gtk.Label(label=subtitle, xalign=0, ellipsize=3)
        hint.get_style_context().add_class("subtitle")
        texts.pack_start(hint, False, False, 0)
        line.pack_start(texts, True, True, 0)
        line.pack_start(Gtk.Label(label="›"), False, False, 0)
        button.add(line)
        button.connect("clicked", lambda *_: GLib.idle_add(self.open_page, page))
        parent.pack_start(button, False, False, 0)
        return button

    def actions(self, parent, buttons):
        line = Gtk.Box(spacing=8)
        for title, callback, *rest in buttons:
            button = Gtk.Button(label=title)
            button.set_sensitive(rest[0] if rest else True)
            button.connect("clicked", lambda *_, cb=callback: cb())
            line.pack_start(button, False, False, 0)
        parent.pack_start(line, False, False, 0)
        return line

    def spawn(self, args):
        try: subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
        except OSError as error: self.show_error(_t("L’opération a échoué"), str(error))

    def tool(self, args, refresh=True, after=None):
        """Commande d’un réglage (winlux-personalize…) sans figer la fenêtre."""
        try:
            process = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True)
        except OSError as error:
            self.show_error(_t("L’opération a échoué"), str(error))
            return

        def wait():
            if process.poll() is None: return True
            if process.returncode:
                self.show_error(_t("L’opération a échoué"), (process.stderr.read() or "").strip()[-2000:])
            if refresh: self.extra_refresh()
            if after is not None: after()
            return False
        GLib.timeout_add(200, wait)

    def browse_button(self, title, file_filter, chosen):
        """Bouton « Parcourir… » (le FileChooserButton de GTK affiche « (None) »)."""
        button = Gtk.Button(label=_t("Parcourir…"))

        def pick(*_):
            dialog = Gtk.FileChooserNative.new(title, self, Gtk.FileChooserAction.OPEN, None, None)
            dialog.add_filter(file_filter)
            if dialog.run() == Gtk.ResponseType.ACCEPT and dialog.get_filename(): chosen(dialog.get_filename())
            dialog.destroy()
        button.connect("clicked", pick)
        return button

    def confirm(self, text):
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, buttons=Gtk.ButtonsType.OK_CANCEL, text=text)
        # Prudence : Entrée annule (#1558), il faut cliquer pour confirmer.
        dialog.set_default_response(Gtk.ResponseType.CANCEL)
        cancel = dialog.get_widget_for_response(Gtk.ResponseType.CANCEL)
        if cancel is not None: cancel.grab_focus()
        answer = dialog.run()
        dialog.destroy()
        return answer == Gtk.ResponseType.OK

    # ── Bluetooth et appareils ──

    def page_bluetooth(self):
        bt = read(RUN / "bluetooth.txt")
        info = keyvals(bt)
        if info.get("present") == "1":
            box = self.card()
            powered = info.get("powered") == "1"
            state = _t("Recherche d’appareils en cours…") if info.get("discovering") == "1" else (
                # « Visible » seulement si l'adaptateur l'est vraiment ; sinon
                # le nom sous lequel le PC apparaît (Forgejo #169).
                (_t("Visible pour les appareils à proximité") if info.get("discoverable") == "1" else
                 _t("Activé, nom du PC : « {name} »").format(name=info["adapter"]) if info.get("adapter") else _t("Activé"))
                if powered else _t("Désactivé"))
            self.switch(box, _t("Bluetooth"), powered,
                        lambda on: self.execute("bluetooth-on" if on else "bluetooth-off"), state)
            self.actions(box, [(_t("Ajouter un appareil"), lambda: self.execute("bluetooth-scan"), powered)])
            devices = [line[len("device="):].split("|") for line in bt.splitlines() if line.startswith("device=")]
            if not devices and powered:
                self.hint(_t("Mettez l’appareil en mode appairage, puis lancez la recherche."), box)
            for fields in devices:
                if len(fields) < 5: continue
                mac, name, kind, paired, connected = fields[:5]
                status = _t("Connecté") if connected == "1" else (_t("Appairé") if paired == "1" else _t("Disponible"))
                line = Gtk.Box(spacing=8)
                line.pack_start(Gtk.Label(label=f"{name} · {_t(BT_KINDS.get(kind, 'Appareil'))} · {status}", xalign=0), True, True, 0)
                verb = "disconnect" if connected == "1" else ("connect" if paired == "1" else "pair")
                title = {"disconnect": "Déconnecter", "connect": "Connecter", "pair": "Appairer"}[verb]
                for label, action in [(title, verb)] + ([("Oublier", "remove")] if paired == "1" else []):
                    button = Gtk.Button(label=_t(label))
                    button.connect("clicked", lambda *_, a=action, m=mac: self.execute(f"bluetooth-{a}", m))
                    line.pack_start(button, False, False, 0)
                box.pack_start(line, False, False, 0)
            if have("blueman-manager"):
                self.actions(box, [(_t("Options Bluetooth avancées"), lambda: self.spawn(["blueman-manager"]))])
        else:
            # Pas d’adaptateur : la page le dit, comme Windows (#815).
            box = self.card()
            self.row(box, _t("Bluetooth"), None, _t("Bluetooth n’est pas disponible sur ce PC : aucun adaptateur Bluetooth n’a été trouvé."))
        self.section(_t("Appareils connectés à ce PC"), _t("Les programmes Windows (.exe) utilisent ces appareils directement."))
        box = self.card()
        status = self.status
        for title, key in (("Manettes de jeu", "gamepads"), ("Webcams", "cameras"),
                           ("Micro par défaut", "microphone"), ("Périphériques d’entrée", "input_devices")):
            value = status.get(key)
            if value: self.row(box, _t(title), Gtk.Label(label=_t(value), xalign=1, selectable=True))

    # ── Appareils mobiles (Téléphone connecté) ──

    def page_phone(self):
        tool = shutil.which("winlux-phone") or str(Path(__file__).resolve().with_name("winlux-phone.py"))
        try: live = json.loads((PHONE_RUNTIME / "status.json").read_text(encoding="utf-8"))
        except (OSError, ValueError): live = {}
        state = {d.get("id"): d for d in live.get("devices", [])} if live.get("running") else {}
        enabled = True
        try: enabled = json.loads((PHONE_CONFIG / "settings.json").read_text(encoding="utf-8")).get("enabled", True) is not False
        except (OSError, ValueError, AttributeError): pass
        self.section(_t("Téléphone connecté"), _t("Notifications, SMS et fichiers de votre téléphone Android sur ce PC, avec l’application KDE Connect."))
        box = self.card()
        self.switch(box, _t("Autoriser la connexion de mes téléphones"), enabled,
                    lambda on: self.tool([tool, "enable" if on else "disable"]),
                    _t("Ports ouverts sur les réseaux privés seulement."))
        self.actions(box, [(_t("Ouvrir Téléphone connecté"), lambda: self.spawn([tool, "gui"]), enabled)])
        for device_id, saved in phone_devices().items():
            live_device = state.get(device_id, {})
            name = live_device.get("name") or saved.get("name") or device_id
            status = _t("Connecté") if live_device.get("connected") else _t("Hors de portée")
            battery = live_device.get("battery")
            if battery: status += " · " + _t("Batterie {level} %").format(level=battery.get("level"))
            self.section(name, status)
            box = self.card()
            prefs = saved.get("prefs", {})
            for key, title, subtitle in (
                    ("notifications", "Notifications du téléphone", "Affichées sur ce PC, avec réponse rapide."),
                    ("sms", "Messages (SMS) et contacts", "Lire et envoyer des SMS depuis ce PC."),
                    ("files", "Recevoir des fichiers", "Enregistrés dans Téléchargements.")):
                self.switch(box, _t(title), prefs.get(key, True) is not False,
                            lambda on, k=key, d=device_id: self.tool([tool, "set", d, k, "on" if on else "off"]),
                            _t(subtitle))
            self.actions(box, [(_t("Faire sonner"), lambda d=device_id: self.tool([tool, "ring", d], refresh=False),
                                bool(live_device.get("connected"))),
                               (_t("Dissocier"), lambda d=device_id: self.tool([tool, "unpair", d]))])

    # ── Personnalisation du bureau ──

    def page_desktop(self):
        prefs = appearance()
        tool = ambiance_tool()
        moods = ambiance_status() if tool else {}

        def fixed_then(args):
            """Choix manuel : le mode automatique ou le diaporama s'arrête, puis la commande."""
            key = "THEME_AUTO" if args[1] == "theme" else "WALLPAPER"
            value = "off" if key == "THEME_AUTO" else "fixed"
            if tool and moods.get(key.lower()) not in (None, value):
                self.tool(tool + ["set", key, value], refresh=False, after=lambda: self.tool(args))
            else:
                self.tool(args)
        current = prefs.get("wallpaper") or desktop_wallpaper()
        accent = prefs.get("accent", "#6a3df0")
        dark = prefs.get("theme", "dark") != "light"
        # Aperçu en tête de page (#898) : fond, mode et accentuation d'un coup d'œil.
        named = {}
        for path, title in wallpapers():
            named[str(path)] = title
            # Le bureau peut tenir le fond au nom court même sur un écran 1440p ou 4K.
            named[str(path.with_name(re.sub(r"-(3840x2160|2560x1440)$", "", path.stem) + path.suffix))] = title
        preview = Gtk.Box(spacing=20)
        preview.get_style_context().add_class("card")
        preview.get_style_context().add_class("hero")
        preview.pack_start(Gtk.Image.new_from_pixbuf(desktop_preview(current if Path(current).is_file() else None, dark, accent,
                                                                     align=self.status.get("align") or "center")),
                           False, False, 0)
        texts = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4, valign=Gtk.Align.CENTER)
        solid = wallpaper_solid_color()
        heading = Gtk.Label(label=_t("Couleur unie") if solid else _t(named[current]) if current in named else (Path(current).name if current else _t("Couleur unie")),
                            xalign=0, ellipsize=3)
        heading.get_style_context().add_class("hero-title")
        texts.pack_start(heading, False, False, 0)
        mode_name = _t("Automatique") if moods.get("theme_auto") == "on" else (_t("Sombre") if dark else _t("Clair"))
        line = Gtk.Label(label=_t("Mode de couleur") + " : " + mode_name + " · " + _t("Couleur d’accentuation") + " " + accent.upper(),
                         xalign=0, wrap=True)
        line.get_style_context().add_class("subtitle")
        texts.pack_start(line, False, False, 0)
        preview.pack_start(texts, True, True, 0)
        self.body.pack_start(preview, False, False, 0)
        self.section(_t("Arrière-plan"))
        flow = Gtk.FlowBox(selection_mode=Gtk.SelectionMode.NONE, max_children_per_line=4, row_spacing=10, column_spacing=10)
        screens = connected_screens(self.status)
        for path, title in wallpapers():
            button = Gtk.Button()
            # Fond en place : liseré de l'accentuation plutôt qu'une coche dans le texte.
            if str(path) == current: button.get_style_context().add_class("chosen")
            inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=6)
            pixbuf = pixbuf_file(path, 176, 99)
            if pixbuf: inner.pack_start(Gtk.Image.new_from_pixbuf(pixbuf), False, False, 0)
            inner.pack_start(Gtk.Label(label=_t(title)), False, False, 0)
            button.add(inner)
            button.connect("clicked", lambda *_, p=path: fixed_then(["winlux-personalize", "wallpaper", str(p)]))
            if len(screens) > 1:
                # Plusieurs écrans (#1297) : clic droit ou touche Menu, un fond
                # pour tous ou pour un seul (outputs de wallpaper.json).
                button.connect("button-press-event", lambda w, event, p=path: event.button == 3 and
                               self.wallpaper_menu(w, screens, p, fixed_then, event) or False)
                button.connect("popup-menu", lambda w, p=path: self.wallpaper_menu(w, screens, p, fixed_then, None))
            flow.add(button)
        self.body.pack_start(flow, False, False, 0)
        images = Gtk.FileFilter()
        images.set_name(_t("Images"))
        images.add_pixbuf_formats()
        box = self.card()
        self.row(box, _t("Choisir une photo…"), self.browse_button(
            _t("Choisir une photo…"), images, lambda path: fixed_then(["winlux-personalize", "wallpaper", path])))
        # Ajustement de l'image (#1292), appliqué par le bureau de Winlux.
        self.combo(box, _t("Ajustement de l’image"), [(key, _t(label)) for key, label in WALLPAPER_FITS], wallpaper_fit(),
                   lambda value: self.tool(["winlux-personalize", "wallpaper-fit", value], refresh=False))
        modes = [("dark", _t("Sombre")), ("light", _t("Clair"))]
        if tool: modes.append(("auto", _t("Automatique : clair le jour, sombre le soir")))
        mode = "auto" if moods.get("theme_auto") == "on" else prefs.get("theme", "dark")

        def set_mode(value):
            if value == "auto": self.tool(tool + ["set", "THEME_AUTO", "on"])
            else: fixed_then(["winlux-personalize", "theme", value])
        self.combo(box, _t("Mode de couleur"), modes, mode, set_mode,
                   _t("Lever et coucher du soleil calculés pour votre fuseau horaire.") if mode == "auto" else None)
        self.wallpaper_modes(box, tool, moods)
        self.animated_wallpaper(box)
        self.section(_t("Couleur d’accentuation"))
        palette = Gtk.Box(spacing=8)
        for color in ACCENTS:
            swatch = Gtk.Button(label="✓" if accent.lower() == color else " ")
            swatch.set_size_request(44, 36)
            if accent.lower() == color: swatch.get_style_context().add_class("chosen")
            provider = Gtk.CssProvider()
            # Coche noire ou blanche selon la teinte (blanc sur turquoise : 2,6:1).
            provider.load_from_data(f"button, button label {{ background: {color}; color: {text_on(color)}; font-weight: bold; "
                                    f"border-color: {color}; }} button.chosen {{ box-shadow: 0 0 0 2px {text_on(color)} inset; }}".encode())
            swatch.get_style_context().add_provider(provider, Gtk.STYLE_PROVIDER_PRIORITY_USER + 2)
            swatch.connect("clicked", lambda *_, c=color: self.tool(["winlux-personalize", "accent", c]))
            palette.pack_start(swatch, False, False, 0)
        custom = Gtk.ColorButton(title=_t("Personnalisée…"))
        # #1273 : le bouton montre la couleur en place et dit ce qu'il fait ;
        # sa boîte s'ouvre sur elle, pas sur le noir (un « Sélectionner »
        # sans rien toucher garde l'accentuation).
        current = Gdk.RGBA()
        if not current.parse(accent): current.parse(ACCENTS[0])
        custom.set_rgba(current)
        custom.set_use_alpha(False)
        custom.set_tooltip_text(_t("Personnalisée…"))
        custom.get_accessible().set_name(_t("Personnalisée…"))
        if accent.lower() not in ACCENTS: custom.get_style_context().add_class("chosen")
        custom.connect("color-set", lambda w: self.tool(["winlux-personalize", "accent", "#%02x%02x%02x" % tuple(
            round(v * 255) for v in (w.get_rgba().red, w.get_rgba().green, w.get_rgba().blue))]))
        palette.pack_start(custom, False, False, 0)
        self.body.pack_start(palette, False, False, 0)
        # Accent tiré du fond et accent sur Démarrer et la barre (#1295).
        box = self.card()
        self.switch(box, _t("Choisir automatiquement une couleur d’accentuation d’après mon arrière-plan"),
                    prefs.get("accent-auto") == "on",
                    lambda on: self.tool(["winlux-personalize", "accent-auto", "on" if on else "off"]))
        self.switch(box, _t("Afficher la couleur d’accentuation sur Démarrer et la barre des tâches"),
                    prefs.get("accent-surfaces") == "on",
                    lambda on: self.tool(["winlux-personalize", "accent-surfaces", "on" if on else "off"]))
        self.section(_t("Barre des tâches"))
        box = self.card()
        # Style, recherche et position de la barre (#703, #110), réglages du compte.
        taskbar = taskbar_preferences()
        vertical = taskbar["POSITION"] in ("left", "right")
        self.combo(box, _t("Position"), [("bottom", _t("En bas de l’écran")), ("top", _t("En haut de l’écran")), ("left", _t("À gauche de l’écran")),
                                         ("right", _t("À droite de l’écran"))],
                   taskbar["POSITION"], lambda value: self.tool(["winlux-personalize", "taskbar-position", value]),
                   _t("Barre verticale : toujours classique. « Centré » place ses boutons au milieu de la hauteur, « À gauche » en haut.") if vertical else None)
        sizes = [("32", _t("Petite")), ("40", _t("Moyenne")), ("48", _t("Grande")), ("56", _t("Très grande"))]
        # Barre verticale : largeur fixe (76 px), la taille choisie va aux icônes.
        size = prefs.get("panel-size", "40")
        self.combo(box, _t("Taille"), sizes, size, lambda value: self.tool(["winlux-personalize", "panel-size", value]))
        style_hint = {"floating": _t("Flottante : la barre prend la largeur de ses boutons, coins arrondis, au centre ou à gauche selon l’alignement."),
                      "statusbar": _t("En haut : l’heure, l’état et les notifications ; en bas : Démarrer, la recherche et les fenêtres.")}
        self.combo(box, _t("Style"), [("classic", _t("Classique, sur toute la largeur")), ("floating", _t("Flottante, au plus juste")),
                                      ("statusbar", _t("Barre d’état en haut, dock en bas"))],
                   taskbar["STYLE"], lambda value: self.tool(["winlux-personalize", "taskbar-style", value]),
                   style_hint.get(taskbar["STYLE"]))
        self.switch(box, _t("Masquer automatiquement la barre des tâches"), taskbar["AUTOHIDE"] == "on",
                    lambda on: self.tool(["winlux-personalize", "taskbar-autohide", "on" if on else "off"]),
                    _t("Elle revient quand le pointeur touche le bord de l’écran."))
        self.switch(box, _t("Afficher le nom des fenêtres"), taskbar["LABELS"] == "on",
                    lambda on: self.tool(["winlux-personalize", "taskbar-labels", "on" if on else "off"]),
                    _t("Le titre de chaque fenêtre ouverte à côté de son icône."))
        self.combo(box, _t("Alignement"), [("center", _t("Centré")), ("left", _t("À gauche"))],
                   self.status.get("align") or "center", lambda value: self.execute("align-" + value))
        self.combo(box, _t("Recherche"), [("box", _t("Zone de recherche")), ("icon", _t("Icône seule")), ("hidden", _t("Masquée"))],
                   taskbar["SEARCH"], lambda value: self.tool(["winlux-personalize", "search", value]),
                   _t("Windows + S ouvre toujours la recherche, même masquée."))
        self.row(box, _t("Icône du menu Démarrer"), self.browse_button(
            _t("Choisir une image…"), images, lambda path: self.tool(["winlux-personalize", "start-icon", path])))
        self.actions(box, [(_t("Icône Winlux"), lambda: self.tool(["winlux-personalize", "start-icon", "default"])),
                           (_t("Rétablir l’apparence par défaut"), lambda: self.tool(["winlux-personalize", "reset", "default"]))])
        self.tray_icon_settings()
        self.start_menu_settings()
        self.theme_files()
        if have("winlux-widgets"):
            self.widget_settings()
        self.section(_t("Icônes du bureau"))
        box = self.card()
        # Icônes du bureau : Windows 11 démarre avec la Corbeille seule.
        for key, title in DESKTOP_ICONS:
            self.switch(box, _t(title), desktop_icon_shown(key),
                        lambda on, k=key: desktop_icon_set(k, on))
        self.actions(box, [(_t("Explorateur"), lambda: self.execute("desktop-icon-explorer")),
                           (_t("Documents"), lambda: self.execute("desktop-icon-documents"))])
        self.hint(_t("Les raccourcis ajoutés se retirent d’un clic droit. Un clic droit sur une application du menu Démarrer crée aussi son raccourci."), box)
        # Les icônes restent sur une grille : seul le rangement automatique
        # est proposé (bureau de Winlux, #799).
        arrange = ["winlux-desktop-shell", "--arrange"] if have("winlux-desktop-shell") else None
        if arrange:
            self.actions(box, [(_t("Réorganiser les icônes"), lambda: self.spawn(arrange))])

    def tray_icon_settings(self):
        """Icônes cachées derrière la flèche, à côté du réseau : une par
        programme, comme « Autres icônes de la barre d’état système » de
        Windows 11. winlux-tray overflow lit et écrit la liste du greffon
        systray d'XFCE, appliquée en direct."""
        if not have("winlux-tray"):
            return
        try:
            listing = subprocess.run(["winlux-tray", "overflow", "list"], capture_output=True, text=True, timeout=5).stdout
            items = json.loads(listing or "[]")
        except (OSError, subprocess.SubprocessError, ValueError):
            items = []
        self.section(_t("Autres icônes de la barre d’état système"))
        box = self.card()
        if not items:
            self.hint(_t("Aucune pour l’instant : chaque programme qui affiche une icône près de l’heure apparaît ici."), box)
            return
        for item in items:
            name = str(item.get("name", ""))
            self.switch(box, name[:1].upper() + name[1:], not item.get("hidden"),
                        lambda on, n=name: self.tool(["winlux-tray", "overflow", "show" if on else "hide", n], refresh=False))
        self.hint(_t("Désactivée, l’icône se range derrière la flèche, à côté du réseau. Un clic sur la flèche la montre."), box)

    def start_menu_settings(self):
        """Menu Démarrer (#685) : volet « Pour vous » et historique local.
        Réglage propre au compte, dans ~/.config/winlux/start.json, relu par le
        menu à chaque ouverture ; proposé ici seulement, pas à l'installation."""
        self.section(_t("Menu Démarrer"))
        box = self.card()
        self.switch(box, _t("Afficher le volet « Pour vous »"), start_menu_state().get("for_you", True) is not False,
                    lambda on: update_start_menu_state(for_you=bool(on)),
                    _t("Fichiers récents, applications habituelles à cette heure et petites choses à faire, calculés sur ce PC sans rien envoyer. Coupé, le menu n’a plus qu’un volet."))
        self.actions(box, [(_t("Effacer l’historique d’utilisation"), lambda: update_start_menu_state(usage=[], recent=[], dismissed=[]))])

    def animated_wallpaper(self, box):
        """Fond « Winlux Aurore » animé (#3079) : étoiles qui scintillent et
        étoile filante, coupés dès que le fond est caché. Désactivé par défaut."""
        if not have("winlux-fond-anime"):
            return
        answer = run(["winlux-fond-anime", "status"])
        state = keyvals(answer.stdout) if answer else {}
        on = state.get("enabled") == "on"
        hint = _t("Les étoiles de Winlux Aurore scintillent et une étoile filante passe de temps en temps. "
                  "L’animation s’arrête d’elle-même en plein écran, fenêtre agrandie, écran éteint ou batterie faible. Elle coûte environ 2 % d’un cœur du processeur tant que le fond est visible, rien quand il est caché.")
        if on and state.get("reason") == "autre-fond":
            hint = _t("Choisissez le fond Winlux Aurore pour voir l’animation.")
        elif on and state.get("reason") == "sans-compositeur":
            hint = _t("Indisponible sans les effets visuels du bureau.")
        self.switch(box, _t("Animer le fond Winlux Aurore"), on,
                    lambda value: self.tool(["winlux-fond-anime", "enable" if value else "disable"]), hint)

    def wallpaper_modes(self, box, tool, moods):
        """Image, couleur unie (#1293), diaporama ou fond selon l'heure
        (winlux-ambiance, #281 ; ces deux-là seulement s'il est installé)."""
        solid = wallpaper_solid_color()
        mode = moods.get("wallpaper", "fixed")
        if solid and mode == "fixed": mode = "color"
        reopen = lambda: self.select(self.nav, None)
        items = [("fixed", _t("Image")), ("color", _t("Couleur unie"))]
        if tool:
            items += [("slideshow", _t("Diaporama")), ("daynight", _t("Winlux Aube le jour, Winlux Nuit le soir"))]

        def choose(value):
            color = ["winlux-personalize", "wallpaper-color", (solid or BACKGROUND_COLORS[0]) if value == "color" else "none"]
            ambiance = "fixed" if value in ("fixed", "color") else value
            if tool and moods.get("wallpaper", "fixed") != ambiance:
                # La couleur s'efface avant le diaporama, et ne se pose qu'une
                # fois le diaporama arrêté.
                if value == "color":
                    self.tool(tool + ["set", "WALLPAPER", ambiance], refresh=False, after=lambda: self.tool(color, refresh=False, after=reopen))
                else:
                    self.tool(color, refresh=False, after=lambda: self.tool(tool + ["set", "WALLPAPER", ambiance], refresh=False, after=reopen))
            else:
                self.tool(color, refresh=False, after=reopen)
        self.combo(box, _t("Personnaliser l’arrière-plan"), items, mode, choose)
        if mode == "color":
            self.solid_colors(box, solid or BACKGROUND_COLORS[0], reopen)
            return
        if mode != "slideshow": return
        folder = moods.get("slide_folder") or ""
        chooser = Gtk.Button(label=_t("Parcourir…"))

        def pick(*_):
            dialog = Gtk.FileChooserNative.new(_t("Choisir un dossier"), self, Gtk.FileChooserAction.SELECT_FOLDER, None, None)
            # #1274 : sans dossier choisi, la boîte s'ouvrait sur « Récents »,
            # une liste vide où « Ouvrir » reste grisé : le dossier Images du
            # compte, là où sont les photos, à défaut le dossier personnel.
            start = folder or GLib.get_user_special_dir(GLib.UserDirectory.DIRECTORY_PICTURES) or str(Path.home())
            if not Path(start).is_dir(): start = str(Path.home())
            dialog.set_current_folder(start)
            if dialog.run() == Gtk.ResponseType.ACCEPT and dialog.get_filename():
                self.tool(tool + ["set", "SLIDE_FOLDER", dialog.get_filename()], refresh=False, after=reopen)
            dialog.destroy()
        chooser.connect("clicked", pick)
        self.row(box, _t("Dossier des images"), chooser, folder or _t("Aucun dossier choisi."))
        self.combo(box, _t("Changer d’image toutes les"),
                   [("10", _t("10 secondes")), ("20", _t("20 secondes")), ("30", _t("30 secondes")),
                    ("60", _t("1 minute")), ("600", _t("10 minutes")), ("1800", _t("30 minutes")),
                    ("3600", _t("1 heure")), ("21600", _t("6 heures")), ("86400", _t("1 jour"))],
                   moods.get("slide_seconds", "1800"),
                   lambda value: self.tool(tool + ["set", "SLIDE_SECONDS", value], refresh=False))
        self.switch(box, _t("Ordre aléatoire"), moods.get("slide_shuffle") == "on",
                    lambda on: self.tool(tool + ["set", "SLIDE_SHUFFLE", "on" if on else "off"], refresh=False))
        self.actions(box, [(_t("Image suivante"), lambda: self.tool(tool + ["next"], refresh=False), bool(folder))])

    def wallpaper_menu(self, widget, screens, path, fixed_then, event):
        """Menu d'une vignette de fond : tous les écrans, ou un seul (#1297)."""
        menu = Gtk.Menu()
        choices = [(_t("Définir pour tous les écrans"), ["winlux-personalize", "wallpaper", str(path)])]
        choices += [(_t("Définir pour l’écran {n}").format(n=n) + f" ({name})",
                     ["winlux-personalize", "wallpaper-output", name, str(path)]) for n, name in enumerate(screens, 1)]
        for label, args in choices:
            item = Gtk.MenuItem(label=label)
            item.connect("activate", lambda *_, a=args: fixed_then(a))
            menu.append(item)
        menu.show_all()
        menu.attach_to_widget(widget, None)
        if event is not None: menu.popup_at_pointer(event)
        else: menu.popup_at_widget(widget, Gdk.Gravity.SOUTH_WEST, Gdk.Gravity.NORTH_WEST, None)
        return True

    def solid_colors(self, box, solid, reopen):
        """Rangée de couleurs unies du fond et couleur personnalisée (#1293)."""
        palette = Gtk.Box(spacing=8)
        for color in BACKGROUND_COLORS:
            swatch = Gtk.Button(label="✓" if solid == color else " ")
            swatch.set_size_request(36, 30)
            swatch.set_tooltip_text(color.upper())
            swatch.get_accessible().set_name(_t("Couleur unie") + " " + color.upper())
            if solid == color: swatch.get_style_context().add_class("chosen")
            provider = Gtk.CssProvider()
            provider.load_from_data(f"button, button label {{ background: {color}; color: {text_on(color)}; font-weight: bold; "
                                    f"border-color: {color}; }}".encode())
            swatch.get_style_context().add_provider(provider, Gtk.STYLE_PROVIDER_PRIORITY_USER + 2)
            swatch.connect("clicked", lambda *_, c=color: self.tool(["winlux-personalize", "wallpaper-color", c], refresh=False, after=reopen))
            palette.pack_start(swatch, False, False, 0)
        custom = Gtk.ColorButton(title=_t("Personnalisée…"))
        current = Gdk.RGBA()
        if not current.parse(solid): current.parse(BACKGROUND_COLORS[0])
        custom.set_rgba(current)
        custom.set_use_alpha(False)
        custom.set_tooltip_text(_t("Personnalisée…"))
        custom.get_accessible().set_name(_t("Personnalisée…"))
        if solid not in BACKGROUND_COLORS: custom.get_style_context().add_class("chosen")
        custom.connect("color-set", lambda w: self.tool(["winlux-personalize", "wallpaper-color", "#%02x%02x%02x" % tuple(
            round(v * 255) for v in (w.get_rgba().red, w.get_rgba().green, w.get_rgba().blue))], refresh=False, after=reopen))
        palette.pack_start(custom, False, False, 0)
        self.row(box, _t("Couleur unie"), palette)

    def theme_files(self):
        """Thème complet (fond, couleur, barre, sons) en un fichier .wlxtheme (#281)."""
        self.section(_t("Thèmes"), _t("Enregistrez votre fond, votre couleur d’accentuation, la taille de la barre et les sons en un fichier à partager."))
        box = self.card()
        themes = Gtk.FileFilter()
        themes.set_name(_t("Thèmes Winlux"))
        themes.add_pattern("*.wlxtheme")

        def save():
            dialog = Gtk.FileChooserNative.new(_t("Enregistrer le thème"), self, Gtk.FileChooserAction.SAVE, None, None)
            dialog.add_filter(themes)
            dialog.set_do_overwrite_confirmation(True)
            dialog.set_current_name(_t("Mon thème") + ".wlxtheme")
            if dialog.run() == Gtk.ResponseType.ACCEPT and dialog.get_filename():
                target = dialog.get_filename()
                if not target.endswith(".wlxtheme"): target += ".wlxtheme"
                self.tool(["winlux-personalize", "export", target], refresh=False)
            dialog.destroy()

        def load():
            dialog = Gtk.FileChooserNative.new(_t("Appliquer un thème"), self, Gtk.FileChooserAction.OPEN, None, None)
            dialog.add_filter(themes)
            if dialog.run() == Gtk.ResponseType.ACCEPT and dialog.get_filename():
                chosen = dialog.get_filename()
                tool = ambiance_tool()
                apply = lambda: self.tool(["winlux-personalize", "import", chosen])
                if tool:
                    self.tool(tool + ["set", "THEME_AUTO", "off"], refresh=False,
                              after=lambda: self.tool(tool + ["set", "WALLPAPER", "fixed"], refresh=False, after=apply))
                else:
                    apply()
            dialog.destroy()
        self.actions(box, [(_t("Enregistrer le thème…"), save), (_t("Appliquer un thème…"), load)])

    def widget_settings(self):
        """Volet Win+W (winlux-widgets) : bouton de la barre, météo, photos."""
        try:
            answer = run(["winlux-widgets", "status"])
            prefs = json.loads(answer.stdout if answer else "{}")
        except ValueError:
            prefs = {}
        self.section(_t("Widgets"), _t("Windows + W ouvre le volet : météo, agenda, état du PC, pense-bête, photos et minuteur."))
        box = self.card()
        self.switch(box, _t("Bouton Widgets dans la barre des tâches"), prefs.get("button"),
                    lambda on: self.tool(["winlux-widgets", "set", "button", "on" if on else "off"], refresh=False),
                    _t("Affiche la météo ; un clic ouvre les widgets."))
        self.switch(box, _t("Météo en ligne"), prefs.get("weather"),
                    lambda on: self.tool(["winlux-widgets", "set", "weather", "on" if on else "off"], refresh=False),
                    _t("Désactivée par défaut. Activée, le service wttr.in reçoit votre adresse IP et le lieu."))
        place = Gtk.Box(spacing=6)
        entry = Gtk.Entry(text=prefs.get("location", ""), placeholder_text=_t("Automatique"), width_chars=20)
        entry.get_accessible().set_name(_t("Lieu de la météo"))
        apply = Gtk.Button(label=_t("Appliquer"))
        save = lambda *_: self.tool(["winlux-widgets", "set", "location", entry.get_text().strip()], refresh=False)
        entry.connect("activate", save)
        apply.connect("clicked", save)
        place.pack_start(entry, False, False, 0)
        place.pack_start(apply, False, False, 0)
        self.row(box, _t("Lieu de la météo"), place, _t("Vide : d’après la connexion Internet. Données de wttr.in."))
        self.combo(box, _t("Unité de température"), [("c", _t("Celsius (°C)")), ("f", _t("Fahrenheit (°F)"))],
                   prefs.get("units", "c"), lambda value: self.tool(["winlux-widgets", "set", "units", value], refresh=False))
        folder = Gtk.Button(label=_t("Choisir un dossier…"))

        def pick(*_):
            dialog = Gtk.FileChooserNative.new(_t("Dossier des photos"), self, Gtk.FileChooserAction.SELECT_FOLDER, None, None)
            if dialog.run() == Gtk.ResponseType.ACCEPT and dialog.get_filename():
                self.tool(["winlux-widgets", "set", "photos", dialog.get_filename()])
            dialog.destroy()
        folder.connect("clicked", pick)
        self.row(box, _t("Dossier des photos"), folder, prefs.get("photos") or _t("Images du compte"))
        self.actions(box, [(_t("Ouvrir les widgets"), lambda: self.spawn(["winlux-widgets"])),
                           (_t("Rétablir les widgets par défaut"), lambda: self.tool(["winlux-widgets", "reset"], refresh=False))])

    # ── Lecteurs réseau ──

    def page_netdrives(self):
        status = drives_status(refresh=True)
        self.section(_t("Lecteurs connectés"))
        box = self.card()
        letters = status.get("drives", "")
        if not letters: self.hint(_t("Aucun lecteur réseau pour l’instant."), box)
        for letter in letters:
            fields = status.get(f"drive.{letter}", "").split("|")
            if len(fields) < 10: continue
            label, protocol, host, state, free = fields[0], fields[1], fields[2], fields[9], fields[10] if len(fields) > 10 else ""
            text = f"{letter}:  {label or host} · {PROTOCOLS.get(protocol, protocol)} · {_t(DRIVE_STATES.get(state, 'Hors ligne'))}"
            if free: text += " · " + _t("Libre : {free}").format(free=free)
            line = Gtk.Box(spacing=8)
            line.pack_start(Gtk.Label(label=text, xalign=0, ellipsize=3), True, True, 0)
            for title, verb in ((("Déconnecter", "disconnect") if state == "ok" else ("Connecter", "connect")), ("Supprimer", "remove")):
                button = Gtk.Button(label=_t(title))
                button.connect("clicked", lambda *_, v=verb, l=letter: self.drive_command(v, l))
                line.pack_start(button, False, False, 0)
            box.pack_start(line, False, False, 0)
        if status.get("message") and status.get("result"):
            self.hint(status["message"], box)
        self.section(_t("Connecter un lecteur réseau"), _t("Le mot de passe est chiffré et ne quitte jamais cet ordinateur."))
        box = self.card()
        offered = [p for p in status.get("protocols", "").split(",") if p in PROTOCOLS]
        self.drive_form = {}
        self.drive_form["protocol"] = self.combo(box, _t("Type de connexion"), [(p, PROTOCOLS[p]) for p in offered],
                                                 offered[0] if offered else None, lambda _: None)
        grid = Gtk.Grid(column_spacing=12, row_spacing=8)
        for index, (key, title, secret) in enumerate((("host", "Serveur", False), ("port", "Port (facultatif)", False),
                                                     ("user", "Nom d’utilisateur", False), ("password", "Mot de passe", True),
                                                     ("path", "Dossier distant", False), ("name", "Nom affiché", False))):
            grid.attach(Gtk.Label(label=_t(title), xalign=0), (index % 2) * 2, index // 2, 1, 1)
            entry = Gtk.Entry(hexpand=True, visibility=not secret)
            if secret: entry.set_input_purpose(Gtk.InputPurpose.PASSWORD)
            grid.attach(entry, (index % 2) * 2 + 1, index // 2, 1, 1)
            self.drive_form[key] = entry
        box.pack_start(grid, False, False, 0)
        used = set(letters)
        free_letters = [chr(c) for c in range(ord("Y"), ord("D") - 1, -1) if chr(c) not in used]
        self.drive_form["letter"] = self.combo(box, _t("Lettre"), [(l, l + ":") for l in free_letters],
                                               status.get("next_letter") or (free_letters[0] if free_letters else None), lambda _: None)
        auto = Gtk.CheckButton(label=_t("Se reconnecter à l’ouverture de session"), active=True)
        remember = Gtk.CheckButton(label=_t("Mémoriser le mot de passe"), active=True)
        box.pack_start(auto, False, False, 0)
        box.pack_start(remember, False, False, 0)
        self.drive_form["auto"], self.drive_form["remember"] = auto, remember
        self.actions(box, [(_t("Tester"), lambda: self.drive_submit("test")), (_t("Connecter"), lambda: self.drive_submit("add"))])

    def drive_submit(self, action):
        form = self.drive_form
        if not form["host"].get_text().strip():
            self.show_error(_t("L’opération a échoué"), _t("Indiquez l’adresse du serveur."))
            return
        values = {"letter": form["letter"].get_active_id() or "", "protocol": form["protocol"].get_active_id() or ""}
        for key in ("host", "port", "user", "password", "path", "name"):
            values[key] = form[key].get_text().replace("\n", " ").strip()
        values["auto"] = "1" if form["auto"].get_active() else "0"
        values["remember"] = "1" if form["remember"].get_active() else "0"
        request = drives_dir() / "netdrive-request"
        try:
            fd = os.open(request, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
            with os.fdopen(fd, "w", encoding="cp1252", errors="replace") as stream:
                stream.write("".join(f"{key}={value}\n" for key, value in values.items()))
        except OSError as error:
            self.show_error(_t("L’opération a échoué"), str(error))
            return
        form["password"].set_text("")
        self.tool(drives_tool() + [action])

    def drive_command(self, verb, letter):
        if verb == "remove" and not self.confirm(_t("Supprimer le lecteur {letter}: ?").format(letter=letter)): return
        self.tool(drives_tool() + [verb, letter])

    # ── Mise à jour application (APT, page 17) ──

    def page_sysupdate(self):
        status = self.status
        self.hint(_t("Les mises à jour de Winlux lui-même sont dans « Mise à jour OS »."))
        self.section(_t("Logiciels et pilotes Linux"))
        box = self.card()
        busy = status.get("sysupdate_busy") == "1"
        try: count = int(status.get("sysupdate_count", "0"))
        except ValueError: count = 0
        last = status.get("sysupdate_last", "jamais")
        title = _t("Aucune recherche pour l’instant.") if last == "jamais" and not count else _t("Votre système est à jour.")
        self.row(box, title if not count else updates_available_text(count),
                 None, _t("Dernière recherche : {date}").format(date=_t(last) if last == "jamais" else last))
        packages = read(RUN / "sysupdates.txt").strip().splitlines()
        if count and packages:
            # #1324 : une phrase lisible ; la liste brute d'apt reste repliée.
            self.hint(_t("Programmes et bibliothèques du système, installés ensemble par « Tout installer »."), box)
            details = Gtk.Expander(label=_t("Voir les paquets ({count})").format(count=len(packages)))
            lines = [package_update_line(line) for line in packages[:40]]
            listing = Gtk.Label(label="\n".join(lines) + ("\n…" if len(packages) > 40 else ""), xalign=0, selectable=True)
            details.add(listing)
            box.pack_start(details, False, False, 0)
        if busy: self.hint(_t("Recherche ou installation en cours…"), box)
        self.actions(box, [(_t("Rechercher des mises à jour"), lambda: self.execute("sysupdate-check"), not busy)]
                     + ([(_t("Tout installer"), lambda: self.execute("sysupdate-apply"), not busy)] if count else []))
        self.section(_t("Installation des mises à jour"))
        box = self.card()
        mode = status.get("sysupdate_mode", "manual")
        self.combo(box, _t("Installation des mises à jour"), [("auto", _t("Automatique")), ("manual", _t("Manuelle (je choisis quand)")),
                                                             ("scheduled", _t("Planifiée"))], mode,
                   lambda value: value != mode and self.execute("sysupdate-mode-" + value))
        if mode == "scheduled":
            hour, day = status.get("sysupdate_hour", "3"), status.get("sysupdate_day", "daily")
            when = (_t("Chaque jour à {hour} h").format(hour=hour) if day not in DAYS
                    else _t("Chaque {day} à {hour} h").format(day=_t(DAYS[day]), hour=hour))
            self.row(box, when, None)
            self.actions(box, [(_t("Heure −"), lambda: self.execute("sysupdate-hour-down")),
                               (_t("Heure +"), lambda: self.execute("sysupdate-hour-up")),
                               (_t("Changer de jour"), lambda: self.execute("sysupdate-day-next"))])
        log = read(run_file("sysupdate.log")).strip()
        if log:
            self.section(_t("Journal"))
            self.body.pack_start(Gtk.Label(label=log[-4000:], xalign=0, wrap=True, selectable=True), False, False, 0)

    # ── Son avancé ──

    def page_sound(self):
        sinks, sources = audio_devices()
        if not sinks and not sources:
            self.section(_t("Sortie"))
            box = self.card()
            self.hint(_t("Aucun haut-parleur, casque ni micro n’est reconnu sur ce PC. Si l’ordinateur en a, "
                         "son pilote ou son micrologiciel audio manque : la page Matériel et pilotes l’installe."), box)
            self.actions(box, [(_t("Matériel et pilotes"), lambda: self.open_page(PAGE_HARDWARE))])
            self.watch_audio_cards()
        for kind, title, devices, default in (("sink", "Sortie", sinks, pactl_default("sink")),
                                              ("source", "Entrée", sources, pactl_default("source"))):
            if not devices: continue
            self.section(_t(title))
            box = self.card()
            items = list(zip((d.get("name", "") for d in devices), distinct_labels(devices)))
            self.combo(box, _t("Haut-parleurs ou casque") if kind == "sink" else _t("Micro"), items, default,
                       lambda name, k=kind: run(["pactl", f"set-default-{k}", name]) and self.audio_refresh())
            device = next((d for d in devices if d.get("name") == default), devices[0])
            self.volume_row(box, _t("Volume"), volume_percent(device),
                            lambda v, k=kind: run(["pactl", f"set-{k}-volume", f"@DEFAULT_{k.upper()}@", f"{v}%"]))
            self.switch(box, _t("Muet"), device.get("mute"),
                        lambda on, k=kind: run(["pactl", f"set-{k}-mute", f"@DEFAULT_{k.upper()}@", "1" if on else "0"]))
        self.section(_t("Mélangeur de volume"))
        box = self.card()
        streams = pactl_list("sink-inputs")
        if not streams: self.hint(_t("Aucune application ne joue de son pour l’instant."), box)
        for stream in streams:
            props = stream.get("properties") or {}
            name = props.get("application.name") or props.get("application.process.binary") or props.get("media.name") or "?"
            self.volume_row(box, name, volume_percent(stream),
                            lambda v, i=stream.get("index"): run(["pactl", "set-sink-input-volume", str(i), f"{v}%"]))
        self.section_startup_sound()

    def section_startup_sound(self):
        """Son « Éveil » à l’ouverture de session (#605), activé par défaut."""
        tool = startup_sound_tool()
        result = run(tool + ["status"]) if tool else None
        state = keyvals(result.stdout) if result else {}
        sounds = [name for name in state.get("sounds", "").split(",") if name]
        if not sounds: return
        choice = {"sound": state.get("sound") if state.get("sound") in sounds else sounds[0],
                  "on": state.get("enabled") == "1"}

        def save(**changes):
            choice.update(changes)
            run(tool + ["set", "on" if choice["on"] else "off", choice["sound"]])
        self.section(_t("Son de démarrage"))
        box = self.card()
        self.switch(box, _t("Jouer un son à l’ouverture de session"), choice["on"], lambda on: save(on=on),
                    _t("Un son court et doux, une fois par session."))
        if len(sounds) > 1:
            self.combo(box, _t("Son"), [(name, STARTUP_SOUND_NAMES.get(name, name)) for name in sounds],
                       choice["sound"], lambda name: save(sound=name))
        self.actions(box, [(_t("Écouter"), lambda: self.spawn(tool + ["preview", choice["sound"]]))])

    def volume_row(self, parent, title, value, changed):
        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 1)
        scale.set_value(min(100, value))
        scale.set_size_request(260, -1)
        scale.set_value_pos(Gtk.PositionType.RIGHT)
        pending = {}

        def apply():
            pending.pop("id", None)
            changed(round(scale.get_value()))
            return False

        def moved(_):
            if "id" not in pending: pending["id"] = GLib.timeout_add(120, apply)
        scale.connect("value-changed", moved)
        self.row(parent, title, scale)

    def audio_refresh(self):
        GLib.idle_add(self.extra_refresh)
        return True

    def watch_audio_cards(self):
        """Carte reconnue plus tard (pilote installé, casque USB branché) : la
        page se met à jour seule, sans redémarrer."""
        if getattr(self, "_audio_watch", None): return

        def check():
            if self.page != PAGE_SOUND:
                self._audio_watch = None
                return False
            sinks, sources = audio_devices()
            if sinks or sources:
                self._audio_watch = None
                self.extra_refresh()
                return False
            return True
        self._audio_watch = GLib.timeout_add_seconds(3, check)

    # ── Gestionnaire de fichiers ──

    def page_files(self):
        self.section(_t("Explorateur de fichiers"), _t("S’applique aux prochaines fenêtres de l’Explorateur et aux programmes Windows."))
        box = self.card()
        hidden = reg_dword(EXPLORER_ADVANCED, "Hidden")
        hide_ext = reg_dword(EXPLORER_ADVANCED, "HideFileExt")
        self.switch(box, _t("Afficher les fichiers et dossiers cachés"), hidden == 1,
                    lambda on: self.reg_change(EXPLORER_ADVANCED, "Hidden", 1 if on else 2))
        self.switch(box, _t("Afficher les extensions des noms de fichiers"), hide_ext != 1,
                    lambda on: self.reg_change(EXPLORER_ADVANCED, "HideFileExt", 0 if on else 1))
        view = reg_dword(EXPLORER_WINLUX, "DefaultView")
        self.combo(box, _t("Affichage par défaut"), [(i, _t(v)) for i, v in enumerate(VIEWS)], 5 if view is None else view,
                   lambda value: self.reg_change(EXPLORER_WINLUX, "DefaultView", int(value)))
        self.actions(box, [(_t("Ouvrir l’Explorateur"), lambda: self.spawn(["winlux-shell-app", "explorer"]))])

    def reg_change(self, key, name, value):
        if not reg_set_dword(key, name, value):
            self.show_error(_t("L’opération a échoué"), f"{key}\\{name}")

    # ── Localisation ──

    def page_locale(self):
        status = self.status
        box = self.card()
        self.combo(box, _t("Langue de l’interface"), LANGUAGES, status.get("lang") or "fr",
                   lambda value: self.execute("lang-" + value), _t("La langue s’applique à tout le bureau à la prochaine ouverture de session."))
        self.combo(box, _t("Disposition du clavier"), [(k, _t(v)) for k, v in LAYOUTS], status.get("layout") or "fr",
                   lambda value: self.execute("keyboard-" + value))
        try:
            import zoneinfo
            zones = sorted(z for z in zoneinfo.available_timezones() if "/" in z and not z.startswith(("Etc/", "SystemV/", "posix/", "right/")))
        except Exception:
            zones = []
        current = status.get("timezone", "")
        if zones:
            zone = Gtk.ComboBoxText.new_with_entry()
            for name in zones: zone.append(name, name)
            zone.set_active_id(current) if current in zones else zone.get_child().set_text(current)
            completion = Gtk.EntryCompletion()
            model = Gtk.ListStore(str)
            for name in zones: model.append([name])
            completion.set_model(model)
            completion.set_text_column(0)
            completion.set_match_func(lambda c, key, it, m: key.casefold() in m[it][0].casefold(), model)
            zone.get_child().set_completion(completion)
            line = Gtk.Box(spacing=8)
            line.pack_start(zone, False, False, 0)
            apply = Gtk.Button(label=_t("Appliquer"))
            apply.set_name("timezone-apply")
            apply.connect("clicked", lambda *_: zone.get_child().get_text().strip() in zones
                          and zone.get_child().get_text().strip() != current
                          and self.execute("tz-" + zone.get_child().get_text().strip()))
            line.pack_start(apply, False, False, 0)
            # Un nom tapé qui n'est pas un fuseau connu est signalé, et « Appliquer »
            # reste grisé : rien n'était dit avant (#2249).
            unknown = Gtk.Label(xalign=0)
            unknown.set_name("timezone-unknown")
            unknown.set_no_show_all(True)

            def zone_typed(*_):
                text = zone.get_child().get_text().strip()
                apply.set_sensitive(text in zones and text != current)
                unknown.set_text("" if not text or text in zones else _t("Fuseau horaire inconnu : choisissez-le dans la liste."))
                unknown.set_visible(bool(unknown.get_text()))
            zone.get_child().connect("changed", zone_typed)
            zone_typed()
            column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
            column.pack_start(line, False, False, 0)
            column.pack_start(unknown, False, False, 0)
            self.row(box, _t("Fuseau horaire"), column)
        # Heure réglée automatiquement : une date fausse fait refuser tous les sites sécurisés.
        # Sa section « Date et heure » donne la date du système : pas une seconde
        # fois ici dans un autre format (#817).
        module = certificates_page()
        if module is not None:
            self.time_switch = module.time_section(self)
        else:
            now = GLib.DateTime.new_now_local().format("%x %X")
            self.hint(_t("Date et heure actuelles : {now}").format(now=now), box)

    # ── Accessibilité ──

    def page_accessibility(self):
        values = a11y_read()
        self.hint(_t("Le contraste et le pointeur s’appliquent aussi aux programmes Windows."))
        self.section(_t("Vision"))
        box = self.card()
        self.combo(box, _t("Thème de contraste"), [(i, _t(n)) for i, n in enumerate(CONTRASTS)], values.get("contrast", 0),
                   lambda value: self.set_contrast(int(value)))
        self.combo(box, _t("Taille du pointeur"), [(i + 1, f"{size} px") for i, size in enumerate(POINTER_SIZES)],
                   values.get("pointer_size", 1), lambda value: self.set_pointer(int(value)))
        self.switch(box, _t("Effets d’animation"), values.get("animations", 1) == 1, self.set_animations)
        self.section(_t("Interaction"))
        box = self.card()
        self.switch(box, _t("Touches rémanentes"), values.get("sticky", 0) == 1,
                    lambda on: (a11y_write(sticky=on), run(["winlux-xsettings", "keys"], timeout=10)),
                    _t("Appuyez sur Ctrl, Maj ou Alt l’une après l’autre au lieu de les maintenir."))
        self.switch(box, _t("Touches filtres"), values.get("filter", 0) == 1, self.set_filter_keys,
                    _t("Ignore les frappes trop brèves ou répétées."))
        if have("orca"):
            running = run(["pgrep", "-x", "orca"], timeout=2) is not None
            self.switch(box, _t("Narrateur (Orca)"), running,
                        lambda on: self.spawn(["orca", "--replace"]) if on else run(["pkill", "-x", "orca"]),
                        _t("Lit à voix haute ce qui est à l’écran."))
        self.sections_speech()

    def sections_speech(self):
        """Dictée vocale (Windows + H) et sous-titres en direct (#662), sur ce PC seulement."""
        tool = speech_tool()
        if tool is None: return
        result = run(tool + ["status"], timeout=10)
        state = keyvals(result.stdout) if result else {}
        mic, output = state.get("mic") == "1", state.get("output") == "1"
        # Ni micro ni sortie audio lisible : rien à proposer (détection réelle).
        if not mic and not output: return
        self.section(_t("Voix"), _t("La reconnaissance vocale tourne entièrement sur ce PC : aucun son n’est envoyé en ligne."))
        box = self.card()
        sizes = {key: state.get("size_" + key, "?") for key in ("base", "small")}
        models = [("base", _t("Standard (environ {size} Mo)").format(size=sizes["base"])),
                  ("small", _t("Précise, plus lente (environ {size} Mo)").format(size=sizes["small"]))]
        installed = state.get("engine") == "1" and state.get("model", "none") != "none"
        if installed:
            current = state.get("model")
            self.row(box, _t("Reconnaissance vocale installée"), None, dict(models).get(current))
            other = "small" if current == "base" else "base"
            self.actions(box, [(_t("Retirer"), lambda: self.tool(tool + ["remove"])),
                               (_t("Passer au modèle précis") if other == "small" else _t("Passer au modèle standard"),
                                lambda: self.tool(tool + ["install", other]))])
        else:
            choice = {"model": "base"}
            self.combo(box, _t("Modèle de reconnaissance vocale"), models, "base", lambda value: choice.update(model=value),
                       _t("Modèle Whisper libre, téléchargé une fois, empreinte vérifiée. Français, anglais, allemand, espagnol et d’autres langues."))
            self.actions(box, [(_t("Télécharger"), lambda: self.tool(tool + ["install", choice["model"]]))])
        languages = [("auto", _t("Détection automatique")), ("fr", "Français"), ("en", "English"), ("de", "Deutsch"), ("es", "Español")]
        if mic:
            box = self.card()
            self.row(box, _t("Dictée vocale"), None,
                     _t("Windows + H dans une zone de texte : ce que vous dites y est tapé, ponctuation comprise. « À la ligne » passe à la ligne."))
            self.combo(box, _t("Langue de la dictée"), languages, state.get("dictation_language", "fr"),
                       lambda value: self.tool(tool + ["set", "dictation_language", value], refresh=False))
            self.actions(box, [(_t("Essayer la dictée"), lambda: self.spawn(tool + ["dictate"]), installed)])
        if output:
            box = self.card()
            self._captions_syncing = False
            captions = self.switch(box, _t("Sous-titres en direct"), state.get("captions") == "on",
                                   lambda on: self._captions_syncing or self.spawn(tool + ["captions", "start" if on else "stop"]),
                                   _t("Windows + Ctrl + L : une bande affiche le texte de ce qui sort des haut-parleurs."))
            self.watch_captions(captions)
            self.combo(box, _t("Langue des sous-titres"), languages, state.get("captions_language", "auto"),
                       lambda value: self.tool(tool + ["set", "captions_language", value], refresh=False))
            self.combo(box, _t("Position"), [("bottom", _t("En bas de l’écran")), ("top", _t("En haut de l’écran"))],
                       state.get("captions_position", "bottom"),
                       lambda value: self.tool(tool + ["set", "captions_position", value], refresh=False))
            if mic:
                self.combo(box, _t("Son sous-titré"), [("output", _t("Son du PC")), ("both", _t("Son du PC et micro"))],
                           state.get("captions_source", "output"),
                           lambda value: self.tool(tool + ["set", "captions_source", value], refresh=False))

    CAPTIONS_WATCH_MS = 1500

    def watch_captions(self, widget):
        """Windows + Ctrl + L ouvre ou ferme la bande pendant que la page est
        affichée : l'interrupteur suit, sans relancer l'outil (#907)."""
        alive = {"on": True}
        widget.connect("destroy", lambda *_: alive.update(on=False))

        def check():
            if not alive["on"]: return False
            running = captions_running()
            if widget.get_active() != running:
                self._captions_syncing = True
                try: widget.set_active(running)
                finally: self._captions_syncing = False
            return True
        GLib.timeout_add(self.CAPTIONS_WATCH_MS, check)

    def set_contrast(self, index):
        a11y_write(contrast=index)
        theme = CONTRAST_GTK[index] if 0 <= index < len(CONTRAST_GTK) else None
        mode = appearance().get("theme", "dark")
        if theme is None and have("winlux-personalize"):
            # Retour au thème Winlux du compte (couleurs et accent compris).
            run(["winlux-personalize", "theme", mode if mode in ("dark", "light") else "dark"], timeout=30)
            return
        # « Adwaita-dark » n'est pas un thème GTK 3 installé (rendu clair).
        if theme is None: theme = "Adwaita"
        xsettings_set("/Net/ThemeName", "string", theme)

    def set_pointer(self, size):
        a11y_write(pointer_size=size)
        xsettings_set("/Gtk/CursorThemeSize", "int", POINTER_SIZES[max(1, min(5, size)) - 1])

    def set_animations(self, on):
        a11y_write(animations=on)
        xsettings_set("/Gtk/EnableAnimations", "bool", str(on).lower())
        if openbox_get("theme", "animateIconify") is not None or OPENBOX_RC.is_file():
            openbox_set("theme", "animateIconify", "yes" if on else "no")

    def set_filter_keys(self, on):
        a11y_write(filter=on)
        run(["winlux-xsettings", "keys"], timeout=10)  # touches lentes et à rebond (XKB)

    # ── Effets visuels ──

    def page_effects(self):
        box = self.card()
        self.switch(box, _t("Effets d’animation"), a11y_read().get("animations", 1) == 1, self.set_animations,
                    _t("Animer l’ouverture et la réduction des fenêtres et des menus."))
        if OPENBOX_RC.is_file():
            self.switch(box, _t("Afficher le contenu des fenêtres pendant le redimensionnement"),
                        openbox_get("resize", "drawContents") != "no",
                        lambda on: openbox_set("resize", "drawContents", "yes" if on else "no"))
        antialias = xsettings_get("/Xft/Antialias")
        if antialias is not None or have("winlux-xsettings"):
            self.switch(box, _t("Lisser les polices de l’écran"), antialias != "0",
                        lambda on: xsettings_set("/Xft/Antialias", "int", 1 if on else 0))
            hint = xsettings_get("/Xft/HintStyle") or "hintslight"
            self.combo(box, _t("Rendu des polices"), [("hintslight", _t("Lissage léger")), ("hintfull", _t("Lissage complet")),
                                                      ("hintnone", _t("Sans ajustement"))], hint,
                       lambda value: xsettings_set("/Xft/HintStyle", "string", value))

    # ── Programmes Windows ──

    def page_programs(self):
        module = catalogue()
        programs = installed_programs(module)
        self.hybrid = gpu_hybrid()
        self.hint(_t("Les réglages s’appliquent au prochain lancement du programme."))
        # Une seule liste des applications installées, avec les vraies icônes
        # des .exe (#756) ; la fenêtre du shell PE n'en montrait aucune.
        if installed_apps_module() is not None:
            self.actions(self.body, [(_t("Installer ou désinstaller des programmes"), self.open_installed_windows)])
        else:
            self.actions(self.body, [(_t("Installer ou désinstaller des programmes"), lambda: self.spawn(["winlux-shell-app", "programs"]))])
        exes = Gtk.FileFilter()
        exes.set_name(_t("Programmes Windows (.exe)"))
        exes.add_pattern("*.exe")
        exes.add_pattern("*.EXE")
        self.row(self.body, _t("Réglages d’un autre programme…"), self.browse_button(
            _t("Réglages d’un autre programme…"), exes,
            lambda path: self.program_card(module, Path(path), Path(path).stem, first=True)))
        self.section(_t("Programmes installés"))
        self.programs_box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=12)
        self.body.pack_start(self.programs_box, False, False, 0)
        if not programs:
            self.hint(_t("Aucun programme Windows installé pour l’instant. Double-cliquez sur un installateur .exe pour en ajouter un."), self.programs_box)
        self.program_cards = {}
        # Ouvert depuis « Compatibilité » de l'Explorateur : ce programme en
        # premier, même s'il n'est pas dans la liste des programmes installés.
        wanted, self.pending_exe = getattr(self, "pending_exe", None), None
        if wanted is not None:
            name = next((n for e, n in programs if e == wanted), wanted.stem)
            self.program_card(module, wanted, name, first=True)
        for exe, name in programs:
            if exe == wanted: continue
            self.program_card(module, exe, name)
        GLib.timeout_add(1500, self.forget_uninstalled, self.programs_box)

    def forget_uninstalled(self, programs_box):
        """Un programme désinstallé (fenêtre « Applications installées ») disparaît
        de la liste sans rouvrir la page."""
        if programs_box is not self.programs_box or programs_box.get_parent() is None: return False
        for exe, card in list(self.program_cards.items()):
            if not exe.is_file():
                card.destroy()
                del self.program_cards[exe]
        return True

    def program_card(self, module, exe, name, first=False):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        box.get_style_context().add_class("card")
        head = Gtk.Box(spacing=12)
        pixbuf = pe_pixbuf(module, exe)
        if pixbuf: head.pack_start(Gtk.Image.new_from_pixbuf(pixbuf), False, False, 0)
        names = Gtk.Box(orientation=Gtk.Orientation.VERTICAL)
        names.pack_start(Gtk.Label(label=name, xalign=0), False, False, 0)
        where = Gtk.Label(label=str(exe), xalign=0, ellipsize=3)
        where.get_style_context().add_class("subtitle")
        names.pack_start(where, False, False, 0)
        head.pack_start(names, True, True, 0)
        for title, args in ((_t("Lancer"), ["winlux-launch-exe", "desktop", str(exe)]),
                            (_t("Ouvrir l’emplacement"), ["winlux-shell-app", "explorer", str(exe.parent)])):
            button = Gtk.Button(label=title, valign=Gtk.Align.CENTER)
            button.connect("clicked", lambda *_, a=args: self.spawn(a))
            head.pack_start(button, False, False, 0)
        box.pack_start(head, False, False, 0)
        profile = profile_read(exe)
        self.combo(box, _t("Échelle"), [(k, _t(v)) for k, v in EXE_SCALES], profile.get("ui_scale", "auto"),
                   lambda value: self.save_program(exe, ui_scale=value))
        self.combo(box, _t("Priorité du processeur"), [(k, _t(v)) for k, v in EXE_PRIORITIES], profile.get("cpu_priority", "auto"),
                   lambda value: self.save_program(exe, cpu_priority=None if value == "auto" else value))
        if keyvals(read(RUN / "cpu.txt")).get("cap_hybrid") == "1":
            self.combo(box, _t("Cœurs utilisés"), [(k, _t(v)) for k, v in EXE_CORES], profile.get("cpu_cores", "auto"),
                       lambda value: self.save_program(exe, cpu_cores=None if value == "auto" else value))
        if self.hybrid:
            self.combo(box, _t("Carte graphique"), [(k, _t(v)) for k, v in EXE_GPUS], profile.get("gpu", "auto"),
                       lambda value: self.save_program(exe, gpu=None if value == "auto" else value))
        self.switch(box, _t("Journal de diagnostic"), profile.get("trace") == "1",
                    lambda on: self.save_program(exe, trace="1" if on else "0"))
        self.programs_box.pack_start(box, False, False, 0)
        if not first: self.program_cards[exe] = box
        if first: self.programs_box.reorder_child(box, 0)
        box.show_all()

    def save_program(self, exe, **changes):
        if not profile_write(exe, **changes):
            self.show_error(_t("L’opération a échoué"),
                            _t("Enregistrement impossible : le dossier du programme doit être accessible en écriture."))

    # ── Clavier et souris (le pavé tactile n’apparaît que s’il existe) ──

    def page_input(self):
        status = self.status
        self.section(_t("Clavier"))
        box = self.card()
        self.combo(box, _t("Disposition du clavier"), [(k, _t(v)) for k, v in LAYOUTS], status.get("layout") or "fr",
                   lambda value: self.execute("keyboard-" + value), _t("Langue et fuseau horaire : Heure et langue."))
        osk = osk_tool()
        if osk is not None:
            state = keyvals(getattr(run(osk + ["icon"], timeout=5), "stdout", "") or "")
            self.combo(box, _t("Icône du clavier tactile"), [(k, _t(v)) for k, v in OSK_ICON], state.get("setting", "auto"),
                       lambda value: self.tool(osk + ["set", value], refresh=False),
                       _t("Dans la barre des tâches. « Sans clavier physique » la montre quand aucun clavier n’est branché."))
            self.actions(box, [(_t("Ouvrir le clavier tactile"), lambda: self.spawn(osk + ["show"]))])
        self.sections_mouse(status)
        if status.get("touchpad_present") != "1": return
        if status.get("touchpad_present") != "1": return
        self.section(_t("Pavé tactile"))
        box = self.card()
        for key, title, subtitle in TOUCHPAD:
            value = status.get("touchpad_" + key, "")
            if not value: continue
            self.switch(box, _t(title), value == "1",
                        lambda on, k=key: self.execute("touchpad-set", k, "1" if on else "0"), _t(subtitle))
        speed = status.get("touchpad_speed", "")
        if speed.isdigit():
            self.level_row(box, _t("Vitesse du curseur"), int(speed), lambda v: self.execute("touchpad-set", "speed", str(v)))
        if status.get("touchpad_gestures") == "1":
            self.row(box, _t("Pincer pour zoomer"), None, _t("Les applications zooment comme avec Ctrl + molette."))

    def sections_mouse(self, status):
        """Souris : comme Paramètres > Bluetooth et appareils > Souris de Windows 11."""
        tool = mouse_tool()
        result = run(tool + ["status"], timeout=10) if tool else None
        mouse = keyvals(result.stdout) if result else {}
        if not mouse:
            self.section(_t("Souris"))
            box = self.card()
            speeds = [("25", _t("Lente")), ("50", _t("Normale")), ("75", _t("Rapide"))]
            self.combo(box, _t("Vitesse du pointeur"), speeds, status.get("mouse_speed") if status.get("mouse_speed") in ("25", "75") else "50",
                       lambda value: self.execute({"25": "mouse-slow", "75": "mouse-fast"}.get(value, "mouse-normal")))
            return

        def set_value(key, value):
            self.tool(tool + ["set", key, str(value)], refresh=False)
        # Section masquée sans souris libinput (tablette d'une VM, écran tactile seul).
        if "1" in (mouse.get("cap_left"), mouse.get("cap_speed"), mouse.get("cap_precision")):
            self.section(_t("Souris"))
            box = self.card()
        if mouse.get("cap_left") == "1":
            self.combo(box, _t("Bouton principal de la souris"), [("0", _t("Gauche")), ("1", _t("Droit"))],
                       mouse.get("left", "0"), lambda value: set_value("left", value))
        if mouse.get("cap_speed") == "1":
            speed = mouse.get("speed", "50")
            self.level_row(box, _t("Vitesse du pointeur"), int(speed) if speed.isdigit() else 50,
                           lambda value: set_value("speed", value))
        if mouse.get("cap_precision") == "1":
            self.switch(box, _t("Améliorer la précision du pointeur"), mouse.get("precision", "1") == "1",
                        lambda on: set_value("precision", int(on)),
                        _t("Le pointeur va plus loin quand la souris bouge vite."))
        self.section(_t("Défilement"))
        box = self.card()
        lines = mouse.get("lines", "3")
        choices = sorted({1, 2, 3, 4, 5, 6, 8, 10, 15, 20} | ({int(lines)} if lines.isdigit() else set()))
        self.combo(box, _t("Lignes à faire défiler à chaque cran de la molette"), [(str(n), str(n)) for n in choices], lines,
                   lambda value: set_value("lines", value), _t("Programmes Windows ; 3 par défaut."))
        if mouse.get("cap_natural") == "1":
            self.switch(box, _t("Sens de défilement inversé"), mouse.get("natural") == "1",
                        lambda on: set_value("natural", int(on)),
                        _t("Tourner la molette vers le bas fait monter le contenu."))
        self.section(_t("Double-clic"))
        box = self.card()
        double = mouse.get("double", "500")
        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 200, 900, 50)
        scale.set_value(int(double) if double.isdigit() else 500)
        scale.set_inverted(True)  # à droite : plus rapide, comme Windows
        scale.set_draw_value(False)
        scale.set_size_request(260, -1)
        scale.connect("button-release-event", lambda w, _: set_value("double", int(round(w.get_value() / 50) * 50)) and False)
        self.row(box, _t("Vitesse du double-clic"), scale, _t("Plus lente à gauche, plus rapide à droite."))
        test = Gtk.EventBox()
        icon = Gtk.Image.new_from_icon_name("folder", Gtk.IconSize.DIALOG)
        test.add(icon)
        test.set_tooltip_text(_t("Double-cliquez sur le dossier pour tester."))

        def clicked(_widget, event):
            if event.type == Gdk.EventType._2BUTTON_PRESS:
                closed = icon.get_icon_name()[0] == "folder"
                icon.set_from_icon_name("folder-open" if closed else "folder", Gtk.IconSize.DIALOG)
            return True
        test.connect("button-press-event", clicked)
        self.row(box, _t("Zone de test"), test, _t("Double-cliquez sur le dossier : il s’ouvre ou se ferme si la vitesse vous convient."))
        self.section(_t("Pointeur"))
        box = self.card()
        if mouse.get("cap_color") == "1":
            self.combo(box, _t("Couleur du pointeur"), [(k, _t(v)) for k, v in POINTER_COLORS], mouse.get("color", "default"),
                       lambda value: set_value("color", value))
        self.combo(box, _t("Taille du pointeur"), [(i + 1, f"{size} px") for i, size in enumerate(POINTER_SIZES)],
                   a11y_read().get("pointer_size", 1), lambda value: self.set_pointer(int(value)))
        trail = mouse.get("trail", "0")
        self.combo(box, _t("Traînée du pointeur"), [(k, _t(v)) for k, v in POINTER_TRAILS],
                   trail if trail in dict(POINTER_TRAILS) else "0", lambda value: set_value("trail", value),
                   _t("Des copies du pointeur le suivent quand il bouge : il se repère mieux sur un grand écran."))

    def level_row(self, parent, title, value, changed):
        """Curseur 0-100 appliqué quand on le relâche (une commande, pas cent)."""
        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 10)
        scale.set_value(min(100, max(0, value)))
        scale.set_size_request(260, -1)
        scale.connect("button-release-event", lambda w, _: changed(round(w.get_value())) and False)
        self.row(parent, title, scale)

    # ── Processeur : sections que le matériel propose vraiment ──

    def sections_cpu(self):
        report = keyvals(read(RUN / "cpu.txt"))
        if report.get("cpu_model") or report.get("cpu_count"):
            box = self.card()
            detail = _t("{count} processeurs logiques").format(count=report.get("cpu_count", "?"))
            if report.get("freq_max"): detail += " · " + _t("jusqu’à {mhz} MHz").format(mhz=report["freq_max"])
            self.row(box, report.get("cpu_model") or _t("Processeur"), None, detail)
        profiles = [p for p in report.get("profiles", "").split(",") if p in CPU_PROFILES]
        if report.get("cap_governor") == "1" and profiles:
            self.section(_t("Mode du processeur"), _t("Performances : vitesse maximale. Économie : moins de chaleur et de bruit."))
            box = self.card()
            self.combo(box, _t("Mode"), [(p, _t(CPU_PROFILES[p])) for p in profiles], report.get("profile"),
                       lambda value: self.execute("cpu-profile-" + value))
        if report.get("cap_hybrid") == "1":
            self.section(_t("Cœurs performants et cœurs économes"))
            box = self.card()
            self.combo(box, _t("Placement des programmes Windows"), [(k, _t(v)) for k, v in CPU_HYBRID],
                       report.get("hybrid_policy") or "auto", lambda value: self.execute("cpu-hybrid-" + value),
                       _t("P-cores : {p} · E-cores : {e}").format(p=report.get("pcores", "?"), e=report.get("ecores", "?")))
        if report.get("cap_fan_control") == "1":
            self.section(_t("Ventilateurs"))
            box = self.card()
            for entry in [f for f in report.get("fans", "").split(",") if ":" in f][:8]:
                label, rpm = entry.split(":", 1)
                self.row(box, label, None, _t("{rpm} tr/min").format(rpm=rpm))
            self.combo(box, _t("Courbe des ventilateurs"), [(k, _t(v)) for k, v in CPU_FANS],
                       report.get("fan_curve") if report.get("fan_curve") in dict(CPU_FANS) else "auto",
                       lambda value: self.execute("cpu-fan-" + value))
        hardware = hardware_page()
        if hardware is not None: hardware.cpu_section(self)
        self.hint(_t("Priorité et cœurs d’un programme précis : Applications › Programmes Windows."))

    # ── À propos de ce PC ──

    def sections_about(self):
        """En-tête du PC, tuiles du matériel, démarrage mesuré (#3053), puis
        « Votre PC » ; affichée aussitôt, complétée hors du fil GTK."""
        hardware = hardware_page()
        if hardware is None: return
        accent = appearance().get("accent", "#6a3df0")
        hardware.about_panel(self, self.status, accent, lambda glyph, size=24: svg_image(line_svg(glyph, accent), size))

    # ── Presse-papiers (Windows + V) ──

    def page_clipboard(self):
        tool = clipboard_tool()
        result = run(tool + ["status"])
        state = keyvals(result.stdout) if result else {}
        box = self.card()
        self.switch(box, _t("Historique du presse-papiers"), state.get("history", "on") == "on",
                    lambda on: self.tool(tool + ["set", "HISTORY", "on" if on else "off"]),
                    _t("Gardez plusieurs éléments copiés et retrouvez-les avec Windows + V."))
        box = self.card()
        self.row(box, _t("Effacer les données du presse-papiers"), None,
                 _t("Efface tout l’historique, sauf les éléments épinglés."))
        self.actions(box, [(_t("Effacer"), lambda: self.tool(tool + ["clear"]),
                            state.get("items", "0") != state.get("pinned", "0"))])
        ocr = ocr_tool()
        if ocr is None: return
        result = run(ocr + ["status"])
        state = keyvals(result.stdout) if result else {}
        self.section(_t("Copier le texte d’une image"),
                     _t("Windows + Maj + T encadre une zone de l’écran et copie son texte ; la visionneuse d’images et le clic droit sur une image le proposent aussi."))
        box = self.card()
        if state.get("installed") == "1":
            names = {"fra": _t("français"), "eng": _t("anglais"), "spa": _t("espagnol"), "deu": _t("allemand")}
            languages = ", ".join(names[code] for code in state.get("languages", "").split(",") if code in names)
            self.row(box, _t("Reconnaissance de texte installée"), None, languages or None)
            self.actions(box, [(_t("Retirer"), lambda: self.tool(ocr + ["remove"]))])
        else:
            self.row(box, _t("Reconnaissance de texte"), None,
                     _t("Téléchargée à la première utilisation (environ 15 Mo), en français, anglais, espagnol et allemand."))
            self.actions(box, [(_t("Télécharger"), lambda: self.tool(ocr + ["install"]))])

    # ── Notifications (#812) ──

    def page_notifications(self):
        """Système › Notifications : tout couper, Ne pas déranger, et pour chaque
        application vue dans l’historique : notifications, bulles, son. Le
        service de notifications relit ces fichiers à chaque message."""
        config = Path(os.environ.get("XDG_CONFIG_HOME", HOME / ".config")) / "winlux"
        state = Path(os.environ.get("XDG_STATE_HOME", HOME / ".local/state")) / "winlux"
        off, quiet, rules_file = config / "notifications-off", config / "do-not-disturb", config / "notifications-apps.json"

        def flag(path, on):
            try:
                path.parent.mkdir(parents=True, exist_ok=True)
                if on: path.touch(mode=0o600)
                else: path.unlink(missing_ok=True)
            except OSError as error:
                self.show_error(_t("L’opération a échoué"), str(error))

        try: rules = json.loads(rules_file.read_text(encoding="utf-8"))
        except (OSError, ValueError): rules = {}
        if not isinstance(rules, dict): rules = {}

        def save(app, key, value):
            rule = rules.setdefault(app, {})
            if not isinstance(rule, dict): rule = rules[app] = {}
            rule[key] = value
            try:
                rules_file.parent.mkdir(parents=True, exist_ok=True)
                temporary = rules_file.with_suffix(".tmp")
                temporary.write_text(json.dumps(rules, ensure_ascii=False, indent=1), encoding="utf-8")
                temporary.chmod(0o600)
                temporary.replace(rules_file)
            except OSError as error:
                self.show_error(_t("L’opération a échoué"), str(error))

        box = self.card()
        self.switch(box, _t("Recevoir les notifications des applications"), not off.exists(),
                    lambda on: flag(off, not on),
                    _t("Coupées : rien ne s’affiche et rien n’est gardé dans le centre de notifications."))
        self.switch(box, _t("Ne pas déranger"), quiet.exists(), lambda on: flag(quiet, on),
                    _t("Les notifications restent dans le centre, sans bulle ni son."))
        try: history = json.loads((state / "notifications.json").read_text(encoding="utf-8"))
        except (OSError, ValueError): history = []
        names = {item.get("app") for item in history if isinstance(item, dict)} if isinstance(history, list) else set()
        names = sorted({name for name in names | set(rules) if isinstance(name, str) and name.strip()}, key=str.casefold)
        self.section(_t("Notifications des applications"))
        if not names:
            self.hint(_t("Les applications apparaissent ici après leur première notification."))
            return
        for name in names:
            rule = rules.get(name) if isinstance(rules.get(name), dict) else {}
            box = self.card()
            self.switch(box, name, rule.get("show") is not False, lambda on, name=name: save(name, "show", on))
            line = Gtk.Box(spacing=18, margin_start=12)
            banner = Gtk.CheckButton(label=_t("Afficher les bulles"), active=rule.get("banner") is not False)
            sound = Gtk.CheckButton(label=_t("Jouer un son"), active=rule.get("sound") is not False)
            sound.set_sensitive(banner.get_active())  # le son accompagne la bulle
            def banner_toggled(widget, name=name, sound=sound):
                save(name, "banner", widget.get_active())
                sound.set_sensitive(widget.get_active())
            banner.connect("toggled", banner_toggled)
            sound.connect("toggled", lambda widget, name=name: save(name, "sound", widget.get_active()))
            line.pack_start(banner, False, False, 0)
            line.pack_start(sound, False, False, 0)
            box.pack_start(line, False, False, 0)

    # ── Comptes ──

    def account_action(self, args, password=None):
        """winlux-control account-* : Contrôle de compte d’utilisateur, puis
        action en root ; le mot de passe passe par l’entrée standard."""
        try:
            process = subprocess.Popen(["winlux-control", *args], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL,
                                       stderr=subprocess.PIPE, text=True)
            process.stdin.write((password or "") + "\n")
            process.stdin.close()
        except OSError as error:
            self.show_error(_t("L’opération a échoué"), str(error))
            return

        def wait():
            if process.poll() is None: return True
            # 199 : Contrôle de compte annulé, rien à signaler comme sous Windows (#786).
            if process.returncode and process.returncode != 1223 % 256:
                detail = read(run_file("action.log")).strip()[-2000:] or (process.stderr.read() or "").strip()
                self.show_error(_t("L’opération a échoué"), detail)
            self.extra_refresh()
            return False
        GLib.timeout_add(200, wait)

    def account_dialog(self, title, name_field, admin_field, current_field=False, check=None):
        """Boîte « Ajouter un compte » / « Changer le mot de passe ». Pour son
        propre compte (#763), current_field ajoute le mot de passe actuel et
        check(values) applique le changement : il rend un message d'erreur, ou
        None quand c'est fait (la boîte reste ouverte sur une erreur)."""
        dialog = Gtk.Dialog(title=title, transient_for=self, modal=True)
        dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        dialog.add_button(_t("Valider"), Gtk.ResponseType.OK)
        dialog.set_default_response(Gtk.ResponseType.OK)
        area = dialog.get_content_area()
        area.set_spacing(8)
        area.set_border_width(16)
        fields = {}

        def entry(key, label, secret=False, hint=None):
            area.pack_start(Gtk.Label(label=label, xalign=0), False, False, 0)
            widget = Gtk.Entry(visibility=not secret, activates_default=True)
            widget.get_accessible().set_name(label)
            area.pack_start(widget, False, False, 0)
            if hint: self.hint(hint, area)
            fields[key] = widget
        if name_field:
            entry("name", _t("Nom du compte"), hint=_t("Lettres minuscules, chiffres, - et _ (32 au plus), en commençant par une lettre."))
            entry("fullname", _t("Nom complet (facultatif)"))
        if current_field:
            entry("current", _t("Mot de passe actuel"), True)
        entry("password", _t("Nouveau mot de passe") if current_field else _t("Mot de passe"), True,
              _t("Laissez vide pour un compte sans mot de passe."))
        entry("confirm", _t("Confirmer le mot de passe"), True)
        if admin_field:
            admin_box = Gtk.CheckButton(label=_t("Administrateur de ce PC"))
            area.pack_start(admin_box, False, False, 0)
            self.hint(_t("Un administrateur installe des logiciels et change les réglages du système ; un compte standard en a besoin pour ces actions."), area)
            fields["admin"] = admin_box
        # Place réservée pour deux lignes de message, comme les boîtes du
        # code PIN (#1501) : Valider ne bouge pas quand l’erreur s’affiche.
        error = Gtk.Label(xalign=0, yalign=0, wrap=True, width_chars=44, max_width_chars=60)
        error.set_name("winlux-account-error")
        error.set_size_request(-1, error.create_pango_layout("\n").get_pixel_size()[1])
        area.pack_start(error, False, False, 0)
        dialog.show_all()
        existing = {account["name"] for account in accounts_module().accounts()}
        while dialog.run() == Gtk.ResponseType.OK:
            values = {key: (w.get_active() if isinstance(w, Gtk.CheckButton) else w.get_text()) for key, w in fields.items()}
            for widget in fields.values(): widget.get_style_context().remove_class("error")
            problem = account_form_problem(values, existing, name_field)
            if problem is None and check is not None and (message := check(values)):
                problem = ("current", message)
            if problem is None:
                dialog.destroy()
                return values
            field, message = problem
            error.set_markup('<span foreground="#e5484d" weight="bold">' + GLib.markup_escape_text(message) + "</span>")
            fields[field].get_style_context().add_class("error")
            fields[field].grab_focus()
        dialog.destroy()
        return None

    def add_account(self):
        values = self.account_dialog(_t("Ajouter un compte"), True, True)
        if values is None: return
        args = ["account-add", values["name"], "admin" if values["admin"] else "user"]
        if values["fullname"].strip(): args.append(values["fullname"].strip().replace(":", " "))
        self.account_action(args, values["password"])

    def change_password(self, name):
        if name == self.current_user():
            self.change_own_password()
            return
        values = self.account_dialog(_t("Nouveau mot de passe pour {name}").format(name=name), False, False)
        if values is not None: self.account_action(["account-password", name], values["password"])

    @staticmethod
    def current_user():
        import pwd
        try: return pwd.getpwuid(os.getuid()).pw_name
        except KeyError: return os.environ.get("USER", "")

    def change_own_password(self):
        """Son propre mot de passe (#763) : l'actuel suffit, vérifié par le
        relais root (op « own-password ») ; aucun administrateur n'est demandé."""
        def apply(values):
            answer = own_password(values["current"], values["password"])
            if answer.get("ok"): return None
            if answer.get("error") == "wrong-password": return _t("Le mot de passe actuel est incorrect.")
            return _t("Échec de l’opération. Le journal indique la cause.")
        if self.account_dialog(_t("Changer votre mot de passe"), False, False, current_field=True, check=apply) is not None:
            self.extra_refresh()

    def change_type(self, account):
        others = [a for a in accounts_module().accounts() if a["admin"] and a["name"] != account["name"]]
        if account["admin"] and not others:
            self.show_error(_t("L’opération a échoué"), _t("Il faut garder au moins un compte administrateur."))
            return
        role = self.account_type_dialog(account)
        # Type inchangé ou boîte annulée : rien à faire, pas d'UAC (#785).
        if role is None or role == ("admin" if account["admin"] else "user"): return
        self.account_action(["account-role", account["name"], role])

    def account_type_dialog(self, account, answer=None):
        """Boîte « Changer le type de compte » de Windows 11 : le type
        actuel est coché, rien ne change avant OK (#785). Rend "admin",
        "user" ou None (annulé). `answer` sert aux tests."""
        dialog = Gtk.Dialog(title=_t("Changer le type de compte"), transient_for=self, modal=True)
        # Assez large pour le titre entier (« Chan…mpte » sinon).
        dialog.set_default_size(440, -1)
        dialog.add_button(_t("OK"), Gtk.ResponseType.OK)
        dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        dialog.set_default_response(Gtk.ResponseType.OK)
        area = dialog.get_content_area()
        area.set_spacing(8)
        area.set_border_width(16)
        name = account["fullname"] if account.get("fullname") and account["fullname"] != account["name"] else account["name"]
        heading = Gtk.Label(label=name, xalign=0)
        heading.get_style_context().add_class("section")
        area.pack_start(heading, False, False, 0)
        area.pack_start(Gtk.Label(label=_t("Type de compte"), xalign=0), False, False, 0)
        admin = Gtk.RadioButton.new_with_label(None, _t("Administrateur"))
        user = Gtk.RadioButton.new_with_label_from_widget(admin, _t("Utilisateur standard"))
        (admin if account["admin"] else user).set_active(True)
        area.pack_start(admin, False, False, 0)
        area.pack_start(user, False, False, 0)
        dialog.show_all()
        response = answer(dialog, admin, user) if answer else dialog.run()
        role = ("admin" if admin.get_active() else "user") if response == Gtk.ResponseType.OK else None
        dialog.destroy()
        return role

    def remove_account(self, account):
        # Question destructive (#867) : titre, icône d’avertissement, le nom
        # affiché dans la liste et un bouton qui dit ce qu’il fait.
        dialog = Gtk.MessageDialog(transient_for=self, modal=True, message_type=Gtk.MessageType.WARNING,
                                   buttons=Gtk.ButtonsType.NONE, title=_t("Supprimer le compte"),
                                   text=_t("Supprimer le compte {name} ?").format(name=account_label(account)))
        dialog.format_secondary_text(_t("Son bureau et ses réglages disparaissent de ce PC. Ses fichiers sont gardés, sauf si vous cochez la case ci-dessous."))
        dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        confirm = dialog.add_button(_t("Supprimer"), Gtk.ResponseType.OK)
        confirm.get_style_context().add_class("destructive-action")
        dialog.set_default_response(Gtk.ResponseType.CANCEL)
        wipe = Gtk.CheckButton(label=_t("Effacer aussi ses fichiers (Bureau, Documents, Images…)"))
        dialog.get_message_area().pack_start(wipe, False, False, 0)
        dialog.show_all()
        answer = dialog.run()
        files = "delete" if wipe.get_active() else "keep"
        dialog.destroy()
        if answer == Gtk.ResponseType.OK: self.account_action(["account-remove", account["name"], files])

    def page_accounts(self):
        module = accounts_module()
        import pwd
        try: me = pwd.getpwuid(os.getuid()).pw_name
        except KeyError: me = os.environ.get("USER", "")
        everyone = module.accounts()
        open_sessions = self.open_sessions()
        self.watch_open_sessions(open_sessions)

        def kind(account):
            return _t("Administrateur") if account["admin"] else _t("Standard")
        mine = next((a for a in everyone if a["name"] == me), None)
        if mine:
            # Carte d'en-tête du compte ouvert (#898) : nom, type, compte local.
            name = mine["fullname"] if mine["fullname"] and mine["fullname"] != me else me
            detail = " · ".join(part for part in (me if name != me else "", kind(mine), _t("Compte local")) if part)
            self.hero("user", name, detail, [(_t("Changer le mot de passe"), lambda: self.change_password(me))])
        self.hint(_t("Comptes locaux sur ce PC. Chacun a son bureau, ses fichiers et ses réglages ; « Changer d’utilisateur » dans le menu Démarrer passe de l’un à l’autre sans rien fermer."))
        if mine: self.sections_signin(me)
        self.section(_t("Autres utilisateurs"))
        box = self.card()
        add = Gtk.Button(label=_t("Ajouter un compte"))
        add.connect("clicked", lambda *_: self.add_account())
        self.row(box, _t("Ajouter un autre utilisateur à ce PC"), add)
        others = [a for a in everyone if a["name"] != me]
        if not others:
            self.hint(_t("Aucun autre compte sur ce PC."), box)
        accent = appearance().get("accent", "#6a3df0")
        for account in others:
            box.pack_start(Gtk.Separator(), False, False, 0)
            title = account_label(account)
            subtitle = kind(account) + (" · " + _t("Session ouverte") if account["name"] in open_sessions else "")
            line = self.row(box, title, None, subtitle)
            line.pack_start(Gtk.Image.new_from_pixbuf(svg_pixbuf(line_svg("user", accent), 28)), False, False, 0)
            line.reorder_child(line.get_children()[-1], 0)
            self.actions(box, [(_t("Changer le type de compte"), lambda a=account: self.change_type(a)),
                               (_t("Changer le mot de passe"), lambda n=account["name"]: self.change_password(n)),
                               (_t("Supprimer"), lambda a=account: self.remove_account(a),
                                account["name"] not in open_sessions)]).set_margin_start(40)
        if PAGE_BACKUP not in self.hidden_pages and page_available(PAGE_BACKUP):
            self.section(_t("Paramètres associés"))
            box = self.card()
            box.set_spacing(0)
            self.nav_row(box, "backup", _t("Sauvegarde"), _t("Copier vos documents sur un disque ou un dossier partagé."), PAGE_BACKUP)

    # ── Comptes : options de connexion (code PIN, empreinte digitale, #659) ──

    def sections_signin(self, me):
        """Code PIN et empreinte du compte. Sans relais root, rien ; sans
        lecteur d’empreintes (ou sans fprintd), la carte empreinte est masquée."""
        module = signin_module()
        if module is None or not Path(module.relay_socket()).exists(): return
        status = module.client_status(me)
        if not status: return
        self.section(_t("Options de connexion"))
        box = self.card()
        if not status.get("password"):
            self.row(box, _t("Code PIN"), None,
                     _t("Ajoutez d’abord un mot de passe à votre compte : le code PIN et l’empreinte s’utilisent à sa place à la connexion."))
            return
        if status.get("pin"):
            subtitle = (_t("Bloqué après trop d’essais : il revient après votre prochaine connexion par mot de passe.")
                        if status.get("pin_locked") else _t("Configuré : tapez-le à la place du mot de passe pour vous connecter ou déverrouiller."))
            self.row(box, _t("Code PIN"), None, subtitle)
            self.actions(box, [(_t("Modifier le code PIN"), lambda: self.pin_dialog(me, True)),
                               (_t("Supprimer"), lambda: self.signin_remove(me, "pin-remove"))])
        else:
            self.row(box, _t("Code PIN"), None, _t("Un code chiffré, propre à ce PC, pour vous connecter plus vite. Votre mot de passe reste valable."))
            self.actions(box, [(_t("Configurer"), lambda: self.pin_dialog(me, False))])
        self.watch_signin_reader(me, bool(status.get("reader")))
        if not status.get("reader"): return
        box = self.card()
        count = int(status.get("fingers") or 0)
        if count:
            subtitle = (_t("Un doigt enregistré.") if count == 1 else _t("{n} doigts enregistrés.").format(n=count)) + " " + \
                _t("Posez-le sur le lecteur pour vous connecter ou déverrouiller.")
        else:
            subtitle = _t("Posez le doigt sur le lecteur pour vous connecter, sans rien taper.")
        self.row(box, _t("Reconnaissance d’empreinte digitale"), None, subtitle)
        self.actions(box, [(_t("Ajouter un doigt") if count else _t("Configurer"), lambda: self.finger_enroll(me), count < 10),
                           (_t("Supprimer"), lambda: self.signin_remove(me, "fp-delete"), count > 0)])

    SESSIONS_WATCH_MS = 2000

    @staticmethod
    def open_sessions():
        """Comptes dont la session est ouverte (/run/winlux/sessions/<compte>)."""
        try: return set(os.listdir(RUN / "sessions"))
        except OSError: return set()

    def watch_open_sessions(self, shown):
        """Un autre compte ouvre ou ferme sa session pendant que la page
        Comptes est affichée (« Changer d’utilisateur ») : « Session ouverte »
        et « Supprimer » suivent sans quitter la page (#874). Relu toutes les
        2 s ; la page n’est pas reconstruite sous une boîte de dialogue."""
        self._sessions_shown = set(shown)
        if getattr(self, "_sessions_watch", None): return

        def check():
            if self.page != PAGE_ACCOUNTS:
                self._sessions_watch = None
                return False
            if any(w.get_visible() and w.get_transient_for() is self for w in Gtk.Window.list_toplevels()):
                return True
            if self.open_sessions() != self._sessions_shown:
                self.extra_refresh()
            return True
        self._sessions_watch = GLib.timeout_add(self.SESSIONS_WATCH_MS, check)

    SIGNIN_WATCH_MS = 3000

    def watch_signin_reader(self, me, shown):
        """Lecteur d’empreintes branché ou retiré (ou simulateur activé) page
        ouverte : la carte empreinte apparaît ou disparaît seule (#1500).
        L’état est demandé au relais hors du fil GTK, une demande à la fois."""
        self._signin_reader = shown
        if getattr(self, "_signin_watch", None): return
        import threading
        busy = []

        def check():
            if self.page != PAGE_ACCOUNTS:
                self._signin_watch = None
                return False
            if busy: return True
            busy.append(True)

            def work():
                module = signin_module()
                status = (module.client_status(me) if module is not None else None) or {}

                def apply():
                    busy.clear()
                    if self._signin_watch and self.page == PAGE_ACCOUNTS \
                            and bool(status.get("reader")) != self._signin_reader:
                        self._signin_reader = bool(status.get("reader"))
                        self.extra_refresh()
                    return False
                GLib.idle_add(apply)
            threading.Thread(target=work, daemon=True).start()
            return True
        self._signin_watch = GLib.timeout_add(self.SIGNIN_WATCH_MS, check)

    def signin_dialog(self, title, fields, intro=None):
        """Boîte à champs masqués ; renvoie (dialogue, champs, étiquette d’erreur)."""
        dialog = Gtk.Dialog(title=title, transient_for=self, modal=True)
        dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        dialog.add_button(_t("Valider"), Gtk.ResponseType.OK)
        dialog.set_default_response(Gtk.ResponseType.OK)
        area = dialog.get_content_area()
        area.set_spacing(8)
        area.set_border_width(16)
        if intro: self.hint(intro, area)
        widgets = {}
        for key, label, pin in fields:
            area.pack_start(Gtk.Label(label=label, xalign=0), False, False, 0)
            widget = Gtk.Entry(visibility=False, activates_default=True)
            widget.set_input_purpose(Gtk.InputPurpose.PIN if pin else Gtk.InputPurpose.PASSWORD)
            widget.get_accessible().set_name(label)
            area.pack_start(widget, False, False, 0)
            widgets[key] = widget
        # Place réservée pour trois lignes de message : la boîte garde sa
        # taille et Valider ne bouge pas quand une erreur s’affiche (#1501).
        error = Gtk.Label(xalign=0, yalign=0, wrap=True, width_chars=44, max_width_chars=44)
        error.set_size_request(-1, error.create_pango_layout("\n\n").get_pixel_size()[1])
        area.pack_start(error, False, False, 0)
        dialog.show_all()
        return dialog, widgets, error

    def pin_dialog(self, me, change):
        module = signin_module()
        dialog, fields, error = self.signin_dialog(
            _t("Modifier le code PIN") if change else _t("Configurer un code PIN"),
            [("password", _t("Mot de passe actuel"), False), ("pin", _t("Nouveau code PIN"), True),
             ("confirm", _t("Confirmer le code PIN"), True)],
            _t("De 4 à 32 chiffres. Évitez les chiffres répétés ou qui se suivent (1111, 1234)."))
        while dialog.run() == Gtk.ResponseType.OK:
            values = {key: widget.get_text() for key, widget in fields.items()}
            problem = module.pin_problem(values["pin"]) or ("pin-mismatch" if values["pin"] != values["confirm"] else None)
            if problem is None:
                answer = module.ask("pin-set", user=me, password=values["password"], pin=values["pin"], timeout=30)
                if answer.get("ok"): break
                problem = answer.get("error")
            error.set_text(module.message(problem))
            for key in ("pin", "confirm") if problem != "password" else ("password",):
                fields[key].set_text("")
        dialog.destroy()
        self.extra_refresh()

    def signin_remove(self, me, action):
        module = signin_module()
        dialog, fields, error = self.signin_dialog(
            _t("Supprimer le code PIN") if action == "pin-remove" else _t("Supprimer les empreintes"),
            [("password", _t("Mot de passe actuel"), False)],
            _t("Confirmez votre mot de passe. Vous vous connecterez ensuite avec lui."))
        while dialog.run() == Gtk.ResponseType.OK:
            answer = module.ask(action, user=me, password=fields["password"].get_text(), timeout=60)
            if answer.get("ok"): break
            error.set_text(module.message(answer.get("error")))
            fields["password"].set_text("")
        dialog.destroy()
        self.extra_refresh()

    def finger_enroll(self, me):
        """Mot de passe, puis le doigt posé et levé plusieurs fois : la barre
        avance à chaque passage réussi (étapes annoncées par fprintd)."""
        module = signin_module()
        dialog, fields, error = self.signin_dialog(_t("Reconnaissance d’empreinte digitale"),
                                                   [("password", _t("Mot de passe actuel"), False)],
                                                   _t("Confirmez d’abord votre mot de passe."))
        password = None
        while dialog.run() == Gtk.ResponseType.OK:
            password = fields["password"].get_text()
            break
        dialog.destroy()
        if password is None: return
        import threading
        dialog = Gtk.Dialog(title=_t("Reconnaissance d’empreinte digitale"), transient_for=self, modal=True)
        cancel = dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        area = dialog.get_content_area()
        area.set_spacing(12)
        area.set_border_width(20)
        label = Gtk.Label(label=_t("Posez votre doigt sur le lecteur, puis levez-le. Recommencez jusqu’à ce que la barre soit pleine."),
                          xalign=0, wrap=True, max_width_chars=48)
        area.pack_start(label, False, False, 0)
        bar = Gtk.ProgressBar()
        area.pack_start(bar, False, False, 0)
        dialog.show_all()
        request = module.Request({"action": "fp-enroll", "user": me, "password": password})

        def event(item):
            def show():
                if item.get("event") == "stage" and item.get("total"):
                    bar.set_fraction(min(1.0, item["done"] / item["total"]))
                    label.set_text(_t("Encore une fois : posez puis levez le même doigt."))
                elif item.get("event") == "retry":
                    label.set_text(module.message("retry"))
                return False
            GLib.idle_add(show)

        def done(answer):
            if request.cancelled: return False
            if answer.get("ok"):
                bar.set_fraction(1.0)
                label.set_text(_t("Empreinte enregistrée. Posez ce doigt sur le lecteur pour vous connecter."))
            else:
                label.set_text(module.message(answer.get("error")))
            cancel.set_label(_t("Fermer"))
            return False
        threading.Thread(target=lambda: (lambda answer: GLib.idle_add(done, answer))(
            request.run(event, timeout=module.ENROLL_SECONDS + 60)), daemon=True).start()
        dialog.run()
        request.cancel()
        dialog.destroy()
        self.extra_refresh()

    # ── Écran : éclairage nocturne ──

    def sections_screens(self):
        """Chaque écran : définition, fréquence d’actualisation, échelle ; avec
        plusieurs écrans, disposition et écran principal (comme Windows 11)."""
        status = self.status
        try: count = min(4, int(status.get("display_count", "0")))
        except ValueError: count = 0
        if count < 1 or not status.get("display_1_name"): return
        names = [status.get(f"display_{n}_name", "") for n in range(1, count + 1)]
        models = display_models()
        labels = {name: screen_label(n, name, status.get(f"display_{n}_internal") == "1", models.get(name, ""))
                  for n, name in enumerate(names, 1) if name}

        def display_set(*words):
            self.execute("display-set", *words)
        if count > 1:
            self.section(_t("Plusieurs écrans"))
            box = self.card()
            layouts = [("extend", _t("Étendre ces écrans")), ("duplicate", _t("Dupliquer ces écrans"))]
            layouts += [(f"only:{name}", _t("Afficher seulement sur {name}").format(name=labels[name])) for name in names if name]
            self.combo(box, _t("Disposition"), layouts, status.get("display_layout", "extend"),
                       lambda value: display_set("layout", "only", value[5:]) if value.startswith("only:")
                       else display_set("layout", value))
            primary = next((name for n, name in enumerate(names, 1) if status.get(f"display_{n}_primary") == "1"), names[0])
            self.combo(box, _t("Écran principal"), [(name, labels[name]) for name in names if name], primary,
                       lambda value: display_set("primary", value))
        for n, name in enumerate(names, 1):
            if not name: continue
            # Un seul écran : le groupe de Windows 11, pas un second « Écran »
            # sous le titre de la page (#803).
            if count > 1:
                title = labels[name]
            else:
                title = _t("Mise à l’échelle et disposition")
                if status.get(f"display_{n}_internal") == "1": title += " · " + _t("écran intégré")
            self.section(title)
            box = self.card()
            if count > 1:
                self.hint(_t("Connecteur {name}").format(name=name), box)
            modes = [m for m in status.get(f"display_{n}_modes", "").split(",") if m]
            if modes:
                mode = status.get(f"display_{n}_mode") or modes[0]
                self.combo(box, _t("Définition de l’écran"), [(m, m.replace("x", " × ")) for m in modes],
                           mode, lambda value, name=name, old=mode: self.display_change("mode", name, old, value))
            rates = [r for r in status.get(f"display_{n}_rates", "").split(",") if r]
            # Une seule fréquence (VM, écran 60 Hz) : rien à choisir, ligne masquée.
            if len(rates) > 1:
                rate_names = {}
                for rate in rates: rate_names.setdefault(rate_label(rate), rate)
                choices = [("auto", _t("Automatique"))] + [(rate, label) for label, rate in rate_names.items()]
                active = "auto" if status.get(f"display_{n}_rate_auto", "1") == "1" else status.get(f"display_{n}_rate")
                self.combo(box, _t("Fréquence d’actualisation"), choices, active if active in dict(choices) else "auto",
                           lambda value, name=name: display_set("rate", name, value),
                           _t("Plus elle est élevée, plus les mouvements sont fluides (jeux, défilement)."))
            scales = [("auto", _t("Automatique"))] + [(v, f"{round(float(v) * 100)} %") for v in DISPLAY_SCALES]
            current = "auto" if status.get(f"display_{n}_scale_auto", "1") == "1" else status.get(f"display_{n}_scale", "auto")
            self.combo(box, _t("Échelle"), scales, current,
                       lambda value, name=name, old=current: self.display_change("scale", name, old, value))
        if status.get("display_restart_hint") == "1":
            self.hint(_t("La nouvelle échelle s’applique complètement à la prochaine ouverture de session."))

    # Échelle et définition : « Conserver ce réglage ? » avec compte à rebours
    # (#1343). Un réglage qui rend l'écran inutilisable (fenêtre plus grande
    # que l'écran, définition non affichée) revient tout seul au précédent.
    DISPLAY_KEEP_SECONDS = 15

    def display_change(self, what, name, old, new):
        if new == old: return
        self.execute("display-set", what, name, new)
        if self.process is None: return  # opération refusée ou déjà en cours
        GLib.timeout_add(200, self.display_keep_wait, what, name, old)

    def display_keep_wait(self, what, name, old):
        if self.process is not None or self.busy: return True
        self.display_keep(what, name, old)
        return False

    def display_keep(self, what, name, old):
        dialog = Gtk.Dialog(title=_t("Affichage"), transient_for=self, modal=True)
        # Centré sur l'écran : la fenêtre des Paramètres peut le dépasser.
        dialog.set_position(Gtk.WindowPosition.CENTER_ALWAYS)
        dialog.set_keep_above(True)
        dialog.add_button(_t("Rétablir"), Gtk.ResponseType.CANCEL)
        keep = dialog.add_button(_t("Conserver"), Gtk.ResponseType.OK)
        keep.get_style_context().add_class("suggested-action")
        # Entrée et Échap rétablissent : seul un clic voulu conserve.
        dialog.set_default_response(Gtk.ResponseType.CANCEL)
        area = dialog.get_content_area()
        area.set_border_width(16)
        area.set_spacing(8)
        label = Gtk.Label(xalign=0, wrap=True, max_width_chars=36)
        area.pack_start(label, False, False, 0)
        left = [self.DISPLAY_KEEP_SECONDS]
        running = [True]

        def tick():
            if left[0] <= 0:
                running[0] = False
                dialog.response(Gtk.ResponseType.CANCEL)
                return False
            label.set_text(_t("Conserver ce réglage d’affichage ? Retour au précédent dans {n} s.").format(n=left[0]))
            left[0] -= 1
            return True
        tick()
        source = GLib.timeout_add_seconds(1, tick)
        self.display_keep_dialog = dialog
        dialog.show_all()
        answer = dialog.run()
        if running[0]:
            GLib.source_remove(source)
        dialog.destroy()
        self.display_keep_dialog = None
        if answer != Gtk.ResponseType.OK:
            self.execute("display-set", what, name, old)
        return answer == Gtk.ResponseType.OK

    def sections_display(self):
        self.section_brightness()
        self.sections_screens()
        state = ambiance_status()
        # Pilote sans rampe gamma (certaines VM) : section masquée.
        if state.get("supported") != "1": return
        tool = ambiance_tool()
        self.section(_t("Éclairage nocturne"), _t("Des couleurs plus chaudes le soir reposent les yeux et aident à s’endormir."))
        box = self.card()
        self.switch(box, _t("Activer maintenant"), state.get("nightlight") == "on",
                    lambda on: self.tool(tool + ["set", "NIGHTLIGHT", "on" if on else "off"], refresh=False))
        try: strength = int(state.get("strength", "50"))
        except ValueError: strength = 50
        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 0, 100, 5)
        scale.set_value(strength)
        scale.set_size_request(240, -1)
        scale.set_draw_value(False)
        pending = {}

        def moved(widget):
            # Valeur envoyée quand le curseur s’arrête, pas à chaque pixel.
            if pending.get("id"): GLib.source_remove(pending["id"])
            def send():
                pending["id"] = None
                self.tool(tool + ["set", "STRENGTH", str(int(widget.get_value()))], refresh=False)
                return False
            pending["id"] = GLib.timeout_add(250, send)
        scale.connect("value-changed", moved)
        self.row(box, _t("Intensité"), scale)
        sunset, sunrise = state.get("sunset", "20:00"), state.get("sunrise", "07:00")
        schedule = state.get("schedule") if state.get("schedule") in ("off", "sun", "manual") else "off"
        self.combo(box, _t("Planifier l’éclairage nocturne"),
                   [("off", _t("Jamais")),
                    ("sun", _t("Du coucher au lever du soleil ({sunset} – {sunrise})").format(sunset=sunset, sunrise=sunrise)),
                    ("manual", _t("Définir les heures"))], schedule,
                   lambda value: self.tool(tool + ["set", "SCHEDULE", value], refresh=False,
                                           after=lambda: self.select(self.nav, None)))
        if schedule == "sun":
            self.hint(_t("Heures calculées pour votre fuseau horaire, sans connexion à Internet.")
                      if state.get("sun_known") == "1" else _t("Fuseau horaire sans coordonnées : 20:00 – 07:00 par défaut."), box)
        if schedule == "manual":
            for title, key, value in ((_t("Activer à"), "FROM", state.get("from", "21:00")),
                                      (_t("Désactiver à"), "TO", state.get("to", "07:00"))):
                entry = Gtk.Entry(text=value, width_chars=6, max_length=5)
                entry.connect("activate", lambda widget, k=key: self.tool(tool + ["set", k, widget.get_text()], refresh=False))
                self.row(box, title, entry)

    # ── Jeux : bibliothèque, temps de jeu, dossiers de jeux ──

    def page_games(self):
        games = games_module()
        if games is None: return
        config = games.load_config()

        def change(edit):
            games.update_config(edit)
            GLib.idle_add(self.extra_refresh)

        def setter(key, on):
            def edit(c): c[key] = "1" if on else "0"
            change(edit)
        self.section(_t("Bibliothèque de jeux"), _t("L’application Jeux rassemble vos jeux Windows installés : GOG, itch.io, dossiers de jeux et programmes 3D."))
        box = self.card()
        self.actions(box, [(_t("Ouvrir Jeux"), lambda: subprocess.Popen(
            ["/usr/bin/python3", str(games.APP_PATH)], start_new_session=True,
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))])
        self.switch(box, _t("Rechercher les nouveaux jeux à l’ouverture"), config["AUTOSCAN"] == "1",
                    lambda on: setter("AUTOSCAN", on))
        self.switch(box, _t("Compter le temps de jeu"), config["PLAYTIME"] == "1",
                    lambda on: setter("PLAYTIME", on), _t("Enregistré sur ce PC uniquement, pour chaque jeu lancé."))

        def forget():
            if self.confirm(_t("Effacer le temps de jeu de tous les jeux ?")):
                games.forget_playtime()
        self.actions(box, [(_t("Effacer le temps de jeu"), forget, games.data_dir().is_dir())])
        self.section(_t("Dossiers de jeux"), _t("Toujours parcourus : C:\\Games, C:\\Jeux, C:\\GOG Games, Program Files et les jeux itch.io. Ajoutez ici un disque ou un dossier où vous rangez d’autres jeux."))
        box = self.card()
        if not config["FOLDER"]: self.hint(_t("Aucun dossier ajouté."), box)
        for folder in config["FOLDER"]:
            remove = Gtk.Button(label=_t("Retirer"))
            remove.connect("clicked", lambda *_, f=folder: change(lambda c: c["FOLDER"].remove(f) if f in c["FOLDER"] else None))
            self.row(box, folder, remove)

        def pick():
            dialog = Gtk.FileChooserNative.new(_t("Choisir un dossier"), self, Gtk.FileChooserAction.SELECT_FOLDER, None, None)
            if dialog.run() == Gtk.ResponseType.ACCEPT and dialog.get_filename():
                chosen = dialog.get_filename()
                change(lambda c: chosen in c["FOLDER"] or c["FOLDER"].append(chosen))
            dialog.destroy()
        self.actions(box, [(_t("Ajouter un dossier…"), pick)])
        if config["HIDDEN"]:
            self.section(_t("Jeux retirés de la bibliothèque"))
            box = self.card()
            for exe in config["HIDDEN"][:50]:
                restore = Gtk.Button(label=_t("Remettre"))
                restore.connect("clicked", lambda *_, e=exe: change(lambda c: e in c["HIDDEN"] and c["HIDDEN"].remove(e)))
                self.row(box, Path(exe).name, restore, exe)
        self.section(_t("Performances en jeu"), _t("Le mode jeu, le choix de la carte graphique et la superposition de performances s’appliquent tout seuls à chaque jeu."))
        box = self.card()
        self.actions(box, [(_t("Mode jeu (Processeur)"), lambda: GLib.idle_add(self.open_page, 19)),
                           (_t("Superposition et carte graphique (Graphismes)"), lambda: GLib.idle_add(self.open_page, 24))])

    # ── Graphismes : overlay de performances en jeu ──

    def sections_graphics(self):
        status = self.status
        # Pilote de la carte, NVIDIA propriétaire, VA-API/NVENC (#matériel réel).
        hardware = hardware_page()
        if hardware is not None: hardware.gpu_section(self)
        self.section(_t("Superposition de performances en jeu"))
        box = self.card()
        enabled = status.get("overlay_enabled") == "1"
        self.switch(box, _t("Afficher la superposition dans les jeux"), enabled,
                    lambda on: self.execute("overlay-on" if on else "overlay-off"))
        if not enabled: return
        self.combo(box, _t("Raccourci clavier"), [(k, _t(v)) for k, v in OVERLAY_KEYS], status.get("overlay_hotkey") or "shift-f12",
                   lambda value: self.execute("overlay-key-" + value))
        self.combo(box, _t("Position"), [(k, _t(v)) for k, v in OVERLAY_POSITIONS], status.get("overlay_position") or "top-left",
                   lambda value: self.execute("overlay-pos-" + value))
        self.switch(box, _t("Afficher au lancement d’un jeu"), status.get("overlay_autoshow") == "1",
                    lambda on: self.execute("overlay-auto-on" if on else "overlay-auto-off"))

    # ── Écran : luminosité (winlux-brightness), cachée sans contrôle réel ──

    def section_brightness(self):
        tool = brightness_tool()
        state = brightness_state(tool)
        if state.get("method") in (None, "none") or state.get("percent") is None: return
        self.section(_t("Luminosité et couleur"))
        box = self.card()
        scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 5, 100, 1)
        scale.set_name("winlux-brightness")
        scale.set_value(int(state["percent"]))
        scale.set_size_request(240, -1)
        scale.set_draw_value(True)
        scale.set_value_pos(Gtk.PositionType.RIGHT)
        scale.get_accessible().set_name(_t("Luminosité de l’écran, en pourcentage"))
        pending = {}

        def moved(widget):
            # Valeur envoyée quand le curseur s’arrête, pas à chaque pixel.
            if pending.get("id"): GLib.source_remove(pending["id"])
            def send():
                pending["id"] = None
                self.tool(tool + ["set", str(int(widget.get_value()))], refresh=False)
                return False
            pending["id"] = GLib.timeout_add(150, send)
        scale.connect("value-changed", moved)
        self.brightness_scale = scale
        hint = {"backlight": None, "ddc": _t("Écran réglé par son câble (DDC/CI)."),
                "soft": _t("Cet écran n’a pas de rétroéclairage pilotable : Winlux assombrit l’image.")}.get(state["method"])
        self.row(box, _t("Luminosité"), scale, hint)

    # ── Réseau : carte de connexion et accès aux pages voisines (#898) ──

    def sections_network(self):
        title, subtitle, glyph = network_summary(self.status)
        _, self.network_hero = self.hero(glyph, title, subtitle,
                                         [(_t("Renouveler la connexion"), lambda: self.execute("network-renew"))])
        self.network_profile_card()
        rows = [(PAGE_WIFI, "wifi", _t("Wi-Fi"), _t("Choisir un réseau, entrer sa clé, WPS, réseaux cachés et mode avion.")),
                (PAGE_VPN, "vpn", _t("VPN"), _t("Ajouter, connecter et déconnecter un VPN.")),
                (PAGE_HOTSPOT, "hotspot", _t("Point d’accès sans fil mobile"), _t("Partager la connexion de ce PC en Wi-Fi.")),
                (PAGE_NETDRIVES, "drive", _t("Lecteurs réseau"), _t("Dossiers partagés d’autres PC, ouverts dans l’Explorateur.")),
                (PAGE_SHARING, "share", _t("Partage et transfert"), _t("Partager un dossier, envoyer des fichiers à un PC proche."))]
        rows = [row for row in rows if row[0] not in self.hidden_pages and page_available(row[0], self.status)]
        if not rows: return
        box = self.card()
        box.set_spacing(0)
        for page, icon, name, text in rows:
            self.nav_row(box, icon, name, text, page)

    def network_profile_card(self):
        """Réseau public ou privé (#1103), comme Windows 11 : le pare-feu,
        le partage de dossiers et la découverte en dépendent."""
        current = firewall_profile()
        box = self.card()
        self.combo(box, _t("Type de profil réseau"),
                   [("private", _t("Réseau privé")), ("public", _t("Réseau public"))], current,
                   lambda value: value != firewall_profile() and self.execute(f"firewall-profile-{value}"),
                   _t("Public : ce PC n’est pas visible des autres et ses dossiers partagés sont inaccessibles (café, gare, hôtel). Privé : réseau de confiance, à la maison ou au travail."))

    def refresh_network_hero(self, status):
        title, subtitle, glyph = network_summary(status)
        labels = getattr(self, "network_hero", None)
        if labels and (labels[0].get_label(), labels[1].get_label()) != (title, subtitle):
            labels[0].set_label(title)
            labels[1].set_label(subtitle)

    # ── VPN (winlux-vpn) et point d’accès sans fil mobile (winlux-hotspot), #660 ──

    def page_vpn(self):
        module = vpn_page()
        if module is not None:
            self.vpn_panel = module.page(self)

    def page_hotspot(self):
        module = hotspot_page()
        if module is not None:
            self.hotspot_panel = module.page(self)

    def page_storage(self):
        module = storage_page()
        if module is not None:
            self.storage_panel = module.page(self)

    # ── Wi-Fi : réseaux, clé de sécurité, WPS, réseaux cachés (winlux-wifi) ──

    def page_wifi(self):
        module = wifi_page()
        if module is not None:
            self.wifi_panel = module.page(self)

    # ── Certificats : autorités ajoutées, heure, test d'un site (winlux-certificates) ──

    def page_certificates(self):
        module = certificates_page()
        if module is not None:
            self.certificates_panel = module.page(self)

    # ── Mises à jour : secours et restauration, dans la page ──

    def sections_recovery(self):
        # Vue Historique de la page Mises à jour : pas de secours en dessous.
        if getattr(self, "update_view", "main") == "history": return
        self.section(_t("Secours et restauration"))
        box = self.card()
        # La version précédente est sur la ligne « Revenir à la version
        # précédente » de la page (winlux-update-page), relue à chaque relevé
        # avec la carte d'état : un seul avis (#636).
        self.row(box, _t("Si le bureau ne démarre plus"), None,
                 _t("Choisissez « Winlux secours » au démarrage, ou démarrez sur la clé USB d’installation. Gardez une copie de vos documents sur un autre support."))
        if page_available(PAGE_RECOVERY):
            self.actions(box, [(_t("Réinitialiser ce PC et clé de secours"), lambda: self.open_page(PAGE_RECOVERY))])

    # ── Récupération : réinitialiser ce PC, clé de secours (#283) ──

    def page_recovery(self):
        module = reset_page()
        if module is not None:
            self.recovery_panel = module.RecoveryPanel(self)

    # ── Matériel et pilotes : diagnostic et pilotes recommandés ──

    def page_hardware(self):
        module = hardware_page()
        if module is not None: module.page(self)

    # ── Signaler un problème ──

    def page_report(self):
        status = self.status
        self.hint(_t("Décrivez ce qui s’est passé, ajoutez une capture si vous voulez : Winlux joint le journal et le matériel pour les développeurs."))
        box = self.card()
        self.actions(box, [(_t("Signaler un problème"), lambda: self.spawn(["winlux-report"])),
                           (_t("Dernier plantage"), lambda: self.spawn(["winlux-report", "--crash", "--force"])),
                           (_t("Rapports enregistrés"), lambda: self.spawn(["winlux-report", "--open-saved"])),
                           # Issues envoyées et leur état (#1052).
                           (_t("Mes signalements"), lambda: self.spawn(["winlux-report", "--mine"]))])
        # Compte GitHub de l'utilisateur (#725) : connexion dans la fenêtre de
        # winlux-report, qui garde le jeton dans le compte (0600).
        self.section(_t("Compte GitHub"))
        box = self.card()
        login = report_account()
        if login:
            self.row(box, _t("Connecté en tant que"), Gtk.Label(label="@" + login),
                     _t("Vos rapports partent directement sur GitHub, sous votre nom, quand vous cliquez « Envoyer »."))
            self.actions(box, [(_t("Changer de compte"), lambda: self.tool(["winlux-report", "--account-connect"])),
                               # Révoque le jeton chez GitHub après confirmation (#1051).
                               (_t("Se déconnecter"), lambda: self.tool(["winlux-report", "--account-disconnect"]))])
        else:
            self.hint(_t("Connectez votre compte GitHub pour envoyer vos rapports directement depuis Winlux. Sans compte, chaque rapport s’ouvre, prérempli, sur le site GitHub."), box)
            self.actions(box, [(_t("Se connecter avec GitHub"), lambda: self.tool(["winlux-report", "--account-connect"])),
                               (_t("Créer un compte GitHub gratuitement"), lambda: self.spawn(["xdg-open", GITHUB_SIGNUP_URL]))])
        self.section(_t("Préférences"))
        box = self.card()
        self.switch(box, _t("Proposer un rapport après un plantage"), status.get("report_offer") != "off",
                    lambda on: self.execute("report-offer-on" if on else "report-offer-off"))
        self.switch(box, _t("Masquer les informations personnelles"), status.get("report_redact") != "off",
                    lambda on: self.execute("report-redact-on" if on else "report-redact-off"),
                    _t("Nom d’utilisateur, adresses et chemins personnels sont remplacés dans le rapport."))
        mode = status.get("report_mode") if status.get("report_mode") in ("browser", "file") else "auto"
        self.combo(box, _t("Envoi du rapport"), [(k, _t(v)) for k, v in REPORT_MODES], mode,
                   lambda value: self.execute("report-mode-" + value))
        # Envoi automatique des plantages (#438) : AUTO=default = actif
        # seulement avec le jeton du système ; l'installateur règle on/off.
        token = status.get("report_token") == "1" or report_token_file().exists()
        setting = status.get("report_auto") or "default"
        active = setting == "on" or (setting == "default" and token)
        self.section(_t("Envoi automatique des plantages"))
        box = self.card()
        self.switch(box, _t("Envoyer automatiquement les plantages"), active,
                    lambda on: self.execute("report-auto-on" if on else "report-auto-off"),
                    _t("Au démarrage suivant, en arrière-plan et sans fenêtre : rapport anonymisé (pas de noms de fichiers personnels, de mots de passe, de nom de réseau Wi-Fi ni d’adresses)."))
        waiting = report_queue_size()
        if waiting:
            self.row(box, _t("Rapports en attente d’envoi"), Gtk.Label(label=str(waiting)),
                     _t("Ils partiront au prochain démarrage connecté à Internet."))
            if login and not token and status.get("report_relay") != "1":
                # Sans jeton du système, le compte relié peut les envoyer,
                # après une confirmation qui les liste (#1052).
                self.actions(box, [(_t("Envoyer avec mon compte GitHub…"),
                                    lambda: self.tool(["winlux-report", "--send-queue"]))])
        if not token and status.get("report_relay") != "1":
            self.hint(_t("Aucun service d’envoi n’est encore configuré : les rapports restent sur ce PC."), box)
        # Jeton GitHub du système : réservé aux développeurs (#1323), replié
        # par défaut ; la page commence par « Signaler un problème », un
        # formulaire sans jeton ni dépôt à saisir.
        developer = Gtk.Expander(label=_t("Options pour les développeurs"))
        developer.set_expanded(bool(token))
        inner = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8, margin_top=8)
        self.hint(_t("Un jeton GitHub du système envoie les plantages sans compte. Inutile pour signaler un problème."), inner)
        self.actions(inner, [(_t("Jeton GitHub…"), self.report_token_dialog),
                             (_t("Oublier le jeton"), lambda: self.execute("report-token-forget"), token)])
        developer.add(inner)
        box.pack_start(developer, False, False, 0)

    def report_token_dialog(self):
        """Jeton GitHub du système (droit Issues : lecture et écriture) : passé
        à root par l’entrée standard, gardé en 0600 root, jamais lisible par
        un compte ni par un .exe."""
        dialog = Gtk.Dialog(title=_t("Jeton GitHub"), transient_for=self, modal=True)
        dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        dialog.add_button(_t("Valider"), Gtk.ResponseType.OK)
        dialog.set_default_response(Gtk.ResponseType.OK)
        area = dialog.get_content_area()
        area.set_spacing(8)
        area.set_border_width(16)
        self.hint(_t("Jeton « fine-grained » limité au dépôt Univers4craft/winlux, permission Issues en lecture et écriture."), area)
        create = Gtk.Button(label=_t("Créer le jeton sur GitHub"))
        create.connect("clicked", lambda *_: self.spawn(["xdg-open", REPORT_TOKEN_URL]))
        create.set_halign(Gtk.Align.START)
        area.pack_start(create, False, False, 0)
        entry = Gtk.Entry(visibility=False, activates_default=True)
        entry.get_accessible().set_name(_t("Jeton GitHub"))
        area.pack_start(entry, False, False, 0)
        self.hint(_t("Seul le système le lit : ni votre compte ni les programmes Windows n’y ont accès."), area)
        error = Gtk.Label(xalign=0, wrap=True)
        area.pack_start(error, False, False, 0)
        dialog.show_all()
        while dialog.run() == Gtk.ResponseType.OK:
            result = subprocess.run(["winlux-control", "report-token-set"], input=entry.get_text() + "\n",
                                    capture_output=True, text=True)
            entry.set_text("")
            if result.returncode == 0:
                break
            error.set_text(_t("Jeton refusé : vérifiez qu’il commence par github_pat_ et que l’administrateur a confirmé."))
        dialog.destroy()
        self.extra_refresh()

    # ── Imprimantes et scanners (CUPS) ──

    @staticmethod
    def printers_state():
        """(imprimante par défaut, imprimantes) d'après CUPS ; lent quand
        cupsd tarde à répondre, donc lu hors du fil GTK (#3021)."""
        default = run(["lpstat", "-d"], timeout=3)
        default = default.stdout.split(":", 1)[-1].strip() if default and ":" in default.stdout else ""
        listed = run(["lpstat", "-e"], timeout=3)
        return default, tuple(listed.stdout.split() if listed else ())

    def page_printers(self):
        state = self.status_later("printers", self.printers_state)
        default, printers = state or ("", ())
        self.section(_t("Imprimantes installées"))
        box = self.card()
        if state is None: self.hint(_t("Recherche des imprimantes…"), box)
        elif not printers: self.hint(_t("Aucune imprimante pour l’instant."), box)
        for name in printers:
            line = Gtk.Box(spacing=6)
            for title, args, show in ((_t("Par défaut"), ["lpoptions", "-d", name], name != default),
                                      (_t("Page de test"), ["lp", "-d", name, "/usr/share/cups/data/testprint"],
                                       Path("/usr/share/cups/data/testprint").is_file()),
                                      (_t("Annuler les impressions"), ["cancel", "-a", name], True),
                                      (_t("Supprimer"), ["lpadmin", "-x", name], True)):
                if not show: continue
                button = Gtk.Button(label=title)
                button.connect("clicked", lambda *_, a=args: self.tool(a))
                line.pack_start(button, False, False, 0)
            self.row(box, name, line, _t("Imprimante par défaut") if name == default else None)
        if not have("lpinfo"): return
        self.section(_t("Ajouter une imprimante"), _t("Imprimantes du réseau et USB trouvées par CUPS (pilote sans installation)."))
        box = self.card()
        self.printer_list = Gtk.ComboBoxText()
        self.row(box, _t("Appareil"), self.printer_list)
        # Recherche dès l'ouverture, hors du fil GTK : une imprimante branchée
        # apparaît sans cliquer sur « Rechercher » (Forgejo #164).
        devices = self.status_later("printer-devices", self.printer_devices)
        if devices is None: self.hint(_t("Recherche des imprimantes branchées…"), box)
        elif devices and devices[0] is not None: self.fill_printers(devices)
        self.actions(box, [(_t("Rechercher"), self.find_printers),
                           (_t("Ajouter"), self.add_printer)])

    @staticmethod
    def printer_devices():
        """Imprimantes que CUPS voit : tuple de (uri, libellé, device-id), ou
        (None, message) si la recherche est refusée. `lpinfo -l -v` donne le
        nom lisible (« make-and-model ») et l'identifiant IEEE 1284 qui sert
        à choisir le pilote (Forgejo #162, #163)."""
        try:
            found = subprocess.run(["lpinfo", "-l", "-v"], capture_output=True, text=True, timeout=30)
        except (OSError, subprocess.SubprocessError) as error:
            return (None, str(error))
        if found.returncode:
            # « Interdit » (compte hors de lpadmin, #622) ou CUPS arrêté : la
            # vraie raison, pas « vérifiez qu'elle est allumée ».
            return (None, (found.stderr or found.stdout).strip()[-500:] or f"lpinfo : code {found.returncode}")
        devices, current = [], None
        for line in found.stdout.splitlines():
            key, _, value = line.strip().partition(" = ")
            if line.startswith("Device: uri = "):
                current = {"uri": line[len("Device: uri = "):].strip()}
                devices.append(current)
            elif current is not None and key in ("info", "make-and-model", "device-id"):
                current[key] = value.strip()
        result = []
        for device in devices:
            uri = device["uri"]
            if "://" not in uri or uri.startswith(("file:", "beh:", "cups-pdf:")): continue
            name = device.get("make-and-model") or device.get("info") or uri
            if name.lower() == "unknown": name = device.get("info") or uri
            where = _t("USB") if uri.startswith("usb:") else _t("réseau")
            result.append((uri, f"{name} ({where})", device.get("device-id", "")))
        return tuple(result)

    @staticmethod
    def printer_driver(uri, device_id):
        """Pilote pour lpadmin -m : IPP Everywhere seulement pour une
        imprimante IPP (réseau ou IPP sur USB) ; sinon le pilote que CUPS
        associe à l'identifiant de l'imprimante, puis un pilote générique
        d'après les langages qu'elle annonce (CMD:). None : aucun (Forgejo #162)."""
        scheme = uri.split(":", 1)[0].lower()
        if scheme in ("ipp", "ipps") or (scheme == "dnssd" and "._ipp" in uri):
            return "everywhere"
        if device_id:
            match = run(["lpinfo", "--device-id", device_id, "-m"], timeout=30)
            for line in (match.stdout.splitlines() if match and not match.returncode else ()):
                if line.split():
                    return line.split()[0]
        fields = dict(part.split(":", 1) for part in device_id.split(";") if ":" in part)
        languages = {item.strip().upper() for item in
                     (fields.get("CMD") or fields.get("COMMAND SET") or "").split(",")}
        models = run(["lpinfo", "-m"], timeout=30)
        listed = models.stdout if models and not models.returncode else ""
        for wanted, ppd in ((("POSTSCRIPT", "PS", "POSTSCRIPT2", "BR-SCRIPT"), "drv:///sample.drv/generic.ppd"),
                            (("PDF",), "Generic-PDF_Printer-PDF.ppd"),
                            (("PCL", "PCL5", "PCL5E", "PCLXL", "PCL6"), "drv:///sample.drv/generpcl.ppd")):
            if languages & set(wanted):
                for line in listed.splitlines():
                    if line.split() and line.split()[0].endswith(ppd.split("/")[-1]):
                        return line.split()[0]
        return None

    def fill_printers(self, devices):
        self.printer_list.remove_all()
        self.printer_ids = {}
        for uri, label, device_id in devices:
            self.printer_list.append(uri, label)
            self.printer_ids[uri] = (label, device_id)
        if devices: self.printer_list.set_active(0)

    def find_printers(self):
        devices = self.printer_devices()
        if devices and devices[0] is None:
            self.show_error(_t("Ajouter une imprimante"), _t("Le service d’impression a refusé la recherche :") + " " + devices[1])
            return
        self.__dict__.get("_later", {}).get("known", {})["printer-devices"] = devices
        self.fill_printers(devices)
        if not devices:
            self.show_error(_t("Ajouter une imprimante"), _t("Aucune imprimante trouvée. Vérifiez qu’elle est allumée et branchée."))

    def add_printer(self):
        uri = self.printer_list.get_active_id()
        if not uri: return
        label, device_id = getattr(self, "printer_ids", {}).get(uri, (uri, ""))
        driver = self.printer_driver(uri, device_id)
        if driver is None:
            self.show_error(_t("Ajouter une imprimante"),
                            _t("Aucun pilote installé ne convient à « {name} ». La page Matériel et pilotes installe les pilotes d’imprimantes.").format(name=label))
            return
        base = label.rsplit(" (", 1)[0] if label != uri else uri.split("://", 1)[-1]
        name = re.sub(r"[^A-Za-z0-9_-]+", "_", base)[:40].strip("_") or "Imprimante"
        self.tool(["lpadmin", "-p", name, "-E", "-v", uri, "-m", driver, "-D", base[:127]])

    # ── Bureau à distance ──

    def page_remote(self):
        if have("winlux-remote-config"): run(["winlux-remote-config", "status"], timeout=5)
        info = keyvals(read(RUN / "remote.txt"))
        enabled = info.get("enabled") == "1"
        box = self.card()
        self.switch(box, _t("Bureau à distance"), enabled, lambda on: self.execute("remote-enable" if on else "remote-disable"),
                    _t("Permet de prendre la main sur ce PC depuis un autre ordinateur du réseau."))
        if not enabled: return
        clients = info.get("clients", "0")
        state = _t("Service arrêté") if info.get("running") != "1" else (
            _t("En attente de connexion") if clients in ("", "0") else _t("{count} connexion(s) en cours").format(count=clients))
        address = f"{info.get('address') or _t('ce PC')}:{info.get('port', '5900')}"
        self.row(box, _t("Adresse"), None, address + " · " + state)
        if info.get("fingerprint"): self.row(box, _t("Empreinte"), None, info["fingerprint"])
        self.switch(box, _t("Affichage seul (sans souris ni clavier)"), info.get("view_only") == "1",
                    lambda on: self.execute("remote-view-only" if on else "remote-full-control"))
        self.switch(box, _t("Compatibilité VNC classique"), info.get("legacy") == "1",
                    lambda on: self.execute("remote-legacy-on" if on else "remote-legacy-off"),
                    _t("Mot de passe : {password}").format(password=info["legacy_password"]) if info.get("legacy_password") else None)
        self.actions(box, [("Port −", lambda: self.execute("remote-port-down")), ("Port 5900", lambda: self.execute("remote-port-default")),
                           ("Port +", lambda: self.execute("remote-port-up"))])
        accounts = [line.split("=", 1)[1].split("|")[0] for line in read(RUN / "remote.txt").splitlines()
                    if line.startswith("account=") and line.endswith("|1")]
        if accounts:
            self.section(_t("Comptes autorisés"))
            box = self.card()
            allowed = info.get("allowed", "").split(",")
            for name in accounts:
                self.switch(box, name, name in allowed, lambda on, n=name: self.execute("remote-allow" if on else "remote-deny", n))

    # ── Assistant IA (#286) : Claude, ChatGPT, IA locale, tous désactivés par défaut ──

    ASSISTANTS = (
        ("claude", "Claude",
         "Le modèle d’Anthropic, avec votre compte Claude. Le plus fin pour expliquer pourquoi un programme .exe ne s’ouvre pas.",
         "À l’activation, Claude Code est téléchargé s’il manque (environ 300 Mo), puis vous vous connectez à votre compte Claude (Google, e-mail…)."),
        ("chatgpt", "ChatGPT",
         "Le modèle d’OpenAI, avec votre compte ChatGPT.",
         "À l’activation, Codex, l’outil officiel d’OpenAI, est téléchargé (environ 170 Mo), puis vous vous connectez à votre compte ChatGPT (Google, e-mail…)."),
        ("local", "IA locale",
         "Une petite IA qui tourne sur ce PC, sans compte ni Internet. Trois agents : retrouver un fichier et l’ouvrir dans l’Explorateur, changer un réglage, aider sur un programme.",
         ""),
    )

    def page_assistant(self):
        import sys, threading
        module = assistant_module()
        module.protect_credentials()
        self.hint(_t("Un bouton dans la barre des tâches, et Windows+C, pour poser une question sur Winlux. Activez un ou plusieurs assistants ; s’il y en a plusieurs, on choisit dans le panneau."))
        for key, name, text, before in self.ASSISTANTS:
            backend = module.provider(key)
            if not backend.supported(): continue  # matériel trop juste : option cachée, pas grisée
            enabled = module.is_enabled(key)
            running = self.assistant_setup_running(key)
            box = self.card()
            self.switch(box, _t(name), enabled or running, lambda on, k=key: self.assistant_toggle(k, on), _t(text))
            if running and not enabled:
                # Page reconstruite pendant qu'une autre activation se termine.
                self.hint(_t("Activation en cours dans sa fenêtre."), box)
                self.actions(box, [(_t("Afficher la fenêtre d’activation"), lambda k=key: self.assistant_toggle(k, True))])
                continue
            if not enabled:
                # IA locale : modèle choisi pour ce PC et ce qu'il coûte (#928).
                self.hint(module.plan_text(backend.plan()) if not backend.remote else _t(before), box)
                continue
            account = Gtk.Label(label=_t("Vérification de la connexion…"), xalign=0)
            account.get_style_context().add_class("subtitle")
            if backend.remote:
                self.row(box, _t("Compte {name}").format(name=name), account)
                buttons = self.actions(box, [(_t("Ouvrir l’assistant"), lambda k=key: self.assistant_open(k)),
                                             (_t("Se déconnecter"), lambda k=key: self.tool([sys.executable, module.__file__, "--deconnecter", k]))])
            else:
                self.row(box, _t("Modèle"), account)
                buttons = self.actions(box, [(_t("Ouvrir l’assistant"), lambda k=key: self.assistant_open(k)),
                                             (_t("Supprimer l’IA locale"), lambda: self.tool([sys.executable, module.__file__, "--supprimer", "local"]))])

            def checked(status, account=account, buttons=buttons, key=key, backend=backend):
                if not status.get("installed"): text = _t("Pas encore téléchargé")
                elif not backend.remote: text = module.local_model_text()
                elif status.get("loggedIn"):
                    who = module.account_name(status)
                    text = _t("Connecté : {account}").format(account=who) if who else _t("Connecté au compte")
                else: text = _t("Non connecté")
                if account.get_toplevel() is not None: account.set_text(text)
                if not status.get("loggedIn"):
                    for child in buttons.get_children(): child.destroy()
                    login = Gtk.Button(label=_t("Se connecter au compte") if backend.remote and status.get("installed") else _t("Terminer l’installation"))
                    login.connect("clicked", lambda *_: self.assistant_toggle(key, True))
                    buttons.pack_start(login, False, False, 0)
                    login.show()
                return False
            threading.Thread(target=lambda b=backend, c=checked: GLib.idle_add(c, b.status()), daemon=True).start()
        self.section(_t("Ce qui est envoyé"))
        box = self.card()
        for text in ("Claude et ChatGPT : seuls votre question et la conversation en cours partent vers Anthropic ou OpenAI. Rien n’est gardé sur ce PC une fois la fenêtre fermée.",
                     "Ils ne lisent rien et ne changent rien tout seuls : chaque lecture (journal d’un programme, recherche de fichier) vous montre le texte exact avant l’envoi.",
                     "IA locale : rien ne quitte ce PC. Ce qu’elle lit (recherche de fichier, journal) vous est montré.",
                     "Pour les trois, chaque action (réglage, dossier, page des Paramètres) attend votre clic sur « Faire ».",
                     "Les connexions à vos comptes sont gardées dans votre dossier personnel, lisibles par vous seul.",
                     "Désactivé, un assistant n’apparaît nulle part et rien ne tourne."):
            self.hint(_t(text), box)

    def assistant_open(self, key):
        import sys
        module = assistant_module()
        module.write_config(current=key)
        self.spawn([sys.executable, module.__file__])

    def assistant_setup_running(self, key):
        process = getattr(self, "assistant_setups", {}).get(key)
        return process is not None and process.poll() is None

    def assistant_toggle(self, key, on):
        """Activer ouvre la fenêtre de configuration (téléchargement, connexion) ;
        l’assistant n’est activé qu’une fois tout prêt. Désactiver est immédiat.
        Chaque assistant a sa propre fenêtre (#910) : activer ChatGPT pendant que
        celle de Claude est ouverte ne doit pas être ignoré en silence."""
        import sys
        module = assistant_module()
        setups = self.__dict__.setdefault("assistant_setups", {})
        if not on:
            process = setups.pop(key, None)
            if process is not None and process.poll() is None: process.terminate()
            self.tool([sys.executable, module.__file__, "--desactiver", key])
            return
        command = [sys.executable, module.__file__, "--configurer", key]
        if self.assistant_setup_running(key):
            self.spawn(command)  # la fenêtre déjà ouverte revient devant
            return
        try:
            process = setups[key] = subprocess.Popen(command, start_new_session=True)
        except OSError as error:
            self.show_error(_t("L’opération a échoué"), str(error))
            return

        def wait():
            if process.poll() is None: return True
            if setups.get(key) is process: setups.pop(key)
            self.extra_refresh()
            return False
        GLib.timeout_add(500, wait)

    # ── Partage et transfert ──

    # ── Sauvegarde : mes dossiers vers un disque externe ou un partage (#N) ──

    BACKUP_FREQUENCIES = ((10, "Toutes les 10 minutes"), (15, "Toutes les 15 minutes"), (30, "Toutes les 30 minutes"),
                          (60, "Toutes les heures"), (180, "Toutes les 3 heures"), (360, "Toutes les 6 heures"),
                          (720, "Toutes les 12 heures"), (1440, "Une fois par jour"))
    BACKUP_KEEP = ((0, "Toujours"), (7, "1 semaine"), (30, "1 mois"), (90, "3 mois"), (180, "6 mois"),
                   (365, "1 an"), (730, "2 ans"))

    def backup_do(self, action, *args):
        """Action winlux-backup pour ce compte (relais root sur le système installé)."""
        self.execute(action, backup_user(), *args)

    def page_backup(self):
        user = backup_user()
        info, text = backup_state(user)
        if getattr(self, "backup_timer", None):
            GLib.source_remove(self.backup_timer)
            self.backup_timer = None
        self.section(_t("Sauvegarde de mes fichiers"),
                     _t("Copie vos dossiers sur un disque externe ou un partage réseau. Chaque sauvegarde est complète, mais seuls les fichiers modifiés prennent de la place."))
        destination = info.get("destination", "")
        running = info.get("running") == "1"
        box = self.card()
        if running:
            last = _t("Sauvegarde en cours…")
        elif info.get("last_run_text"):
            last = info["last_run_text"]
        else:
            last = _t("Aucune sauvegarde pour l’instant")
        detail = []
        if info.get("last_result") == "unavailable":
            detail.append(_t("Destination indisponible : branchez le disque ou vérifiez le partage."))
        elif info.get("last_result") == "ok" and info.get("used"):
            detail.append(_t("Place utilisée : {size}").format(size=info["used"]))
        if info.get("free"): detail.append(_t("Libre sur la destination : {size}").format(size=info["free"]))
        self.row(box, _t("Dernière sauvegarde"), None, last + ("\n" + " · ".join(detail) if detail else ""))
        self.actions(box, [(_t("Sauvegarder maintenant"), lambda: self.backup_do("backup-run"),
                            bool(destination) and not running)])
        if running:
            # Rafraîchie tant que la sauvegarde tourne, page ouverte.
            page = self.page

            def again():
                self.backup_timer = None
                if self.page == page: self.extra_refresh()
                return False
            self.backup_timer = GLib.timeout_add_seconds(3, again)

        # Destination : disques réellement branchés, sinon le partage choisi.
        self.section(_t("Destination"))
        box = self.card()
        drives = backup_drives()
        items = [(path, f"{backup_drive_name(path)} · " + _t("{size} libres").format(size=free)) for path, free in drives]
        network = info.get("network") == "1"
        if destination and destination not in [path for path, _ in drives]:
            label = destination if network else _t("{name} (non branché)").format(name=backup_drive_name(destination))
            items.insert(0, (destination, label))
        if items:
            self.combo(box, _t("Sauvegarder sur"), items, destination or None,
                       lambda path: path != destination and self.backup_do("backup-set", "DESTINATION", path),
                       _t("Un dossier WinluxFileHistory y est créé ; rien d’autre n’est touché."))
        else:
            self.hint(_t("Aucun disque externe détecté. Branchez un disque ou une clé USB : il apparaîtra ici."), box)
        if info.get("same_disk") == "1":
            self.hint(_t("Attention : cette destination est sur le même disque que vos fichiers ; elle ne les protège pas d’une panne de ce disque."), box)
        buttons = [(_t("Partage réseau…"), self.backup_share_dialog)]
        if destination:
            buttons.append((_t("Ne plus utiliser cette destination"),
                            lambda: self.confirm(_t("Arrêter de sauvegarder sur cette destination ? Les sauvegardes déjà faites y restent.")) and self.backup_do("backup-set", "DESTINATION", "")))
        self.actions(box, buttons)

        if destination:
            self.section(_t("Planification"))
            box = self.card()
            enabled = info.get("enabled") == "1"
            self.switch(box, _t("Sauvegarder automatiquement"), enabled,
                        lambda on: self.backup_do("backup-set", "ENABLED", "1" if on else "0"),
                        _t("Jamais pendant une mise à jour ni pendant une partie (mode jeu)."))
            if enabled:
                self.combo(box, _t("Fréquence"), [(m, _t(t)) for m, t in self.BACKUP_FREQUENCIES], info.get("frequency") or "60",
                           lambda value: self.backup_do("backup-set", "FREQUENCY", value))
                self.combo(box, _t("Conserver les sauvegardes"), [(d, _t(t)) for d, t in self.BACKUP_KEEP], info.get("keep_days") or "0",
                           lambda value: self.backup_do("backup-set", "KEEP_DAYS", value),
                           _t("La sauvegarde la plus récente est toujours gardée."))

        self.section(_t("Dossiers sauvegardés"))
        box = self.card()
        home = info.get("home", "")
        for line in text.splitlines():
            if not line.startswith("folder="): continue
            present, _, path = line[7:].partition("|")
            remove = Gtk.Button(label=_t("Retirer"))
            remove.connect("clicked", lambda *_, p=path: self.backup_do("backup-remove", p))
            name = path[len(home) + 1:] if home and path.startswith(home + "/") else path
            self.row(box, name, remove, path if present == "1" else _t("{path} (dossier absent, ignoré)").format(path=path))

        def pick():
            dialog = Gtk.FileChooserNative.new(_t("Choisir un dossier"), self, Gtk.FileChooserAction.SELECT_FOLDER, None, None)
            if dialog.run() == Gtk.ResponseType.ACCEPT and dialog.get_filename():
                self.backup_do("backup-add", dialog.get_filename())
            dialog.destroy()
        self.actions(box, [(_t("Ajouter un dossier…"), pick)])

        if destination and info.get("available") == "1":
            snapshots = backup_snapshots(user)
            self.section(_t("Historique et restauration"),
                         _t("Restaurer ne supprime aucun fichier récent. Par défaut, un fichier modifié depuis garde sa version actuelle et la version sauvegardée est ajoutée à côté."))
            box = self.card()
            if not snapshots:
                self.hint(_t("Aucune sauvegarde sur cette destination pour l’instant."), box)
            for name, files in snapshots[:10]:
                button = Gtk.Button(label=_t("Restaurer…"))
                button.connect("clicked", lambda *_, n=name: self.backup_restore_dialog(n, text, home))
                self.row(box, backup_snapshot_date(name), button, _t("{count} fichiers").format(count=files))
            if len(snapshots) > 10:
                self.hint(_t("{count} sauvegardes plus anciennes sont gardées sur la destination.").format(count=len(snapshots) - 10), box)
        # Pas de liste de points dans Récupération : le texte dit ce qui existe (#784).
        self.hint(_t("Avant chaque mise à jour, Winlux garde un point de restauration et la version précédente : « Revenir en arrière » apparaît alors dans Système › Récupération. La sauvegarde, elle, protège vos fichiers."))

    def backup_share_dialog(self):
        dialog = Gtk.Dialog(title=_t("Partage réseau"), transient_for=self, modal=True)
        dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        dialog.add_button(_t("Valider"), Gtk.ResponseType.OK)
        dialog.set_default_response(Gtk.ResponseType.OK)
        area = dialog.get_content_area()
        area.set_spacing(8)
        area.set_border_width(16)
        fields = {}
        for key, label, secret in (("url", _t("Adresse du partage"), False), ("account", _t("Compte (facultatif)"), False),
                                   ("password", _t("Mot de passe"), True)):
            area.pack_start(Gtk.Label(label=label, xalign=0), False, False, 0)
            widget = Gtk.Entry(visibility=not secret, activates_default=True)
            widget.get_accessible().set_name(label)
            area.pack_start(widget, False, False, 0)
            fields[key] = widget
        fields["url"].set_placeholder_text("smb://nas/sauvegardes")
        self.hint(_t("Partage Windows ou NAS : smb://serveur/partage. Partage NFS : serveur:/chemin. Le mot de passe est gardé par le système, lisible par root seul."), area)
        error = Gtk.Label(xalign=0, wrap=True)
        area.pack_start(error, False, False, 0)
        dialog.show_all()
        values = None
        while dialog.run() == Gtk.ResponseType.OK:
            url, account = fields["url"].get_text().strip(), fields["account"].get_text().strip()
            if not BACKUP_SHARE.match(url):
                error.set_text(_t("Adresse attendue : smb://serveur/partage ou serveur:/chemin."))
            elif "\n" in account or "|" in account:
                error.set_text(_t("Nom de compte invalide."))
            else:
                values = (url, account, fields["password"].get_text())
                break
        dialog.destroy()
        if values is None: return
        url, account, password = values
        args = ["backup-share", backup_user(), url] + ([account, "-"] if account else [])
        self.account_action(args, password if account else None)

    def backup_restore_dialog(self, snapshot, text, home):
        dialog = Gtk.Dialog(title=_t("Restaurer la sauvegarde du {date}").format(date=backup_snapshot_date(snapshot)),
                            transient_for=self, modal=True)
        dialog.add_button(_t("Annuler"), Gtk.ResponseType.CANCEL)
        dialog.add_button(_t("Restaurer"), Gtk.ResponseType.OK)
        dialog.set_default_response(Gtk.ResponseType.OK)
        area = dialog.get_content_area()
        area.set_spacing(8)
        area.set_border_width(16)
        area.pack_start(Gtk.Label(label=_t("Que restaurer ?"), xalign=0), False, False, 0)
        what = Gtk.ComboBoxText()
        what.append("/", _t("Tous les dossiers sauvegardés"))
        for line in text.splitlines():
            if not line.startswith("folder="): continue
            path = line[7:].partition("|")[2]
            what.append(path, path[len(home) + 1:] if home and path.startswith(home + "/") else path)
        what.set_active(0)
        area.pack_start(what, False, False, 0)
        area.pack_start(Gtk.Label(label=_t("Fichiers déjà présents :"), xalign=0), False, False, 0)
        safe = Gtk.RadioButton.new_with_label(None, _t("Conserver les deux (recommandé)"))
        replace = Gtk.RadioButton.new_with_label_from_widget(safe, _t("Remplacer par la version sauvegardée"))
        elsewhere = Gtk.RadioButton.new_with_label_from_widget(safe, _t("Restaurer dans un autre dossier…"))
        for widget in (safe, replace, elsewhere): area.pack_start(widget, False, False, 0)
        self.hint(_t("« Conserver les deux » : un fichier modifié depuis la sauvegarde garde sa version actuelle, l’ancienne arrive à côté avec « (restauré …) » dans son nom."), area)
        dialog.show_all()
        answer = dialog.run()
        path = what.get_active_id() or "/"
        mode = "replace" if replace.get_active() else "safe"
        other = elsewhere.get_active()
        dialog.destroy()
        if answer != Gtk.ResponseType.OK: return
        if other:
            chooser = Gtk.FileChooserNative.new(_t("Choisir un dossier"), self, Gtk.FileChooserAction.SELECT_FOLDER, None, None)
            target = chooser.get_filename() if chooser.run() == Gtk.ResponseType.ACCEPT else None
            chooser.destroy()
            if not target: return
            mode = target
        elif mode == "replace" and not self.confirm(_t("Remplacer vos fichiers actuels par ceux de la sauvegarde ? Les fichiers modifiés depuis seront écrasés.")):
            return
        self.backup_do("backup-restore", snapshot, path, mode)
        self.show_info(_t("Restauration lancée"), _t("Vos fichiers sont remis en place en arrière-plan. Les fichiers créés depuis la sauvegarde ne sont pas touchés."))

    def page_sharing(self):
        shares = read(RUN / "shares.txt")
        if have("winlux-control"):
            shares = self.status_later("share", lambda: self.control_status("share-status", RUN / "shares.txt"), shares)
        info = keyvals(shares)
        if info.get("available") == "1":
            self.section(_t("Dossiers partagés"), _t("Visibles des autres PC (Windows, Mac, Linux) du réseau privé."))
            if info.get("firewall_profile") == "public":
                # Pare-feu en profil Public (#1104) : partage fermé, on le dit.
                warn = self.card()
                self.hint(_t("Ce PC est sur un réseau public : vos dossiers partagés ne sont pas accessibles depuis les autres PC."), warn)
                self.actions(warn, [(_t("Passer en réseau privé"), lambda: self.execute("firewall-profile-private"))])
            box = self.card()
            self.switch(box, _t("Partage de fichiers"), info.get("enabled") == "1",
                        lambda on: self.execute("share-enable" if on else "share-disable"))
            for line in shares.splitlines():
                if not line.startswith("share="): continue
                parts = line[6:].split("|")
                if len(parts) < 3: continue
                remove = Gtk.Button(label=_t("Arrêter le partage"))
                remove.connect("clicked", lambda *_, i=parts[0]: self.execute("share-remove", i))
                self.row(box, parts[1], remove, f"\\\\{info.get('host', '')}\\{parts[1]} · {parts[2]}")

            def pick():
                folders = Gtk.FileChooserNative.new(_t("Choisir un dossier"), self, Gtk.FileChooserAction.SELECT_FOLDER, None, None)
                if folders.run() == Gtk.ResponseType.ACCEPT and folders.get_filename():
                    self.execute("share-add", folders.get_filename())
                folders.destroy()
            self.actions(box, [(_t("Partager un dossier…"), pick)])
            self.hint(_t("Droits par compte : clic droit sur le dossier › « Partager ce dossier… »."), box)
        nearby = nearby_page()
        if nearby is not None and nearby.available():
            self.nearby_switch = nearby.settings_section(self)
        if not have("winlux-transfer") and not run_file("transfer.txt").is_file(): return
        transfer = read(run_file("transfer.txt"))
        if have("winlux-control"):
            transfer = self.status_later("transfer", lambda: self.control_status("transfer-status", run_file("transfer.txt")), transfer)
        self.section(_t("Transférer mes réglages"), _t("Un fichier .wlxprofile emporte vos réglages vers un autre PC Winlux."))
        box = self.card()
        targets = [line[7:] for line in transfer.splitlines() if line.startswith("target=")]
        if targets:
            where = Gtk.ComboBoxText()
            for index, target in enumerate(targets): where.append(str(index), target.split("|", 1)[-1])
            where.set_active(0)
            self.row(box, _t("Exporter vers"), where)
            self.actions(box, [(_t("Exporter mes réglages"), lambda: self.execute("transfer-export", where.get_active_id() or "0"))])
        found = [line[6:].split("|") for line in transfer.splitlines() if line.startswith("found=")]
        for index, parts in enumerate(found):
            button = Gtk.Button(label=_t("Importer"))
            button.connect("clicked", lambda *_, i=index: self.confirm(_t("Importer ces réglages ?")) and self.execute("transfer-import", str(i)))
            self.row(box, parts[0], button, " · ".join(p for p in parts[1:] if p))
        if keyvals(transfer).get("backup") == "1":
            self.actions(box, [(_t("Annuler le dernier import"), lambda: self.execute("transfer-undo"))])
        if not targets and not found and keyvals(transfer).get("backup") != "1":
            self.hint(_t("Aucun emplacement d’export pour l’instant : branchez une clé USB ou ouvrez Documents."), box)

    # ── Applications : installer, par défaut, démarrage (dans la page) ──

    def store_catalogs_section(self):
        """Boutiques de logiciels (docs/BOUTIQUES.md) : aucune fournie ni
        présélectionnée, ordre alphabétique, téléchargées chez l'éditeur."""
        rows = store_catalogs()
        if not rows: return
        self.section(_t("Boutiques de logiciels"), _t("Winlux ne fournit ni n’impose aucune boutique. Celles que vous activez s’ajoutent au Store : le nécessaire est téléchargé chez l’éditeur et vérifié, puis la boutique apparaît dans le menu Démarrer. Sans connexion, elle est ajoutée au démarrage suivant."))
        box = self.card()
        for ident, state, platform, name, summary, _site in rows:
            label = f"{name} · {_t('Logiciels Windows') if platform == 'windows' else _t('Logiciels Linux')}"
            if state == "pending": summary = _t("En attente du réseau : ajoutée au prochain démarrage.") + "\n" + summary
            self.switch(box, label, state != "off",
                        lambda on, i=ident: self.execute(f"store-catalog-{'add' if on else 'remove'}-{i}"), summary)
        self.actions(box, [(_t("Ouvrir le Store"), lambda: self.spawn(["winlux-shell-app", "store"]))])

    def store_update_section(self):
        """Mises à jour du Store depuis GitHub (#3133) : réglage visible, rien
        n'est téléchargé sans clic, retours en arrière au choix de l'utilisateur."""
        if store_update_tool() is None: return
        launcher = store_launcher_module()
        if launcher is None: return
        self.section(_t("Mises à jour du Store"), _t("Le Store peut se mettre à jour depuis GitHub, dans votre compte et sans mot de passe. Chaque version est signée par Winlux et vérifiée avant d’être utilisée ; sinon, le Store livré avec le système reste utilisé."))
        box = self.card()
        delivered = launcher.numero_livree()
        used = launcher.copie_du_compte()
        if used:
            keys = launcher.lire_cles(os.path.join(used[0], "MANIFESTE")) or {}
            version = _t("Version {n} téléchargée depuis GitHub").format(n=keys.get("numero", "?"))
            commit = keys.get("commit", "")[:12]
            if commit: version += f" ({commit})"
        else:
            version = _t("Version livrée avec le système") + (f" ({delivered})" if delivered else "")
        self.row(box, _t("Version utilisée"), None, version)
        failed = launcher.echecs(launcher.dossier())
        if failed:
            self.hint(_t("La version {n} n’a pas démarré : le Store livré est utilisé à sa place.").format(n=", ".join(sorted(failed))), box)
        self.switch(box, _t("Rechercher au lancement du Store"), launcher.reglage_auto(),
                    lambda on: self.store_update(["auto", "oui" if on else "non"], quiet=True),
                    _t("Au plus une fois toutes les 6 heures. Seule la description signée est lue ; une bulle signale une nouvelle version, rien n’est installé sans votre accord."))
        base = launcher.dossier()
        previous = ""
        try:
            previous = os.readlink(os.path.join(base, "precedente"))
        except OSError:
            pass
        self.actions(box, [(_t("Rechercher maintenant"), lambda: self.store_update(["rechercher"])),
                           (_t("Installer la mise à jour"), lambda: self.store_update(["installer"])),
                           (_t("Revenir à la version précédente"), lambda: self.store_update(["precedente"]), bool(previous.isdigit())),
                           (_t("Revenir à la version livrée"), lambda: self.store_update(["livree"]), bool(used))])

    def store_update(self, args, quiet=False):
        """winlux-boutique-maj hors du fil GTK ; son verdict « resultat= » est traduit ici."""
        tool = store_update_tool()
        if tool is None: return
        try:
            process = subprocess.Popen([tool, *args], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        except OSError as error:
            self.show_error(_t("L’opération a échoué"), str(error))
            return
        messages = {
            "a_jour": _t("Le Store est à jour."),
            "disponible": _t("La version {n} du Store est disponible. Cliquez sur « Installer la mise à jour » pour voir sa source et son empreinte avant de l’installer."),
            "pose": _t("La version {n} du Store est installée. Elle sera utilisée à la prochaine ouverture du Store."),
            "fait": _t("C’est fait. Le changement sera visible à la prochaine ouverture du Store."),
            "hors_ligne": _t("GitHub ne répond pas ou vous n’êtes pas connecté. Le Store actuel est gardé."),
            "signature": _t("La signature de la version publiée ne correspond pas à la clé de Winlux : rien n’a été installé."),
            "empreinte": _t("Un fichier téléchargé ne correspond pas à son empreinte SHA-256 : rien n’a été installé."),
            "invalide": _t("La description publiée est illisible : rien n’a été installé."),
            "ancien": _t("La version publiée est plus ancienne que celle utilisée : rien n’a été installé."),
            "cle_absente": _t("La clé de vérification du Store manque sur ce PC : les mises à jour depuis GitHub sont impossibles."),
            "aucune": _t("Aucune version précédente n’est gardée."),
        }

        def wait():
            if process.poll() is None: return True
            keys = keyvals(process.stdout.read() or "")
            result = keys.get("resultat", "")
            text = messages.get(result, "").replace("{n}", keys.get("numero", "?"))
            if result in ("signature", "empreinte", "invalide", "cle_absente"):
                self.show_error(_t("Mise à jour du Store refusée"), text + "\n" + _t("Source : {source}").format(source=keys.get("source", "")))
            elif text and not quiet and result != "annule":
                self.show_info(_t("Mises à jour du Store"), text)
            self.extra_refresh()
            return False
        GLib.timeout_add(200, wait)

    def page_installed(self):
        """Applications installées (#722) : tout ce qui est installé, Linux et
        Windows, avec recherche, tri, taille et Désinstaller."""
        module = installed_apps_module()
        if module is None: return
        # « Installer ou désinstaller des programmes » (Programmes Windows,
        # winlux-shell-app programs) : liste filtrée sur Windows (#756).
        kind = getattr(self, "installed_filter", None) or os.environ.pop("WINLUX_INSTALLED_FILTER", None)
        self.installed_filter = None
        self.body.pack_start(module.InstalledAppsPanel(self, kind), False, False, 0)

    def page_parental(self):
        """Contrôle parental (#661) : temps d’écran, applications et sites, activité."""
        module = parental_module()
        if module is not None:
            self.parental_panel = module.page(self)

    def open_installed_windows(self):
        self.installed_filter = "windows"
        self.open_page(PAGE_INSTALLED)

    def page_apps(self):
        if installed_apps_module() is not None:
            box = self.card()
            self.row(box, _t("Applications installées"), None, _t("Liste complète des applications Linux et des programmes Windows, avec leur taille et la désinstallation."))
            self.actions(box, [(_t("Voir les applications installées"), lambda: self.open_page(PAGE_INSTALLED))])
        self.store_catalogs_section()
        self.store_update_section()
        panel = default_apps_panel(self)
        if panel is not None:
            self.section(_t("Applications par défaut"))
            self.body.pack_start(panel, False, False, 0)
        if have("flatpak") or Path("/usr/share/winlux/apt-base").is_file():
            self.section(_t("Installer des applications Linux"), _t("Les programmes Windows s’installent en ouvrant leur installateur .exe."))
            box = self.card()
            if Path("/usr/share/winlux/apt-base").is_file():
                package = Gtk.Entry(placeholder_text=_t("Nom du paquet Ubuntu, par exemple vlc"))
                self.row(box, _t("Paquet Linux (APT)"), package)
                self.actions(box, [(_t("Installer"), lambda: self.package("apt", "install", package.get_text())),
                                   (_t("Désinstaller"), lambda: self.package("apt", "remove", package.get_text()))])
            if have("flatpak"):
                ident = Gtk.Entry(placeholder_text=_t("Identifiant Flatpak, par exemple org.videolan.VLC"))
                self.row(box, "Flatpak", ident)
                self.actions(box, [(_t("Installer"), lambda: self.package("flatpak", "install", ident.get_text())),
                                   (_t("Désinstaller"), lambda: self.package("flatpak", "uninstall", ident.get_text())),
                                   (_t("Tout mettre à jour"), lambda: self.tool(["flatpak", "update", "--user", "--noninteractive"]))])
        self.section(_t("Démarrage"), _t("Programmes lancés à l’ouverture de session."))
        box = self.card()
        autostart = HOME / ".config/autostart"
        entries = sorted(autostart.glob("*.desktop")) if autostart.is_dir() else []
        shown = 0
        for path in entries:
            key = GLib.KeyFile()
            try: key.load_from_file(str(path), GLib.KeyFileFlags.NONE)
            except GLib.Error: continue
            try: name = key.get_locale_string("Desktop Entry", "Name", None)
            except GLib.Error: name = path.stem
            try: hidden = key.get_boolean("Desktop Entry", "Hidden")
            except GLib.Error: hidden = False
            self.switch(box, name, not hidden, lambda on, p=path: self.set_autostart(p, on))
            shown += 1
        if not shown: self.hint(_t("Aucun programme ne démarre avec la session."), box)
        apps = sorted((app for app in Gio.AppInfo.get_all() if app.should_show() and app.get_id() and app.get_filename()),
                      key=lambda app: app.get_display_name().casefold())
        if apps:
            choice = Gtk.ComboBoxText()
            for app in apps: choice.append(app.get_id(), app.get_display_name())
            choice.set_active(0)
            line = Gtk.Box(spacing=8)
            line.pack_start(choice, False, False, 0)
            add = Gtk.Button(label=_t("Ajouter"))
            add.connect("clicked", lambda *_: self.add_autostart({a.get_id(): a for a in apps}.get(choice.get_active_id())))
            line.pack_start(add, False, False, 0)
            self.row(box, _t("Lancer aussi au démarrage"), line)

    def package(self, kind, action, name):
        name = name.strip()
        if kind == "apt" and not re.fullmatch(r"[a-z0-9][a-z0-9+.-]+", name) or \
           kind == "flatpak" and not re.fullmatch(r"[A-Za-z][A-Za-z0-9_-]*(?:\.[A-Za-z0-9_-]+){2,}", name):
            self.show_error(_t("L’opération a échoué"), _t("Nom invalide : {name}").format(name=name or "—"))
            return
        if not self.confirm(_t("Installer {name} ?" if action == "install" else "Désinstaller {name} ?").format(name=name)): return
        if kind == "apt":
            self.tool(["env", "DEBIAN_FRONTEND=noninteractive", "apt-get", "-y", "-o", "Dpkg::Options::=--force-confold", action, name])
        else:
            self.tool(["flatpak", action, "--user", "--noninteractive"] + (["flathub", name] if action == "install" else [name]))

    def add_autostart(self, app):
        if app is None: return
        target = HOME / ".config/autostart" / Path(app.get_filename()).name
        try:
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(app.get_filename(), target)
        except OSError as error:
            self.show_error(_t("L’opération a échoué"), str(error))
            return
        self.set_autostart(target, True)
        self.extra_refresh()

    def set_autostart(self, path, enabled):
        key = GLib.KeyFile()
        try:
            key.load_from_file(str(path), GLib.KeyFileFlags.KEEP_TRANSLATIONS)
            key.set_boolean("Desktop Entry", "Hidden", not enabled)
            path.write_text(key.to_data()[0])
        except (GLib.Error, OSError) as error:
            self.show_error(_t("L’opération a échoué"), str(error))
