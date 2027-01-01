//! Contrôles communs de comctl32 : arborescence (SysTreeView32), liste à
//! colonnes (SysListView32), onglets (SysTabControl32), barre d'état
//! (msctls_statusbar32), barre de progression (msctls_progress32), curseur
//! (msctls_trackbar32), flèches haut/bas (msctls_updown32) et info-bulles
//! (tooltips_class32, affichée en mode suivi : TTF_TRACK).
//!
//! Même principe que les contrôles de user32 : une fenêtre enfant peinte
//! par Winlux, qui prévient son parent par `WM_NOTIFY`.

use super::*;

const WM_NOTIFY: u32 = 0x004E;

const NM_CLICK: i32 = -2;
const NM_DBLCLK: i32 = -3;
const NM_RETURN: i32 = -4;
const NM_SETFOCUS: i32 = -7;
const NM_KILLFOCUS: i32 = -8;

#[repr(C)]
#[derive(Clone, Copy)]
struct NmHdr {
    hwnd_from: usize,
    id_from: usize,
    code: i32,
}

/// Envoie `WM_NOTIFY` au parent avec une structure qui commence par NMHDR.
fn notify_struct<T>(hwnd: usize, code: i32, data: &mut T) -> isize {
    let hdr = data as *mut T as *mut NmHdr;
    let id = user32::control_id(hwnd) as usize;
    // NMLVKEYDOWN est compacté (pshpack1) : son NMHDR n'est pas forcément
    // aligné sur 8, d'où des écritures non alignées et champ par champ (une
    // écriture du NMHDR entier déborderait sur wVKey par son remplissage).
    unsafe {
        std::ptr::addr_of_mut!((*hdr).hwnd_from).write_unaligned(hwnd);
        std::ptr::addr_of_mut!((*hdr).id_from).write_unaligned(id);
        std::ptr::addr_of_mut!((*hdr).code).write_unaligned(code);
    }
    send(parent(hwnd), WM_NOTIFY, id, data as *mut T as isize)
}

fn notify_simple(hwnd: usize, code: i32) -> isize {
    let mut hdr = NmHdr {
        hwnd_from: 0,
        id_from: 0,
        code: 0,
    };
    notify_struct(hwnd, code, &mut hdr)
}

/// Texte d'une structure TVITEM/LVITEM/TCITEM (A ou W selon le message).
unsafe fn read_text_ptr(ptr: usize, wide: bool) -> Option<String> {
    // LPSTR_TEXTCALLBACK (-1, ou 0xFFFFFFFF venu d'un programme 32 bits) et
    // toute valeur sous 64 Kio ne sont pas des chaînes.
    if ptr < 0x10000 || ptr == usize::MAX || ptr == u32::MAX as usize {
        return None;
    }
    Some(if wide {
        super::super::wstr(ptr as *const u16)
    } else {
        super::super::cstr(ptr as *const u8)
    })
}

unsafe fn write_text_ptr(ptr: usize, cap: i32, s: &str, wide: bool) {
    if ptr == 0 || cap <= 0 {
        return;
    }
    if wide {
        super::super::put_text_w(s, ptr as *mut u16, cap as u32);
    } else {
        super::super::put_text_a(s, ptr as *mut u8, cap as u32);
    }
}

#[derive(Clone, Default)]
pub(super) struct CommonState {
    // TreeView
    tree: Vec<TreeNode>,
    next_item: usize,
    selected_item: usize,
    // ListView
    columns: Vec<(String, i32)>,
    rows: Vec<LvRow>,
    lv_focus: i32,
    lv_top: i32,
    /// Champ d'édition du renommage en place (LVM_EDITLABEL) et sa ligne.
    lv_edit: usize,
    lv_edit_item: i32,
    /// Style étendu (LVM_SETEXTENDEDLISTVIEWSTYLE), dont LVS_EX_CHECKBOXES.
    lv_ex_style: u32,
    /// Listes d'images : normale (LVSIL_NORMAL) et petite (LVSIL_SMALL).
    lv_images: [usize; 2],
    // Onglets / barre d'état
    tabs: Vec<(String, isize)>,
    tab_sel: i32,
    /// Taille fixée par TCM_SETITEMSIZE (onglets de largeur fixe ou dessinés
    /// par le programme).
    tab_size: (i32, i32),
    /// TCM_SETPADDING (0 : valeur par défaut), TCM_SETMINTABWIDTH et
    /// présence d'une liste d'images (TCM_SETIMAGELIST).
    tab_pad: i32,
    tab_min: i32,
    tab_images: usize,
    parts: Vec<i32>,
    part_text: Vec<String>,
    /// Parties SBT_OWNERDRAW : valeur passée au parent dans WM_DRAWITEM.
    part_owner: Vec<Option<isize>>,
    simple: bool,
    // Progression / curseur / flèches
    lo: i32,
    hi: i32,
    value: i32,
    step: i32,
    page: i32,
    buddy: usize,
    dragging: bool,
    // Infobulle : délais (TTDT_RESHOW, TTDT_AUTOPOP, TTDT_INITIAL ; None =
    // valeur par défaut), largeur maximale et couleurs fixées par le programme.
    tt_delays: [Option<i32>; 3],
    tt_max_width: Option<i32>,
    tt_colors: [Option<u32>; 2],
    /// Outils inscrits (TTM_ADDTOOL), l'outil suivi affiché
    /// (TTM_TRACKACTIVATE), la position de suivi (TTM_TRACKPOSITION, en
    /// coordonnées écran) et TTM_ACTIVATE(FALSE).
    tt_tools: Vec<TtTool>,
    tt_tracked: Option<(usize, usize)>,
    tt_pos: (i32, i32),
    tt_inactive: bool,
    /// Outil sous le pointeur (affichage au survol, #1708) et texte de la
    /// bulle affichée quand il vient de TTN_GETDISPINFO.
    tt_hover: Option<(usize, usize)>,
    tt_text: Option<String>,
}

#[derive(Clone)]
struct TreeNode {
    handle: usize,
    parent: usize,
    text: String,
    param: isize,
    state: u32,
    children_hint: i32,
    /// Texte donné en LPSTR_TEXTCALLBACK : demandé au parent par
    /// TVN_GETDISPINFO à chaque dessin (TTreeView de la VCL, #1249).
    callback: bool,
}

#[derive(Clone, Default)]
struct LvRow {
    texts: Vec<String>,
    param: isize,
    state: u32,
    /// Bit k : le texte de la colonne k est fourni à la demande
    /// (LPSTR_TEXTCALLBACK, ou liste virtuelle LVS_OWNERDATA).
    callback: u64,
    /// Index dans la liste d'images (LVIF_IMAGE), -1 = demandé au parent.
    image: i32,
}

fn common() -> &'static Mutex<HashMap<usize, CommonState>> {
    static S: OnceLock<Mutex<HashMap<usize, CommonState>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}

fn with_common<R>(hwnd: usize, f: impl FnOnce(&mut CommonState) -> R) -> R {
    let mut map = lock(common());
    f(map.entry(hwnd).or_default())
}

fn common_snapshot(hwnd: usize) -> CommonState {
    lock(common()).get(&hwnd).cloned().unwrap_or_default()
}

pub(super) fn forget(hwnd: usize) {
    lock(common()).remove(&hwnd);
    lock(hover_windows()).retain(|&(w, t)| w != hwnd && t != hwnd);
}

pub(super) fn class_kind(name: &str) -> Option<Kind> {
    Some(match name {
        "systreeview32" => Kind::TreeView,
        "syslistview32" => Kind::ListView,
        "systabcontrol32" => Kind::Tab,
        "msctls_statusbar32" => Kind::StatusBar,
        "msctls_progress32" => Kind::Progress,
        "msctls_trackbar32" => Kind::TrackBar,
        "msctls_updown32" => Kind::UpDown,
        "tooltips_class32" => Kind::ToolTip,
        _ => return None,
    })
}

pub(super) fn init(kind: Kind, hwnd: usize) {
    with_common(hwnd, |s| {
        s.next_item = 0x1000;
        s.tab_sel = -1;
        s.lv_focus = -1;
        s.hi = 100;
        s.step = 10;
        s.page = 10;
        if kind == Kind::UpDown {
            s.lo = 100;
            s.hi = 0;
        }
    });
    match kind {
        Kind::StatusBar => {
            // Le titre de la fenêtre est le texte de la première partie.
            let t = title(hwnd);
            with_common(hwnd, |s| s.part_text = vec![t]);
            place_status_bar(hwnd);
        }
        Kind::UpDown => attach_buddy(hwnd),
        Kind::ToolBar | Kind::ReBar | Kind::ComboBoxEx => super::bars::init(kind, hwnd),
        Kind::ToolTip => {
            gui::set_window_style(hwnd, style(hwnd) & !0x1000_0000);
            unsafe {
                user32::show_window(hwnd, 0);
            }
        }
        _ => {}
    }
}

pub(super) fn paint(kind: Kind, hwnd: usize, c: &Ctl, p: &Painter, r: Rect) {
    match kind {
        Kind::TreeView => paint_tree(hwnd, c, p, r),
        Kind::ListView => paint_listview(hwnd, c, p, r),
        Kind::Tab => paint_tabs(hwnd, p, r),
        Kind::StatusBar => paint_status(hwnd, p, r),
        Kind::Progress => paint_progress(hwnd, p, r),
        Kind::TrackBar => paint_trackbar(hwnd, p, r),
        Kind::UpDown => paint_updown(hwnd, c, p, r),
        Kind::ToolBar | Kind::ReBar | Kind::ComboBoxEx => super::bars::paint(kind, hwnd, c, p, r),
        Kind::ToolTip => paint_tooltip(hwnd, c, p, r),
        _ => {}
    }
}

pub(super) unsafe fn proc_impl(
    kind: Kind,
    hwnd: usize,
    msg: u32,
    wp: usize,
    lp: isize,
) -> Option<isize> {
    match kind {
        Kind::TreeView => tree_proc(hwnd, msg, wp, lp),
        Kind::ListView => listview_proc(hwnd, msg, wp, lp),
        Kind::Tab => tab_proc(hwnd, msg, wp, lp),
        Kind::StatusBar => status_proc(hwnd, msg, wp, lp),
        Kind::Progress => progress_proc(hwnd, msg, wp, lp),
        Kind::TrackBar => trackbar_proc(hwnd, msg, wp, lp),
        Kind::UpDown => updown_proc(hwnd, msg, wp, lp),
        Kind::ToolBar | Kind::ReBar | Kind::ComboBoxEx => {
            super::bars::proc_impl(kind, hwnd, msg, wp, lp)
        }
        Kind::ToolTip => tooltip_proc(hwnd, msg, wp, lp),
        _ => None,
    }
}

// =====================================================================
// tooltips_class32
// =====================================================================
//
// Deux modes d'affichage :
// - suivi (TTF_TRACK) : le programme place et montre lui-même l'infobulle
//   par TTM_TRACKPOSITION et TTM_TRACKACTIVATE. C'est le chemin de WinForms
//   (ToolTip.Show, pour les barres ToolStrip de Paint.NET, #938) ;
// - survol (#1708) : les messages de souris de la fenêtre de l'outil
//   arrivent par TTM_RELAYEVENT, ou d'eux-mêmes pour un outil TTF_SUBCLASS
//   (vus ici au passage de DispatchMessage, pas par une vraie sous-classe :
//   les messages de souris envoyés par SendMessage n'y passent pas). Le
//   pointeur posé sur l'outil pendant le délai d'apparition montre la
//   bulle sous lui ; elle se cache au délai de disparition, à un clic, ou
//   quand le pointeur quitte l'outil.

const TTDT_AUTOMATIC: usize = 0;
const TTDT_RESHOW: usize = 1;
const TTDT_AUTOPOP: usize = 2;
const TTDT_INITIAL: usize = 3;

/// Délai d'une infobulle, en millisecondes. Par défaut, comme le documente
/// TTM_SETDELAYTIME : apparition = GetDoubleClickTime, disparition = dix
/// fois plus, réapparition = cinq fois moins. Jamais 0 : WinForms en fait
/// l'intervalle d'un minuteur, qui refuse 0 (Paint.NET, #1803).
fn tooltip_delay(hwnd: usize, which: usize) -> i32 {
    let initial = user32::get_double_click_time().max(1) as i32;
    let fixed = common_snapshot(hwnd).tt_delays;
    match which {
        TTDT_RESHOW => fixed[0].unwrap_or(initial / 5),
        TTDT_AUTOPOP => fixed[1].unwrap_or(initial * 10),
        _ => fixed[2].unwrap_or(initial),
    }
}

const TTF_IDISHWND: u32 = 0x0001;
const TTF_SUBCLASS: u32 = 0x0010;
const TTF_TRACK: u32 = 0x0020;
const TTF_DI_SETITEM: u32 = 0x8000;
const TTN_GETDISPINFOA: i32 = -520;
const TTN_GETDISPINFOW: i32 = -530;
/// Minuteurs de l'infobulle au survol : apparition, disparition, sortie du
/// pointeur (vérifiée toutes les 100 ms).
const TT_TIMER_SHOW: usize = 0x7701;
const TT_TIMER_POP: usize = 0x7702;
const TT_TIMER_LEAVE: usize = 0x7703;
/// La bulle au survol s'ouvre sous le pointeur, décalée de la hauteur
/// d'un curseur ordinaire (inférence : la position exacte dépend du
/// curseur, comctl32 ne la documente pas).
const TT_CURSOR_OFFSET: i32 = 20;
const TTN_SHOW: i32 = -521;
const TTN_POP: i32 = -522;
/// Marges intérieures de la bulle (horizontale, verticale) et bordure.
const TT_PAD: (i32, i32) = (8, 5);
const TT_BORDER: u32 = 0x0076_7676;

/// Un outil inscrit : identifié par (hwnd, uId), comme TOOLINFO.
#[derive(Clone, Default)]
struct TtTool {
    flags: u32,
    hwnd: usize,
    id: usize,
    rect: Rect,
    hinst: usize,
    /// Texte, ou identifiant de chaîne de `hinst` (lpszText < 0x10000).
    text: String,
    text_res: u32,
    param: isize,
    /// lpszText = LPSTR_TEXTCALLBACK : texte demandé par TTN_GETDISPINFO.
    callback: bool,
    /// Inscrit par un message W (TTN_GETDISPINFOW) ou A.
    wide: bool,
}

/// TOOLINFOW / TOOLINFOA en 64 bits (mêmes positions, texte A ou W). Les
/// appelants x86 passent par la disposition TOOLINFO de wow32/comctl.rs.
#[repr(C)]
struct ToolInfo {
    cb_size: u32,
    flags: u32,
    hwnd: usize,
    id: usize,
    rect: Rect,
    hinst: usize,
    text: usize,
    param: isize,
    reserved: usize,
}

// Même taille que la disposition TOOLINFO de wow32 (72 octets en 64 bits).
const _: () = assert!(std::mem::size_of::<ToolInfo>() == 72);

/// Taille de TOOLINFO jusqu'à lParam compris (TTTOOLINFO_V2_SIZE en 64 bits).
const TOOLINFO_V2: u32 = 64;

/// Identité (hwnd, uId) d'un TOOLINFO du programme.
unsafe fn tool_key(lp: isize) -> Option<(usize, usize)> {
    if lp == 0 {
        return None;
    }
    let ti = lp as *const ToolInfo;
    Some((
        std::ptr::addr_of!((*ti).hwnd).read_unaligned(),
        std::ptr::addr_of!((*ti).id).read_unaligned(),
    ))
}

/// Outil décrit par un TOOLINFO du programme (`wide` : message W).
unsafe fn read_tool(lp: isize, wide: bool) -> Option<TtTool> {
    let (hwnd, id) = tool_key(lp)?;
    let ti = lp as *const ToolInfo;
    let size = std::ptr::addr_of!((*ti).cb_size).read_unaligned();
    let text = std::ptr::addr_of!((*ti).text).read_unaligned();
    let mut tool = TtTool {
        flags: std::ptr::addr_of!((*ti).flags).read_unaligned(),
        hwnd,
        id,
        rect: std::ptr::addr_of!((*ti).rect).read_unaligned(),
        hinst: std::ptr::addr_of!((*ti).hinst).read_unaligned(),
        param: if size >= TOOLINFO_V2 {
            std::ptr::addr_of!((*ti).param).read_unaligned()
        } else {
            0
        },
        ..TtTool::default()
    };
    set_tool_text(&mut tool, text, wide);
    tool.wide = wide;
    Some(tool)
}

/// Texte d'un outil : chaîne, ressource de `hinst`, ou LPSTR_TEXTCALLBACK
/// (demandé à l'affichage par TTN_GETDISPINFO).
unsafe fn set_tool_text(tool: &mut TtTool, text: usize, wide: bool) {
    tool.text_res = 0;
    tool.callback = text == usize::MAX || text == 0xFFFF_FFFF;
    tool.text = match read_text_ptr(text, wide) {
        Some(t) => t,
        None => {
            if text != 0 && text < 0x10000 {
                tool.text_res = text as u32;
            }
            String::new()
        }
    };
}

/// Texte à afficher (chaîne de ressource chargée au moment voulu).
fn tool_text(tool: &TtTool) -> String {
    if tool.text_res == 0 {
        return tool.text.clone();
    }
    let mut buf = [0u16; 1024];
    let n = unsafe { user32::load_string_w(tool.hinst, tool.text_res, buf.as_mut_ptr(), 1024) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Remplit le TOOLINFO du programme avec `tool` (TTM_GETTOOLINFO) : le texte
/// va dans le tampon lpszText s'il y en a un (80 caractères, la taille que
/// la documentation de TTM_GETTEXT donne aux anciens appelants).
unsafe fn write_tool(lp: isize, tool: &TtTool, wide: bool) {
    let ti = lp as *mut ToolInfo;
    let size = std::ptr::addr_of!((*ti).cb_size).read_unaligned();
    std::ptr::addr_of_mut!((*ti).flags).write_unaligned(tool.flags);
    std::ptr::addr_of_mut!((*ti).rect).write_unaligned(tool.rect);
    std::ptr::addr_of_mut!((*ti).hinst).write_unaligned(tool.hinst);
    if size >= TOOLINFO_V2 {
        std::ptr::addr_of_mut!((*ti).param).write_unaligned(tool.param);
    }
    let text = std::ptr::addr_of!((*ti).text).read_unaligned();
    if text >= 0x10000 && text != usize::MAX && text != u32::MAX as usize {
        write_text_ptr(text, 80, &tool_text(tool), wide);
    }
}

fn find_tool(hwnd: usize, key: (usize, usize)) -> Option<TtTool> {
    common_snapshot(hwnd)
        .tt_tools
        .into_iter()
        .find(|t| (t.hwnd, t.id) == key)
}

/// Lignes et taille de la bulle pour `text`. Sans TTM_SETMAXTIPWIDTH, une
/// seule ligne ; avec, coupure aux mots et aux retours à la ligne.
fn tooltip_layout(hwnd: usize, text: &str) -> (Vec<String>, i32, i32) {
    let font = snapshot(hwnd)
        .map(|c| font_of(&c))
        .unwrap_or_else(|| gdi32::get_stock_object(17));
    let lines = match common_snapshot(hwnd).tt_max_width {
        Some(w) if w >= 0 => wrap(font, text, (w - 2 * TT_PAD.0).max(1)),
        _ => vec![text.replace(['\r', '\n'], " ")],
    };
    let lh = line_height(font);
    let w = lines.iter().map(|l| measure(font, l).0).max().unwrap_or(0);
    (
        lines.clone(),
        w + 2 * TT_PAD.0,
        lh * lines.len().max(1) as i32 + 2 * TT_PAD.1,
    )
}

/// Prévient la fenêtre de l'outil (TTN_SHOW, TTN_POP) ; idFrom = uId.
fn tooltip_notify(hwnd: usize, tool: &TtTool, code: i32) -> isize {
    if tool.hwnd == 0 {
        return 0;
    }
    let mut hdr = NmHdr {
        hwnd_from: hwnd,
        id_from: tool.id,
        code,
    };
    send(
        tool.hwnd,
        WM_NOTIFY,
        tool.id,
        &mut hdr as *mut NmHdr as isize,
    )
}

/// Place l'infobulle suivie à sa position (coordonnées écran), gardée dans
/// l'écran, à la taille de son texte.
fn place_tooltip(hwnd: usize, tool: &TtTool) {
    let (_, w, h) = tooltip_layout(hwnd, &shown_text(hwnd, tool));
    let (mut x, mut y) = common_snapshot(hwnd).tt_pos;
    let (sw, sh) = (user32::get_system_metrics(0), user32::get_system_metrics(1));
    if sw > 0 && sh > 0 {
        x = x.min(sw - w).max(0);
        y = y.min(sh - h).max(0);
    }
    // Une infobulle créée en fenêtre enfant (rare) se place dans son parent.
    if style(hwnd) & 0x4000_0000 != 0 {
        let mut pt = gui::Point { x, y };
        unsafe { user32::screen_to_client(parent(hwnd), &mut pt) };
        (x, y) = (pt.x, pt.y);
    }
    unsafe {
        // HWND_TOPMOST, SWP_NOACTIVATE.
        user32::set_window_pos(hwnd, usize::MAX, x, y, w, h, 0x0010);
    }
}

/// Montre l'outil suivi (TTM_TRACKACTIVATE(TRUE)) : taille, position,
/// TTN_SHOW (qui rend TRUE si le programme a placé la bulle lui-même),
/// puis affichage sans activation.
fn show_tracked(hwnd: usize) {
    let s = common_snapshot(hwnd);
    let Some(tool) = s.tt_tracked.and_then(|k| find_tool(hwnd, k)) else {
        return;
    };
    if s.tt_inactive || shown_text(hwnd, &tool).is_empty() {
        return;
    }
    place_tooltip(hwnd, &tool);
    if tooltip_notify(hwnd, &tool, TTN_SHOW) != 0 && user32::window_diag() {
        eprintln!("winlux[fenetre] infobulle {hwnd:#x} placée par le programme (TTN_SHOW)");
    }
    unsafe {
        user32::show_window(hwnd, 4); // SW_SHOWNOACTIVATE
    }
    invalidate(hwnd);
}

fn hide_tooltip(hwnd: usize) {
    let tracked = with_common(hwnd, |s| {
        s.tt_text = None;
        s.tt_tracked.take()
    });
    user32::kill_timer(hwnd, TT_TIMER_POP);
    user32::kill_timer(hwnd, TT_TIMER_LEAVE);
    if !gui::is_window_visible(hwnd) {
        return;
    }
    unsafe {
        user32::show_window(hwnd, 0);
    }
    if let Some(tool) = tracked.and_then(|k| find_tool(hwnd, k)) {
        tooltip_notify(hwnd, &tool, TTN_POP);
    }
}

/// Texte changé ou outil mis à jour pendant l'affichage : nouvelle taille.
fn refresh_tracked(hwnd: usize, key: (usize, usize)) {
    if common_snapshot(hwnd).tt_tracked == Some(key) && gui::is_window_visible(hwnd) {
        if let Some(tool) = find_tool(hwnd, key) {
            place_tooltip(hwnd, &tool);
            invalidate(hwnd);
        }
    }
}

/// Texte de la bulle affichée : celui rendu par TTN_GETDISPINFO s'il y en
/// a un, sinon celui de l'outil.
fn shown_text(hwnd: usize, tool: &TtTool) -> String {
    common_snapshot(hwnd)
        .tt_text
        .filter(|_| tool.callback)
        .unwrap_or_else(|| tool_text(tool))
}

/// NMTTDISPINFOW / NMTTDISPINFOA en 64 bits.
#[repr(C)]
struct TtDispInfoW {
    hdr: NmHdr,
    text: usize,
    sz: [u16; 80],
    hinst: usize,
    flags: u32,
    param: isize,
}
#[repr(C)]
struct TtDispInfoA {
    hdr: NmHdr,
    text: usize,
    sz: [u8; 80],
    hinst: usize,
    flags: u32,
    param: isize,
}
// Tailles que donne la disposition de wow32/comctl.rs (216 et 136 octets).
const _: () = assert!(std::mem::size_of::<TtDispInfoW>() == 216);
const _: () = assert!(std::mem::size_of::<TtDispInfoA>() == 136);

/// Texte d'un outil LPSTR_TEXTCALLBACK, demandé à la fenêtre de l'outil par
/// TTN_GETDISPINFO (idFrom = uId) : chaîne pointée par lpszText, tampon
/// szText, ou ressource de hinst si lpszText est un identifiant. Avec
/// TTF_DI_SETITEM, le texte est retenu et n'est plus redemandé.
fn dispinfo_text(hwnd: usize, tool: &TtTool) -> String {
    macro_rules! ask {
        ($t:ty, $code:expr, $wide:expr) => {{
            let mut nm: $t = unsafe { std::mem::zeroed() };
            nm.hdr = NmHdr {
                hwnd_from: hwnd,
                id_from: tool.id,
                code: $code,
            };
            nm.text = nm.sz.as_ptr() as usize;
            nm.hinst = tool.hinst;
            nm.flags = tool.flags;
            nm.param = tool.param;
            if tool.hwnd != 0 {
                send(tool.hwnd, WM_NOTIFY, tool.id, &mut nm as *mut $t as isize);
            }
            let own = nm.sz.as_ptr() as usize;
            let text = if nm.text != 0 && nm.text < 0x10000 && nm.hinst != 0 {
                let mut buf = [0u16; 1024];
                let n = unsafe {
                    user32::load_string_w(nm.hinst, nm.text as u32, buf.as_mut_ptr(), 1024)
                };
                String::from_utf16_lossy(&buf[..n.max(0) as usize])
            } else if nm.text == own || nm.text == 0 {
                unsafe { read_text_ptr(own, $wide) }.unwrap_or_default()
            } else {
                unsafe { read_text_ptr(nm.text, $wide) }.unwrap_or_default()
            };
            (text, nm.flags)
        }};
    }
    let (text, flags) = if tool.wide {
        ask!(TtDispInfoW, TTN_GETDISPINFOW, true)
    } else {
        ask!(TtDispInfoA, TTN_GETDISPINFOA, false)
    };
    if flags & TTF_DI_SETITEM != 0 {
        let keep = text.clone();
        with_common(hwnd, |s| {
            if let Some(t) = s
                .tt_tools
                .iter_mut()
                .find(|t| (t.hwnd, t.id) == (tool.hwnd, tool.id))
            {
                t.text = keep;
                t.callback = false;
            }
        });
    }
    text
}

/// Fenêtres dont les messages de souris vont à une infobulle (outils
/// TTF_SUBCLASS) : (fenêtre de l'outil, infobulle).
fn hover_windows() -> &'static Mutex<Vec<(usize, usize)>> {
    static S: OnceLock<Mutex<Vec<(usize, usize)>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(Vec::new()))
}

/// Fenêtre dont l'outil couvre la zone : uId avec TTF_IDISHWND, sinon hwnd.
fn tool_window(t: &TtTool) -> usize {
    if t.flags & TTF_IDISHWND != 0 {
        t.id
    } else {
        t.hwnd
    }
}

/// Zone de l'outil dans les coordonnées client de sa fenêtre.
fn tool_rect(t: &TtTool) -> Rect {
    if t.flags & TTF_IDISHWND != 0 {
        let mut r = Rect::default();
        unsafe { user32::get_client_rect(t.id, &mut r) };
        r
    } else {
        t.rect
    }
}

/// Tient à jour la liste des fenêtres suivies pour l'infobulle `hwnd`.
fn sync_hover_windows(hwnd: usize) {
    let wins: Vec<usize> = common_snapshot(hwnd)
        .tt_tools
        .iter()
        .filter(|t| t.flags & TTF_SUBCLASS != 0)
        .map(tool_window)
        .collect();
    let mut list = lock(hover_windows());
    list.retain(|&(_, t)| t != hwnd);
    for w in wins {
        if w != 0 && !list.contains(&(w, hwnd)) {
            list.push((w, hwnd));
        }
    }
}

/// Message de souris d'une fenêtre, vu au passage de DispatchMessage : les
/// infobulles qui ont un outil TTF_SUBCLASS sur elle le reçoivent.
pub(super) fn relay_mouse(win: usize, msg: u32, lp: isize) {
    if !(0x0200..=0x020E).contains(&msg) {
        return;
    }
    let tips: Vec<usize> = lock(hover_windows())
        .iter()
        .filter(|&&(w, _)| w == win)
        .map(|&(_, t)| t)
        .collect();
    for tip in tips {
        hover_relay(tip, win, msg, lp);
    }
}

fn point_in(r: &Rect, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Cache la bulle affichée au survol (pas une bulle suivie).
fn hide_hover(hwnd: usize) {
    user32::kill_timer(hwnd, TT_TIMER_SHOW);
    let s = common_snapshot(hwnd);
    if let Some(key) = s.tt_tracked {
        if find_tool(hwnd, key).is_some_and(|t| t.flags & TTF_TRACK == 0) {
            hide_tooltip(hwnd);
        }
    }
}

/// Un message de souris de la fenêtre `win` (TTM_RELAYEVENT, ou TTF_SUBCLASS),
/// lParam en coordonnées client de `win`.
fn hover_relay(hwnd: usize, win: usize, msg: u32, lp: isize) {
    let s = common_snapshot(hwnd);
    if s.tt_inactive {
        return;
    }
    // Une bulle suivie (TTF_TRACK) montrée par le programme ne bouge pas.
    if let Some(key) = s.tt_tracked {
        if find_tool(hwnd, key).is_some_and(|t| t.flags & TTF_TRACK != 0) {
            return;
        }
    }
    if msg != 0x0200 {
        // Clic ou molette : la bulle se cache, et ne revient qu'une fois le
        // pointeur sorti de l'outil.
        hide_hover(hwnd);
        return;
    }
    let (x, y) = (
        lp as u32 as u16 as i16 as i32,
        (lp as u32 >> 16) as u16 as i16 as i32,
    );
    let hit = s
        .tt_tools
        .iter()
        .find(|t| {
            t.flags & TTF_TRACK == 0 && tool_window(t) == win && point_in(&tool_rect(t), x, y)
        })
        .map(|t| (t.hwnd, t.id));
    if hit == s.tt_hover {
        return;
    }
    let shown = s.tt_tracked.is_some() && gui::is_window_visible(hwnd);
    hide_hover(hwnd);
    with_common(hwnd, |s| s.tt_hover = hit);
    if hit.is_some() {
        let delay = tooltip_delay(hwnd, if shown { TTDT_RESHOW } else { TTDT_INITIAL });
        user32::set_timer(hwnd, TT_TIMER_SHOW, delay.max(1) as u32, 0);
    }
}

/// Le pointeur est-il encore sur l'outil `key` ?
fn cursor_on_tool(hwnd: usize, key: (usize, usize)) -> Option<(TtTool, gui::Point)> {
    let tool = find_tool(hwnd, key)?;
    let mut pt = gui::Point::default();
    unsafe { user32::get_cursor_pos(&mut pt) };
    let screen = pt;
    unsafe { user32::screen_to_client(tool_window(&tool), &mut pt) };
    point_in(&tool_rect(&tool), pt.x, pt.y).then_some((tool, screen))
}

/// Minuteurs de l'infobulle au survol.
fn hover_timer(hwnd: usize, id: usize) {
    match id {
        TT_TIMER_SHOW => {
            user32::kill_timer(hwnd, TT_TIMER_SHOW);
            let Some(key) = common_snapshot(hwnd).tt_hover else {
                return;
            };
            let Some((tool, at)) = cursor_on_tool(hwnd, key) else {
                with_common(hwnd, |s| s.tt_hover = None);
                return;
            };
            let text = if tool.callback {
                Some(dispinfo_text(hwnd, &tool))
            } else {
                None
            };
            with_common(hwnd, |s| {
                s.tt_text = text;
                s.tt_tracked = Some(key);
                s.tt_pos = (at.x, at.y + TT_CURSOR_OFFSET);
            });
            show_tracked(hwnd);
            if gui::is_window_visible(hwnd) {
                let pop = tooltip_delay(hwnd, TTDT_AUTOPOP).max(1) as u32;
                user32::set_timer(hwnd, TT_TIMER_POP, pop, 0);
                user32::set_timer(hwnd, TT_TIMER_LEAVE, 100, 0);
            } else {
                with_common(hwnd, |s| {
                    s.tt_tracked = None;
                    s.tt_text = None;
                });
            }
        }
        TT_TIMER_POP => hide_hover(hwnd),
        TT_TIMER_LEAVE => {
            let gone = common_snapshot(hwnd)
                .tt_hover
                .is_none_or(|k| cursor_on_tool(hwnd, k).is_none());
            if gone {
                hide_hover(hwnd);
                with_common(hwnd, |s| s.tt_hover = None);
            }
        }
        _ => {}
    }
}

fn paint_tooltip(hwnd: usize, c: &Ctl, p: &Painter, r: Rect) {
    let s = common_snapshot(hwnd);
    let bk = s.tt_colors[0].unwrap_or_else(|| user32::get_sys_color(24)); // COLOR_INFOBK
    let fg = s.tt_colors[1].unwrap_or_else(|| user32::get_sys_color(23)); // COLOR_INFOTEXT
    p.fill(r, bk);
    p.frame(r, TT_BORDER);
    let Some(tool) = s.tt_tracked.and_then(|k| find_tool(hwnd, k)) else {
        return;
    };
    let (lines, _, _) = tooltip_layout(hwnd, &shown_text(hwnd, &tool));
    let lh = line_height(font_of(c));
    for (i, line) in lines.iter().enumerate() {
        p.raw_text(
            r.left + TT_PAD.0,
            r.top + TT_PAD.1 + lh * i as i32,
            lh,
            line,
            fg,
        );
    }
}

/// Messages qui portent un TOOLINFO en version W (les autres : A).
fn tooltip_wide(msg: u32) -> bool {
    (0x0432..=0x043B).contains(&msg)
}

fn tooltip_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let wide = tooltip_wide(msg);
    Some(match msg {
        // TTM_ADDTOOLA/W : un outil de même (hwnd, uId) est remplacé.
        0x0404 | 0x0432 => {
            let Some(tool) = (unsafe { read_tool(lp, wide) }) else {
                return Some(0);
            };
            with_common(hwnd, |s| {
                s.tt_tools
                    .retain(|t| (t.hwnd, t.id) != (tool.hwnd, tool.id));
                s.tt_tools.push(tool);
            });
            sync_hover_windows(hwnd);
            1
        }
        // TTM_DELTOOLA/W
        0x0405 | 0x0433 => {
            if let Some(key) = unsafe { tool_key(lp) } {
                if common_snapshot(hwnd).tt_tracked == Some(key) {
                    hide_tooltip(hwnd);
                }
                with_common(hwnd, |s| {
                    s.tt_tools.retain(|t| (t.hwnd, t.id) != key);
                    if s.tt_hover == Some(key) {
                        s.tt_hover = None;
                    }
                });
                sync_hover_windows(hwnd);
            }
            0
        }
        // TTM_NEWTOOLRECTA/W
        0x0406 | 0x0434 => {
            if let Some(tool) = unsafe { read_tool(lp, wide) } {
                with_common(hwnd, |s| {
                    for t in s
                        .tt_tools
                        .iter_mut()
                        .filter(|t| (t.hwnd, t.id) == (tool.hwnd, tool.id))
                    {
                        t.rect = tool.rect;
                    }
                });
            }
            0
        }
        // TTM_GETTOOLINFOA/W : TRUE si l'outil existe.
        0x0408 | 0x0435 => match unsafe { tool_key(lp) }.and_then(|k| find_tool(hwnd, k)) {
            Some(tool) => {
                unsafe { write_tool(lp, &tool, wide) };
                1
            }
            None => 0,
        },
        // TTM_SETTOOLINFOA/W : sans effet sur un outil inconnu.
        0x0409 | 0x0436 => {
            if let Some(tool) = unsafe { read_tool(lp, wide) } {
                let key = (tool.hwnd, tool.id);
                with_common(hwnd, |s| {
                    if let Some(t) = s.tt_tools.iter_mut().find(|t| (t.hwnd, t.id) == key) {
                        *t = tool;
                    }
                });
                sync_hover_windows(hwnd);
                refresh_tracked(hwnd, key);
            }
            0
        }
        // TTM_GETTEXTA/W : wParam = taille du tampon lpszText (W) ; 80 en A.
        0x040B | 0x0438 => {
            if let Some(tool) = unsafe { tool_key(lp) }.and_then(|k| find_tool(hwnd, k)) {
                let buf =
                    unsafe { std::ptr::addr_of!((*(lp as *const ToolInfo)).text).read_unaligned() };
                let cap = if wide {
                    wp.min(i32::MAX as usize) as i32
                } else {
                    80
                };
                unsafe { write_text_ptr(buf, cap, &tool_text(&tool), wide) };
            }
            0
        }
        // TTM_UPDATETIPTEXTA/W
        0x040C | 0x0439 => {
            if let Some(key) = unsafe { tool_key(lp) } {
                let text =
                    unsafe { std::ptr::addr_of!((*(lp as *const ToolInfo)).text).read_unaligned() };
                with_common(hwnd, |s| {
                    if let Some(t) = s.tt_tools.iter_mut().find(|t| (t.hwnd, t.id) == key) {
                        unsafe { set_tool_text(t, text, wide) };
                    }
                });
                refresh_tracked(hwnd, key);
            }
            0
        }
        // TTM_GETTOOLCOUNT
        0x040D => common_snapshot(hwnd).tt_tools.len() as isize,
        // TTM_ACTIVATE : désactivée, l'infobulle se cache et ne s'affiche plus.
        0x0401 => {
            with_common(hwnd, |s| s.tt_inactive = wp == 0);
            if wp == 0 {
                hide_tooltip(hwnd);
            }
            0
        }
        // TTM_TRACKACTIVATE : wParam TRUE/FALSE, lParam = l'outil.
        0x0411 => {
            if wp != 0 {
                let Some(key) = (unsafe { tool_key(lp) }) else {
                    return Some(0);
                };
                if find_tool(hwnd, key).is_some_and(|t| t.flags & TTF_TRACK != 0) {
                    with_common(hwnd, |s| s.tt_tracked = Some(key));
                    show_tracked(hwnd);
                }
            } else {
                hide_tooltip(hwnd);
            }
            0
        }
        // TTM_TRACKPOSITION : MAKELPARAM(x, y) en coordonnées écran.
        0x0412 => {
            let pos = (
                lp as u32 as i32 as i16 as i32,
                (lp as u32 >> 16) as i16 as i32,
            );
            let tracked = with_common(hwnd, |s| {
                s.tt_pos = pos;
                s.tt_tracked
            });
            if let Some(key) = tracked {
                refresh_tracked(hwnd, key);
            }
            0
        }
        // TTM_RELAYEVENT : lParam = MSG du programme, pour un outil sans
        // TTF_SUBCLASS (ou pour compléter ce qu'il voit).
        0x0407 => {
            if lp != 0 {
                let m = unsafe { (lp as *const gui::Msg).read_unaligned() };
                hover_relay(hwnd, m.hwnd, m.message, m.lparam);
            }
            0
        }
        // WM_TIMER : minuteurs du survol.
        0x0113 if (TT_TIMER_SHOW..=TT_TIMER_LEAVE).contains(&wp) => {
            hover_timer(hwnd, wp);
            0
        }
        // TTM_POP
        0x041C => {
            hide_tooltip(hwnd);
            0
        }
        // TTM_GETBUBBLESIZE : MAKELONG(largeur, hauteur) de la bulle de l'outil.
        0x041E => match unsafe { tool_key(lp) }.and_then(|k| find_tool(hwnd, k)) {
            Some(tool) => {
                let (_, w, h) = tooltip_layout(hwnd, &tool_text(&tool));
                ((w & 0xFFFF) | ((h & 0xFFFF) << 16)) as isize
            }
            None => 0,
        },
        // TTM_GETCURRENTTOOLA/W : l'outil affiché ; lParam NULL demande
        // seulement s'il y en a un.
        0x040F | 0x043B => {
            let shown = gui::is_window_visible(hwnd);
            match common_snapshot(hwnd)
                .tt_tracked
                .filter(|_| shown)
                .and_then(|k| find_tool(hwnd, k))
            {
                Some(tool) => {
                    if lp != 0 {
                        unsafe {
                            let ti = lp as *mut ToolInfo;
                            std::ptr::addr_of_mut!((*ti).hwnd).write_unaligned(tool.hwnd);
                            std::ptr::addr_of_mut!((*ti).id).write_unaligned(tool.id);
                            write_tool(lp, &tool, wide);
                        }
                    }
                    1
                }
                None => 0,
            }
        }
        // TTM_SETDELAYTIME : LOWORD(lParam) en ms, -1 rend la valeur par
        // défaut ; TTDT_AUTOMATIC règle les trois d'après l'apparition.
        0x0403 => {
            // Seul 0xFFFF (-1) rend la valeur par défaut : jusqu'à 65 534 ms.
            let ms = lp as u16;
            let value = (ms != 0xFFFF).then_some(i32::from(ms));
            with_common(hwnd, |s| match wp {
                TTDT_AUTOMATIC => {
                    s.tt_delays = match value {
                        Some(t) => [Some(t / 5), Some(t * 10), Some(t)],
                        None => [None; 3],
                    }
                }
                TTDT_RESHOW | TTDT_AUTOPOP | TTDT_INITIAL => s.tt_delays[wp - 1] = value,
                _ => {}
            });
            0
        }
        0x0415 => tooltip_delay(hwnd, wp) as isize,
        // TTM_SETMAXTIPWIDTH rend l'ancienne largeur ; -1 = pas de limite.
        0x0418 => {
            let previous = with_common(hwnd, |s| s.tt_max_width.replace(lp as i32));
            previous.unwrap_or(-1) as isize
        }
        0x0419 => common_snapshot(hwnd).tt_max_width.unwrap_or(-1) as isize,
        // TTM_SETTIPBKCOLOR / TEXTCOLOR, et leurs lectures (couleurs système
        // COLOR_INFOBK et COLOR_INFOTEXT par défaut).
        0x0413 | 0x0414 => {
            with_common(hwnd, |s| {
                s.tt_colors[(msg - 0x0413) as usize] = Some(wp as u32)
            });
            invalidate(hwnd);
            0
        }
        0x0416 | 0x0417 => {
            let i = (msg - 0x0416) as usize;
            common_snapshot(hwnd).tt_colors[i]
                .unwrap_or_else(|| user32::get_sys_color(if i == 0 { 24 } else { 23 }))
                as isize
        }
        _ if (0x0400..0x0500).contains(&msg) => 0,
        _ => return None,
    })
}

// =====================================================================
// SysTreeView32
// =====================================================================

const TVI_ROOT: usize = 0xFFFF_FFFF_FFFF_0000;
const TVI_FIRST: usize = 0xFFFF_FFFF_FFFF_0001;
const TVI_LAST: usize = 0xFFFF_FFFF_FFFF_0002;
const TVI_SORT: usize = 0xFFFF_FFFF_FFFF_0003;
const TVIF_TEXT: u32 = 0x1;
const TVIF_PARAM: u32 = 0x4;
const TVIF_STATE: u32 = 0x8;
const TVIF_HANDLE: u32 = 0x10;
const TVIF_CHILDREN: u32 = 0x40;
const TVIS_SELECTED: u32 = 0x2;
const TVIS_EXPANDED: u32 = 0x20;
const TVIS_BOLD: u32 = 0x10;
const TVS_HASBUTTONS: u32 = 0x1;
const TVS_HASLINES: u32 = 0x2;
const TVS_LINESATROOT: u32 = 0x4;
const TVS_DISABLEDRAGDROP: u32 = 0x10;

/// TVITEMW / TVITEMA (64 bits) : mêmes positions, texte A ou W.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TvItem {
    mask: u32,
    item: usize,
    state: u32,
    state_mask: u32,
    text: usize,
    text_max: i32,
    image: i32,
    selected_image: i32,
    children: i32,
    param: isize,
}

#[repr(C)]
struct NmTreeView {
    hdr: NmHdr,
    action: u32,
    old: TvItem,
    new: TvItem,
    pt: [i32; 2],
}

/// Texte affiché d'un élément : celui qui est retenu, ou, pour un élément
/// LPSTR_TEXTCALLBACK, celui que le parent rend à TVN_GETDISPINFO.
/// TVIF_DI_SETITEM demande de le retenir et de ne plus redemander.
fn tree_text(hwnd: usize, n: &TreeNode) -> String {
    const TVIF_DI_SETITEM: u32 = 0x1000;
    const TVN_GETDISPINFOA: i32 = -403;
    const TVN_GETDISPINFOW: i32 = -452;
    if !n.callback {
        return n.text.clone();
    }
    #[repr(C)]
    struct DispInfo {
        hdr: NmHdr,
        item: TvItem,
    }
    let wide = snapshot(hwnd).is_none_or(|c| c.wide);
    let mut buf = [0u16; 520];
    let mut nm = DispInfo {
        hdr: NmHdr {
            hwnd_from: 0,
            id_from: 0,
            code: 0,
        },
        item: TvItem {
            mask: TVIF_TEXT,
            item: n.handle,
            state: n.state,
            state_mask: u32::MAX,
            text: buf.as_mut_ptr() as usize,
            text_max: if wide { 260 } else { 520 },
            param: n.param,
            ..Default::default()
        },
    };
    let code = if wide {
        TVN_GETDISPINFOW
    } else {
        TVN_GETDISPINFOA
    };
    let r = notify_struct(hwnd, code, &mut nm);
    // Le parent peut remplir notre tampon ou pointer vers le sien.
    let text = unsafe { read_text_ptr(nm.item.text, wide) }.unwrap_or_default();
    if user32::window_diag() {
        eprintln!(
            "winlux[fenetre] TVN_GETDISPINFO{} {hwnd:#x} élément {:#x} lParam {:#x} -> {r}, mask {:#x}, texte {:#x} {text:?}",
            if wide { "W" } else { "A" },
            n.handle,
            n.param,
            nm.item.mask,
            nm.item.text
        );
    }
    if nm.item.mask & TVIF_DI_SETITEM != 0 {
        let h = n.handle;
        let keep = text.clone();
        with_common(hwnd, |s| {
            if let Some(m) = s.tree.iter_mut().find(|m| m.handle == h) {
                m.text = keep;
                m.callback = false;
            }
        });
    }
    text
}

fn tree_node(s: &CommonState, h: usize) -> Option<&TreeNode> {
    s.tree.iter().find(|n| n.handle == h)
}

fn tree_children(s: &CommonState, parent: usize) -> Vec<usize> {
    s.tree
        .iter()
        .filter(|n| n.parent == parent)
        .map(|n| n.handle)
        .collect()
}

/// Éléments affichés (parents dépliés), avec leur profondeur.
fn visible_items(s: &CommonState) -> Vec<(usize, usize)> {
    fn walk(s: &CommonState, parent: usize, depth: usize, out: &mut Vec<(usize, usize)>) {
        for h in tree_children(s, parent) {
            out.push((h, depth));
            if tree_node(s, h).is_some_and(|n| n.state & TVIS_EXPANDED != 0) {
                walk(s, h, depth + 1, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(s, 0, 0, &mut out);
    out
}

fn has_children(s: &CommonState, h: usize) -> bool {
    s.tree.iter().any(|n| n.parent == h) || tree_node(s, h).is_some_and(|n| n.children_hint > 0)
}

fn tree_row_height(c: &Ctl) -> i32 {
    item_height(c).max(20)
}

fn paint_tree(hwnd: usize, c: &Ctl, p: &Painter, r: Rect) {
    background(hwnd, p.hdc, 0, FIELD, p, r);
    if has_border(hwnd) {
        p.frame(r, CONTROL_BORDER);
    }
    let s = common_snapshot(hwnd);
    let rows = visible_items(&s);
    let ih = tree_row_height(c);
    let st = style(hwnd);
    let root_lines = st & TVS_LINESATROOT != 0;
    let indent = 18;
    let top = s.lv_top.max(0) as usize;
    for (k, &(h, depth)) in rows.iter().enumerate().skip(top) {
        let y = r.top + 2 + (k - top) as i32 * ih;
        if y > r.bottom {
            break;
        }
        let Some(n) = tree_node(&s, h) else {
            continue;
        };
        let level = depth as i32 + root_lines as i32;
        let x = r.left + 4 + level * indent;
        let row = Rect {
            left: r.left + 2,
            top: y,
            right: r.right - 2,
            bottom: y + ih,
        };
        let selected = h == s.selected_item;
        if selected {
            let bg = if c.focused {
                0x00F7_E6D9
            } else {
                SELECTION_SOFT
            };
            p.shape(row, bg, bg, 4, false);
            if c.focused {
                // Trait d'accent à gauche, comme dans l'Explorateur.
                p.shape(
                    Rect::from_size(row.left, y + 4, 3, ih - 8),
                    ACCENT,
                    ACCENT,
                    1,
                    false,
                );
            }
        }
        if (st & TVS_HASBUTTONS != 0 || st & TVS_HASLINES != 0) && has_children(&s, h) {
            // Chevron : vers la droite fermé, vers le bas ouvert.
            let cx = x - indent / 2;
            let cy = y + ih / 2;
            let col = 0x005D_5D5D;
            if n.state & TVIS_EXPANDED != 0 {
                p.line(cx - 4, cy - 2, cx, cy + 2, col, 1);
                p.line(cx, cy + 2, cx + 4, cy - 2, col, 1);
            } else {
                p.line(cx - 2, cy - 4, cx + 2, cy, col, 1);
                p.line(cx + 2, cy, cx - 2, cy + 4, col, 1);
            }
        }
        let tr = Rect {
            left: x + 2,
            right: r.right - 4,
            ..row
        };
        let color = if enabled(hwnd) { TEXT } else { TEXT_DISABLED };
        let label = tree_text(hwnd, n);
        p.text(tr, &label, color, 0);
        if n.state & TVIS_BOLD != 0 {
            p.text(
                Rect {
                    left: tr.left + 1,
                    ..tr
                },
                &label,
                color,
                0,
            );
        }
    }
}

fn tree_notify_sel(
    hwnd: usize,
    code_w: i32,
    code_a: i32,
    old: usize,
    new: usize,
    action: u32,
    pt: [i32; 2],
) -> isize {
    let s = common_snapshot(hwnd);
    let item = |h: usize| {
        let n = tree_node(&s, h);
        TvItem {
            mask: TVIF_HANDLE | TVIF_PARAM | TVIF_STATE,
            item: h,
            state: n.map_or(0, |n| n.state),
            param: n.map_or(0, |n| n.param),
            ..TvItem::default()
        }
    };
    let mut nm = NmTreeView {
        hdr: NmHdr {
            hwnd_from: 0,
            id_from: 0,
            code: 0,
        },
        action,
        old: item(old),
        new: item(new),
        pt,
    };
    let code = if wide_for(hwnd) { code_w } else { code_a };
    notify_struct(hwnd, code, &mut nm)
}

/// Sélectionne un élément (et prévient le parent) ; vrai si accepté.
fn tree_select(hwnd: usize, h: usize, action: u32) -> bool {
    let old = common_snapshot(hwnd).selected_item;
    if old == h {
        return true;
    }
    if tree_notify_sel(hwnd, -450, -401, old, h, action, [0, 0]) != 0 {
        return false; // TVN_SELCHANGING refusé
    }
    with_common(hwnd, |s| {
        for n in s.tree.iter_mut() {
            if n.handle == h {
                n.state |= TVIS_SELECTED;
            } else {
                n.state &= !TVIS_SELECTED;
            }
        }
        s.selected_item = h;
        // Les parents d'un élément sélectionné sont dépliés.
        let mut p = s
            .tree
            .iter()
            .find(|n| n.handle == h)
            .map_or(0, |n| n.parent);
        while p != 0 {
            let mut next = 0;
            if let Some(n) = s.tree.iter_mut().find(|n| n.handle == p) {
                n.state |= TVIS_EXPANDED;
                next = n.parent;
            }
            p = next;
        }
    });
    tree_ensure_visible(hwnd, h);
    tree_notify_sel(hwnd, -451, -402, old, h, action, [0, 0]);
    invalidate(hwnd);
    true
}

fn tree_visible_rows(hwnd: usize) -> i32 {
    let c = snapshot(hwnd);
    let ih = c.as_ref().map_or(20, tree_row_height);
    ((client(hwnd).height() - 4) / ih).max(1)
}

fn tree_ensure_visible(hwnd: usize, h: usize) {
    let rows = tree_visible_rows(hwnd);
    with_common(hwnd, |s| {
        let vis = visible_items(s);
        if let Some(k) = vis.iter().position(|&(x, _)| x == h) {
            let k = k as i32;
            if k < s.lv_top {
                s.lv_top = k;
            } else if k >= s.lv_top + rows {
                s.lv_top = k - rows + 1;
            }
        }
    });
}

fn tree_expand(hwnd: usize, h: usize, how: u32) -> bool {
    let s = common_snapshot(hwnd);
    let Some(n) = tree_node(&s, h) else {
        return false;
    };
    let expanded = n.state & TVIS_EXPANDED != 0;
    let want = match how & 0x3 {
        1 => false,
        2 => true,
        3 => !expanded,
        _ => return false,
    };
    if want == expanded {
        return true;
    }
    let action = if want { 2 } else { 1 };
    if tree_notify_sel(hwnd, -454, -405, 0, h, action, [0, 0]) != 0 {
        return false;
    }
    with_common(hwnd, |s| {
        if let Some(n) = s.tree.iter_mut().find(|n| n.handle == h) {
            if want {
                n.state |= TVIS_EXPANDED;
            } else {
                n.state &= !TVIS_EXPANDED;
            }
        }
        // Un élément sélectionné caché par le repli : sélection au parent.
        if !want {
            let mut p = s
                .tree
                .iter()
                .find(|n| n.handle == s.selected_item)
                .map_or(0, |n| n.parent);
            while p != 0 && p != h {
                p = s
                    .tree
                    .iter()
                    .find(|n| n.handle == p)
                    .map_or(0, |n| n.parent);
            }
            if p == h && s.selected_item != h {
                s.selected_item = h;
            }
        }
    });
    tree_notify_sel(hwnd, -455, -406, 0, h, action, [0, 0]);
    invalidate(hwnd);
    true
}

unsafe fn tree_insert(hwnd: usize, lp: isize, wide: bool) -> isize {
    if lp == 0 {
        return 0;
    }
    let parent_h = *(lp as *const usize);
    let after = *((lp as *const usize).add(1));
    let item = std::ptr::read_unaligned((lp as *const u8).add(16) as *const TvItem);
    let parent_h = if parent_h == TVI_ROOT { 0 } else { parent_h };
    let text = if item.mask & TVIF_TEXT != 0 {
        read_text_ptr(item.text, wide).unwrap_or_default()
    } else {
        String::new()
    };
    with_common(hwnd, |s| {
        if parent_h != 0 && tree_node(s, parent_h).is_none() {
            return 0;
        }
        s.next_item += 1;
        let handle = s.next_item;
        let node = TreeNode {
            handle,
            parent: parent_h,
            callback: item.mask & TVIF_TEXT != 0 && item.text == LPSTR_TEXTCALLBACK,
            text: text.clone(),
            param: if item.mask & TVIF_PARAM != 0 {
                item.param
            } else {
                0
            },
            state: if item.mask & TVIF_STATE != 0 {
                item.state & item.state_mask & !TVIS_SELECTED
            } else {
                0
            },
            children_hint: if item.mask & TVIF_CHILDREN != 0 {
                item.children
            } else {
                0
            },
        };
        let siblings: Vec<usize> = s
            .tree
            .iter()
            .enumerate()
            .filter(|(_, n)| n.parent == parent_h)
            .map(|(i, _)| i)
            .collect();
        let at = match after {
            TVI_FIRST => siblings.first().copied().unwrap_or(s.tree.len()),
            TVI_LAST | TVI_ROOT | 0 => siblings.last().map_or(s.tree.len(), |&i| i + 1),
            TVI_SORT => siblings
                .iter()
                .copied()
                .find(|&i| s.tree[i].text.to_lowercase() > text.to_lowercase())
                .unwrap_or_else(|| siblings.last().map_or(s.tree.len(), |&i| i + 1)),
            h => s.tree.iter().position(|n| n.handle == h).map_or_else(
                || siblings.last().map_or(s.tree.len(), |&i| i + 1),
                |i| i + 1,
            ),
        };
        s.tree.insert(at.min(s.tree.len()), node);
        handle as isize
    })
}

fn tree_delete(hwnd: usize, h: usize) {
    let doomed: Vec<usize> = {
        let s = common_snapshot(hwnd);
        if h == 0 || h == TVI_ROOT {
            s.tree.iter().map(|n| n.handle).collect()
        } else {
            let mut out = vec![h];
            let mut k = 0;
            while k < out.len() {
                out.extend(tree_children(&s, out[k]));
                k += 1;
            }
            out
        }
    };
    with_common(hwnd, |s| {
        s.tree.retain(|n| !doomed.contains(&n.handle));
        if doomed.contains(&s.selected_item) {
            s.selected_item = 0;
        }
        s.lv_top = 0;
    });
    invalidate(hwnd);
}

fn tree_next(hwnd: usize, flag: usize, from: usize) -> usize {
    let s = common_snapshot(hwnd);
    let vis = visible_items(&s);
    let parent_of = |h: usize| tree_node(&s, h).map_or(0, |n| n.parent);
    match flag {
        0 => tree_children(&s, 0).first().copied().unwrap_or(0),
        1 | 2 => {
            let sib = tree_children(&s, parent_of(from));
            let Some(i) = sib.iter().position(|&x| x == from) else {
                return 0;
            };
            if flag == 1 {
                sib.get(i + 1).copied().unwrap_or(0)
            } else if i > 0 {
                sib[i - 1]
            } else {
                0
            }
        }
        3 => parent_of(from),
        4 => tree_children(&s, if from == TVI_ROOT { 0 } else { from })
            .first()
            .copied()
            .unwrap_or(0),
        5 => vis.get(s.lv_top.max(0) as usize).map_or(0, |v| v.0),
        6 | 7 => {
            let Some(i) = vis.iter().position(|v| v.0 == from) else {
                return 0;
            };
            if flag == 6 {
                vis.get(i + 1).map_or(0, |v| v.0)
            } else if i > 0 {
                vis[i - 1].0
            } else {
                0
            }
        }
        9 => s.selected_item,
        0xA => vis.last().map_or(0, |v| v.0),
        _ => 0,
    }
}

unsafe fn tree_get_item(hwnd: usize, lp: isize, wide: bool) -> isize {
    if lp == 0 {
        return 0;
    }
    let it = &mut *(lp as *mut TvItem);
    let s = common_snapshot(hwnd);
    let Some(n) = tree_node(&s, it.item) else {
        return 0;
    };
    if it.mask & TVIF_TEXT != 0 {
        write_text_ptr(it.text, it.text_max, &n.text, wide);
    }
    if it.mask & TVIF_PARAM != 0 {
        it.param = n.param;
    }
    if it.mask & TVIF_STATE != 0 {
        it.state = n.state
            & if it.state_mask == 0 {
                u32::MAX
            } else {
                it.state_mask
            };
    }
    if it.mask & TVIF_CHILDREN != 0 {
        it.children = has_children(&s, n.handle) as i32;
    }
    1
}

unsafe fn tree_set_item(hwnd: usize, lp: isize, wide: bool) -> isize {
    if lp == 0 {
        return 0;
    }
    let it = std::ptr::read_unaligned(lp as *const TvItem);
    let text = if it.mask & TVIF_TEXT != 0 {
        read_text_ptr(it.text, wide)
    } else {
        None
    };
    let ok = with_common(hwnd, |s| {
        let Some(n) = s.tree.iter_mut().find(|n| n.handle == it.item) else {
            return 0;
        };
        if it.mask & TVIF_TEXT != 0 {
            n.callback = it.text == LPSTR_TEXTCALLBACK;
        }
        if let Some(t) = text {
            n.text = t;
        }
        if it.mask & TVIF_PARAM != 0 {
            n.param = it.param;
        }
        if it.mask & TVIF_STATE != 0 {
            n.state = (n.state & !it.state_mask) | (it.state & it.state_mask);
        }
        if it.mask & TVIF_CHILDREN != 0 {
            n.children_hint = it.children;
        }
        1
    });
    invalidate(hwnd);
    ok
}

fn tree_hit(hwnd: usize, y: i32) -> usize {
    let c = snapshot(hwnd);
    let ih = c.as_ref().map_or(20, tree_row_height);
    let s = common_snapshot(hwnd);
    let vis = visible_items(&s);
    let k = s.lv_top + (y - 2) / ih;
    if y < 2 || k < 0 {
        return 0;
    }
    vis.get(k as usize).map_or(0, |v| v.0)
}

unsafe fn tree_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let wide = wide_for(hwnd);
    let r = match msg {
        0x1100 | 0x1132 => tree_insert(hwnd, lp, msg == 0x1132), // TVM_INSERTITEMA/W
        0x1101 => {
            tree_delete(hwnd, lp as usize);
            1
        }
        0x1102 => tree_expand(hwnd, lp as usize, wp as u32) as isize, // TVM_EXPAND
        0x1104 => {
            // TVM_GETITEMRECT : lp pointe sur le HTREEITEM, reçoit le RECT.
            if lp == 0 {
                return Some(0);
            }
            let h = *(lp as *const usize);
            let s = common_snapshot(hwnd);
            let vis = visible_items(&s);
            let Some(k) = vis.iter().position(|v| v.0 == h) else {
                return Some(0);
            };
            let c = snapshot(hwnd)?;
            let ih = tree_row_height(&c);
            let y = 2 + (k as i32 - s.lv_top) * ih;
            *(lp as *mut Rect) = Rect::from_size(0, y, client(hwnd).width(), ih);
            1
        }
        0x1105 => common_snapshot(hwnd).tree.len() as isize, // TVM_GETCOUNT
        0x1106 => 18,                                        // TVM_GETINDENT
        0x1107 | 0x1109 | 0x111D | 0x111E | 0x112C | 0x1121 => 0, // indentation, images, couleurs
        0x1108 => 0,                                         // TVM_GETIMAGELIST
        0x110A => tree_next(hwnd, wp, lp as usize) as isize, // TVM_GETNEXTITEM
        0x110B => {
            // TVM_SELECTITEM
            match wp {
                9 => (lp == 0 || tree_select(hwnd, lp as usize, 0)) as isize,
                5 => {
                    let k = visible_items(&common_snapshot(hwnd))
                        .iter()
                        .position(|v| v.0 == lp as usize);
                    if let Some(k) = k {
                        with_common(hwnd, |s| s.lv_top = k as i32);
                        invalidate(hwnd);
                    }
                    k.is_some() as isize
                }
                _ => 1,
            }
        }
        0x110C | 0x113E => tree_get_item(hwnd, lp, msg == 0x113E),
        0x110D | 0x113F => tree_set_item(hwnd, lp, msg == 0x113F),
        0x1110 => tree_visible_rows(hwnd) as isize, // TVM_GETVISIBLECOUNT
        0x1111 => {
            // TVM_HITTEST : TVHITTESTINFO { POINT, flags, hItem }
            if lp == 0 {
                return Some(0);
            }
            let y = *((lp as *const i32).add(1));
            let h = tree_hit(hwnd, y);
            *((lp as *mut u32).add(2)) = if h != 0 { 0x46 } else { 1 }; // TVHT_ONITEM / NOWHERE
            *((lp as *mut usize).add(2)) = h;
            h as isize
        }
        0x1113 => {
            // TVM_SORTCHILDREN
            let parent_h = if lp as usize == TVI_ROOT {
                0
            } else {
                lp as usize
            };
            with_common(hwnd, |s| {
                let mut kids: Vec<TreeNode> = s
                    .tree
                    .iter()
                    .filter(|n| n.parent == parent_h)
                    .cloned()
                    .collect();
                kids.sort_by_key(|n| n.text.to_lowercase());
                let mut it = kids.into_iter();
                for n in s.tree.iter_mut().filter(|n| n.parent == parent_h) {
                    if let Some(k) = it.next() {
                        *n = k;
                    }
                }
            });
            invalidate(hwnd);
            1
        }
        0x1114 => {
            tree_ensure_visible(hwnd, lp as usize);
            invalidate(hwnd);
            1
        }
        0x111B => {
            with_ctl(hwnd, |c| c.item_h = wp as i32);
            invalidate(hwnd);
            0
        }
        0x111C => snapshot(hwnd).map_or(20, |c| tree_row_height(&c)) as isize,
        0x1127 => {
            // TVM_GETITEMSTATE
            let s = common_snapshot(hwnd);
            tree_node(&s, wp).map_or(0, |n| (n.state & lp as u32) as isize)
        }
        0x110E | 0x110F => 0, // TVM_GETEDITCONTROL, TVM_EDITLABEL : pas d'édition
        WM_GETDLGCODE => DLGC_WANTARROWS | DLGC_WANTCHARS,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            user32::set_focus(hwnd);
            let (x, y) = point(lp);
            let h = tree_hit(hwnd, y);
            if h != 0 {
                let s = common_snapshot(hwnd);
                let depth = visible_items(&s)
                    .iter()
                    .find(|v| v.0 == h)
                    .map_or(0, |v| v.1) as i32;
                let level = depth + (style(hwnd) & TVS_LINESATROOT != 0) as i32;
                let button_x = 4 + level * 18;
                if x < button_x && x >= button_x - 18 && has_children(&s, h) {
                    tree_expand(hwnd, h, 3);
                } else {
                    tree_select(hwnd, h, 1); // TVC_BYMOUSE
                    if msg == WM_LBUTTONDBLCLK && notify_simple(hwnd, NM_DBLCLK) == 0 {
                        tree_expand(hwnd, h, 3);
                    }
                    // TVN_BEGINDRAG (#1138), sauf TVS_DISABLEDRAGDROP.
                    if msg == WM_LBUTTONDOWN
                        && style(hwnd) & TVS_DISABLEDRAGDROP == 0
                        && begins_drag(hwnd, (x, y))
                    {
                        tree_notify_sel(hwnd, -456, -407, 0, h, 0, [x, y]);
                        return Some(0);
                    }
                }
            }
            if msg == WM_LBUTTONDOWN {
                notify_simple(hwnd, NM_CLICK);
            }
            0
        }
        WM_KEYDOWN => {
            #[repr(C)]
            struct NmTvKeyDown {
                hdr: NmHdr,
                vkey: u16,
                flags: u32,
            }
            let mut nm = NmTvKeyDown {
                hdr: NmHdr {
                    hwnd_from: 0,
                    id_from: 0,
                    code: 0,
                },
                vkey: wp as u16,
                flags: 0,
            };
            notify_struct(hwnd, -412, &mut nm); // TVN_KEYDOWN
            let s = common_snapshot(hwnd);
            let cur = s.selected_item;
            let vis = visible_items(&s);
            let pos = vis.iter().position(|v| v.0 == cur);
            let target = match wp {
                VK_UP => pos.and_then(|i| i.checked_sub(1)).map(|i| vis[i].0),
                VK_DOWN => match pos {
                    Some(i) => vis.get(i + 1).map(|v| v.0),
                    None => vis.first().map(|v| v.0),
                },
                VK_HOME => vis.first().map(|v| v.0),
                VK_END => vis.last().map(|v| v.0),
                VK_RIGHT => {
                    if has_children(&s, cur)
                        && tree_node(&s, cur).is_some_and(|n| n.state & TVIS_EXPANDED == 0)
                    {
                        tree_expand(hwnd, cur, 2);
                        None
                    } else {
                        tree_children(&s, cur).first().copied()
                    }
                }
                VK_LEFT => {
                    if tree_node(&s, cur).is_some_and(|n| n.state & TVIS_EXPANDED != 0) {
                        tree_expand(hwnd, cur, 1);
                        None
                    } else {
                        tree_node(&s, cur).map(|n| n.parent).filter(|&p| p != 0)
                    }
                }
                VK_RETURN => {
                    notify_simple(hwnd, NM_RETURN);
                    None
                }
                _ => None,
            };
            if let Some(t) = target {
                tree_select(hwnd, t, 2); // TVC_BYKEYBOARD
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as u16 as i16 as i32;
            let rows = tree_visible_rows(hwnd);
            with_common(hwnd, |s| {
                let n = visible_items(s).len() as i32;
                s.lv_top = (s.lv_top - delta / 120 * 3).clamp(0, (n - rows).max(0));
            });
            invalidate(hwnd);
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            with_ctl(hwnd, |c| c.focused = msg == WM_SETFOCUS);
            invalidate(hwnd);
            notify_simple(
                hwnd,
                if msg == WM_SETFOCUS {
                    NM_SETFOCUS
                } else {
                    NM_KILLFOCUS
                },
            );
            0
        }
        _ => return None,
    };
    let _ = wide;
    Some(r)
}

// =====================================================================
// SysListView32
// =====================================================================

const LVIF_TEXT: u32 = 0x1;
const LVIF_IMAGE: u32 = 0x2;
const I_IMAGECALLBACK: i32 = -1;
const LVIF_PARAM: u32 = 0x4;
const LVIF_STATE: u32 = 0x8;
const LVIS_FOCUSED: u32 = 0x1;
const LVIS_SELECTED: u32 = 0x2;
const LVS_REPORT: u32 = 0x1;
const LVS_SINGLESEL: u32 = 0x4;
const LVS_NOCOLUMNHEADER: u32 = 0x4000;
const LVS_OWNERDATA: u32 = 0x1000;
const LPSTR_TEXTCALLBACK: usize = usize::MAX;
const LVN_GETDISPINFOA: i32 = -150;
const LVN_GETDISPINFOW: i32 = -177;
/// Nombre de lignes maximal d'une liste virtuelle tenu en mémoire.
const LV_VIRTUAL_MAX: usize = 1 << 20;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct LvItem {
    mask: u32,
    item: i32,
    sub_item: i32,
    state: u32,
    state_mask: u32,
    text: usize,
    text_max: i32,
    image: i32,
    param: isize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct LvColumn {
    mask: u32,
    fmt: i32,
    cx: i32,
    text: usize,
    text_max: i32,
    sub_item: i32,
}

#[repr(C)]
struct NmListView {
    hdr: NmHdr,
    item: i32,
    sub_item: i32,
    new_state: u32,
    old_state: u32,
    changed: u32,
    pt: [i32; 2],
    param: isize,
}

/// NMITEMACTIVATE : NM_CLICK, NM_DBLCLK et LVN_ITEMACTIVATE d'une liste.
#[repr(C)]
struct NmItemActivate {
    hdr: NmHdr,
    item: i32,
    sub_item: i32,
    new_state: u32,
    old_state: u32,
    changed: u32,
    pt: [i32; 2],
    param: isize,
    key_flags: u32,
}

/// NMLVKEYDOWN, déclarée en paquet de 1 dans commctrl.h.
#[repr(C, packed(1))]
struct NmLvKeyDown {
    hdr: NmHdr,
    vkey: u16,
    flags: u32,
}

fn lv_notify_item(hwnd: usize, code: i32, item: i32, pt: (i32, i32)) -> isize {
    let mut keys = 0;
    if ctrl_down() {
        keys |= 0x1; // LVKF_CONTROL
    }
    let param = (item >= 0)
        .then(|| {
            common_snapshot(hwnd)
                .rows
                .get(item as usize)
                .map(|r| r.param)
        })
        .flatten()
        .unwrap_or(0);
    let mut nm = NmItemActivate {
        hdr: NmHdr {
            hwnd_from: 0,
            id_from: 0,
            code: 0,
        },
        item,
        sub_item: 0,
        new_state: 0,
        old_state: 0,
        changed: 0,
        pt: [pt.0, pt.1],
        param,
        key_flags: keys,
    };
    notify_struct(hwnd, code, &mut nm)
}

fn report(hwnd: usize) -> bool {
    style(hwnd) & 0x3 == LVS_REPORT
}

fn callback_bit(sub: usize) -> u64 {
    if sub < 64 {
        1 << sub
    } else {
        0
    }
}

/// Texte d'une cellule. Quand le programme a donné LPSTR_TEXTCALLBACK, ou
/// pour une liste virtuelle (LVS_OWNERDATA), le texte est demandé au parent
/// par `LVN_GETDISPINFO`, comme le fait comctl32.
fn lv_cell_text(hwnd: usize, item: usize, sub: usize, row: &LvRow) -> String {
    // Une sous-colonne jamais renseignée d'une ligne « callback » est aussi
    // demandée au parent : 7-Zip ne remplit Taille, Modifié le… que par
    // LVN_GETDISPINFO.
    let inherited = sub > 0 && row.callback & 1 != 0 && row.texts.len() <= sub;
    if row.callback & callback_bit(sub) == 0 && !inherited {
        return row.texts.get(sub).cloned().unwrap_or_default();
    }
    lv_dispinfo(hwnd, item, sub, row.param, LVIF_TEXT).0
}

/// Image de la ligne (colonne 0) : I_IMAGECALLBACK la demande au parent.
fn lv_row_image(hwnd: usize, item: usize, row: &LvRow) -> i32 {
    if row.image == I_IMAGECALLBACK {
        lv_dispinfo(hwnd, item, 0, row.param, LVIF_IMAGE).1
    } else {
        row.image
    }
}

fn lv_dispinfo(hwnd: usize, item: usize, sub: usize, param: isize, mask: u32) -> (String, i32) {
    #[repr(C)]
    struct DispInfo {
        hdr: NmHdr,
        item: LvItem,
        // iIndent, iGroupId, cColumns, puColumns, piColFmt, iGroup
        tail: [u8; 48],
    }
    let wide = snapshot(hwnd).is_none_or(|c| c.wide);
    let mut buf = [0u16; 520];
    let mut nm = DispInfo {
        hdr: NmHdr {
            hwnd_from: 0,
            id_from: 0,
            code: 0,
        },
        item: LvItem {
            mask,
            item: item as i32,
            sub_item: sub as i32,
            text: buf.as_mut_ptr() as usize,
            text_max: if wide { 260 } else { 520 },
            param,
            ..Default::default()
        },
        tail: [0; 48],
    };
    let code = if wide {
        LVN_GETDISPINFOW
    } else {
        LVN_GETDISPINFOA
    };
    notify_struct(hwnd, code, &mut nm);
    let image = if mask & LVIF_IMAGE != 0 {
        nm.item.image
    } else {
        -2
    };
    if mask & LVIF_TEXT == 0 || nm.item.mask & LVIF_TEXT == 0 {
        return (String::new(), image);
    }
    // Le programme peut remplir notre tampon ou pointer vers le sien.
    let text = unsafe { read_text_ptr(nm.item.text, wide) }.unwrap_or_default();
    (text, image)
}

fn header_h(hwnd: usize, c: &Ctl) -> i32 {
    if report(hwnd) && style(hwnd) & LVS_NOCOLUMNHEADER == 0 {
        line_height(font_of(c)) + 10
    } else {
        0
    }
}

fn lv_row_h(c: &Ctl) -> i32 {
    item_height(c).max(22)
}

fn paint_listview(hwnd: usize, c: &Ctl, p: &Painter, r: Rect) {
    background(hwnd, p.hdc, 0, FIELD, p, r);
    if has_border(hwnd) {
        p.frame(r, CONTROL_BORDER);
    }
    let s = common_snapshot(hwnd);
    let hh = header_h(hwnd, c);
    let rh = lv_row_h(c);
    let columns: Vec<(String, i32)> = if report(hwnd) && !s.columns.is_empty() {
        s.columns.clone()
    } else {
        vec![(String::new(), r.width())]
    };
    if hh > 0 {
        let mut x = r.left;
        for (title, w) in &columns {
            let cell = Rect::from_size(x, r.top, *w, hh);
            p.text(
                Rect {
                    left: x + 10,
                    right: x + w - 6,
                    ..cell
                },
                title,
                0x005D_5D5D,
                0,
            );
            p.line(
                x + w - 1,
                r.top + 6,
                x + w - 1,
                r.top + hh - 6,
                CONTROL_BORDER,
                1,
            );
            x += w;
        }
        p.line(
            r.left,
            r.top + hh - 1,
            r.right,
            r.top + hh - 1,
            CONTROL_BORDER,
            1,
        );
    }
    let top = s.lv_top.max(0) as usize;
    // Vue icônes : liste normale si elle seule existe ; sinon la petite.
    let images = if style(hwnd) & 0x3 == 0 && s.lv_images[0] != 0 {
        s.lv_images[0]
    } else if s.lv_images[1] != 0 {
        s.lv_images[1]
    } else {
        s.lv_images[0]
    };
    for (k, row) in s.rows.iter().enumerate().skip(top) {
        let y = r.top + hh + 2 + (k - top) as i32 * rh;
        if y > r.bottom {
            break;
        }
        let line = Rect {
            left: r.left + 2,
            top: y,
            right: r.right - 2,
            bottom: y + rh,
        };
        if row.state & LVIS_SELECTED != 0 {
            let bg = if c.focused {
                0x00F7_E6D9
            } else {
                SELECTION_SOFT
            };
            p.shape(line, bg, bg, 4, false);
        }
        let mut x = r.left;
        for (i, (_, w)) in columns.iter().enumerate() {
            let text = lv_cell_text(hwnd, k, i, row);
            let text = text.as_str();
            let mut cell = Rect {
                left: x + 10,
                right: x + w - 6,
                ..line
            };
            if i == 0 && s.lv_ex_style & LVS_EX_CHECKBOXES != 0 {
                // Case à cocher de la ligne (#1153), dessinée comme un bouton.
                let size = 13;
                let bx = cell.left - 4;
                let by = line.top + (rh - size) / 2;
                let bxr = Rect::from_size(bx, by, size, size);
                let checked = row.state & LVIS_STATEIMAGEMASK == 0x2000;
                let (fill, border) = if checked {
                    (ACCENT, ACCENT)
                } else {
                    (FIELD, STRONG_BORDER)
                };
                p.shape(bxr, fill, border, 3, false);
                if checked {
                    let y = by + size / 2;
                    p.line(bx + 3, y, bx + 6, y + 3, FIELD, 2);
                    p.line(bx + 6, y + 3, bx + size - 4, by + 4, FIELD, 2);
                }
                cell.left += LV_CHECK_W;
            }
            if i == 0 && images != 0 {
                let image = lv_row_image(hwnd, k, row);
                if let Some((iw, ih)) = crate::dlls::icons::list_size(images) {
                    let bg = if row.state & LVIS_SELECTED != 0 {
                        None
                    } else {
                        Some(FIELD)
                    };
                    crate::dlls::icons::draw_list_image(
                        images,
                        image,
                        p.hdc,
                        cell.left - 4,
                        line.top + (rh - ih) / 2,
                        bg,
                    );
                    cell.left += iw + 2;
                }
            }
            p.text(
                cell,
                text,
                if enabled(hwnd) { TEXT } else { TEXT_DISABLED },
                0,
            );
            x += w;
        }
    }
}

fn lv_notify_change(hwnd: usize, item: i32, old: u32, new: u32) {
    let param = common_snapshot(hwnd)
        .rows
        .get(item as usize)
        .map_or(0, |r| r.param);
    let mut nm = NmListView {
        hdr: NmHdr {
            hwnd_from: 0,
            id_from: 0,
            code: 0,
        },
        item,
        sub_item: 0,
        new_state: new,
        old_state: old,
        changed: LVIF_STATE,
        pt: [0, 0],
        param,
    };
    notify_struct(hwnd, -101, &mut nm); // LVN_ITEMCHANGED
}

/// Change l'état (sélection, focus) d'une ligne ou de toutes (-1).
fn lv_set_state(hwnd: usize, item: i32, state: u32, mask: u32) {
    let changes: Vec<(i32, u32, u32)> = with_common(hwnd, |s| {
        let mut out = Vec::new();
        let n = s.rows.len() as i32;
        for i in 0..n {
            if item >= 0 && i != item {
                continue;
            }
            let row = &mut s.rows[i as usize];
            let old = row.state;
            row.state = (old & !mask) | (state & mask);
            if row.state != old {
                out.push((i, old, row.state));
            }
            if state & mask & LVIS_FOCUSED != 0 {
                s.lv_focus = i;
            }
        }
        out
    });
    for (i, old, new) in changes {
        lv_notify_change(hwnd, i, old, new);
    }
    invalidate(hwnd);
}

fn lv_select_only(hwnd: usize, item: i32) {
    let others: Vec<i32> = common_snapshot(hwnd)
        .rows
        .iter()
        .enumerate()
        .filter(|(i, r)| *i as i32 != item && r.state & (LVIS_SELECTED | LVIS_FOCUSED) != 0)
        .map(|(i, _)| i as i32)
        .collect();
    for i in others {
        lv_set_state(hwnd, i, 0, LVIS_SELECTED | LVIS_FOCUSED);
    }
    lv_set_state(
        hwnd,
        item,
        LVIS_SELECTED | LVIS_FOCUSED,
        LVIS_SELECTED | LVIS_FOCUSED,
    );
    lv_ensure_visible(hwnd, item);
}

fn lv_rows_visible(hwnd: usize) -> i32 {
    let Some(c) = snapshot(hwnd) else {
        return 1;
    };
    ((client(hwnd).height() - header_h(hwnd, &c) - 2) / lv_row_h(&c)).max(1)
}

fn lv_ensure_visible(hwnd: usize, item: i32) {
    let rows = lv_rows_visible(hwnd);
    with_common(hwnd, |s| {
        if item < s.lv_top {
            s.lv_top = item.max(0);
        } else if item >= s.lv_top + rows {
            s.lv_top = item - rows + 1;
        }
    });
}

unsafe fn lv_set_item(hwnd: usize, lp: isize, wide: bool, insert: bool) -> isize {
    if lp == 0 {
        return -1;
    }
    let it = std::ptr::read_unaligned(lp as *const LvItem);
    let text = if it.mask & LVIF_TEXT != 0 {
        read_text_ptr(it.text, wide)
    } else {
        None
    };
    let is_callback = it.mask & LVIF_TEXT != 0 && it.text == LPSTR_TEXTCALLBACK;
    let r = with_common(hwnd, |s| {
        if insert {
            let at = (it.item.max(0) as usize).min(s.rows.len());
            let mut row = LvRow::default();
            row.texts.push(text.clone().unwrap_or_default());
            if is_callback {
                row.callback = 1;
            }
            if it.mask & LVIF_IMAGE != 0 {
                row.image = it.image;
            }
            if it.mask & LVIF_PARAM != 0 {
                row.param = it.param;
            }
            if it.mask & LVIF_STATE != 0 {
                row.state = it.state & it.state_mask;
            }
            // Cases à cocher : une ligne sans image d'état est décochée (1).
            if s.lv_ex_style & LVS_EX_CHECKBOXES != 0 && row.state & LVIS_STATEIMAGEMASK == 0 {
                row.state |= 0x1000;
            }
            s.rows.insert(at, row);
            if s.lv_focus >= at as i32 {
                s.lv_focus += 1;
            }
            return at as isize;
        }
        let Some(row) = s
            .rows
            .get_mut(it.item.max(0) as usize)
            .filter(|_| it.item >= 0)
        else {
            return -1;
        };
        let k = it.sub_item.max(0) as usize;
        if is_callback {
            row.callback |= callback_bit(k);
        } else if let Some(t) = text.clone() {
            if row.texts.len() <= k {
                row.texts.resize(k + 1, String::new());
            }
            row.texts[k] = t;
            row.callback &= !callback_bit(k);
        }
        if it.mask & LVIF_PARAM != 0 && it.sub_item == 0 {
            row.param = it.param;
        }
        if it.mask & LVIF_IMAGE != 0 && it.sub_item == 0 {
            row.image = it.image;
        }
        1
    });
    if !insert && it.mask & LVIF_STATE != 0 && r >= 0 {
        lv_set_state(hwnd, it.item, it.state, it.state_mask);
    }
    invalidate(hwnd);
    r
}

unsafe fn lv_get_item(hwnd: usize, lp: isize, wide: bool, text_only: Option<usize>) -> isize {
    if lp == 0 {
        return 0;
    }
    let it = &mut *(lp as *mut LvItem);
    let s = common_snapshot(hwnd);
    let idx = text_only.unwrap_or(it.item.max(0) as usize);
    let Some(row) = s.rows.get(idx) else {
        return 0;
    };
    let wants_text = text_only.is_some() || it.mask & LVIF_TEXT != 0;
    let text = if wants_text {
        lv_cell_text(hwnd, idx, it.sub_item.max(0) as usize, row)
    } else {
        String::new()
    };
    if wants_text {
        write_text_ptr(it.text, it.text_max, &text, wide);
        if text_only.is_some() {
            return text.chars().count() as isize;
        }
    }
    if it.mask & LVIF_PARAM != 0 {
        it.param = row.param;
    }
    if it.mask & LVIF_IMAGE != 0 {
        it.image = row.image;
    }
    if it.mask & LVIF_STATE != 0 {
        it.state = row.state & it.state_mask;
    }
    1
}

/// Largeur d'une colonne ajustée à son en-tête et à ses textes : environ
/// 7 pixels par caractère plus les marges, 60 pixels au moins.
fn autosize_width(header: &str, texts: &[&str]) -> i32 {
    let chars = texts
        .iter()
        .map(|t| t.chars().count())
        .chain(std::iter::once(header.chars().count()))
        .max()
        .unwrap_or(0);
    (chars as i32 * 7 + 20).max(60)
}

unsafe fn lv_column(hwnd: usize, wp: usize, lp: isize, wide: bool, insert: bool) -> isize {
    if lp == 0 {
        return -1;
    }
    let col = std::ptr::read_unaligned(lp as *const LvColumn);
    let title = if col.mask & 0x4 != 0 {
        read_text_ptr(col.text, wide).unwrap_or_default()
    } else {
        String::new()
    };
    let width = if col.mask & 0x2 != 0 { col.cx } else { 100 };
    // cx négatif (LVSCW_AUTOSIZE -1, LVSCW_AUTOSIZE_USEHEADER -2) : largeur
    // ajustée, jamais négative. wxWidgets insère ainsi ses colonnes ; gardée
    // telle quelle, la largeur faisait chevaucher les en-têtes (#1055).
    let width = if width < 0 {
        autosize_width(&title, &[])
    } else {
        width
    };
    let r = with_common(hwnd, |s| {
        if insert {
            let at = wp.min(s.columns.len());
            s.columns.insert(at, (title.clone(), width));
            for row in s.rows.iter_mut() {
                if at > 0 && row.texts.len() >= at {
                    row.texts.insert(at, String::new());
                }
            }
            at as isize
        } else if let Some(c) = s.columns.get_mut(wp) {
            if col.mask & 0x4 != 0 {
                c.0 = title.clone();
            }
            if col.mask & 0x2 != 0 {
                c.1 = width;
            }
            1
        } else {
            0
        }
    });
    invalidate(hwnd);
    r
}

/// LVM_GETCOLUMN : 7-Zip relit largeur et ordre de chaque colonne à chaque
/// changement de dossier et lance une exception si l'appel échoue (#553).
unsafe fn lv_get_column(hwnd: usize, wp: usize, lp: isize, wide: bool) -> isize {
    if lp == 0 {
        return 0;
    }
    let Some((title, width)) = common_snapshot(hwnd).columns.get(wp).cloned() else {
        return 0;
    };
    let mut col = std::ptr::read_unaligned(lp as *const LvColumn);
    if col.mask & 0x1 != 0 {
        col.fmt = 0; // LVCFMT_LEFT
    }
    if col.mask & 0x2 != 0 {
        col.cx = width;
    }
    if col.mask & 0x4 != 0 && col.text != 0 {
        write_text_ptr(col.text, col.text_max, &title, wide);
    }
    if col.mask & 0x8 != 0 {
        col.sub_item = wp as i32;
    }
    std::ptr::write_unaligned(lp as *mut LvColumn, col);
    if col.mask & 0x20 != 0 {
        // LVCF_ORDER : iOrder après iImage (x64 : décalage 0x24).
        std::ptr::write_unaligned((lp as usize + 0x24) as *mut i32, wp as i32);
    }
    1
}

fn lv_hit(hwnd: usize, y: i32) -> i32 {
    let Some(c) = snapshot(hwnd) else {
        return -1;
    };
    let s = common_snapshot(hwnd);
    let y = y - header_h(hwnd, &c) - 2;
    if y < 0 {
        return -1;
    }
    let i = s.lv_top + y / lv_row_h(&c);
    if (i as usize) < s.rows.len() {
        i
    } else {
        -1
    }
}

/// Le bouton gauche, pressé en `pt` (coordonnées client), commence-t-il un
/// glisser ? (DragDetect, #1138)
fn begins_drag(hwnd: usize, pt: (i32, i32)) -> bool {
    let mut p = crate::dlls::gui::Point { x: pt.0, y: pt.1 };
    unsafe {
        user32::client_to_screen(hwnd, &mut p);
        user32::drag_detect_at(hwnd, p.x, p.y)
    }
}

/// LVN_BEGINDRAG : le parent lance le glisser-déposer (DoDragDrop de
/// wxWidgets, de l'Explorateur…), #1138.
fn lv_begin_drag(hwnd: usize, item: i32, pt: (i32, i32)) {
    let mut nm = NmListView {
        hdr: NmHdr {
            hwnd_from: 0,
            id_from: 0,
            code: 0,
        },
        item,
        sub_item: 0,
        new_state: 0,
        old_state: 0,
        changed: 0,
        pt: [pt.0, pt.1],
        param: 0,
    };
    notify_struct(hwnd, -109, &mut nm); // LVN_BEGINDRAG
}

const NM_RCLICK: i32 = -5;
const LVS_EX_CHECKBOXES: u32 = 0x4;
const LVIS_STATEIMAGEMASK: u32 = 0xF000;
/// Largeur de la case à cocher d'une ligne (LVS_EX_CHECKBOXES), marges comprises.
const LV_CHECK_W: i32 = 18;

/// Coche ou décoche la ligne (image d'état 2 ou 1) ; LVN_ITEMCHANGED suit.
fn lv_toggle_check(hwnd: usize, item: i32) {
    let Some(state) = common_snapshot(hwnd)
        .rows
        .get(item as usize)
        .map(|r| r.state)
    else {
        return;
    };
    let next = if state & LVIS_STATEIMAGEMASK == 0x2000 {
        0x1000
    } else {
        0x2000
    };
    lv_set_state(hwnd, item, next, LVIS_STATEIMAGEMASK);
}
const WM_RBUTTONDOWN: u32 = 0x0204;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_RBUTTONDBLCLK: u32 = 0x0206;
const WM_CONTEXTMENU: u32 = 0x007B;
const VK_F2: usize = 0x71;
const VK_F10: usize = 0x79;
const LVS_EDITLABELS: u32 = 0x0200;
const LVN_BEGINLABELEDITA: i32 = -105;
const LVN_ENDLABELEDITA: i32 = -106;
const LVN_BEGINLABELEDITW: i32 = -175;
const LVN_ENDLABELEDITW: i32 = -176;
/// Message interne : fin du renommage en place (wp = 1 pour valider).
const LV_END_EDIT: u32 = 0x10F0;

/// NMLVDISPINFO : NMHDR suivi d'un LVITEM complet.
#[repr(C)]
struct LvDispInfo {
    hdr: NmHdr,
    item: LvItem,
    // iIndent, iGroupId, cColumns, puColumns, piColFmt, iGroup
    tail: [u8; 48],
}

/// WM_CONTEXTMENU d'une liste, en coordonnées écran ; (-1, -1) au clavier.
fn lv_context_menu(hwnd: usize, pt: Option<(i32, i32)>) {
    let lp = match pt {
        Some((x, y)) => {
            let (ox, oy) = gui::content_origin(hwnd).unwrap_or((0, 0));
            ((((y + oy) as u16 as u32) << 16) | (x + ox) as u16 as u32) as i32 as isize
        }
        None => -1,
    };
    send(hwnd, WM_CONTEXTMENU, hwnd, lp);
}

/// LVN_BEGINLABELEDIT / LVN_ENDLABELEDIT. `text` est le nouveau libellé
/// (None : renommage annulé, pszText = NULL).
fn lv_label_notify(hwnd: usize, begin: bool, item: i32, text: Option<&str>) -> isize {
    let wide = snapshot(hwnd).is_none_or(|c| c.wide);
    let param = common_snapshot(hwnd)
        .rows
        .get(item.max(0) as usize)
        .map_or(0, |r| r.param);
    let mut wbuf: Vec<u16> = Vec::new();
    let mut abuf: Vec<u8> = Vec::new();
    let ptr = match text {
        Some(t) if wide => {
            wbuf = t.encode_utf16().chain([0]).collect();
            wbuf.as_mut_ptr() as usize
        }
        Some(t) => {
            abuf = crate::dlls::encode_ansi(t);
            abuf.push(0);
            abuf.as_mut_ptr() as usize
        }
        None => 0,
    };
    let mut nm = LvDispInfo {
        hdr: NmHdr {
            hwnd_from: 0,
            id_from: 0,
            code: 0,
        },
        item: LvItem {
            mask: LVIF_TEXT | 0x4, // LVIF_PARAM
            item,
            text: ptr,
            text_max: if wide { wbuf.len() } else { abuf.len() } as i32,
            param,
            ..Default::default()
        },
        tail: [0; 48],
    };
    let code = match (begin, wide) {
        (true, true) => LVN_BEGINLABELEDITW,
        (true, false) => LVN_BEGINLABELEDITA,
        (false, true) => LVN_ENDLABELEDITW,
        (false, false) => LVN_ENDLABELEDITA,
    };
    notify_struct(hwnd, code, &mut nm)
}

/// Champs de renommage en place : champ → (liste, procédure d'origine).
fn lv_edits() -> &'static Mutex<HashMap<usize, (usize, usize)>> {
    static M: OnceLock<Mutex<HashMap<usize, (usize, usize)>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// Procédure du champ de renommage : Entrée valide, Échap annule, la perte
/// du focus valide, comme dans l'Explorateur.
unsafe extern "win64" fn lv_edit_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> isize {
    let Some((lv, prev)) = lv_edits().lock().unwrap().get(&hwnd).copied() else {
        return gui::def_window_proc(hwnd, msg, wp, lp);
    };
    match msg {
        WM_KEYDOWN if wp == VK_RETURN || wp == VK_ESCAPE => {
            user32::post_message_w(lv, LV_END_EDIT, (wp == VK_RETURN) as usize, 0);
            return 0;
        }
        WM_CHAR if wp == 0x0D || wp == 0x1B => return 0,
        WM_KILLFOCUS => {
            user32::post_message_w(lv, LV_END_EDIT, 1, 0);
        }
        WM_GETDLGCODE => {
            return gui::call_wndproc(prev, hwnd, msg, wp, lp) | DLGC_WANTALLKEYS;
        }
        _ => {}
    }
    gui::call_wndproc(prev, hwnd, msg, wp, lp)
}

/// LVM_GETSUBITEMRECT : rectangle de la cellule (`item`, `rect.top`) en
/// coordonnées client ; `rect.top` = 0 désigne la ligne entière, comme
/// LVM_GETITEMRECT. Sert à poser un champ d'édition sur une cellule.
unsafe fn lv_subitem_rect(hwnd: usize, item: i32, rect: *mut [i32; 4]) -> bool {
    if rect.is_null() {
        return false;
    }
    let sub = (*rect)[1];
    if sub == 0 {
        return lv_item_rect(hwnd, item, rect);
    }
    let s = common_snapshot(hwnd);
    let Some(c) = snapshot(hwnd) else {
        return false;
    };
    if item < 0 || item as usize >= s.rows.len() || sub < 0 || sub as usize >= s.columns.len() {
        return false;
    }
    let rh = lv_row_h(&c);
    let top = header_h(hwnd, &c) + 2 + (item - s.lv_top) * rh;
    let left: i32 = s.columns[..sub as usize].iter().map(|c| c.1).sum();
    *rect = [left, top, left + s.columns[sub as usize].1, top + rh];
    true
}

/// LVM_GETITEMRECT : rectangle de la ligne `item` en coordonnées client.
/// `rect.left` donne la partie : LVIR_BOUNDS (0), LVIR_ICON (1),
/// LVIR_LABEL (2), LVIR_SELECTBOUNDS (3). 7-Zip y place le menu ouvert au
/// clavier (Maj+F10, touche Applications), #1139.
unsafe fn lv_item_rect(hwnd: usize, item: i32, rect: *mut [i32; 4]) -> bool {
    if rect.is_null() {
        return false;
    }
    let s = common_snapshot(hwnd);
    let Some(c) = snapshot(hwnd) else {
        return false;
    };
    if item < 0 || item as usize >= s.rows.len() {
        return false;
    }
    let part = (*rect)[0];
    let rh = lv_row_h(&c);
    let top = header_h(hwnd, &c) + 2 + (item - s.lv_top) * rh;
    let icon = if s.lv_images[1] != 0 { 20 } else { 0 };
    let total: i32 = if s.columns.is_empty() {
        client(hwnd).width()
    } else {
        s.columns.iter().map(|c| c.1).sum()
    };
    let first = s.columns.first().map_or(total, |c| c.1);
    let (left, right) = match part {
        1 => (2, 2 + icon),
        2 => (2 + icon, first),
        3 => (2, first),
        _ => (0, total),
    };
    *rect = [left, top, right, top + rh];
    true
}

/// LVM_EDITLABEL : ouvre le champ de renommage sur la ligne `item`.
unsafe fn lv_edit_label(hwnd: usize, item: i32) -> isize {
    lv_end_edit(hwnd, false);
    let s = common_snapshot(hwnd);
    let Some(row) = (item >= 0).then(|| s.rows.get(item as usize)).flatten() else {
        return 0;
    };
    let Some(c) = snapshot(hwnd) else {
        return 0;
    };
    let text = lv_cell_text(hwnd, item as usize, 0, row);
    user32::set_focus(hwnd);
    if lv_label_notify(hwnd, true, item, None) != 0 {
        return 0;
    }
    lv_ensure_visible(hwnd, item);
    let s = common_snapshot(hwnd);
    let rh = lv_row_h(&c);
    let y = header_h(hwnd, &c) + 2 + (item - s.lv_top) * rh;
    let icon = if s.lv_images[1] != 0 { 20 } else { 0 };
    let w = s
        .columns
        .first()
        .map_or(client(hwnd).width(), |c| c.1)
        .max(60);
    let class: Vec<u16> = "Edit".encode_utf16().chain([0]).collect();
    let title: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL
    let edit = with_charset(c.wide, || {
        user32::create_window_ex_w(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0x4000_0000 | 0x1000_0000 | WS_BORDER | 0x80,
            2 + icon,
            y,
            (w - icon - 2).max(40),
            rh,
            hwnd,
            0,
            0,
            std::ptr::null_mut(),
        )
    });
    if edit == 0 {
        return 0;
    }
    let font = send(hwnd, WM_GETFONT, 0, 0);
    if font != 0 {
        send(edit, WM_SETFONT, font as usize, 0);
    }
    let prev = user32::set_window_long_ptr_w(edit, -4, lv_edit_proc as *const () as usize as isize);
    lv_edits()
        .lock()
        .unwrap()
        .insert(edit, (hwnd, prev as usize));
    with_common(hwnd, |s| {
        s.lv_edit = edit;
        s.lv_edit_item = item;
    });
    user32::set_focus(edit);
    send(edit, 0x00B1, 0, -1); // EM_SETSEL : tout le nom
    edit as isize
}

/// Ferme le champ de renommage ; `commit` envoie le nouveau nom au parent,
/// qui l'accepte en répondant TRUE à LVN_ENDLABELEDIT.
unsafe fn lv_end_edit(hwnd: usize, commit: bool) {
    let (edit, item) = with_common(hwnd, |s| {
        let out = (s.lv_edit, s.lv_edit_item);
        s.lv_edit = 0;
        out
    });
    if edit == 0 {
        return;
    }
    let text = commit.then(|| {
        let mut buf = vec![0u16; 1024];
        let n = user32::send_message_w(edit, WM_GETTEXT, buf.len(), buf.as_mut_ptr() as isize);
        String::from_utf16_lossy(&buf[..(n.max(0) as usize).min(buf.len())])
    });
    lv_edits().lock().unwrap().remove(&edit);
    // Comme sous Windows, la liste reprend le focus du champ fermé.
    if gui::focused_window() == edit {
        user32::set_focus(hwnd);
    }
    user32::destroy_window(edit);
    let accepted = lv_label_notify(hwnd, false, item, text.as_deref()) != 0;
    if let (true, Some(t)) = (accepted, text) {
        with_common(hwnd, |s| {
            if let Some(row) = s.rows.get_mut(item as usize) {
                if row.callback & 1 == 0 {
                    match row.texts.first_mut() {
                        Some(first) => *first = t,
                        None => row.texts.push(t),
                    }
                }
            }
        });
    }
    invalidate(hwnd);
}

unsafe fn listview_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let r = match msg {
        0x1004 => common_snapshot(hwnd).rows.len() as isize, // LVM_GETITEMCOUNT
        0x1007 | 0x104D => lv_set_item(hwnd, lp, msg == 0x104D, true), // INSERTITEM
        0x1006 | 0x104C => lv_set_item(hwnd, lp, msg == 0x104C, false), // SETITEM
        0x102E | 0x1074 => {
            // SETITEMTEXT : wp = ligne
            if lp != 0 {
                let mut it = std::ptr::read_unaligned(lp as *const LvItem);
                it.item = wp as i32;
                it.mask = LVIF_TEXT;
                lv_set_item(hwnd, &it as *const LvItem as isize, msg == 0x1074, false)
            } else {
                0
            }
        }
        0x1005 | 0x104B => lv_get_item(hwnd, lp, msg == 0x104B, None), // GETITEM
        0x102D | 0x1073 => lv_get_item(hwnd, lp, msg == 0x1073, Some(wp)), // GETITEMTEXT
        0x1008 => {
            // DELETEITEM
            let ok = with_common(hwnd, |s| {
                if wp < s.rows.len() {
                    s.rows.remove(wp);
                    true
                } else {
                    false
                }
            });
            invalidate(hwnd);
            ok as isize
        }
        0x1009 => {
            with_common(hwnd, |s| {
                s.rows.clear();
                s.lv_top = 0;
                s.lv_focus = -1;
            });
            invalidate(hwnd);
            1
        }
        0x101B | 0x1061 => lv_column(hwnd, wp, lp, msg == 0x1061, true), // INSERTCOLUMN
        0x101A | 0x1060 => lv_column(hwnd, wp, lp, msg == 0x1060, false), // SETCOLUMN
        0x1019 | 0x105F => lv_get_column(hwnd, wp, lp, msg == 0x105F),   // GETCOLUMN
        0x101C => {
            with_common(hwnd, |s| {
                if wp < s.columns.len() {
                    s.columns.remove(wp);
                    for row in s.rows.iter_mut() {
                        if wp < row.texts.len() {
                            row.texts.remove(wp);
                        }
                    }
                }
            });
            invalidate(hwnd);
            1
        }
        0x101D => common_snapshot(hwnd)
            .columns
            .get(wp)
            .map_or(0, |c| c.1 as isize), // GETCOLUMNWIDTH
        0x101E => {
            // SETCOLUMNWIDTH (-1 : contenu, -2 : contenu et en-tête). La
            // macro ListView_SetColumnWidth passe MAKELPARAM(cx, 0) : -2 arrive
            // donc en 0xFFFE et se lit sur le mot bas signé (#1055).
            let cx = lp as u16 as i16 as i32;
            with_common(hwnd, |s| {
                let w = if cx < 0 {
                    let texts: Vec<&str> = s
                        .rows
                        .iter()
                        .filter_map(|r| r.texts.get(wp).map(String::as_str))
                        .collect();
                    let header = if cx == -2 {
                        s.columns.get(wp).map_or("", |c| c.0.as_str())
                    } else {
                        ""
                    };
                    autosize_width(header, &texts)
                } else {
                    cx
                };
                if let Some(c) = s.columns.get_mut(wp) {
                    c.1 = w;
                }
            });
            invalidate(hwnd);
            1
        }
        0x100E => lv_item_rect(hwnd, wp as i32, lp as *mut [i32; 4]) as isize, // GETITEMRECT
        0x1038 => lv_subitem_rect(hwnd, wp as i32, lp as *mut [i32; 4]) as isize, // GETSUBITEMRECT
        0x100C => {
            // GETNEXTITEM : wp = départ (-1), lp = LVNI_*
            let s = common_snapshot(hwnd);
            let start = wp as isize as i32;
            let flags = lp as u32;
            let mut found = -1;
            for (i, row) in s.rows.iter().enumerate() {
                if (i as i32) <= start {
                    continue;
                }
                let ok = (flags & 0x2 == 0 || row.state & LVIS_SELECTED != 0)
                    && (flags & 0x1 == 0 || row.state & LVIS_FOCUSED != 0);
                if ok {
                    found = i as i32;
                    break;
                }
            }
            found as isize
        }
        0x102B => {
            // SETITEMSTATE
            if lp != 0 {
                let it = std::ptr::read_unaligned(lp as *const LvItem);
                lv_set_state(hwnd, wp as isize as i32, it.state, it.state_mask);
            }
            1
        }
        0x102C => common_snapshot(hwnd)
            .rows
            .get(wp)
            .map_or(0, |r| (r.state & lp as u32) as isize), // GETITEMSTATE
        0x1032 => common_snapshot(hwnd)
            .rows
            .iter()
            .filter(|r| r.state & LVIS_SELECTED != 0)
            .count() as isize, // GETSELECTEDCOUNT
        0x1013 => {
            lv_ensure_visible(hwnd, wp as i32);
            invalidate(hwnd);
            1
        }
        0x1012 | 0x1039 => {
            // HITTEST / SUBITEMHITTEST : LVHITTESTINFO { POINT, flags, iItem, iSubItem }
            if lp == 0 {
                return Some(-1);
            }
            let y = *((lp as *const i32).add(1));
            let i = lv_hit(hwnd, y);
            *((lp as *mut u32).add(2)) = if i >= 0 { 0x6 } else { 1 };
            *((lp as *mut i32).add(3)) = i;
            if msg == 0x1039 {
                // Colonne sous le point (#868) : -1 à droite de la dernière.
                let x = *(lp as *const i32);
                let s = common_snapshot(hwnd);
                let mut sub = if s.columns.is_empty() { 0 } else { -1 };
                let mut left = 0;
                for (k, c) in s.columns.iter().enumerate() {
                    if x >= left && x < left + c.1 {
                        sub = k as i32;
                        break;
                    }
                    left += c.1;
                }
                *((lp as *mut i32).add(4)) = sub;
            }
            i as isize
        }
        0x1030 | 0x1051 => {
            // SORTITEMS / SORTITEMSEX : comparaison du programme
            let cmp_fn = lp as usize;
            if cmp_fn != 0 {
                let cmp: unsafe extern "win64" fn(isize, isize, isize) -> i32 =
                    std::mem::transmute(cmp_fn);
                let mut rows = common_snapshot(hwnd).rows;
                let ex = msg == 0x1051;
                let idx: Vec<usize> = (0..rows.len()).collect();
                let mut order = idx.clone();
                order.sort_by(|&a, &b| {
                    let (x, y) = if ex {
                        (a as isize, b as isize)
                    } else {
                        (rows[a].param, rows[b].param)
                    };
                    cmp(x, y, wp as isize).cmp(&0)
                });
                rows = order.into_iter().map(|i| rows[i].clone()).collect();
                with_common(hwnd, |s| s.rows = rows);
                invalidate(hwnd);
            }
            1
        }
        0x1053 | 0x100D => {
            // FINDITEMW/A : LVFINDINFO { flags, psz, lParam… }
            if lp == 0 {
                return Some(-1);
            }
            let flags = *(lp as *const u32);
            let text_ptr = *((lp as *const usize).add(1));
            let param = *((lp as *const isize).add(2));
            // psz n'est lu qu'avec LVFI_STRING, LVFI_SUBSTRING ou
            // LVFI_PARTIAL : avec LVFI_PARAM seul, il ne vaut rien (WinSCP
            // x86 y laissait 1, #1325).
            let needle = if flags & 0xE != 0 {
                read_text_ptr(text_ptr, msg == 0x1053)
                    .unwrap_or_default()
                    .to_lowercase()
            } else {
                String::new()
            };
            let s = common_snapshot(hwnd);
            s.rows
                .iter()
                .enumerate()
                .skip((wp as isize + 1).max(0) as usize)
                .find(|(_, r)| {
                    if flags & 0x1 != 0 {
                        r.param == param
                    } else {
                        let t = r
                            .texts
                            .first()
                            .map(|t| t.to_lowercase())
                            .unwrap_or_default();
                        if flags & 0xA != 0 {
                            t.starts_with(&needle)
                        } else {
                            t == needle
                        }
                    }
                })
                .map_or(-1, |(i, _)| i as isize)
        }
        0x102F => {
            // SETITEMCOUNT : nombre de lignes d'une liste virtuelle, simple
            // réservation sinon.
            if style(hwnd) & LVS_OWNERDATA != 0 {
                let n = wp.min(LV_VIRTUAL_MAX);
                with_common(hwnd, |s| {
                    s.rows.resize_with(n, || LvRow {
                        callback: u64::MAX,
                        image: I_IMAGECALLBACK,
                        ..Default::default()
                    });
                    let max_top = (n as i32 - 1).max(0);
                    s.lv_top = s.lv_top.clamp(0, max_top);
                    if s.lv_focus >= n as i32 {
                        s.lv_focus = -1;
                    }
                });
                invalidate(hwnd);
            }
            1
        }
        0x1003 => {
            // SETIMAGELIST : wp = LVSIL_NORMAL (0), LVSIL_SMALL (1)
            let k = (wp == 1) as usize;
            if wp > 1 {
                return Some(0);
            }
            let old = with_common(hwnd, |s| {
                std::mem::replace(&mut s.lv_images[k], lp as usize)
            });
            invalidate(hwnd);
            old as isize
        }
        0x1002 => {
            if wp > 1 {
                return Some(0);
            }
            common_snapshot(hwnd).lv_images[(wp == 1) as usize] as isize
        }
        0x1036 => {
            // SETEXTENDEDLISTVIEWSTYLE : wp = masque (0 : tous), lp = style.
            let mask = if wp == 0 { u32::MAX } else { wp as u32 };
            let old = with_common(hwnd, |s| {
                let old = s.lv_ex_style;
                s.lv_ex_style = (old & !mask) | (lp as u32 & mask);
                // Cases activées : chaque ligne devient décochée (#1153).
                if s.lv_ex_style & LVS_EX_CHECKBOXES != 0 && old & LVS_EX_CHECKBOXES == 0 {
                    for row in s.rows.iter_mut() {
                        if row.state & LVIS_STATEIMAGEMASK == 0 {
                            row.state |= 0x1000;
                        }
                    }
                }
                old
            });
            invalidate(hwnd);
            old as isize
        }
        0x1037 => common_snapshot(hwnd).lv_ex_style as isize, // GETEXTENDEDLISTVIEWSTYLE
        0x1001 | 0x1024 | 0x1026 | 0x1015 => 0,
        0x101F => 0, // GETHEADER : pas de contrôle séparé
        0x1027 => common_snapshot(hwnd).lv_top as isize, // GETTOPINDEX
        0x1028 => lv_rows_visible(hwnd) as isize, // GETCOUNTPERPAGE
        WM_GETDLGCODE => DLGC_WANTARROWS | DLGC_WANTCHARS,
        0x1076 | 0x1017 => lv_edit_label(hwnd, wp as i32), // EDITLABEL W/A
        0x1018 => common_snapshot(hwnd).lv_edit as isize,  // GETEDITCONTROL
        0x10B3 => {
            // CANCELEDITLABEL
            lv_end_edit(hwnd, false);
            1
        }
        LV_END_EDIT => {
            lv_end_edit(hwnd, wp != 0);
            0
        }
        // Clic droit : la ligne visée est sélectionnée (la sélection est
        // gardée si elle en fait partie), NM_RCLICK part au parent puis,
        // s'il ne l'a pas traité, WM_CONTEXTMENU ouvre le menu (#1139).
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => {
            user32::set_focus(hwnd);
            let pt = point(lp);
            let c = snapshot(hwnd)?;
            if pt.1 >= header_h(hwnd, &c) {
                let i = lv_hit(hwnd, pt.1);
                if i >= 0 {
                    let state = common_snapshot(hwnd).rows[i as usize].state;
                    if state & LVIS_SELECTED == 0 {
                        lv_select_only(hwnd, i);
                    } else {
                        lv_set_state(hwnd, i, LVIS_FOCUSED, LVIS_FOCUSED);
                    }
                } else if !ctrl_down() {
                    lv_set_state(hwnd, -1, 0, LVIS_SELECTED);
                }
                if lv_notify_item(hwnd, NM_RCLICK, i, pt) != 0 {
                    return Some(0);
                }
            }
            lv_context_menu(hwnd, Some(pt));
            0
        }
        // Le menu est déjà demandé à l'appui : pas de second WM_CONTEXTMENU.
        WM_RBUTTONUP => 0,
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            user32::set_focus(hwnd);
            let (_, y) = point(lp);
            let i = lv_hit(hwnd, y);
            let c = snapshot(hwnd)?;
            if y < header_h(hwnd, &c) {
                // Clic sur un en-tête : LVN_COLUMNCLICK
                let (x, _) = point(lp);
                let s = common_snapshot(hwnd);
                let mut acc = 0;
                let mut col = 0;
                for (k, (_, w)) in s.columns.iter().enumerate() {
                    acc += w;
                    if x < acc {
                        col = k;
                        break;
                    }
                }
                let mut nm = NmListView {
                    hdr: NmHdr {
                        hwnd_from: 0,
                        id_from: 0,
                        code: 0,
                    },
                    item: -1,
                    sub_item: col as i32,
                    new_state: 0,
                    old_state: 0,
                    changed: 0,
                    pt: [0, 0],
                    param: 0,
                };
                notify_struct(hwnd, -108, &mut nm);
                return Some(0);
            }
            let pt = point(lp);
            // Clic sur la case à cocher de la ligne : elle bascule, puis la
            // ligne est sélectionnée comme par un clic ordinaire (#1153).
            if msg == WM_LBUTTONDOWN
                && i >= 0
                && common_snapshot(hwnd).lv_ex_style & LVS_EX_CHECKBOXES != 0
                && (2..8 + LV_CHECK_W).contains(&pt.0)
            {
                lv_toggle_check(hwnd, i);
            }
            // Glisser depuis un élément déjà sélectionné : la sélection
            // multiple est gardée, comme sous Windows (#1138).
            let selected =
                i >= 0 && common_snapshot(hwnd).rows[i as usize].state & LVIS_SELECTED != 0;
            if msg == WM_LBUTTONDOWN && selected && !ctrl_down() && begins_drag(hwnd, pt) {
                lv_begin_drag(hwnd, i, pt);
                return Some(0);
            }
            if i >= 0 {
                let multi = style(hwnd) & LVS_SINGLESEL == 0 && ctrl_down();
                if multi {
                    let sel = common_snapshot(hwnd).rows[i as usize].state & LVIS_SELECTED;
                    lv_set_state(
                        hwnd,
                        i,
                        sel ^ LVIS_SELECTED | LVIS_FOCUSED,
                        LVIS_SELECTED | LVIS_FOCUSED,
                    );
                } else {
                    lv_select_only(hwnd, i);
                }
            } else {
                lv_set_state(hwnd, -1, 0, LVIS_SELECTED);
            }
            if msg == WM_LBUTTONDOWN && i >= 0 && !selected && begins_drag(hwnd, pt) {
                lv_begin_drag(hwnd, i, pt);
                return Some(0);
            }
            lv_notify_item(
                hwnd,
                if msg == WM_LBUTTONDBLCLK {
                    NM_DBLCLK
                } else {
                    NM_CLICK
                },
                i,
                pt,
            );
            if msg == WM_LBUTTONDBLCLK && i >= 0 {
                lv_notify_item(hwnd, -114, i, pt); // LVN_ITEMACTIVATE
            }
            0
        }
        WM_KEYDOWN => {
            // LVN_KEYDOWN d'abord : 7-Zip y traite Entrée et Retour arrière.
            let mut kd = NmLvKeyDown {
                hdr: NmHdr {
                    hwnd_from: 0,
                    id_from: 0,
                    code: 0,
                },
                vkey: wp as u16,
                flags: 0,
            };
            notify_struct(hwnd, -155, &mut kd);
            let s = common_snapshot(hwnd);
            // Maj+F10 : menu contextuel ; F2 : renommage en place (#1139).
            if wp == VK_F10 && shift_down() {
                lv_context_menu(hwnd, None);
                return Some(0);
            }
            // Espace : coche ou décoche la ligne courante (#1153).
            if wp == VK_SPACE && s.lv_ex_style & LVS_EX_CHECKBOXES != 0 && s.lv_focus >= 0 {
                lv_toggle_check(hwnd, s.lv_focus);
                return Some(0);
            }
            if wp == VK_F2 && style(hwnd) & LVS_EDITLABELS != 0 && s.lv_focus >= 0 {
                lv_edit_label(hwnd, s.lv_focus);
                return Some(0);
            }
            let n = s.rows.len() as i32;
            if n == 0 {
                return Some(0);
            }
            let cur = s.lv_focus.max(0);
            let rows = lv_rows_visible(hwnd);
            let target = match wp {
                VK_UP => Some(cur - 1),
                VK_DOWN => Some(if s.lv_focus < 0 { 0 } else { cur + 1 }),
                VK_HOME => Some(0),
                VK_END => Some(n - 1),
                VK_PRIOR => Some(cur - rows + 1),
                VK_NEXT => Some(cur + rows - 1),
                VK_RETURN => {
                    if notify_simple(hwnd, NM_RETURN) == 0 && s.lv_focus >= 0 {
                        lv_notify_item(hwnd, -114, s.lv_focus, (0, 0));
                    }
                    None
                }
                _ => None,
            };
            if let Some(t) = target {
                lv_select_only(hwnd, t.clamp(0, n - 1));
            }
            0
        }
        WM_MOUSEWHEEL => {
            let delta = (wp >> 16) as u16 as i16 as i32;
            let rows = lv_rows_visible(hwnd);
            with_common(hwnd, |s| {
                let n = s.rows.len() as i32;
                s.lv_top = (s.lv_top - delta / 120 * 3).clamp(0, (n - rows).max(0));
            });
            invalidate(hwnd);
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            with_ctl(hwnd, |c| c.focused = msg == WM_SETFOCUS);
            invalidate(hwnd);
            notify_simple(
                hwnd,
                if msg == WM_SETFOCUS {
                    NM_SETFOCUS
                } else {
                    NM_KILLFOCUS
                },
            );
            0
        }
        _ => return None,
    };
    Some(r)
}

// =====================================================================
// SysTabControl32
// =====================================================================

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TcItem {
    mask: u32,
    state: u32,
    state_mask: u32,
    text: usize,
    text_max: i32,
    image: i32,
    param: isize,
}

fn tab_h(hwnd: usize, c: &Ctl) -> i32 {
    let (_, h) = common_snapshot(hwnd).tab_size;
    if h > 0 {
        h
    } else {
        line_height(font_of(c)) + 14
    }
}

const TCS_FIXEDWIDTH: u32 = 0x400;
const TCS_OWNERDRAWFIXED: u32 = 0x2000;

/// Rectangles des onglets (une seule rangée).
fn tab_rects(hwnd: usize, c: &Ctl) -> Vec<Rect> {
    let s = common_snapshot(hwnd);
    let h = tab_h(hwnd, c);
    let fixed = style(hwnd) & TCS_FIXEDWIDTH != 0 && s.tab_size.0 > 0;
    let mut x = 2;
    s.tabs
        .iter()
        .map(|(t, _)| {
            let w = if fixed {
                s.tab_size.0
            } else {
                // Comme Windows : marge de chaque côté, et place de l'icône
                // quand une liste d'images est posée (Notepad++ y dessine
                // ses boutons épingler et fermer).
                let pad = if s.tab_pad > 0 { s.tab_pad } else { 12 };
                let icon = if s.tab_images != 0 { 16 + pad / 2 } else { 0 };
                (measure(font_of(c), t).0 + pad * 2 + icon).max(s.tab_min)
            };
            let r = Rect::from_size(x, 0, w, h);
            x += w + 2;
            r
        })
        .collect()
}

fn paint_tabs(hwnd: usize, p: &Painter, r: Rect) {
    let Some(c) = snapshot(hwnd) else {
        return;
    };
    background(hwnd, p.hdc, WM_CTLCOLORSTATIC, face_color(), p, r);
    let s = common_snapshot(hwnd);
    let h = tab_h(hwnd, &c);
    let owner_draw = style(hwnd) & TCS_OWNERDRAWFIXED != 0;
    let body = Rect {
        top: r.top + h,
        ..r
    };
    p.shape(body, FIELD, CONTROL_BORDER, 4, false);
    for (i, tr) in tab_rects(hwnd, &c).into_iter().enumerate() {
        let selected = i as i32 == s.tab_sel;
        if selected {
            p.shape(
                Rect {
                    bottom: tr.bottom + 4,
                    ..tr
                },
                FIELD,
                CONTROL_BORDER,
                4,
                false,
            );
            p.fill(
                Rect::from_size(tr.left + 1, tr.bottom - 1, tr.width() - 2, 4),
                FIELD,
            );
            p.line(tr.left + 8, tr.top + 2, tr.right - 8, tr.top + 2, ACCENT, 2);
        }
        if owner_draw {
            // TCS_OWNERDRAWFIXED : le parent dessine l'onglet (ODT_TAB).
            super::draw_item(hwnd, p.hdc, 101, i as i32, selected as u32, tr, s.tabs[i].1);
            continue;
        }
        let color = if enabled(hwnd) { TEXT } else { TEXT_DISABLED };
        p.text(tr, &s.tabs[i].0, color, 1);
    }
}

fn tab_select(hwnd: usize, i: i32, from_user: bool) -> isize {
    let old = common_snapshot(hwnd).tab_sel;
    let n = common_snapshot(hwnd).tabs.len() as i32;
    if i < 0 || i >= n {
        return -1;
    }
    if i == old {
        return old as isize;
    }
    if from_user && notify_simple(hwnd, -552) != 0 {
        return old as isize; // TCN_SELCHANGING refusé
    }
    with_common(hwnd, |s| s.tab_sel = i);
    invalidate(hwnd);
    if from_user {
        notify_simple(hwnd, -551); // TCN_SELCHANGE
    }
    old as isize
}

unsafe fn tab_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let r = match msg {
        0x1307 | 0x133E => {
            // TCM_INSERTITEMA/W
            if lp == 0 {
                return Some(-1);
            }
            let it = std::ptr::read_unaligned(lp as *const TcItem);
            let text = if it.mask & 0x1 != 0 {
                read_text_ptr(it.text, msg == 0x133E).unwrap_or_default()
            } else {
                String::new()
            };
            let at = with_common(hwnd, |s| {
                let at = wp.min(s.tabs.len());
                s.tabs
                    .insert(at, (text, if it.mask & 0x8 != 0 { it.param } else { 0 }));
                if s.tab_sel < 0 {
                    s.tab_sel = 0;
                } else if s.tab_sel >= at as i32 && s.tabs.len() > 1 {
                    s.tab_sel += 1;
                }
                at as isize
            });
            invalidate(hwnd);
            at
        }
        0x1306 | 0x133D => {
            // TCM_SETITEMA/W
            if lp == 0 {
                return Some(0);
            }
            let it = std::ptr::read_unaligned(lp as *const TcItem);
            // pszText n'est lu qu'avec TCIF_TEXT : sinon le champ peut être
            // non initialisé (la VCL de Delphi ne remplit que mask et
            // lParam pour ranger l'objet d'un onglet, #1129).
            let text = if it.mask & 0x1 != 0 {
                read_text_ptr(it.text, msg == 0x133D)
            } else {
                None
            };
            let ok = with_common(hwnd, |s| match s.tabs.get_mut(wp) {
                Some(t) => {
                    if it.mask & 0x1 != 0 {
                        if let Some(x) = text {
                            t.0 = x;
                        }
                    }
                    if it.mask & 0x8 != 0 {
                        t.1 = it.param;
                    }
                    1
                }
                None => 0,
            });
            invalidate(hwnd);
            ok
        }
        0x1305 | 0x133C => {
            // TCM_GETITEMA/W
            if lp == 0 {
                return Some(0);
            }
            let it = &mut *(lp as *mut TcItem);
            match common_snapshot(hwnd).tabs.get(wp) {
                Some((t, param)) => {
                    if it.mask & 0x1 != 0 {
                        write_text_ptr(it.text, it.text_max, t, msg == 0x133C);
                    }
                    if it.mask & 0x8 != 0 {
                        it.param = *param;
                    }
                    1
                }
                None => 0,
            }
        }
        0x1304 => common_snapshot(hwnd).tabs.len() as isize, // GETITEMCOUNT
        // TCM_GETROWCOUNT : une seule rangée d'onglets (Notepad++ en déduit
        // la hauteur de la bande d'onglets au-dessus de l'éditeur).
        0x132C => 1,
        0x1308 => {
            let ok = with_common(hwnd, |s| {
                if wp < s.tabs.len() {
                    s.tabs.remove(wp);
                    s.tab_sel = s.tab_sel.min(s.tabs.len() as i32 - 1);
                    1
                } else {
                    0
                }
            });
            invalidate(hwnd);
            ok
        }
        0x1309 => {
            with_common(hwnd, |s| {
                s.tabs.clear();
                s.tab_sel = -1;
            });
            invalidate(hwnd);
            1
        }
        0x130B => common_snapshot(hwnd).tab_sel as isize, // GETCURSEL
        0x130C => tab_select(hwnd, wp as i32, false),     // SETCURSEL
        0x130A => {
            // GETITEMRECT
            let c = snapshot(hwnd)?;
            match tab_rects(hwnd, &c).get(wp) {
                Some(r) if lp != 0 => {
                    *(lp as *mut Rect) = *r;
                    1
                }
                _ => 0,
            }
        }
        0x1328 => {
            // TCM_ADJUSTRECT : wp TRUE = zone d'affichage → fenêtre
            if lp != 0 {
                let c = snapshot(hwnd)?;
                let h = tab_h(hwnd, &c);
                let r = &mut *(lp as *mut Rect);
                if wp != 0 {
                    r.top -= h + 2;
                    r.left -= 2;
                    r.right += 2;
                    r.bottom += 2;
                } else {
                    r.top += h + 2;
                    r.left += 2;
                    r.right -= 2;
                    r.bottom -= 2;
                }
            }
            0
        }
        0x1329 => {
            // TCM_SETITEMSIZE : lParam = largeur | hauteur << 16 ; renvoie
            // l'ancienne taille.
            let (w, h) = ((lp & 0xFFFF) as i32, ((lp >> 16) & 0xFFFF) as i32);
            let old = with_common(hwnd, |s| std::mem::replace(&mut s.tab_size, (w, h)));
            invalidate(hwnd);
            ((old.1 as isize & 0xFFFF) << 16) | (old.0 as isize & 0xFFFF)
        }
        0x1303 => {
            // TCM_SETIMAGELIST : renvoie la liste précédente.
            let old = with_common(hwnd, |s| std::mem::replace(&mut s.tab_images, lp as usize));
            invalidate(hwnd);
            old as isize
        }
        0x1302 => common_snapshot(hwnd).tab_images as isize, // TCM_GETIMAGELIST
        0x132B => {
            // TCM_SETPADDING : marge horizontale autour de l'icône et du texte.
            with_common(hwnd, |s| s.tab_pad = (lp & 0xFFFF) as i32);
            invalidate(hwnd);
            0
        }
        0x1331 => {
            // TCM_SETMINTABWIDTH : renvoie l'ancienne largeur minimale.
            let old = with_common(hwnd, |s| std::mem::replace(&mut s.tab_min, lp as i32));
            invalidate(hwnd);
            old as isize
        }
        WM_GETDLGCODE => DLGC_WANTARROWS,
        WM_LBUTTONDOWN => {
            let c = snapshot(hwnd)?;
            let (x, y) = point(lp);
            if let Some(i) = tab_rects(hwnd, &c)
                .iter()
                .position(|r| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            {
                user32::set_focus(hwnd);
                tab_select(hwnd, i as i32, true);
            }
            notify_simple(hwnd, NM_CLICK);
            0
        }
        WM_KEYDOWN => {
            let s = common_snapshot(hwnd);
            match wp {
                VK_LEFT => {
                    tab_select(hwnd, s.tab_sel - 1, true);
                }
                VK_RIGHT => {
                    tab_select(hwnd, s.tab_sel + 1, true);
                }
                _ => {}
            }
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            with_ctl(hwnd, |c| c.focused = msg == WM_SETFOCUS);
            invalidate(hwnd);
            0
        }
        _ => return None,
    };
    Some(r)
}

// =====================================================================
// msctls_statusbar32
// =====================================================================

const STATUS_H: i32 = 26;

/// Une barre d'état se place seule en bas de la zone client de son parent.
fn place_status_bar(hwnd: usize) {
    let par = parent(hwnd);
    let Some(pr) = gui::window_client_rect(par) else {
        return;
    };
    if style(hwnd) & 0x1 != 0 {
        return; // CCS_TOP : laissé à sa place
    }
    unsafe {
        user32::set_window_pos(
            hwnd,
            0,
            0,
            pr.height() - STATUS_H,
            pr.width(),
            STATUS_H,
            0x14,
        );
    }
}

fn paint_status(hwnd: usize, p: &Painter, r: Rect) {
    p.fill(r, 0x00F3_F3F3);
    p.line(r.left, r.top, r.right, r.top, CONTROL_BORDER, 1);
    let s = common_snapshot(hwnd);
    let color = TEXT;
    if s.simple || s.parts.is_empty() {
        let text = if s.simple {
            s.part_text.get(255).cloned().unwrap_or_default()
        } else {
            s.part_text.first().cloned().unwrap_or_else(|| title(hwnd))
        };
        p.text(
            Rect {
                left: r.left + 10,
                ..r
            },
            &text,
            color,
            0,
        );
        return;
    }
    let mut x = r.left;
    for (i, &edge) in s.parts.iter().enumerate() {
        let right = if edge < 0 { r.right } else { edge.min(r.right) };
        if let Some(Some(data)) = s.part_owner.get(i) {
            let part = Rect {
                left: x,
                right,
                ..r
            };
            super::draw_item(hwnd, p.hdc, 0, i as i32, 0, part, *data);
            if edge >= 0 && right < r.right {
                p.line(right, r.top + 6, right, r.bottom - 6, CONTROL_BORDER, 1);
            }
            x = right;
            continue;
        }
        let text = s.part_text.get(i).cloned().unwrap_or_default();
        p.text(
            Rect {
                left: x + 10,
                right: right - 4,
                ..r
            },
            &text,
            color,
            0,
        );
        if edge >= 0 && right < r.right {
            p.line(right, r.top + 6, right, r.bottom - 6, CONTROL_BORDER, 1);
        }
        x = right;
    }
}

unsafe fn status_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let r = match msg {
        0x0401 | 0x040B => {
            // SB_SETTEXTA/W : wp bas = partie (255 = mode simple)
            let part = wp & 0xFF;
            // SBT_OWNERDRAW : lParam est une valeur pour le parent, pas un texte.
            let owner = (wp & 0x1000 != 0).then_some(lp);
            let text = if owner.is_some() {
                String::new()
            } else {
                read_text_ptr(lp as usize, msg == 0x040B).unwrap_or_default()
            };
            with_common(hwnd, |s| {
                if s.part_text.len() <= part {
                    s.part_text.resize(part + 1, String::new());
                }
                if s.part_owner.len() <= part {
                    s.part_owner.resize(part + 1, None);
                }
                s.part_text[part] = text;
                s.part_owner[part] = owner;
            });
            invalidate(hwnd);
            1
        }
        0x0402 | 0x040D => {
            // SB_GETTEXTA/W
            let s = common_snapshot(hwnd);
            let text = s.part_text.get(wp & 0xFF).cloned().unwrap_or_default();
            if lp != 0 {
                write_text_ptr(lp as usize, i32::MAX / 4, &text, msg == 0x040D);
            }
            text.chars().count() as isize
        }
        0x0403 | 0x040C => {
            // SB_GETTEXTLENGTH
            let s = common_snapshot(hwnd);
            s.part_text
                .get(wp & 0xFF)
                .map_or(0, |t| t.chars().count() as isize)
        }
        0x0404 => {
            // SB_SETPARTS
            let n = wp.min(256);
            let edges: Vec<i32> = (0..n).map(|i| *(lp as *const i32).add(i)).collect();
            with_common(hwnd, |s| s.parts = edges);
            invalidate(hwnd);
            1
        }
        0x0406 => {
            // SB_GETPARTS
            let s = common_snapshot(hwnd);
            if lp != 0 {
                for (i, &e) in s.parts.iter().take(wp).enumerate() {
                    *(lp as *mut i32).add(i) = e;
                }
            }
            s.parts.len() as isize
        }
        0x0409 => {
            with_common(hwnd, |s| s.simple = wp != 0);
            invalidate(hwnd);
            0
        }
        0x040A => {
            // SB_GETRECT
            let s = common_snapshot(hwnd);
            let r = client(hwnd);
            if lp != 0 {
                let left = if wp == 0 {
                    0
                } else {
                    s.parts.get(wp - 1).copied().unwrap_or(0)
                };
                let right = s
                    .parts
                    .get(wp)
                    .copied()
                    .filter(|&e| e >= 0)
                    .unwrap_or(r.right);
                *(lp as *mut Rect) = Rect { left, right, ..r };
            }
            1
        }
        0x0407 => {
            // SB_GETBORDERS : bordure horizontale, verticale, écart entre
            // parties. wxWidgets en tire la hauteur de la barre d'état : sans
            // réponse, il lisait des entiers non initialisés et donnait à la
            // barre 130 000 pixels de haut, ne laissant rien au reste de la
            // fenêtre (Audacity, #1053).
            if lp != 0 {
                let out = lp as *mut i32;
                *out = 0;
                *out.add(1) = 2;
                *out.add(2) = 2;
            }
            1
        }
        0x0408 | 0x040E | 0x040F | 0x0410 | 0x2001 => 0, // hauteur, icônes, couleur
        WM_SIZE => {
            place_status_bar(hwnd);
            invalidate(hwnd);
            0
        }
        _ => return None,
    };
    Some(r)
}

// =====================================================================
// msctls_progress32
// =====================================================================

fn paint_progress(hwnd: usize, p: &Painter, r: Rect) {
    background(hwnd, p.hdc, WM_CTLCOLORSTATIC, face_color(), p, r);
    let s = common_snapshot(hwnd);
    let vertical = style(hwnd) & 0x4 != 0; // PBS_VERTICAL
    let track_h = 4.min(r.height());
    let track = if vertical {
        Rect::from_size(
            r.left + (r.width() - track_h) / 2,
            r.top,
            track_h,
            r.height(),
        )
    } else {
        Rect::from_size(
            r.left,
            r.top + (r.height() - track_h) / 2,
            r.width(),
            track_h,
        )
    };
    p.shape(track, 0x00D0_D0D0, 0x00D0_D0D0, 2, false);
    let range = (s.hi - s.lo).max(1);
    let marquee = style(hwnd) & 0x8 != 0; // PBS_MARQUEE
    let frac = if marquee {
        30
    } else {
        ((s.value - s.lo).clamp(0, range) * 100) / range
    };
    if frac > 0 {
        let fill = if vertical {
            let h = track.height() * frac / 100;
            Rect::from_size(track.left, track.bottom - h, track.width(), h)
        } else {
            let w = track.width() * frac / 100;
            let x = if marquee {
                track.left + (track.width() - w) / 2
            } else {
                track.left
            };
            Rect::from_size(x, track.top, w, track.height())
        };
        p.shape(fill, ACCENT, ACCENT, 2, false);
    }
}

unsafe fn progress_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let s = common_snapshot(hwnd);
    let r = match msg {
        0x0401 => {
            // PBM_SETRANGE (16 bits)
            let (lo, hi) = (lp as u32 as u16 as i32, (lp as u32 >> 16) as u16 as i32);
            with_common(hwnd, |s| {
                s.lo = lo;
                s.hi = hi;
            });
            invalidate(hwnd);
            ((s.hi as isize & 0xFFFF) << 16) | (s.lo as isize & 0xFFFF)
        }
        0x0406 => {
            // PBM_SETRANGE32
            with_common(hwnd, |s| {
                s.lo = wp as i32;
                s.hi = lp as i32;
            });
            invalidate(hwnd);
            ((s.hi as isize & 0xFFFF) << 16) | (s.lo as isize & 0xFFFF)
        }
        0x0407 => {
            // PBM_GETRANGE : wp TRUE = minimum
            if lp != 0 {
                *(lp as *mut i32) = s.lo;
                *((lp as *mut i32).add(1)) = s.hi;
            }
            if wp != 0 {
                s.lo as isize
            } else {
                s.hi as isize
            }
        }
        0x0402 => {
            with_common(hwnd, |st| {
                st.value = (wp as i32).clamp(st.lo.min(st.hi), st.hi.max(st.lo))
            });
            invalidate(hwnd);
            s.value as isize
        }
        0x0403 => {
            with_common(hwnd, |st| {
                st.value = (st.value + wp as i32).clamp(st.lo, st.hi)
            });
            invalidate(hwnd);
            s.value as isize
        }
        0x0404 => {
            with_common(hwnd, |st| st.step = wp as i32);
            s.step as isize
        }
        0x0405 => {
            with_common(hwnd, |st| {
                st.value += st.step;
                if st.value > st.hi {
                    st.value = st.lo + (st.value - st.hi);
                }
            });
            invalidate(hwnd);
            s.value as isize
        }
        0x0408 => s.value as isize, // PBM_GETPOS
        0x0409 | 0x2001 => 0,       // couleurs
        0x040A => 1,                // PBM_SETMARQUEE
        0x0410 => 1,                // PBM_SETSTATE
        0x0411 => 1,                // PBM_GETSTATE (PBST_NORMAL)
        _ => return None,
    };
    Some(r)
}

// =====================================================================
// msctls_trackbar32
// =====================================================================

fn trackbar_vertical(hwnd: usize) -> bool {
    style(hwnd) & 0x2 != 0 // TBS_VERT
}

fn thumb_pos(hwnd: usize, s: &CommonState) -> (i32, i32) {
    let r = client(hwnd);
    let len = if trackbar_vertical(hwnd) {
        r.height()
    } else {
        r.width()
    } - 20;
    let range = (s.hi - s.lo).max(1);
    (
        10 + len.max(1) * (s.value - s.lo).clamp(0, range) / range,
        len.max(1),
    )
}

fn paint_trackbar(hwnd: usize, p: &Painter, r: Rect) {
    background(hwnd, p.hdc, WM_CTLCOLORSTATIC, face_color(), p, r);
    let s = common_snapshot(hwnd);
    let (at, len) = thumb_pos(hwnd, &s);
    if trackbar_vertical(hwnd) {
        let cx = r.width() / 2;
        p.shape(
            Rect::from_size(cx - 2, 10, 4, len),
            STRONG_BORDER,
            STRONG_BORDER,
            2,
            false,
        );
        p.shape(
            Rect::from_size(cx - 2, 10, 4, at - 10),
            ACCENT,
            ACCENT,
            2,
            false,
        );
        p.shape(
            Rect::from_size(cx - 10, at - 10, 20, 20),
            FIELD,
            CONTROL_BORDER,
            0,
            true,
        );
        p.shape(
            Rect::from_size(cx - 5, at - 5, 10, 10),
            ACCENT,
            ACCENT,
            0,
            true,
        );
    } else {
        let cy = r.height() / 2;
        p.shape(
            Rect::from_size(10, cy - 2, len, 4),
            STRONG_BORDER,
            STRONG_BORDER,
            2,
            false,
        );
        p.shape(
            Rect::from_size(10, cy - 2, at - 10, 4),
            ACCENT,
            ACCENT,
            2,
            false,
        );
        p.shape(
            Rect::from_size(at - 10, cy - 10, 20, 20),
            FIELD,
            CONTROL_BORDER,
            0,
            true,
        );
        p.shape(
            Rect::from_size(at - 5, cy - 5, 10, 10),
            ACCENT,
            ACCENT,
            0,
            true,
        );
    }
}

fn trackbar_set(hwnd: usize, value: i32, code: usize) {
    let changed = with_common(hwnd, |s| {
        let v = value.clamp(s.lo.min(s.hi), s.hi.max(s.lo));
        std::mem::replace(&mut s.value, v) != v
    });
    invalidate(hwnd);
    if changed || code == 8 {
        let msg = if trackbar_vertical(hwnd) {
            WM_VSCROLL
        } else {
            WM_HSCROLL
        };
        let pos = common_snapshot(hwnd).value;
        send(
            parent(hwnd),
            msg,
            code | ((pos as u16 as usize) << 16),
            hwnd as isize,
        );
    }
}

unsafe fn trackbar_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let s = common_snapshot(hwnd);
    let r = match msg {
        0x0400 => s.value as isize, // TBM_GETPOS
        0x0401 => s.lo as isize,
        0x0402 => s.hi as isize,
        0x0405 => {
            with_common(hwnd, |st| {
                st.value = (lp as i32).clamp(st.lo.min(st.hi), st.hi.max(st.lo))
            });
            invalidate(hwnd);
            0
        }
        0x0406 => {
            with_common(hwnd, |st| {
                st.lo = lp as u32 as u16 as i32;
                st.hi = (lp as u32 >> 16) as u16 as i32;
            });
            invalidate(hwnd);
            0
        }
        0x0407 => {
            with_common(hwnd, |st| st.lo = lp as i32);
            invalidate(hwnd);
            0
        }
        0x0408 => {
            with_common(hwnd, |st| st.hi = lp as i32);
            invalidate(hwnd);
            0
        }
        0x0415 => {
            with_common(hwnd, |st| st.page = lp as i32);
            s.page as isize
        }
        0x0417 => {
            with_common(hwnd, |st| st.step = lp as i32);
            s.step as isize
        }
        0x0416 => s.page as isize,
        0x0418 => s.step as isize,
        0x0403..=0x0404 | 0x0409..=0x0414 | 0x0419..=0x0430 => 0, // repères, sélection, bulles
        WM_GETDLGCODE => DLGC_WANTARROWS,
        WM_LBUTTONDOWN | WM_MOUSEMOVE => {
            if msg == WM_LBUTTONDOWN {
                user32::set_focus(hwnd);
                with_common(hwnd, |st| st.dragging = true);
                gui::set_capture(hwnd);
            }
            if common_snapshot(hwnd).dragging {
                let (x, y) = point(lp);
                let at = if trackbar_vertical(hwnd) { y } else { x };
                let (_, len) = thumb_pos(hwnd, &s);
                let range = (s.hi - s.lo).max(1);
                let v = s.lo + ((at - 10).clamp(0, len) * range + len / 2) / len;
                trackbar_set(hwnd, v, 5); // TB_THUMBTRACK
            }
            0
        }
        WM_LBUTTONUP => {
            if with_common(hwnd, |st| std::mem::replace(&mut st.dragging, false)) {
                gui::release_capture();
                trackbar_set(hwnd, common_snapshot(hwnd).value, 4); // TB_THUMBPOSITION
                trackbar_set(hwnd, common_snapshot(hwnd).value, 8); // TB_ENDTRACK
            }
            0
        }
        WM_KEYDOWN => {
            let step = s.step.max(1);
            let page = s.page.max(1);
            let (v, code) = match wp {
                VK_LEFT | VK_UP => (s.value - step, 0),
                VK_RIGHT | VK_DOWN => (s.value + step, 1),
                VK_PRIOR => (s.value - page, 2),
                VK_NEXT => (s.value + page, 3),
                VK_HOME => (s.lo, 7),
                VK_END => (s.hi, 6),
                _ => return Some(0),
            };
            trackbar_set(hwnd, v, code);
            trackbar_set(hwnd, common_snapshot(hwnd).value, 8);
            0
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            with_ctl(hwnd, |c| c.focused = msg == WM_SETFOCUS);
            invalidate(hwnd);
            0
        }
        _ => return None,
    };
    Some(r)
}

// =====================================================================
// msctls_updown32
// =====================================================================

const UDS_SETBUDDYINT: u32 = 0x2;
const UDS_ALIGNRIGHT: u32 = 0x4;
const UDS_ALIGNLEFT: u32 = 0x8;
const UDS_AUTOBUDDY: u32 = 0x10;
const UDS_HORZ: u32 = 0x40;
const UDS_NOTHOUSANDS: u32 = 0x80;

fn attach_buddy(hwnd: usize) {
    if style(hwnd) & UDS_AUTOBUDDY == 0 {
        return;
    }
    let siblings = gui::child_windows(parent(hwnd));
    if let Some(i) = siblings.iter().position(|&h| h == hwnd) {
        if i > 0 {
            set_buddy(hwnd, siblings[i - 1]);
        }
    }
}

/// Colle les flèches au bord du champ associé, qui rétrécit d'autant.
fn set_buddy(hwnd: usize, buddy: usize) -> usize {
    let old = with_common(hwnd, |s| std::mem::replace(&mut s.buddy, buddy));
    let st = style(hwnd);
    if buddy != 0 && st & (UDS_ALIGNRIGHT | UDS_ALIGNLEFT) != 0 {
        if let (Some(b), Some(me)) = (gui::window_rect(buddy), gui::window_rect(hwnd)) {
            let w = me.width().clamp(12, 20);
            unsafe {
                if st & UDS_ALIGNRIGHT != 0 {
                    user32::set_window_pos(
                        buddy,
                        0,
                        b.left,
                        b.top,
                        b.width() - w,
                        b.height(),
                        0x14,
                    );
                    user32::set_window_pos(hwnd, 0, b.right - w, b.top, w, b.height(), 0x14);
                } else {
                    user32::set_window_pos(
                        buddy,
                        0,
                        b.left + w,
                        b.top,
                        b.width() - w,
                        b.height(),
                        0x14,
                    );
                    user32::set_window_pos(hwnd, 0, b.left, b.top, w, b.height(), 0x14);
                }
            }
        }
    }
    if buddy != 0 {
        updown_show(hwnd);
    }
    old
}

fn updown_show(hwnd: usize) {
    let s = common_snapshot(hwnd);
    if s.buddy == 0 || style(hwnd) & UDS_SETBUDDYINT == 0 {
        return;
    }
    let mut text = s.value.to_string();
    if style(hwnd) & UDS_NOTHOUSANDS == 0 && s.value.abs() >= 1000 {
        let digits: Vec<char> = s.value.abs().to_string().chars().collect();
        let mut out = String::new();
        for (i, d) in digits.iter().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push('\u{202F}');
            }
            out.push(*d);
        }
        text = if s.value < 0 { format!("-{out}") } else { out };
    }
    let w: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe {
        user32::set_window_text_w(s.buddy, w.as_ptr());
    }
}

fn paint_updown(hwnd: usize, c: &Ctl, p: &Painter, r: Rect) {
    background(hwnd, p.hdc, WM_CTLCOLORSTATIC, face_color(), p, r);
    let horz = style(hwnd) & UDS_HORZ != 0;
    let col = if enabled(hwnd) {
        0x005D_5D5D
    } else {
        TEXT_DISABLED
    };
    p.shape(
        Rect {
            right: r.right - 1,
            bottom: r.bottom - 1,
            ..r
        },
        CONTROL_FILL,
        CONTROL_BORDER,
        3,
        false,
    );
    if horz {
        let cy = r.height() / 2;
        let q = r.width() / 4;
        p.line(q + 2, cy - 3, q - 1, cy, col, 1);
        p.line(q - 1, cy, q + 2, cy + 3, col, 1);
        p.line(3 * q - 2, cy - 3, 3 * q + 1, cy, col, 1);
        p.line(3 * q + 1, cy, 3 * q - 2, cy + 3, col, 1);
    } else {
        let cx = r.width() / 2;
        let q = r.height() / 4;
        p.line(cx - 3, q + 2, cx, q - 1, col, 1);
        p.line(cx, q - 1, cx + 3, q + 2, col, 1);
        p.line(cx - 3, 3 * q - 2, cx, 3 * q + 1, col, 1);
        p.line(cx, 3 * q + 1, cx + 3, 3 * q - 2, col, 1);
        p.line(
            2,
            r.height() / 2,
            r.width() - 3,
            r.height() / 2,
            CONTROL_BORDER,
            1,
        );
    }
    let _ = c;
}

/// Un cran vers le haut (+1) ou vers le bas (-1), après UDN_DELTAPOS.
fn updown_step(hwnd: usize, delta: i32) {
    #[repr(C)]
    struct NmUpDown {
        hdr: NmHdr,
        pos: i32,
        delta: i32,
    }
    // UDS_SETBUDDYINT : la valeur part du nombre tapé dans le champ associé.
    let buddy = common_snapshot(hwnd).buddy;
    if style(hwnd) & 0x2 != 0 && buddy != 0 {
        let typed: String = title(buddy)
            .chars()
            .filter(|c| *c != ' ' && *c != '\u{202F}')
            .collect();
        if let Ok(v) = typed.trim().parse::<i32>() {
            with_common(hwnd, |st| st.value = v);
        }
    }
    let s = common_snapshot(hwnd);
    // Plage inversée (défaut 100..0) : le haut fait baisser la valeur.
    let delta = if s.lo > s.hi { -delta } else { delta };
    let mut nm = NmUpDown {
        hdr: NmHdr {
            hwnd_from: 0,
            id_from: 0,
            code: 0,
        },
        pos: s.value,
        delta,
    };
    if notify_struct(hwnd, -722, &mut nm) != 0 {
        return;
    }
    let (lo, hi) = (s.lo.min(s.hi), s.lo.max(s.hi));
    let v = (s.value + nm.delta).clamp(lo, hi);
    with_common(hwnd, |st| st.value = v);
    updown_show(hwnd);
    let msg = if style(hwnd) & UDS_HORZ != 0 {
        WM_HSCROLL
    } else {
        WM_VSCROLL
    };
    send(
        parent(hwnd),
        msg,
        4 | ((v as u16 as usize) << 16),
        hwnd as isize,
    );
    send(parent(hwnd), msg, 8, hwnd as isize);
}

unsafe fn updown_proc(hwnd: usize, msg: u32, wp: usize, lp: isize) -> Option<isize> {
    let s = common_snapshot(hwnd);
    let r = match msg {
        0x0465 => {
            // UDM_SETRANGE : lp = MAKELONG(haut, bas)
            with_common(hwnd, |st| {
                st.hi = lp as u32 as u16 as i16 as i32;
                st.lo = (lp as u32 >> 16) as u16 as i16 as i32;
            });
            0
        }
        0x0466 => (((s.lo as isize) & 0xFFFF) << 16) | (s.hi as isize & 0xFFFF),
        0x046F => {
            with_common(hwnd, |st| {
                st.lo = wp as i32;
                st.hi = lp as i32;
            });
            0
        }
        0x0470 => {
            if wp != 0 {
                *(wp as *mut i32) = s.lo;
            }
            if lp != 0 {
                *(lp as *mut i32) = s.hi;
            }
            0
        }
        0x0467 | 0x0471 => {
            let v = if msg == 0x0467 {
                lp as i16 as i32
            } else {
                lp as i32
            };
            let (lo, hi) = (s.lo.min(s.hi), s.lo.max(s.hi));
            with_common(hwnd, |st| st.value = v.clamp(lo, hi));
            updown_show(hwnd);
            s.value as isize
        }
        0x0468 => s.value as isize & 0xFFFF,
        0x0472 => {
            if lp != 0 {
                *(lp as *mut i32) = 0;
            }
            s.value as isize
        }
        0x0469 => set_buddy(hwnd, wp) as isize,
        0x046A => s.buddy as isize,
        0x046B..=0x046E => 0, // accélérations, base
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            if !enabled(hwnd) {
                return Some(0);
            }
            let (x, y) = point(lp);
            let r = client(hwnd);
            let up = if style(hwnd) & UDS_HORZ != 0 {
                x >= r.width() / 2
            } else {
                y < r.height() / 2
            };
            updown_step(hwnd, if up { 1 } else { -1 });
            0
        }
        WM_GETDLGCODE => 0,
        _ => return None,
    };
    Some(r)
}
