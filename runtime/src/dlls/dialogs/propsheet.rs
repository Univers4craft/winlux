//! Feuilles de propriétés : PropertySheetA/W (#1684).
//!
//! Une feuille est une boîte de dialogue (« #32770 ») qui porte un contrôle
//! d'onglets, les boutons OK, Annuler, Appliquer (et Aide si demandé), et
//! une page par onglet. Chaque page est une boîte enfant créée depuis son
//! propre modèle, avec la procédure du programme ; elle reçoit en
//! WM_INITDIALOG l'adresse de sa description PROPSHEETPAGE.
//!
//! Sources : Microsoft Learn, « Property Sheets », « PropertySheet »,
//! « PROPSHEETHEADER », « PROPSHEETPAGE », « PSN_APPLY », « PSN_KILLACTIVE »,
//! « PSN_SETACTIVE », « PSN_QUERYCANCEL », « PSN_RESET » et les pages des
//! messages PSM_* ; valeurs numériques des constantes et ordre des champs :
//! windows-rs (Win32/UI/Controls). Déductions, nommées comme telles dans le
//! code : les marges et tailles de boutons en unités de dialogue, la valeur
//! rendue par une feuille modale, et le style forcé des pages.
//!
//! Les structures sont lues dans la disposition de l'appelant (x86 ou x64) :
//! après dwSize et dwFlags, tous les champs utiles ont la taille d'un
//! pointeur, sauf nPages (un DWORD aligné sur un pointeur).

use std::collections::HashMap;
use std::sync::Mutex;

use super::super::gui::Rect;
use super::super::legacy_com::{get_ptr, ptr_size};
use super::super::{lock, user32};
use super::{create_from_template, parse_template, resource_template, template_bytes, NameOrId};

// Drapeaux de PROPSHEETHEADER.
const PSH_PROPTITLE: u32 = 0x1;
const PSH_PROPSHEETPAGE: u32 = 0x8;
const PSH_WIZARDHASFINISH: u32 = 0x10;
const PSH_WIZARD: u32 = 0x20;
const PSH_USEPSTARTPAGE: u32 = 0x40;
const PSH_NOAPPLYNOW: u32 = 0x80;
const PSH_USECALLBACK: u32 = 0x100;
const PSH_HASHELP: u32 = 0x200;
const PSH_MODELESS: u32 = 0x400;
const PSH_WIZARD97: u32 = 0x2000;
const PSH_AEROWIZARD: u32 = 0x4000;
const PSH_WIZARD_LITE: u32 = 0x40_0000;
const PSH_NOCONTEXTHELP: u32 = 0x0200_0000;
const PSH_HEADER: u32 = 0x8_0000;
const WIZARD_FLAGS: u32 = PSH_WIZARD | PSH_WIZARD97 | PSH_AEROWIZARD | PSH_WIZARD_LITE;

// Drapeaux de PROPSHEETPAGE.
const PSP_DLGINDIRECT: u32 = 0x1;
const PSP_USETITLE: u32 = 0x8;
const PSP_HASHELP: u32 = 0x20;
const PSP_USEREFPARENT: u32 = 0x40;
const PSP_USECALLBACK: u32 = 0x80;
const PSP_HIDEHEADER: u32 = 0x800;
const PSP_USEHEADERTITLE: u32 = 0x1000;
const PSP_USEHEADERSUBTITLE: u32 = 0x2000;

// Rappels.
const PSPCB_ADDREF: u32 = 0;
const PSPCB_RELEASE: u32 = 1;
const PSPCB_CREATE: u32 = 2;
const PSCB_INITIALIZED: u32 = 1;
const PSCB_PRECREATE: u32 = 2;

// Notifications envoyées aux pages (WM_NOTIFY, PSHNOTIFY).
const PSN_SETACTIVE: i32 = -200;
const PSN_KILLACTIVE: i32 = -201;
const PSN_APPLY: i32 = -202;
const PSN_RESET: i32 = -203;
const PSN_HELP: i32 = -205;
const PSN_WIZBACK: i32 = -206;
const PSN_WIZNEXT: i32 = -207;
const PSN_WIZFINISH: i32 = -208;
const PSN_QUERYCANCEL: i32 = -209;
const PSNRET_INVALID: isize = 1;
const PSNRET_INVALID_NOCHANGEPAGE: isize = 2;

// Messages PSM_* (WM_USER + n).
const PSM_SETCURSEL: u32 = 1125;
const PSM_REMOVEPAGE: u32 = 1126;
const PSM_ADDPAGE: u32 = 1127;
const PSM_CHANGED: u32 = 1128;
const PSM_RESTARTWINDOWS: u32 = 1129;
const PSM_REBOOTSYSTEM: u32 = 1130;
const PSM_CANCELTOCLOSE: u32 = 1131;
const PSM_QUERYSIBLINGS: u32 = 1132;
const PSM_UNCHANGED: u32 = 1133;
const PSM_APPLY: u32 = 1134;
const PSM_SETTITLEA: u32 = 1135;
const PSM_PRESSBUTTON: u32 = 1137;
const PSM_SETCURSELID: u32 = 1138;
const PSM_GETTABCONTROL: u32 = 1140;
const PSM_ISDIALOGMESSAGE: u32 = 1141;
const PSM_GETCURRENTPAGEHWND: u32 = 1142;
const PSM_INSERTPAGE: u32 = 1143;
const PSM_SETTITLEW: u32 = 1144;
const PSM_HWNDTOINDEX: u32 = 1153;
const PSM_INDEXTOHWND: u32 = 1154;
const PSM_PAGETOINDEX: u32 = 1155;
const PSM_INDEXTOPAGE: u32 = 1156;
const PSM_IDTOINDEX: u32 = 1157;
const PSM_INDEXTOID: u32 = 1158;
const PSM_GETRESULT: u32 = 1159;
const PSM_RECALCPAGESIZES: u32 = 1160;
const PSM_SETWIZBUTTONS: u32 = 1136;
const PSM_SETFINISHTEXTA: u32 = 1139;
const PSM_SETFINISHTEXTW: u32 = 1145;
const PSM_SETHEADERTITLEA: u32 = 1149;
const PSM_SETHEADERTITLEW: u32 = 1150;
const PSM_SETHEADERSUBTITLEA: u32 = 1151;
const PSM_SETHEADERSUBTITLEW: u32 = 1152;
const PSM_SHOWWIZBUTTONS: u32 = 1162;
const PSM_ENABLEWIZBUTTONS: u32 = 1163;
const PSM_SETBUTTONTEXTW: u32 = 1164;
const PSWIZB_BACK: u32 = 1;
const PSWIZB_NEXT: u32 = 2;
const PSWIZB_FINISH: u32 = 4;
const PSWIZB_DISABLEDFINISH: u32 = 8;
const PSWIZB_CANCEL: u32 = 16;

const PSBTN_BACK: usize = 0;
const PSBTN_NEXT: usize = 1;
const PSBTN_FINISH: usize = 2;
const PSBTN_OK: usize = 3;
const PSBTN_APPLYNOW: usize = 4;
const PSBTN_CANCEL: usize = 5;
const PSBTN_HELP: usize = 6;
const ID_PSRESTARTWINDOWS: isize = 2;
const ID_PSREBOOTSYSTEM: isize = 3;

// Contrôles de la feuille.
const IDOK: usize = 1;
const IDCANCEL: usize = 2;
const IDHELP: usize = 9;
/// Bouton Appliquer et contrôle d'onglets (identifiants de commctrl).
pub(crate) const ID_APPLY_NOW: usize = 0x3021;
pub(crate) const ID_TAB: usize = 0x3020;
/// Boutons d'un assistant et textes de son en-tête (identifiants choisis
/// par Winlux).
pub(crate) const ID_WIZBACK: usize = 0x3023;
pub(crate) const ID_WIZNEXT: usize = 0x3024;
pub(crate) const ID_WIZFINISH: usize = 0x3025;
const ID_HEADER_TITLE: usize = 0x3027;
const ID_HEADER_SUBTITLE: usize = 0x3028;

const WM_INITDIALOG: u32 = 0x0110;
const WM_COMMAND: u32 = 0x0111;
const WM_NOTIFY: u32 = 0x004E;
const WM_DESTROY: u32 = 0x0002;
const WM_SETFONT: u32 = 0x0030;
const WM_GETFONT: u32 = 0x0031;
const DM_SETDEFID: u32 = 0x0401;
const TCM_INSERTITEMW: u32 = 0x133E;
const TCM_DELETEITEM: u32 = 0x1308;
const TCM_GETCURSEL: u32 = 0x130B;
const TCM_SETCURSEL: u32 = 0x130C;
const TCM_ADJUSTRECT: u32 = 0x1328;
const TCN_SELCHANGE: i32 = -551;
const TCN_SELCHANGING: i32 = -552;

const WS_CHILD: u32 = 0x4000_0000;
const WS_POPUP: u32 = 0x8000_0000;
const WS_VISIBLE: u32 = 0x1000_0000;
const WS_CAPTION: u32 = 0x00C0_0000;
const WS_SYSMENU: u32 = 0x0008_0000;
const WS_THICKFRAME: u32 = 0x0004_0000;
const WS_TABSTOP: u32 = 0x0001_0000;
const WS_GROUP: u32 = 0x0002_0000;
const WS_DISABLED: u32 = 0x0800_0000;
const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
const WS_EX_CONTROLPARENT: u32 = 0x0001_0000;
const WS_EX_DLGMODALFRAME: u32 = 0x0000_0001;
const WS_EX_CONTEXTHELP: u32 = 0x0000_0400;
const DS_MODALFRAME: u32 = 0x80;
const DS_SETFONT: u32 = 0x40;
const DS_3DLOOK: u32 = 0x4;
const DS_CONTROL: u32 = 0x400;
const DS_CONTEXTHELP: u32 = 0x2000;
const BS_DEFPUSHBUTTON: u32 = 0x1;
const SS_NOPREFIX: u32 = 0x80;

/// Une page de la feuille : sa description (copie tenue par la feuille ou
/// HPROPSHEETPAGE donné par le programme) et sa fenêtre, une fois créée.
struct Page {
    /// Adresse de la copie de PROPSHEETPAGE (c'est aussi le HPROPSHEETPAGE).
    desc: usize,
    hwnd: usize,
    title: String,
    /// La page n'a pas pu être créée (modèle illisible, PSPCB_CREATE refusé).
    failed: bool,
}

struct Sheet {
    frame: usize,
    tab: usize,
    flags: u32,
    wide: bool,
    pages: Vec<Page>,
    current: Option<usize>,
    /// Pages qui ont signalé une modification (PSM_CHANGED).
    changed: Vec<usize>,
    /// Une application a réussi pendant la vie de la feuille.
    saved: bool,
    /// ID_PSRESTARTWINDOWS / ID_PSREBOOTSYSTEM demandé par une page.
    restart: isize,
    /// La feuille est terminée (OK ou Annuler) ; valeur rendue.
    closed: bool,
    result: isize,
    /// Zone des pages dans la feuille, en pixels client.
    page_rect: Rect,
    /// Taille commune des pages, en unités de dialogue.
    page_du: (i16, i16),
    instance: usize,
    /// Assistant (PSH_WIZARD*) : Précédent / Suivant / Terminer, sans
    /// onglets.
    wizard: bool,
    /// En-tête d'assistant (PSH_WIZARD97 | PSH_HEADER) : titre et
    /// sous-titre de la page.
    header: bool,
    /// Dernier PSM_SETWIZBUTTONS (PSWIZB_*).
    wiz_buttons: u32,
}

fn sheets() -> &'static Mutex<HashMap<usize, Sheet>> {
    static S: std::sync::OnceLock<Mutex<HashMap<usize, Sheet>>> = std::sync::OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn with_sheet<R>(frame: usize, f: impl FnOnce(&mut Sheet) -> R) -> Option<R> {
    lock(sheets()).get_mut(&frame).map(f)
}

// ---------------------------------------------------------------------
// Lecture des structures dans la disposition de l'appelant
// ---------------------------------------------------------------------

/// Champ n° `k` après dwSize et dwFlags (tous de la taille d'un pointeur).
unsafe fn field(base: usize, k: usize) -> usize {
    get_ptr(base + 8 + k * ptr_size())
}

// PROPSHEETPAGE : hInstance, pszTemplate/pResource, hIcon/pszIcon,
// pszTitle, pfnDlgProc, lParam, pfnCallback, pcRefParent.
const PAGE_INSTANCE: usize = 0;
const PAGE_TEMPLATE: usize = 1;
const PAGE_TITLE: usize = 3;
const PAGE_DLGPROC: usize = 4;
const PAGE_CALLBACK: usize = 6;
const PAGE_REFPARENT: usize = 7;
const PAGE_HEADERTITLE: usize = 8;
const PAGE_HEADERSUBTITLE: usize = 9;

// PROPSHEETHEADER : hwndParent, hInstance, hIcon/pszIcon, pszCaption,
// nPages (DWORD aligné), nStartPage/pStartPage, ppsp/phpage, pfnCallback.
const HDR_PARENT: usize = 0;
const HDR_INSTANCE: usize = 1;
const HDR_CAPTION: usize = 3;
const HDR_NPAGES: usize = 4;
const HDR_START: usize = 5;
const HDR_PAGES: usize = 6;
const HDR_CALLBACK: usize = 7;

unsafe fn page_flags(desc: usize) -> u32 {
    ((desc + 4) as *const u32).read_unaligned()
}

/// Procédure appelable en win64 : pour un programme x86, la passerelle des
/// procédures de fenêtre (qui convertit les messages) ou celle des rappels.
fn dlgproc64(raw: usize) -> usize {
    if raw != 0 && crate::wow32::active() {
        crate::wow32::dlgproc64(raw as u32)
    } else {
        raw
    }
}
fn callback64(raw: usize) -> usize {
    if raw != 0 && crate::wow32::active() {
        crate::wow32::callback64(raw as u32)
    } else {
        raw
    }
}

/// Rappel de page (LPFNPSPCALLBACK) : UINT (HWND, UINT, LPPROPSHEETPAGE).
unsafe fn page_callback(desc: usize, msg: u32) -> usize {
    if page_flags(desc) & PSP_USECALLBACK == 0 {
        return 1;
    }
    let cb = callback64(field(desc, PAGE_CALLBACK));
    if cb == 0 {
        return 1;
    }
    let f: extern "win64" fn(usize, u32, usize) -> usize = std::mem::transmute(cb);
    f(0, msg, desc)
}

/// Compteur de références du parent (PSP_USEREFPARENT).
unsafe fn ref_parent(desc: usize, delta: i32) {
    if page_flags(desc) & PSP_USEREFPARENT == 0 {
        return;
    }
    let p = field(desc, PAGE_REFPARENT) as *mut u32;
    if !p.is_null() {
        let v = p.read_unaligned();
        p.write_unaligned(v.wrapping_add_signed(delta));
    }
}

/// Texte ou ressource chaîne (MAKEINTRESOURCE) de `instance`.
unsafe fn text_or_id(instance: usize, value: usize, wide: bool) -> String {
    if value == 0 {
        return String::new();
    }
    if value < 0x1_0000 {
        let mut buf = [0u16; 512];
        let n = user32::load_string_w(instance, value as u32, buf.as_mut_ptr(), buf.len() as i32);
        return String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    }
    if wide {
        crate::dlls::wstr(value as *const u16)
    } else {
        crate::dlls::cstr(value as *const u8)
    }
}

/// Copie d'une description PROPSHEETPAGE (dwSize octets), comme
/// CreatePropertySheetPage ; PSPCB_ADDREF et PSP_USEREFPARENT comptés.
pub(crate) unsafe fn copy_page(psp: usize) -> usize {
    if psp == 0 {
        return 0;
    }
    let size = ((psp as *const u32).read_unaligned() as usize).clamp(4, 0x1000);
    // Au moins la taille de la structure de base, pour lire ses champs.
    let min = 8 + 10 * ptr_size();
    let mut copy = vec![0u8; size.max(min)].into_boxed_slice();
    std::ptr::copy_nonoverlapping(psp as *const u8, copy.as_mut_ptr(), size);
    let desc = Box::into_raw(copy) as *mut u8 as usize;
    ref_parent(desc, 1);
    page_callback(desc, PSPCB_ADDREF);
    desc
}

/// DestroyPropertySheetPage : PSPCB_RELEASE puis libération de la copie.
pub(crate) unsafe fn free_page(desc: usize) {
    if desc == 0 {
        return;
    }
    page_callback(desc, PSPCB_RELEASE);
    ref_parent(desc, -1);
    let size = ((desc as *const u32).read_unaligned() as usize).clamp(4, 0x1000);
    let min = 8 + 10 * ptr_size();
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
        desc as *mut u8,
        size.max(min),
    )));
}

/// Modèle de la page, en octets.
unsafe fn page_template(desc: usize, wide: bool) -> Option<&'static [u8]> {
    let instance = field(desc, PAGE_INSTANCE);
    let t = field(desc, PAGE_TEMPLATE);
    if t == 0 {
        return None;
    }
    if page_flags(desc) & PSP_DLGINDIRECT != 0 {
        Some(template_bytes(t as *const u8))
    } else {
        resource_template(instance, t, wide)
    }
}

/// Titre de l'onglet : pszTitle si PSP_USETITLE, sinon le titre du modèle.
unsafe fn page_title(desc: usize, wide: bool) -> String {
    if page_flags(desc) & PSP_USETITLE != 0 {
        return text_or_id(field(desc, PAGE_INSTANCE), field(desc, PAGE_TITLE), wide);
    }
    page_template(desc, wide)
        .and_then(parse_template)
        .map(|t| t.title)
        .unwrap_or_default()
}

/// Identifiant de ressource du modèle (PSM_IDTOINDEX / PSM_INDEXTOID).
unsafe fn page_resource_id(desc: usize) -> usize {
    if page_flags(desc) & PSP_DLGINDIRECT != 0 {
        0
    } else {
        field(desc, PAGE_TEMPLATE)
    }
}

// ---------------------------------------------------------------------
// Modèle de la feuille
// ---------------------------------------------------------------------

fn push_u16(b: &mut Vec<u8>, v: u16) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn push_u32(b: &mut Vec<u8>, v: u32) {
    b.extend_from_slice(&v.to_le_bytes());
}
fn push_wstr(b: &mut Vec<u8>, s: &str) {
    for u in s.encode_utf16() {
        push_u16(b, u);
    }
    push_u16(b, 0);
}

/// Un contrôle du modèle (DLGITEMTEMPLATE, classe et texte en toutes
/// lettres).
struct Item<'a> {
    style: u32,
    x: i16,
    y: i16,
    cx: i16,
    cy: i16,
    id: u16,
    class: &'a str,
    text: &'a str,
}

/// DLGTEMPLATE de la feuille, tel que le programme le reçoit en
/// PSCB_PRECREATE (il peut en changer le style).
fn frame_template(
    style: u32,
    ex_style: u32,
    size: (i16, i16),
    title: &str,
    font: (u16, &str),
    items: &[Item],
) -> Vec<u8> {
    let mut b = Vec::new();
    push_u32(&mut b, style | DS_SETFONT);
    push_u32(&mut b, ex_style);
    push_u16(&mut b, items.len() as u16);
    for v in [0i16, 0, size.0, size.1] {
        push_u16(&mut b, v as u16);
    }
    push_u16(&mut b, 0); // pas de menu
    push_u16(&mut b, 0); // classe des boîtes
    push_wstr(&mut b, title);
    push_u16(&mut b, font.0);
    push_wstr(&mut b, font.1);
    for it in items {
        while b.len() % 4 != 0 {
            b.push(0);
        }
        push_u32(&mut b, it.style | WS_CHILD | WS_VISIBLE);
        push_u32(&mut b, 0);
        for v in [it.x, it.y, it.cx, it.cy] {
            push_u16(&mut b, v as u16);
        }
        push_u16(&mut b, it.id);
        push_wstr(&mut b, it.class);
        push_wstr(&mut b, it.text);
        push_u16(&mut b, 0);
    }
    b
}

fn tr(fr: &'static str, en: &'static str, de: &'static str, es: &'static str) -> &'static str {
    crate::dlls::comdlg32_ui::tr(fr, en, de, es)
}

fn ok_label() -> &'static str {
    tr("OK", "OK", "OK", "Aceptar")
}
fn cancel_label() -> &'static str {
    tr("Annuler", "Cancel", "Abbrechen", "Cancelar")
}
fn apply_label() -> &'static str {
    tr("Appliquer", "Apply", "Übernehmen", "Aplicar")
}
fn back_label() -> &'static str {
    tr("< &Précédent", "< &Back", "< &Zurück", "< &Atrás")
}
fn next_label() -> &'static str {
    tr("&Suivant >", "&Next >", "&Weiter >", "&Siguiente >")
}
fn finish_label() -> &'static str {
    tr("Terminer", "Finish", "Fertig stellen", "Finalizar")
}
fn help_label() -> &'static str {
    tr("Aide", "Help", "Hilfe", "Ayuda")
}
fn close_label() -> &'static str {
    tr("Fermer", "Close", "Schließen", "Cerrar")
}

/// Titre de la feuille, avec PSH_PROPTITLE « Propriétés de … » (déduction :
/// formulation de la langue de la session).
fn sheet_title(caption: &str, proptitle: bool) -> String {
    if !proptitle {
        return caption.to_string();
    }
    match crate::dlls::dialogs::session_lang().as_str() {
        "fr" => format!("Propriétés de {caption}"),
        "de" => format!("Eigenschaften von {caption}"),
        "es" => format!("Propiedades de {caption}"),
        _ => format!("{caption} Properties"),
    }
}

// Disposition, en unités de dialogue (déduction : marges de 7, boutons de
// 50 x 14 espacés de 4, les mesures usuelles des boîtes de dialogue).
const MARGIN: i16 = 7;
const BUTTON_W: i16 = 50;
const BUTTON_H: i16 = 14;
const GAP: i16 = 4;

/// Boutons de la feuille, de gauche à droite.
fn buttons(flags: u32) -> Vec<(usize, &'static str, u32)> {
    if flags & WIZARD_FLAGS != 0 {
        // Terminer prend la place de Suivant, sauf PSH_WIZARDHASFINISH où
        // il est toujours là (Learn, « PROPSHEETHEADER »).
        // (Terminer caché ou grisé par wiz_buttons() à l'ouverture.)
        let finish = WS_TABSTOP | WS_DISABLED;
        let mut v = vec![
            (ID_WIZBACK, back_label(), WS_TABSTOP | WS_GROUP),
            (ID_WIZNEXT, next_label(), BS_DEFPUSHBUTTON | WS_TABSTOP),
            (ID_WIZFINISH, finish_label(), finish),
            (IDCANCEL, cancel_label(), WS_TABSTOP),
        ];
        if flags & PSH_HASHELP != 0 {
            v.push((IDHELP, help_label(), WS_TABSTOP));
        }
        return v;
    }
    let mut v = vec![
        (IDOK, ok_label(), BS_DEFPUSHBUTTON | WS_TABSTOP | WS_GROUP),
        (IDCANCEL, cancel_label(), WS_TABSTOP),
    ];
    if flags & PSH_NOAPPLYNOW == 0 {
        v.push((ID_APPLY_NOW, apply_label(), WS_TABSTOP | WS_DISABLED));
    }
    if flags & PSH_HASHELP != 0 {
        v.push((IDHELP, help_label(), WS_TABSTOP));
    }
    v
}

// ---------------------------------------------------------------------
// Entrée
// ---------------------------------------------------------------------

/// Ce que WM_INITDIALOG de la feuille reçoit.
struct Pending {
    sheet: Sheet,
    start: usize,
    callback: usize,
}

/// PropertySheetA/W.
pub(crate) unsafe fn property_sheet(header: usize, wide: bool) -> isize {
    if header == 0 {
        return -1;
    }
    let flags = ((header + 4) as *const u32).read_unaligned();
    let wizard = flags & WIZARD_FLAGS != 0;
    let with_header = wizard && flags & PSH_HEADER != 0 && flags & PSH_WIZARD97 != 0;
    let parent = field(header, HDR_PARENT);
    let instance = field(header, HDR_INSTANCE);
    let caption = text_or_id(instance, field(header, HDR_CAPTION), wide);
    let n = (header + 8 + HDR_NPAGES * ptr_size()) as *const u32;
    let n = n.read_unaligned() as usize;
    let list = field(header, HDR_PAGES);
    if list == 0 && n > 0 {
        return -1;
    }
    // Pages : copies des PROPSHEETPAGE (tableau de structures de dwSize
    // octets chacune), ou HPROPSHEETPAGE du programme, que la feuille
    // détruira (Learn, « PROPSHEETHEADER », phpage).
    let mut pages = Vec::with_capacity(n);
    let mut at = list;
    for i in 0..n {
        let desc = if flags & PSH_PROPSHEETPAGE != 0 {
            let size = (at as *const u32).read_unaligned() as usize;
            let d = copy_page(at);
            at += size.max(4);
            d
        } else {
            get_ptr(list + i * ptr_size())
        };
        if desc == 0 {
            continue;
        }
        let title = page_title(desc, wide);
        pages.push(Page {
            desc,
            hwnd: 0,
            title,
            failed: false,
        });
    }
    // Taille commune des pages (la plus grande) et police de la première.
    let mut size = (0i16, 0i16);
    let mut font = (8u16, "MS Shell Dlg".to_string());
    for (i, p) in pages.iter().enumerate() {
        if let Some(t) = page_template(p.desc, wide).and_then(parse_template) {
            size = (size.0.max(t.cx), size.1.max(t.cy));
            if i == 0 && t.style & DS_SETFONT != 0 && !t.face.is_empty() {
                font = (t.point_size, t.face.clone());
            }
        }
    }
    let start = if flags & PSH_USEPSTARTPAGE != 0 {
        let name = text_or_id(instance, field(header, HDR_START), wide);
        pages.iter().position(|p| p.title == name).unwrap_or(0)
    } else {
        get_ptr(header + 8 + HDR_START * ptr_size()) as u32 as usize
    };
    // Modèle de la feuille, en unités de dialogue ; la disposition exacte
    // (hauteur des onglets) est refaite en pixels à WM_INITDIALOG.
    let btns = buttons(flags);
    let tab_w = size.0 + 8;
    let tab_h = size.1 + 20;
    let row = btns.len() as i16 * (BUTTON_W + GAP) - GAP;
    let cx = (tab_w + 2 * MARGIN).max(row + 2 * MARGIN);
    let cy = MARGIN + tab_h + MARGIN + BUTTON_H + MARGIN;
    let mut items = Vec::new();
    if !wizard {
        items.push(Item {
            style: WS_TABSTOP | WS_CLIPSIBLINGS,
            x: MARGIN,
            y: MARGIN,
            cx: tab_w,
            cy: tab_h,
            id: ID_TAB as u16,
            class: "SysTabControl32",
            text: "",
        });
    }
    if with_header {
        for (id, y) in [(ID_HEADER_TITLE, MARGIN), (ID_HEADER_SUBTITLE, MARGIN + 10)] {
            items.push(Item {
                style: SS_NOPREFIX,
                x: MARGIN,
                y,
                cx: tab_w,
                cy: 8,
                id: id as u16,
                class: "Static",
                text: "",
            });
        }
    }
    let mut bx = cx - MARGIN - row;
    for (id, label, style) in &btns {
        items.push(Item {
            style: *style,
            x: bx,
            y: cy - MARGIN - BUTTON_H,
            cx: BUTTON_W,
            cy: BUTTON_H,
            id: *id as u16,
            class: "Button",
            text: label,
        });
        bx += BUTTON_W + GAP;
    }
    let mut style = WS_POPUP | WS_CAPTION | WS_SYSMENU | DS_MODALFRAME | DS_3DLOOK;
    if flags & PSH_NOCONTEXTHELP == 0 && pages.iter().any(|p| page_flags(p.desc) & PSP_HASHELP != 0)
    {
        style |= DS_CONTEXTHELP;
    }
    let ex_style = WS_EX_DLGMODALFRAME | WS_EX_CONTROLPARENT;
    let title = sheet_title(&caption, !wizard && flags & PSH_PROPTITLE != 0);
    let mut bytes = frame_template(style, ex_style, (cx, cy), &title, (font.0, &font.1), &items);
    let callback = if flags & PSH_USECALLBACK != 0 {
        callback64(field(header, HDR_CALLBACK))
    } else {
        0
    };
    if callback != 0 {
        // PSCB_PRECREATE : le programme peut changer le style du modèle.
        let f: extern "win64" fn(usize, u32, isize) -> i32 = std::mem::transmute(callback);
        f(0, PSCB_PRECREATE, bytes.as_mut_ptr() as isize);
    }
    let Some(mut t) = parse_template(&bytes) else {
        return -1;
    };
    if t.style & WS_EX_CONTEXTHELP != 0 {
        t.ex_style |= WS_EX_CONTEXTHELP;
    }
    let modeless = flags & PSH_MODELESS != 0;
    let pending = Box::new(Pending {
        sheet: Sheet {
            frame: 0,
            tab: 0,
            flags,
            wide,
            pages,
            current: None,
            changed: Vec::new(),
            saved: false,
            restart: 0,
            closed: false,
            result: 0,
            page_rect: Rect::default(),
            page_du: size,
            instance,
            wizard,
            header: with_header,
            wiz_buttons: PSWIZB_BACK | PSWIZB_NEXT,
        },
        start,
        callback,
    });
    let owner = if parent != 0 && !modeless {
        super::top_level(parent)
    } else {
        parent
    };
    let frame = create_from_template(
        &t,
        instance,
        owner,
        sheet_proc as *const () as usize,
        Box::into_raw(pending) as isize,
        wide,
    );
    if frame == 0 {
        return -1;
    }
    if modeless {
        user32::show_window(frame, 5);
        return frame as isize;
    }
    super::run_modal(frame, owner);
    // La boucle modale a pu finir sans OK ni Annuler (pas d'affichage,
    // WM_QUIT) : c'est une annulation.
    let result = lock(sheets()).remove(&frame).map(|s| {
        let r = if s.closed {
            s.result
        } else {
            final_result(&s, false)
        };
        free_pages(s.pages);
        r
    });
    result.unwrap_or(0)
}

/// Valeur rendue (Learn, « PropertySheet ») : 1 ou plus si des
/// modifications ont été enregistrées, 0 sinon ; ID_PSRESTARTWINDOWS ou
/// ID_PSREBOOTSYSTEM si une page l'a demandé. Déduction : un OK réussi
/// compte comme enregistrement, même sans PSM_CHANGED.
fn final_result(s: &Sheet, ok: bool) -> isize {
    if ok || s.saved {
        s.restart.max(1)
    } else {
        0
    }
}

unsafe fn free_pages(pages: Vec<Page>) {
    for p in pages {
        free_page(p.desc);
    }
}

// ---------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------

/// WM_NOTIFY d'une notification PSN_* à une page ; rend DWLP_MSGRESULT.
unsafe fn notify(frame: usize, page: usize, code: i32, lparam: isize) -> isize {
    if page == 0 {
        return 0;
    }
    // PSHNOTIFY (disposition x64 ; la passerelle la convertit pour une
    // page x86).
    #[repr(C)]
    struct PshNotify {
        hwnd_from: usize,
        id_from: usize,
        code: i32,
        lparam: isize,
    }
    let mut n = PshNotify {
        hwnd_from: frame,
        id_from: 0,
        code,
        lparam,
    };
    user32::send_message_w(page, WM_NOTIFY, 0, &mut n as *mut PshNotify as isize)
}

/// Crée la page `i` si ce n'est pas encore fait ; rend sa fenêtre.
unsafe fn ensure_page(frame: usize, i: usize) -> usize {
    let Some((desc, hwnd, failed, wide, rect, size)) = with_sheet(frame, |s| {
        s.pages
            .get(i)
            .map(|p| (p.desc, p.hwnd, p.failed, s.wide, s.page_rect, s.page_du))
    })
    .flatten() else {
        return 0;
    };
    if hwnd != 0 || failed {
        return hwnd;
    }
    let created = (|| {
        if page_callback(desc, PSPCB_CREATE) == 0 {
            return 0;
        }
        let Some(mut t) = page_template(desc, wide).and_then(parse_template) else {
            return 0;
        };
        // Une page est une boîte enfant sans cadre ni légende (déduction :
        // les modèles de page portent souvent WS_POPUP | WS_CAPTION).
        t.style &=
            !(WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | DS_MODALFRAME | WS_VISIBLE);
        t.style |= WS_CHILD | DS_CONTROL | WS_TABSTOP;
        t.ex_style |= WS_EX_CONTROLPARENT;
        t.x = 0;
        t.y = 0;
        let _ = size;
        t.menu = NameOrId::None;
        let proc_addr = dlgproc64(field(desc, PAGE_DLGPROC));
        create_from_template(
            &t,
            field(desc, PAGE_INSTANCE),
            frame,
            proc_addr,
            desc as isize,
            wide,
        )
    })();
    if created == 0 {
        crate::trace!("PropertySheet : page {i} non créée");
        with_sheet(frame, |s| {
            if let Some(p) = s.pages.get_mut(i) {
                p.failed = true;
            }
        });
        return 0;
    }
    user32::set_window_pos(
        created,
        0,
        rect.left,
        rect.top,
        rect.width(),
        rect.height(),
        0x0014, // SWP_NOZORDER | SWP_NOACTIVATE
    );
    with_sheet(frame, |s| {
        if let Some(p) = s.pages.get_mut(i) {
            p.hwnd = created;
        }
    });
    created
}

/// Active la page `i` : PSN_SETACTIVE, affichage, onglet.
unsafe fn activate(frame: usize, i: usize) -> bool {
    let hwnd = ensure_page(frame, i);
    if hwnd == 0 {
        return false;
    }
    let (old, tab) = with_sheet(frame, |s| (s.current, s.tab)).unwrap_or((None, 0));
    // PSN_SETACTIVE : -1 refuse l'activation (Learn, « PSN_SETACTIVE »).
    if notify(frame, hwnd, PSN_SETACTIVE, 0) == -1 {
        return false;
    }
    if let Some(o) = old {
        let oh = with_sheet(frame, |s| s.pages.get(o).map_or(0, |p| p.hwnd)).unwrap_or(0);
        if oh != 0 && oh != hwnd {
            user32::show_window(oh, 0);
        }
    }
    with_sheet(frame, |s| s.current = Some(i));
    if tab != 0 && user32::send_message_w(tab, TCM_GETCURSEL, 0, 0) != i as isize {
        user32::send_message_w(tab, TCM_SETCURSEL, i, 0);
    }
    user32::show_window(hwnd, 5);
    update_header(frame, i);
    true
}

/// En-tête d'assistant : titre et sous-titre de la page `i`
/// (PSP_USEHEADERTITLE / PSP_USEHEADERSUBTITLE) ; caché pour une page
/// PSP_HIDEHEADER.
unsafe fn update_header(frame: usize, i: usize) {
    let Some((header, desc, wide)) = with_sheet(frame, |s| {
        (s.header, s.pages.get(i).map_or(0, |p| p.desc), s.wide)
    }) else {
        return;
    };
    if !header || desc == 0 {
        return;
    }
    let flags = page_flags(desc);
    let instance = field(desc, PAGE_INSTANCE);
    let show = flags & PSP_HIDEHEADER == 0;
    for (id, flag, k) in [
        (ID_HEADER_TITLE, PSP_USEHEADERTITLE, PAGE_HEADERTITLE),
        (
            ID_HEADER_SUBTITLE,
            PSP_USEHEADERSUBTITLE,
            PAGE_HEADERSUBTITLE,
        ),
    ] {
        let st = user32::get_dlg_item(frame, id as i32);
        if st == 0 {
            continue;
        }
        let text = if flags & flag != 0 {
            text_or_id(instance, field(desc, k), wide)
        } else {
            String::new()
        };
        set_text(st, &text);
        user32::show_window(st, if show { 5 } else { 0 });
    }
}

unsafe fn set_text(hwnd: usize, text: &str) {
    let w: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    user32::set_window_text_w(hwnd, w.as_ptr());
}

/// État des boutons d'un assistant (PSM_SETWIZBUTTONS, Learn) : Précédent
/// et Suivant actifs selon PSWIZB_BACK / PSWIZB_NEXT ; PSWIZB_FINISH montre
/// Terminer à la place de Suivant, PSWIZB_DISABLEDFINISH le montre grisé.
/// Avec PSH_WIZARDHASFINISH, Suivant et Terminer restent tous deux là.
unsafe fn wiz_buttons(frame: usize, set: u32) {
    let Some(flags) = with_sheet(frame, |s| {
        s.wiz_buttons = set;
        s.flags
    }) else {
        return;
    };
    let item = |id: usize| user32::get_dlg_item(frame, id as i32);
    let (back, next, finish) = (item(ID_WIZBACK), item(ID_WIZNEXT), item(ID_WIZFINISH));
    let finish_shown = set & (PSWIZB_FINISH | PSWIZB_DISABLEDFINISH) != 0;
    let has_finish = flags & PSH_WIZARDHASFINISH != 0;
    user32::enable_window(back, (set & PSWIZB_BACK != 0) as i32);
    user32::enable_window(next, (set & PSWIZB_NEXT != 0) as i32);
    user32::enable_window(finish, (set & PSWIZB_FINISH != 0) as i32);
    if has_finish {
        user32::show_window(next, 5);
        user32::show_window(finish, 5);
    } else {
        user32::show_window(next, if finish_shown { 0 } else { 5 });
        user32::show_window(finish, if finish_shown { 5 } else { 0 });
    }
    // Bouton par défaut (Entrée) : Terminer s'il est montré et actif.
    let def = if set & PSWIZB_FINISH != 0 && (finish_shown || has_finish) {
        ID_WIZFINISH
    } else {
        ID_WIZNEXT
    };
    user32::send_message_w(frame, DM_SETDEFID, def, 0);
}

/// Suivant (`forward`) ou Précédent : PSN_WIZNEXT / PSN_WIZBACK à la page
/// courante. Learn : -1 garde la page, 0 passe à la voisine, une autre
/// valeur est l'identifiant de ressource de la page où aller. Une page qui
/// refuse PSN_SETACTIVE (-1) est sautée dans le même sens.
unsafe fn wiz_step(frame: usize, forward: bool) {
    let page = current_hwnd(frame);
    let code = if forward { PSN_WIZNEXT } else { PSN_WIZBACK };
    let r = if page != 0 {
        notify(frame, page, code, 0)
    } else {
        0
    };
    if r == -1 {
        return;
    }
    let Some((cur, n)) = with_sheet(frame, |s| (s.current, s.pages.len())) else {
        return;
    };
    let cur = cur.unwrap_or(0);
    let target = if r != 0 {
        with_sheet(frame, |s| {
            s.pages
                .iter()
                .position(|p| page_resource_id(p.desc) == r as usize)
        })
        .flatten()
    } else if forward {
        (cur + 1 < n).then_some(cur + 1)
    } else {
        cur.checked_sub(1)
    };
    let Some(mut i) = target else {
        return;
    };
    loop {
        if activate(frame, i) {
            return;
        }
        let next = if forward {
            (i + 1 < n).then_some(i + 1)
        } else {
            i.checked_sub(1)
        };
        match next {
            Some(j) if j != cur => i = j,
            _ => {
                // Aucune page n'accepte : la page courante reste affichée.
                activate(frame, cur);
                return;
            }
        }
    }
}

/// Terminer : PSN_WIZFINISH à la page courante ; 0 ferme l'assistant
/// (Learn, « PSN_WIZFINISH » : une valeur non nulle l'empêche).
unsafe fn wiz_finish(frame: usize) {
    let page = current_hwnd(frame);
    if page != 0 && notify(frame, page, PSN_WIZFINISH, 0) != 0 {
        return;
    }
    close(frame, true);
}

/// PSN_KILLACTIVE à la page courante : faux si elle refuse de partir.
unsafe fn leave_current(frame: usize) -> bool {
    let page = current_hwnd(frame);
    page == 0 || notify(frame, page, PSN_KILLACTIVE, 0) == 0
}

fn current_hwnd(frame: usize) -> usize {
    with_sheet(frame, |s| {
        s.current.and_then(|i| s.pages.get(i)).map_or(0, |p| p.hwnd)
    })
    .unwrap_or(0)
}

fn created_pages(frame: usize) -> Vec<(usize, usize)> {
    with_sheet(frame, |s| {
        s.pages
            .iter()
            .enumerate()
            .filter(|(_, p)| p.hwnd != 0)
            .map(|(i, p)| (i, p.hwnd))
            .collect()
    })
    .unwrap_or_default()
}

/// Applique les pages créées (PSN_KILLACTIVE puis PSN_APPLY à chacune).
/// `ok` : lParam de PSN_APPLY, vrai pour OK. Faux si une page refuse.
unsafe fn apply(frame: usize, ok: bool) -> bool {
    if !leave_current(frame) {
        return false;
    }
    for (i, hwnd) in created_pages(frame) {
        match notify(frame, hwnd, PSN_APPLY, ok as isize) {
            PSNRET_INVALID => {
                activate(frame, i);
                return false;
            }
            PSNRET_INVALID_NOCHANGEPAGE => return false,
            _ => {}
        }
    }
    let had_changes = with_sheet(frame, |s| {
        let had = !s.changed.is_empty();
        s.changed.clear();
        if had {
            s.saved = true;
        }
        had
    })
    .unwrap_or(false);
    let _ = had_changes;
    set_apply_enabled(frame, false);
    true
}

fn set_apply_enabled(frame: usize, on: bool) {
    let b = user32::get_dlg_item(frame, ID_APPLY_NOW as i32);
    if b != 0 {
        unsafe { user32::enable_window(b, on as i32) };
    }
}

/// Fin de la feuille (OK ou Annuler) : résultat noté, boucle modale
/// arrêtée ; une feuille non modale reste à détruire par le programme
/// (PSM_GETCURRENTPAGEHWND rend alors NULL).
unsafe fn close(frame: usize, ok: bool) {
    let modeless = with_sheet(frame, |s| {
        s.closed = true;
        s.result = final_result(s, ok);
        s.flags & PSH_MODELESS != 0
    })
    .unwrap_or(false);
    if !modeless {
        super::end_dialog(frame, 1);
    }
}

unsafe fn cancel(frame: usize) {
    let page = current_hwnd(frame);
    if page != 0 && notify(frame, page, PSN_QUERYCANCEL, 0) != 0 {
        return;
    }
    for (_, hwnd) in created_pages(frame) {
        notify(frame, hwnd, PSN_RESET, 0);
    }
    close(frame, false);
}

/// Mise en place, en pixels : onglets, zone des pages, boutons, taille.
unsafe fn layout(frame: usize) {
    let Some((tab, du, wizard, header, flags)) =
        with_sheet(frame, |s| (s.tab, s.page_du, s.wizard, s.header, s.flags))
    else {
        return;
    };
    let du_rect = |x: i32, y: i32, w: i32, h: i32| {
        let mut r = Rect {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        };
        super::map_dialog_rect(frame, &mut r);
        r
    };
    let page = du_rect(0, 0, du.0 as i32, du.1 as i32);
    let margin = du_rect(0, 0, MARGIN as i32, MARGIN as i32);
    let button = du_rect(0, 0, BUTTON_W as i32, BUTTON_H as i32);
    let gap = du_rect(0, 0, GAP as i32, GAP as i32).width();
    let (mx, my) = (margin.width(), margin.height());
    if wizard {
        layout_wizard(frame, page, (mx, my), button, gap, header, flags);
        return;
    }
    // Rectangle du contrôle d'onglets qui donne cette zone d'affichage.
    let mut outer = Rect {
        left: 0,
        top: 0,
        right: page.width(),
        bottom: page.height(),
    };
    if tab != 0 {
        user32::send_message_w(tab, TCM_ADJUSTRECT, 1, &mut outer as *mut Rect as isize);
    }
    let (tw, th) = (outer.width(), outer.height());
    let page_rect = Rect {
        left: mx - outer.left,
        top: my - outer.top,
        right: mx - outer.left + page.width(),
        bottom: my - outer.top + page.height(),
    };
    let ids: Vec<usize> = [IDOK, IDCANCEL, ID_APPLY_NOW, IDHELP]
        .into_iter()
        .filter(|&id| user32::get_dlg_item(frame, id as i32) != 0)
        .collect();
    let (bw, bh) = (button.width(), button.height());
    let row = ids.len() as i32 * (bw + gap) - gap;
    let cw = (mx + tw + mx).max(row + 2 * mx);
    let ch = my + th + my + bh + my;
    if tab != 0 {
        user32::set_window_pos(tab, 0, mx, my, tw, th, 0x0014);
    }
    let mut x = cw - mx - row;
    for id in ids {
        let b = user32::get_dlg_item(frame, id as i32);
        user32::set_window_pos(b, 0, x, ch - my - bh, bw, bh, 0x0014);
        x += bw + gap;
    }
    resize_frame(frame, cw, ch, page_rect);
}

/// Disposition d'un assistant : en-tête éventuel (titre et sous-titre de la
/// page), zone des pages, puis la rangée Précédent / Suivant (ou Terminer)
/// / Annuler / Aide. Déduction : hauteur d'en-tête de 30 unités, Précédent
/// et Suivant accolés ; ce sont nos choix.
unsafe fn layout_wizard(
    frame: usize,
    page: Rect,
    (mx, my): (i32, i32),
    button: Rect,
    gap: i32,
    header: bool,
    flags: u32,
) {
    let header_h = if header {
        let mut r = Rect {
            left: 0,
            top: 0,
            right: 30,
            bottom: 30,
        };
        super::map_dialog_rect(frame, &mut r);
        r.height()
    } else {
        0
    };
    let page_rect = Rect {
        left: mx,
        top: header_h + my,
        right: mx + page.width(),
        bottom: header_h + my + page.height(),
    };
    let (bw, bh) = (button.width(), button.height());
    let has_finish = flags & PSH_WIZARDHASFINISH != 0;
    let mut slots: Vec<Vec<usize>> = vec![vec![ID_WIZBACK]];
    if has_finish {
        slots.push(vec![ID_WIZNEXT]);
        slots.push(vec![ID_WIZFINISH]);
    } else {
        slots.push(vec![ID_WIZNEXT, ID_WIZFINISH]);
    }
    slots.push(vec![IDCANCEL]);
    if user32::get_dlg_item(frame, IDHELP as i32) != 0 {
        slots.push(vec![IDHELP]);
    }
    let row = slots.len() as i32 * (bw + gap) - gap;
    let cw = (mx + page.width() + mx).max(row + 2 * mx);
    let ch = page_rect.bottom + my + bh + my;
    let mut x = cw - mx - row;
    for (k, slot) in slots.iter().enumerate() {
        for &id in slot {
            let b = user32::get_dlg_item(frame, id as i32);
            if b != 0 {
                user32::set_window_pos(b, 0, x, ch - my - bh, bw, bh, 0x0014);
            }
        }
        // Précédent et Suivant accolés ; un écart entre les autres.
        x += bw + if k == 0 { 0 } else { gap };
    }
    if header {
        let text_h = bh;
        for (k, id) in [ID_HEADER_TITLE, ID_HEADER_SUBTITLE]
            .into_iter()
            .enumerate()
        {
            let s = user32::get_dlg_item(frame, id as i32);
            if s != 0 {
                let y = my / 2 + k as i32 * text_h;
                user32::set_window_pos(s, 0, mx, y, cw - 2 * mx, text_h, 0x0014);
            }
        }
    }
    resize_frame(frame, cw, ch, page_rect);
}

/// Taille extérieure de la feuille pour cette zone client (même centre),
/// puis les pages créées à leur place.
unsafe fn resize_frame(frame: usize, cw: i32, ch: i32, page_rect: Rect) {
    let style = crate::dlls::gui::window_style(frame).unwrap_or(0);
    let ex = crate::dlls::gui::window_ex_style(frame).unwrap_or(0);
    let mut want = Rect {
        left: 0,
        top: 0,
        right: cw,
        bottom: ch,
    };
    user32::adjust_window_rect_ex(&mut want, style, 0, ex);
    let mut now = Rect::default();
    user32::get_window_rect(frame, &mut now);
    let cx = now.left + now.width() / 2;
    let cy = now.top + now.height() / 2;
    let (w, h) = (want.width(), want.height());
    user32::set_window_pos(frame, 0, cx - w / 2, cy - h / 2, w, h, 0x0014);
    with_sheet(frame, |s| s.page_rect = page_rect);
    for (_, hwnd) in created_pages(frame) {
        user32::set_window_pos(
            hwnd,
            0,
            page_rect.left,
            page_rect.top,
            page_rect.width(),
            page_rect.height(),
            0x0014,
        );
    }
}

unsafe fn insert_tab(tab: usize, at: usize, title: &str) {
    #[repr(C)]
    struct TcItemW {
        mask: u32,
        state: u32,
        state_mask: u32,
        text: *const u16,
        text_max: i32,
        image: i32,
        param: isize,
    }
    let w: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
    let it = TcItemW {
        mask: 1, // TCIF_TEXT
        state: 0,
        state_mask: 0,
        text: w.as_ptr(),
        text_max: 0,
        image: -1,
        param: 0,
    };
    user32::send_message_w(tab, TCM_INSERTITEMW, at, &it as *const TcItemW as isize);
}

/// Index d'une page désignée par index (wParam) ou par HPROPSHEETPAGE.
fn page_index(frame: usize, index: usize, hpage: isize) -> Option<usize> {
    with_sheet(frame, |s| {
        if hpage != 0 {
            s.pages.iter().position(|p| p.desc == hpage as usize)
        } else {
            (index < s.pages.len()).then_some(index)
        }
    })
    .flatten()
}

unsafe fn add_page(frame: usize, at: Option<usize>, hpage: usize) -> bool {
    if hpage == 0 {
        return false;
    }
    let Some((wide, tab, len)) = with_sheet(frame, |s| (s.wide, s.tab, s.pages.len())) else {
        return false;
    };
    let at = at.unwrap_or(len).min(len);
    let title = page_title(hpage, wide);
    with_sheet(frame, |s| {
        s.pages.insert(
            at,
            Page {
                desc: hpage,
                hwnd: 0,
                title: title.clone(),
                failed: false,
            },
        );
        if let Some(c) = s.current {
            if c >= at {
                s.current = Some(c + 1);
            }
        }
    });
    if tab != 0 {
        insert_tab(tab, at, &title);
    }
    true
}

unsafe fn remove_page(frame: usize, i: usize) {
    let Some(Some((page, was_current, tab, len))) = with_sheet(frame, |s| {
        if i >= s.pages.len() {
            return None;
        }
        let p = s.pages.remove(i);
        s.changed.retain(|&h| h != p.hwnd);
        let was = s.current == Some(i);
        s.current = match s.current {
            Some(c) if c > i => Some(c - 1),
            Some(c) if c == i => None,
            c => c,
        };
        Some((p, was, s.tab, s.pages.len()))
    }) else {
        return;
    };
    if tab != 0 {
        user32::send_message_w(tab, TCM_DELETEITEM, i, 0);
    }
    if page.hwnd != 0 {
        user32::destroy_window(page.hwnd);
    }
    free_page(page.desc);
    if was_current && len > 0 {
        activate(frame, i.min(len - 1));
    }
}

// ---------------------------------------------------------------------
// Procédure de la feuille
// ---------------------------------------------------------------------

/// Résultat d'un message de la feuille : DWLP_MSGRESULT, et TRUE.
fn reply(frame: usize, value: isize) -> isize {
    unsafe { user32::set_window_long_ptr_w(frame, 0, value) };
    1
}

unsafe extern "win64" fn sheet_proc(frame: usize, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        WM_INITDIALOG => {
            let pending = Box::from_raw(lp as *mut Pending);
            let Pending {
                mut sheet,
                start,
                callback,
            } = *pending;
            sheet.frame = frame;
            sheet.tab = user32::get_dlg_item(frame, ID_TAB as i32);
            let tab = sheet.tab;
            let titles: Vec<String> = sheet.pages.iter().map(|p| p.title.clone()).collect();
            let n = titles.len();
            lock(sheets()).insert(frame, sheet);
            if tab != 0 {
                let font = user32::send_message_w(frame, WM_GETFONT, 0, 0);
                user32::send_message_w(tab, WM_SETFONT, font as usize, 0);
                for (i, t) in titles.iter().enumerate() {
                    insert_tab(tab, i, t);
                }
            }
            let font = user32::send_message_w(frame, WM_GETFONT, 0, 0);
            for id in [ID_HEADER_TITLE, ID_HEADER_SUBTITLE] {
                let st = user32::get_dlg_item(frame, id as i32);
                if st != 0 {
                    user32::send_message_w(st, WM_SETFONT, font as usize, 0);
                }
            }
            layout(frame);
            if with_sheet(frame, |s| s.wizard).unwrap_or(false) {
                wiz_buttons(frame, PSWIZB_BACK | PSWIZB_NEXT);
            }
            if n > 0 {
                let first = if start < n { start } else { 0 };
                if !activate(frame, first) {
                    // Page de départ impossible : la première qui s'ouvre.
                    for i in 0..n {
                        if activate(frame, i) {
                            break;
                        }
                    }
                }
            }
            if callback != 0 {
                let f: extern "win64" fn(usize, u32, isize) -> i32 = std::mem::transmute(callback);
                f(frame, PSCB_INITIALIZED, 0);
            }
            // Focus sur le premier contrôle de la page, sinon sur les
            // onglets.
            let page = current_hwnd(frame);
            let target = if page != 0 {
                super::next_tab_item(page, 0, false)
            } else {
                0
            };
            user32::set_focus(if target != 0 { target } else { tab });
            0
        }
        WM_COMMAND => {
            let id = wp & 0xFFFF;
            let code = (wp >> 16) & 0xFFFF;
            if code != 0 && lp != 0 {
                return 0;
            }
            match id {
                IDOK if with_sheet(frame, |s| s.wizard).unwrap_or(false) => {
                    // Entrée dans un assistant : le bouton par défaut
                    // (déduction : Terminer s'il est actif, sinon Suivant).
                    let set = with_sheet(frame, |s| s.wiz_buttons).unwrap_or(0);
                    if set & PSWIZB_FINISH != 0 {
                        wiz_finish(frame);
                    } else if set & PSWIZB_NEXT != 0 {
                        wiz_step(frame, true);
                    }
                    1
                }
                IDOK => {
                    if apply(frame, true) {
                        close(frame, true);
                    }
                    1
                }
                IDCANCEL => {
                    cancel(frame);
                    1
                }
                ID_APPLY_NOW => {
                    apply(frame, false);
                    1
                }
                IDHELP => {
                    notify(frame, current_hwnd(frame), PSN_HELP, 0);
                    1
                }
                ID_WIZBACK => {
                    wiz_step(frame, false);
                    1
                }
                ID_WIZNEXT => {
                    wiz_step(frame, true);
                    1
                }
                ID_WIZFINISH => {
                    wiz_finish(frame);
                    1
                }
                _ => 0,
            }
        }
        WM_NOTIFY if lp != 0 => {
            let code =
                ((lp as usize + 2 * std::mem::size_of::<usize>()) as *const i32).read_unaligned();
            let from = (lp as *const usize).read_unaligned();
            let tab = with_sheet(frame, |s| s.tab).unwrap_or(0);
            if from != tab || tab == 0 {
                return 0;
            }
            match code {
                TCN_SELCHANGING => reply(frame, (!leave_current(frame)) as isize),
                TCN_SELCHANGE => {
                    let i = user32::send_message_w(tab, TCM_GETCURSEL, 0, 0);
                    if i >= 0 && !activate(frame, i as usize) {
                        // Page refusée : l'onglet revient sur la page courante.
                        if let Some(c) = with_sheet(frame, |s| s.current).flatten() {
                            user32::send_message_w(tab, TCM_SETCURSEL, c, 0);
                        }
                    }
                    reply(frame, 0)
                }
                _ => 0,
            }
        }
        PSM_SETCURSEL => {
            let ok = match page_index(frame, wp, lp) {
                Some(i) if leave_current(frame) => activate(frame, i),
                _ => false,
            };
            reply(frame, ok as isize)
        }
        PSM_SETCURSELID => {
            let i = with_sheet(frame, |s| {
                s.pages
                    .iter()
                    .position(|p| page_resource_id(p.desc) == lp as usize)
            })
            .flatten();
            let ok = match i {
                Some(i) if leave_current(frame) => activate(frame, i),
                _ => false,
            };
            reply(frame, ok as isize)
        }
        PSM_ADDPAGE => reply(frame, add_page(frame, None, lp as usize) as isize),
        PSM_INSERTPAGE => {
            // wParam : index, ou HPROPSHEETPAGE après lequel insérer.
            let at = if wp < 0x1_0000 {
                Some(wp)
            } else {
                page_index(frame, 0, wp as isize).map(|i| i + 1)
            };
            reply(frame, add_page(frame, at, lp as usize) as isize)
        }
        PSM_REMOVEPAGE => {
            if let Some(i) = page_index(frame, wp, lp) {
                remove_page(frame, i);
            }
            reply(frame, 0)
        }
        PSM_CHANGED => {
            with_sheet(frame, |s| {
                if !s.changed.contains(&wp) {
                    s.changed.push(wp);
                }
            });
            set_apply_enabled(frame, true);
            reply(frame, 0)
        }
        PSM_UNCHANGED => {
            let none = with_sheet(frame, |s| {
                s.changed.retain(|&h| h != wp);
                s.changed.is_empty()
            })
            .unwrap_or(true);
            if none {
                set_apply_enabled(frame, false);
            }
            reply(frame, 0)
        }
        PSM_RESTARTWINDOWS | PSM_REBOOTSYSTEM => {
            let v = if msg == PSM_REBOOTSYSTEM {
                ID_PSREBOOTSYSTEM
            } else {
                ID_PSRESTARTWINDOWS
            };
            with_sheet(frame, |s| s.restart = s.restart.max(v));
            reply(frame, 0)
        }
        PSM_CANCELTOCLOSE => {
            let cancel = user32::get_dlg_item(frame, IDCANCEL as i32);
            if cancel != 0 {
                user32::enable_window(cancel, 0);
            }
            let ok = user32::get_dlg_item(frame, IDOK as i32);
            if ok != 0 {
                let w: Vec<u16> = close_label().encode_utf16().chain(Some(0)).collect();
                user32::set_window_text_w(ok, w.as_ptr());
            }
            reply(frame, 0)
        }
        PSM_QUERYSIBLINGS => {
            for (_, hwnd) in created_pages(frame) {
                let r = user32::send_message_w(hwnd, PSM_QUERYSIBLINGS, wp, lp);
                if r != 0 {
                    return reply(frame, r);
                }
            }
            reply(frame, 0)
        }
        PSM_APPLY => reply(frame, apply(frame, false) as isize),
        PSM_SETTITLEW | PSM_SETTITLEA => {
            let (wide, instance) = with_sheet(frame, |s| (s.wide, s.instance)).unwrap_or((true, 0));
            let _ = wide;
            let wide = msg == PSM_SETTITLEW;
            let caption = text_or_id(instance, lp as usize, wide);
            let title = sheet_title(&caption, wp as u32 & PSH_PROPTITLE != 0);
            let w: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
            user32::set_window_text_w(frame, w.as_ptr());
            reply(frame, 0)
        }
        PSM_PRESSBUTTON => {
            let id = match wp {
                PSBTN_BACK => ID_WIZBACK,
                PSBTN_NEXT => ID_WIZNEXT,
                PSBTN_FINISH => ID_WIZFINISH,
                PSBTN_OK => IDOK,
                PSBTN_CANCEL => IDCANCEL,
                PSBTN_APPLYNOW => ID_APPLY_NOW,
                PSBTN_HELP => IDHELP,
                _ => return reply(frame, 0),
            };
            let b = user32::get_dlg_item(frame, id as i32);
            if b != 0 && user32::is_window_enabled(b) != 0 {
                user32::post_message_w(frame, WM_COMMAND, id, b as isize);
            }
            reply(frame, 0)
        }
        PSM_GETTABCONTROL => reply(frame, with_sheet(frame, |s| s.tab).unwrap_or(0) as isize),
        PSM_GETCURRENTPAGEHWND => {
            let closed = with_sheet(frame, |s| s.closed).unwrap_or(true);
            reply(
                frame,
                if closed {
                    0
                } else {
                    current_hwnd(frame) as isize
                },
            )
        }
        PSM_ISDIALOGMESSAGE => {
            let r = if lp != 0 {
                super::is_dialog_message_w(frame, lp as *const super::Msg)
            } else {
                0
            };
            reply(frame, r as isize)
        }
        PSM_HWNDTOINDEX => {
            let i = with_sheet(frame, |s| {
                s.pages.iter().position(|p| p.hwnd == wp && wp != 0)
            })
            .flatten();
            reply(frame, i.map_or(-1, |i| i as isize))
        }
        PSM_INDEXTOHWND => {
            let h = ensure_page(frame, wp);
            reply(frame, h as isize)
        }
        PSM_PAGETOINDEX => {
            let i = page_index(frame, usize::MAX, lp);
            reply(frame, i.map_or(-1, |i| i as isize))
        }
        PSM_INDEXTOPAGE => {
            let p = with_sheet(frame, |s| s.pages.get(wp).map_or(0, |p| p.desc)).unwrap_or(0);
            reply(frame, p as isize)
        }
        PSM_IDTOINDEX => {
            let i = with_sheet(frame, |s| {
                s.pages
                    .iter()
                    .position(|p| page_resource_id(p.desc) == lp as usize)
            })
            .flatten();
            reply(frame, i.map_or(-1, |i| i as isize))
        }
        PSM_INDEXTOID => {
            let id = with_sheet(frame, |s| {
                s.pages.get(wp).map_or(0, |p| page_resource_id(p.desc))
            })
            .unwrap_or(0);
            reply(frame, id as isize)
        }
        PSM_GETRESULT => {
            let r = with_sheet(frame, |s| if s.closed { s.result } else { -1 }).unwrap_or(-1);
            reply(frame, r)
        }
        PSM_SETWIZBUTTONS => {
            wiz_buttons(frame, lp as u32);
            reply(frame, 0)
        }
        PSM_SETFINISHTEXTW | PSM_SETFINISHTEXTA => {
            // Learn : le texte va sur Terminer, qui est montré et actif ;
            // Précédent et Suivant sont cachés.
            let instance = with_sheet(frame, |s| s.instance).unwrap_or(0);
            let text = text_or_id(instance, lp as usize, msg == PSM_SETFINISHTEXTW);
            let item = |id: usize| user32::get_dlg_item(frame, id as i32);
            let finish = item(ID_WIZFINISH);
            if finish != 0 {
                set_text(finish, &text);
                user32::enable_window(finish, 1);
                user32::show_window(finish, 5);
                user32::show_window(item(ID_WIZBACK), 0);
                user32::show_window(item(ID_WIZNEXT), 0);
                user32::send_message_w(frame, DM_SETDEFID, ID_WIZFINISH, 0);
            }
            reply(frame, 0)
        }
        PSM_SETHEADERTITLEW
        | PSM_SETHEADERTITLEA
        | PSM_SETHEADERSUBTITLEW
        | PSM_SETHEADERSUBTITLEA => {
            let (cur, instance) =
                with_sheet(frame, |s| (s.current, s.instance)).unwrap_or((None, 0));
            let wide = matches!(msg, PSM_SETHEADERTITLEW | PSM_SETHEADERSUBTITLEW);
            let id = if matches!(msg, PSM_SETHEADERTITLEW | PSM_SETHEADERTITLEA) {
                ID_HEADER_TITLE
            } else {
                ID_HEADER_SUBTITLE
            };
            let st = user32::get_dlg_item(frame, id as i32);
            if st != 0 && cur == Some(wp) {
                set_text(st, &text_or_id(instance, lp as usize, wide));
            }
            reply(frame, 0)
        }
        PSM_SHOWWIZBUTTONS | PSM_ENABLEWIZBUTTONS => {
            // wParam : boutons à montrer (activer), lParam : boutons
            // concernés (Learn, « PSM_SHOWWIZBUTTONS »).
            let (set, mask) = (wp as u32, lp as u32);
            for (bit, id) in [
                (PSWIZB_BACK, ID_WIZBACK),
                (PSWIZB_NEXT, ID_WIZNEXT),
                (PSWIZB_FINISH, ID_WIZFINISH),
                (PSWIZB_CANCEL, IDCANCEL),
            ] {
                if mask & bit == 0 {
                    continue;
                }
                let b = user32::get_dlg_item(frame, id as i32);
                if b == 0 {
                    continue;
                }
                let on = set & bit != 0;
                if msg == PSM_SHOWWIZBUTTONS {
                    user32::show_window(b, if on { 5 } else { 0 });
                } else {
                    user32::enable_window(b, on as i32);
                }
            }
            reply(frame, 0)
        }
        PSM_SETBUTTONTEXTW => {
            // wParam : PSWIZB_* du bouton, lParam : texte.
            let id = match wp as u32 {
                PSWIZB_BACK => ID_WIZBACK,
                PSWIZB_NEXT => ID_WIZNEXT,
                PSWIZB_FINISH => ID_WIZFINISH,
                PSWIZB_CANCEL => IDCANCEL,
                _ => return reply(frame, 0),
            };
            let b = user32::get_dlg_item(frame, id as i32);
            if b != 0 && lp != 0 {
                set_text(b, &crate::dlls::wstr(lp as *const u16));
            }
            reply(frame, 0)
        }
        PSM_RECALCPAGESIZES => {
            layout(frame);
            reply(frame, 1)
        }
        WM_DESTROY => {
            // Feuille non modale détruite par le programme : ses pages.
            let modeless = with_sheet(frame, |s| s.flags & PSH_MODELESS != 0).unwrap_or(false);
            if modeless {
                if let Some(s) = lock(sheets()).remove(&frame) {
                    free_pages(s.pages);
                }
            }
            0
        }
        _ => 0,
    }
}

#[cfg(test)]
pub(crate) fn test_frame_template(title: &str) -> Vec<u8> {
    frame_template(
        WS_POPUP | WS_CAPTION,
        0,
        (100, 80),
        title,
        (8, "MS Shell Dlg"),
        &[Item {
            style: WS_TABSTOP,
            x: 7,
            y: 7,
            cx: 50,
            cy: 14,
            id: 1,
            class: "Button",
            text: "OK",
        }],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    static SEEN: StdMutex<Vec<(u8, i32)>> = StdMutex::new(Vec::new());
    static POST_FROM_PAGE_1: StdMutex<bool> = StdMutex::new(false);

    unsafe fn page(n: u8, hwnd: usize, msg: u32, lp: isize) -> isize {
        match msg {
            WM_INITDIALOG => {
                if n == 1 && std::mem::take(&mut *POST_FROM_PAGE_1.lock().unwrap()) {
                    // Boîte modale : la suite arrive par la file de messages.
                    let sheet = user32::get_parent(hwnd);
                    user32::post_message_w(sheet, PSM_SETCURSEL, 1, 0);
                    user32::post_message_w(sheet, PSM_CHANGED, hwnd, 0);
                    user32::post_message_w(sheet, PSM_PRESSBUTTON, PSBTN_OK, 0);
                }
                1
            }
            WM_NOTIFY => {
                let code = ((lp as usize + 2 * ptr_size()) as *const i32).read_unaligned();
                SEEN.lock().unwrap().push((n, code));
                0
            }
            _ => 0,
        }
    }
    unsafe extern "win64" fn page1(h: usize, m: u32, _w: usize, l: isize) -> isize {
        page(1, h, m, l)
    }
    unsafe extern "win64" fn page2(h: usize, m: u32, _w: usize, l: isize) -> isize {
        page(2, h, m, l)
    }

    /// PROPSHEETPAGEW (jusqu'à pcRefParent) et PROPSHEETHEADERW (jusqu'à
    /// pfnCallback), mot par mot, dans la disposition 64 bits.
    fn sheet_header(flags: u32, templates: &[Vec<u8>], pages: &mut Vec<[usize; 9]>) -> [usize; 9] {
        let procs = [page1 as *const () as usize, page2 as *const () as usize];
        for (t, p) in templates.iter().zip(procs) {
            let head = 72usize | ((PSP_DLGINDIRECT as usize) << 32);
            pages.push([head, 0, t.as_ptr() as usize, 0, 0, p, 0, 0, 0]);
        }
        let head = 72usize | (((PSH_PROPSHEETPAGE | flags) as usize) << 32);
        [
            head,
            0,
            0,
            0,
            0,
            templates.len(),
            0,
            pages.as_ptr() as usize,
            0,
        ]
    }

    fn codes() -> Vec<(u8, i32)> {
        std::mem::take(&mut *SEEN.lock().unwrap())
    }

    #[test]
    fn feuille_modale_onglet_puis_ok_1684() {
        let _g = super::super::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        codes();
        *POST_FROM_PAGE_1.lock().unwrap() = true;
        let t = vec![
            test_frame_template("Général"),
            test_frame_template("Avancé"),
        ];
        let mut pages = Vec::new();
        let h = sheet_header(0, &t, &mut pages);
        let r = unsafe { property_sheet(h.as_ptr() as usize, true) };
        assert_eq!(r, 1, "OK après une modification : la feuille rend 1");
        assert_eq!(
            codes(),
            vec![
                (1, PSN_SETACTIVE),
                (1, PSN_KILLACTIVE),
                (2, PSN_SETACTIVE),
                (2, PSN_KILLACTIVE),
                (1, PSN_APPLY),
                (2, PSN_APPLY),
            ],
            "onglet suivant, puis OK : KILLACTIVE de la page affichée et APPLY aux pages créées"
        );
    }

    /// Tab parcourt aussi les contrôles de la page affichée (enfant
    /// WS_EX_CONTROLPARENT), puis revient aux boutons de la feuille.
    #[test]
    fn tab_entre_dans_la_page_affichee() {
        let _g = super::super::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        codes();
        let t = vec![
            test_frame_template("Général"),
            test_frame_template("Avancé"),
        ];
        let mut pages = Vec::new();
        let h = sheet_header(PSH_MODELESS, &t, &mut pages);
        let sheet = unsafe { property_sheet(h.as_ptr() as usize, true) } as usize;
        assert_ne!(sheet, 0);
        let page = unsafe { user32::send_message_w(sheet, PSM_GETCURRENTPAGEHWND, 0, 0) } as usize;
        let in_page = user32::get_dlg_item(page, 1);
        let ok = user32::get_dlg_item(sheet, IDOK as i32);
        assert!(in_page != 0 && ok != 0);
        let order: Vec<usize> = (0..8)
            .scan(0usize, |at, _| {
                *at = super::super::next_tab_item(sheet, *at, false);
                Some(*at)
            })
            .collect();
        assert!(
            order.contains(&in_page),
            "le bouton de la page est dans l'ordre de tabulation"
        );
        assert!(order.contains(&ok));
        let back = super::super::next_tab_item(sheet, in_page, true);
        assert_ne!(back, in_page, "Maj+Tab quitte la page");
        let pos = |x: usize| order.iter().position(|&h| h == x).unwrap();
        assert_eq!(
            super::super::next_tab_item(sheet, in_page, false),
            order[(pos(in_page) + 1) % order.len()]
        );
        unsafe { user32::send_message_w(sheet, WM_COMMAND, IDCANCEL, 0) };
        codes();
        super::super::super::gui::destroy_window(sheet);
    }

    /// Assistant : Suivant / Précédent / Terminer, PSN_WIZ* et
    /// PSM_SETWIZBUTTONS.
    #[test]
    fn assistant_suivant_precedent_terminer() {
        let _g = super::super::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        codes();
        let t = vec![
            test_frame_template("Bienvenue"),
            test_frame_template("Options"),
        ];
        let mut pages = Vec::new();
        let h = sheet_header(PSH_WIZARD97 | PSH_MODELESS, &t, &mut pages);
        let sheet = unsafe { property_sheet(h.as_ptr() as usize, true) };
        assert!(sheet > 0, "un assistant s'ouvre (PropertySheet rendait -1)");
        let sheet = sheet as usize;
        let send = |m: u32, w: usize, l: isize| unsafe { user32::send_message_w(sheet, m, w, l) };
        let item = |id: usize| user32::get_dlg_item(sheet, id as i32);
        let visible = |id: usize| crate::dlls::gui::is_window_visible(item(id));
        let enabled = |id: usize| unsafe { user32::is_window_enabled(item(id)) } != 0;
        assert_eq!(send(PSM_GETTABCONTROL, 0, 0), 0, "pas d'onglets");
        assert!(item(ID_WIZBACK) != 0 && item(ID_WIZNEXT) != 0 && item(ID_WIZFINISH) != 0);
        assert!(
            visible(ID_WIZNEXT) && !visible(ID_WIZFINISH),
            "Terminer caché au départ"
        );
        let first = send(PSM_GETCURRENTPAGEHWND, 0, 0) as usize;
        send(WM_COMMAND, ID_WIZNEXT, 0);
        let second = send(PSM_GETCURRENTPAGEHWND, 0, 0) as usize;
        assert!(second != 0 && second != first, "Suivant passe à la page 2");
        send(PSM_SETWIZBUTTONS, 0, (PSWIZB_BACK | PSWIZB_FINISH) as isize);
        assert!(!visible(ID_WIZNEXT) && visible(ID_WIZFINISH) && enabled(ID_WIZFINISH));
        assert!(enabled(ID_WIZBACK));
        send(PSM_SETWIZBUTTONS, 0, PSWIZB_DISABLEDFINISH as isize);
        assert!(visible(ID_WIZFINISH) && !enabled(ID_WIZFINISH) && !enabled(ID_WIZBACK));
        send(PSM_SETWIZBUTTONS, 0, (PSWIZB_BACK | PSWIZB_FINISH) as isize);
        send(WM_COMMAND, ID_WIZBACK, 0);
        assert_eq!(
            send(PSM_GETCURRENTPAGEHWND, 0, 0) as usize,
            first,
            "Précédent revient"
        );
        send(WM_COMMAND, ID_WIZFINISH, 0);
        assert_eq!(
            send(PSM_GETCURRENTPAGEHWND, 0, 0),
            0,
            "Terminer ferme l'assistant"
        );
        assert_eq!(send(PSM_GETRESULT, 0, 0), 1);
        assert_eq!(
            codes(),
            vec![
                (1, PSN_SETACTIVE),
                (1, PSN_WIZNEXT),
                (2, PSN_SETACTIVE),
                (2, PSN_WIZBACK),
                (1, PSN_SETACTIVE),
                (1, PSN_WIZFINISH),
            ]
        );
        super::super::super::gui::destroy_window(sheet);
    }

    #[test]
    fn feuille_non_modale_messages_psm_et_annuler_1684() {
        let _g = super::super::tests::SERIAL
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        codes();
        let t = vec![
            test_frame_template("Général"),
            test_frame_template("Avancé"),
        ];
        let mut pages = Vec::new();
        let h = sheet_header(PSH_MODELESS, &t, &mut pages);
        let sheet = unsafe { property_sheet(h.as_ptr() as usize, true) } as usize;
        assert_ne!(sheet, 0, "PSH_MODELESS rend la fenêtre de la feuille");
        let send = |m: u32, w: usize, l: isize| unsafe { user32::send_message_w(sheet, m, w, l) };
        let tab = send(PSM_GETTABCONTROL, 0, 0) as usize;
        assert_ne!(tab, 0);
        assert_eq!(
            unsafe { user32::send_message_w(tab, 0x1304, 0, 0) },
            2,
            "deux onglets"
        );
        let first = send(PSM_GETCURRENTPAGEHWND, 0, 0) as usize;
        assert_ne!(first, 0);
        assert_eq!(send(PSM_HWNDTOINDEX, first, 0), 0);
        assert_eq!(send(PSM_INDEXTOHWND, 0, 0) as usize, first);
        let apply = user32::get_dlg_item(sheet, ID_APPLY_NOW as i32);
        assert_eq!(
            unsafe { user32::is_window_enabled(apply) },
            0,
            "Appliquer grisé au départ"
        );
        send(PSM_CHANGED, first, 0);
        assert_ne!(
            unsafe { user32::is_window_enabled(apply) },
            0,
            "PSM_CHANGED active Appliquer"
        );
        assert_eq!(send(PSM_SETCURSEL, 1, 0), 1);
        let second = send(PSM_GETCURRENTPAGEHWND, 0, 0) as usize;
        assert!(second != 0 && second != first);
        assert_eq!(
            unsafe { user32::send_message_w(tab, 0x130B, 0, 0) },
            1,
            "onglet suivi"
        );
        send(PSM_UNCHANGED, first, 0);
        assert_eq!(
            unsafe { user32::is_window_enabled(apply) },
            0,
            "PSM_UNCHANGED regrise Appliquer"
        );
        send(WM_COMMAND, IDCANCEL, 0);
        assert_eq!(
            send(PSM_GETCURRENTPAGEHWND, 0, 0),
            0,
            "feuille fermée par Annuler"
        );
        assert_eq!(
            codes(),
            vec![
                (1, PSN_SETACTIVE),
                (1, PSN_KILLACTIVE),
                (2, PSN_SETACTIVE),
                (2, PSN_QUERYCANCEL),
                (1, PSN_RESET),
                (2, PSN_RESET),
            ]
        );
        super::super::super::gui::destroy_window(sheet);
    }
}
