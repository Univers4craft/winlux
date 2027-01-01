//! Menus Win32 : vrais objets menu (éléments, sous-menus, états) derrière
//! CreateMenu, AppendMenu, InsertMenu, ModifyMenu, DeleteMenu, RemoveMenu,
//! GetMenuItemCount, Get/SetMenuItemInfo, CheckMenuItem, EnableMenuItem…
//!
//! Les anciennes versions vides renvoyaient toujours « réussi » : PuTTY vide
//! un menu par `while (DeleteMenu(m, 0, MF_BYPOSITION))` et tournait sans
//! fin. Ici, supprimer un élément qui n'existe pas échoue, comme sous
//! Windows.

use super::{lock, Exports};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const MF_GRAYED: u32 = 0x1;
const MF_DISABLED: u32 = 0x2;
const MF_CHECKED: u32 = 0x8;
const MF_POPUP: u32 = 0x10;
const MF_OWNERDRAW: u32 = 0x100;
const MF_BYPOSITION: u32 = 0x400;
const MF_SEPARATOR: u32 = 0x800;
const MF_RADIOCHECK: u32 = 0x200;
const MF_DEFAULT: u32 = 0x1000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: u32,
    pub flags: u32,
    pub text: String,
    pub submenu: usize,
    pub data: usize,
}

#[derive(Default)]
struct Menus {
    menus: HashMap<usize, Vec<Item>>,
    next: usize,
    window_menu: HashMap<usize, usize>,
    system_menu: HashMap<usize, usize>,
}

fn menus() -> &'static Mutex<Menus> {
    static M: OnceLock<Mutex<Menus>> = OnceLock::new();
    M.get_or_init(|| {
        Mutex::new(Menus {
            next: 0x0010_0000,
            ..Default::default()
        })
    })
}

pub fn create() -> usize {
    let mut m = lock(menus());
    m.next += 4;
    let h = m.next;
    m.menus.insert(h, Vec::new());
    h
}

/// Éléments d'un menu (copie), pour l'affichage.
pub fn items(menu: usize) -> Option<Vec<Item>> {
    lock(menus()).menus.get(&menu).cloned()
}

/// Menu système d'une fenêtre (ou l'un de ses sous-menus) : ses commandes
/// partent en WM_SYSCOMMAND.
pub fn is_system_menu(menu: usize) -> bool {
    lock(menus()).system_menu.values().any(|&h| h == menu)
}

/// Position d'un élément : par position, ou par identifiant de commande
/// (cherché aussi dans les sous-menus). Renvoie (menu, position).
fn locate(m: &Menus, menu: usize, item: u32, by_pos: bool) -> Option<(usize, usize)> {
    let list = m.menus.get(&menu)?;
    if by_pos {
        return ((item as usize) < list.len()).then_some((menu, item as usize));
    }
    // Parcours dans l'ordre des éléments, en descendant dans chaque
    // sous-menu à sa place : Notepad++ a « + » (41001) et « × » (41003) au
    // bout de sa barre, mais « Nouveau » et « Fermer » du menu Fichier,
    // rencontrés avant, sont ceux que ModifyMenu traduit (#709).
    for (i, it) in list.iter().enumerate() {
        if it.submenu != 0 {
            if let Some(found) = locate(m, it.submenu, item, false) {
                return Some(found);
            }
        } else if it.id == item {
            return Some((menu, i));
        }
    }
    // Un sous-menu se désigne aussi par son handle.
    list.iter()
        .position(|it| it.submenu != 0 && it.submenu as u32 == item)
        .map(|i| (menu, i))
}

fn destroy_tree(m: &mut Menus, menu: usize) {
    if let Some(list) = m.menus.remove(&menu) {
        for it in list {
            if it.submenu != 0 {
                destroy_tree(m, it.submenu);
            }
        }
    }
}

fn make_item(flags: u32, id: usize, text: Option<String>) -> Item {
    let popup = flags & MF_POPUP != 0;
    Item {
        id: if popup { u32::MAX } else { id as u32 },
        flags: flags & !MF_BYPOSITION,
        text: if flags & (MF_SEPARATOR | MF_OWNERDRAW | 0x4) == 0 {
            text.unwrap_or_default()
        } else {
            String::new()
        },
        submenu: if popup { id } else { 0 },
        data: 0,
    }
}

unsafe fn text_a(p: *const u8, flags: u32) -> Option<String> {
    (flags & (MF_SEPARATOR | MF_OWNERDRAW | 0x4) == 0 && !p.is_null()).then(|| super::cstr(p))
}
unsafe fn text_w(p: *const u16, flags: u32) -> Option<String> {
    (flags & (MF_SEPARATOR | MF_OWNERDRAW | 0x4) == 0 && !p.is_null()).then(|| super::wstr(p))
}

pub fn append(menu: usize, flags: u32, id: usize, text: Option<String>) -> bool {
    let mut m = lock(menus());
    match m.menus.get_mut(&menu) {
        Some(list) => {
            list.push(make_item(flags, id, text));
            true
        }
        None => false,
    }
}

/// Ajoute un sous-menu dont l'élément porte un identifiant, comme le
/// permet un modèle MENUEX : 7-Zip retrouve ainsi ses menus de premier
/// niveau pour les traduire (GetMenuItemInfoW, MIIM_ID).
pub fn append_popup(menu: usize, flags: u32, sub: usize, text: String, id: u32) -> bool {
    let mut m = lock(menus());
    match m.menus.get_mut(&menu) {
        Some(list) => {
            let mut item = make_item(flags | MF_POPUP, sub, Some(text));
            item.id = id;
            list.push(item);
            true
        }
        None => false,
    }
}

pub fn insert(menu: usize, pos: u32, flags: u32, id: usize, text: Option<String>) -> bool {
    let mut m = lock(menus());
    let by_pos = flags & MF_BYPOSITION != 0;
    let at = if pos == u32::MAX && by_pos {
        None
    } else {
        locate(&m, menu, pos, by_pos)
    };
    let item = make_item(flags, id, text);
    match at {
        Some((owner, i)) => {
            if let Some(l) = m.menus.get_mut(&owner) {
                l.insert(i, item);
            }
            true
        }
        None => match m.menus.get_mut(&menu) {
            // Position inconnue : ajouté à la fin, comme Windows.
            Some(l) => {
                l.push(item);
                true
            }
            None => false,
        },
    }
}

/// Ramène un menu à ses `len` premiers éléments, sans détruire les
/// sous-menus retirés : sert à retirer l'entrée ajoutée le temps d'un
/// menu surgissant (« Ranger dans les icônes cachées », #927).
pub fn truncate(menu: usize, len: usize) {
    if let Some(list) = lock(menus()).menus.get_mut(&menu) {
        list.truncate(len);
    }
}

/// Retire un élément ; `destroy` détruit aussi son sous-menu (DeleteMenu).
pub fn remove(menu: usize, pos: u32, flags: u32, destroy: bool) -> bool {
    let mut m = lock(menus());
    let Some((owner, i)) = locate(&m, menu, pos, flags & MF_BYPOSITION != 0) else {
        return false;
    };
    let item = m.menus.get_mut(&owner).map(|l| l.remove(i));
    if destroy {
        if let Some(sub) = item.map(|it| it.submenu).filter(|&s| s != 0) {
            destroy_tree(&mut m, sub);
        }
    }
    true
}

/// Change les drapeaux d'état (MF_CHECKED, MF_GRAYED…) ; renvoie l'ancien
/// état masqué par `mask`, ou -1 si l'élément n'existe pas.
fn set_state(menu: usize, item: u32, flags: u32, mask: u32) -> i32 {
    let mut m = lock(menus());
    let Some((owner, i)) = locate(&m, menu, item, flags & MF_BYPOSITION != 0) else {
        return -1;
    };
    let Some(it) = m.menus.get_mut(&owner).and_then(|l| l.get_mut(i)) else {
        return -1;
    };
    let old = it.flags & mask;
    it.flags = (it.flags & !mask) | (flags & mask);
    old as i32
}

fn system_menu_items() -> Vec<(u32, &'static str)> {
    let fr = super::dialogs::session_lang() == "fr";
    vec![
        (0xF120, if fr { "&Restaurer" } else { "&Restore" }),
        (0xF010, if fr { "&Déplacer" } else { "&Move" }),
        (0xF000, if fr { "&Taille" } else { "&Size" }),
        (0xF020, if fr { "Réd&uire" } else { "Mi&nimize" }),
        (0xF030, if fr { "Agrandi&r" } else { "Ma&ximize" }),
        (0, ""),
        (
            0xF060,
            if fr {
                "&Fermer\tAlt+F4"
            } else {
                "&Close\tAlt+F4"
            },
        ),
    ]
}

// ---------- Fonctions exportées ----------

extern "win64" fn create_menu() -> usize {
    create()
}
unsafe extern "win64" fn destroy_menu(menu: usize) -> i32 {
    let mut m = lock(menus());
    if !m.menus.contains_key(&menu) {
        return 0;
    }
    destroy_tree(&mut m, menu);
    m.window_menu.retain(|_, v| *v != menu);
    1
}
extern "win64" fn is_menu(menu: usize) -> i32 {
    lock(menus()).menus.contains_key(&menu) as i32
}
unsafe extern "win64" fn append_menu_a(menu: usize, flags: u32, id: usize, t: *const u8) -> i32 {
    append(menu, flags, id, text_a(t, flags)) as i32
}
unsafe extern "win64" fn append_menu_w(menu: usize, flags: u32, id: usize, t: *const u16) -> i32 {
    append(menu, flags, id, text_w(t, flags)) as i32
}
unsafe extern "win64" fn insert_menu_a(
    menu: usize,
    pos: u32,
    flags: u32,
    id: usize,
    t: *const u8,
) -> i32 {
    insert(menu, pos, flags, id, text_a(t, flags)) as i32
}
unsafe extern "win64" fn insert_menu_w(
    menu: usize,
    pos: u32,
    flags: u32,
    id: usize,
    t: *const u16,
) -> i32 {
    insert(menu, pos, flags, id, text_w(t, flags)) as i32
}
unsafe fn modify(menu: usize, pos: u32, flags: u32, id: usize, text: Option<String>) -> i32 {
    let mut m = lock(menus());
    let Some((owner, i)) = locate(&m, menu, pos, flags & MF_BYPOSITION != 0) else {
        return 0;
    };
    let mut item = make_item(flags, id, text);
    if let Some(slot) = m.menus.get_mut(&owner).and_then(|l| l.get_mut(i)) {
        // Sans MF_POPUP, un menu déroulant garde son sous-menu : Notepad++
        // traduit ainsi les titres de sa barre (ModifyMenu MF_BYPOSITION |
        // MF_STRING, identifiant 0), qui ne s'ouvraient plus (#709).
        if flags & MF_POPUP == 0 && slot.submenu != 0 {
            item.submenu = slot.submenu;
            item.id = slot.id;
            item.flags |= MF_POPUP;
        }
        *slot = item;
    }
    1
}
unsafe extern "win64" fn modify_menu_a(
    menu: usize,
    pos: u32,
    flags: u32,
    id: usize,
    t: *const u8,
) -> i32 {
    modify(menu, pos, flags, id, text_a(t, flags))
}
unsafe extern "win64" fn modify_menu_w(
    menu: usize,
    pos: u32,
    flags: u32,
    id: usize,
    t: *const u16,
) -> i32 {
    modify(menu, pos, flags, id, text_w(t, flags))
}
extern "win64" fn delete_menu(menu: usize, pos: u32, flags: u32) -> i32 {
    remove(menu, pos, flags, true) as i32
}
extern "win64" fn remove_menu(menu: usize, pos: u32, flags: u32) -> i32 {
    remove(menu, pos, flags, false) as i32
}
extern "win64" fn get_menu_item_count(menu: usize) -> i32 {
    lock(menus())
        .menus
        .get(&menu)
        .map_or(-1, |l| l.len() as i32)
}
extern "win64" fn get_menu_item_id(menu: usize, pos: i32) -> u32 {
    let m = lock(menus());
    m.menus
        .get(&menu)
        .and_then(|l| l.get(pos as usize))
        .map_or(
            u32::MAX,
            |it| if it.submenu != 0 { u32::MAX } else { it.id },
        )
}
pub(crate) extern "win64" fn get_sub_menu(menu: usize, pos: i32) -> usize {
    let m = lock(menus());
    m.menus
        .get(&menu)
        .and_then(|l| l.get(pos as usize))
        .map_or(0, |it| it.submenu)
}
extern "win64" fn get_menu_state(menu: usize, item: u32, flags: u32) -> u32 {
    let m = lock(menus());
    let Some((owner, i)) = locate(&m, menu, item, flags & MF_BYPOSITION != 0) else {
        return u32::MAX;
    };
    let it = &m.menus[&owner][i];
    if it.submenu != 0 {
        let n = m.menus.get(&it.submenu).map_or(0, |l| l.len() as u32);
        (n << 8) | (it.flags & 0xFF)
    } else {
        it.flags & 0xFFFF
    }
}
extern "win64" fn check_menu_item(menu: usize, item: u32, flags: u32) -> u32 {
    set_state(menu, item, flags, MF_CHECKED) as u32
}
extern "win64" fn enable_menu_item(menu: usize, item: u32, flags: u32) -> i32 {
    set_state(menu, item, flags, MF_GRAYED | MF_DISABLED)
}
extern "win64" fn check_menu_radio_item(
    menu: usize,
    first: u32,
    last: u32,
    check: u32,
    flags: u32,
) -> i32 {
    let mut m = lock(menus());
    let by_pos = flags & MF_BYPOSITION != 0;
    let Some((owner, _)) = locate(&m, menu, check, by_pos) else {
        return 0;
    };
    let Some(list) = m.menus.get_mut(&owner) else {
        return 0;
    };
    for (i, it) in list.iter_mut().enumerate() {
        let key = if by_pos { i as u32 } else { it.id };
        if key >= first && key <= last {
            if key == check {
                it.flags |= MF_CHECKED | MF_RADIOCHECK;
            } else {
                it.flags &= !MF_CHECKED;
            }
        }
    }
    1
}
unsafe fn menu_string(menu: usize, item: u32, flags: u32) -> Option<String> {
    let m = lock(menus());
    let (owner, i) = locate(&m, menu, item, flags & MF_BYPOSITION != 0)?;
    Some(m.menus[&owner][i].text.clone())
}
unsafe extern "win64" fn get_menu_string_a(
    menu: usize,
    item: u32,
    buf: *mut u8,
    cap: i32,
    flags: u32,
) -> i32 {
    let Some(s) = menu_string(menu, item, flags) else {
        return 0;
    };
    if buf.is_null() || cap <= 0 {
        return s.len() as i32;
    }
    super::put_text_a(&s, buf, cap as u32) as i32
}
unsafe extern "win64" fn get_menu_string_w(
    menu: usize,
    item: u32,
    buf: *mut u16,
    cap: i32,
    flags: u32,
) -> i32 {
    let Some(s) = menu_string(menu, item, flags) else {
        return 0;
    };
    if buf.is_null() || cap <= 0 {
        return s.encode_utf16().count() as i32;
    }
    super::put_text_w(&s, buf, cap as u32) as i32
}

// MENUITEMINFO (64 bits) : cbSize 0, fMask 4, fType 8, fState 12, wID 16,
// hSubMenu 24, hbmpChecked 32, hbmpUnchecked 40, dwItemData 48,
// dwTypeData 56, cch 64, hbmpItem 72.
const MIIM_STATE: u32 = 0x1;
const MIIM_ID: u32 = 0x2;
const MIIM_SUBMENU: u32 = 0x4;
const MIIM_TYPE: u32 = 0x10;
const MIIM_DATA: u32 = 0x20;
const MIIM_STRING: u32 = 0x40;
const MIIM_FTYPE: u32 = 0x100;
const TYPE_BITS: u32 = MF_SEPARATOR | MF_OWNERDRAW | MF_RADIOCHECK | 0x4 | 0x20 | 0x40 | 0x4000;
const STATE_BITS: u32 = MF_GRAYED | MF_DISABLED | MF_CHECKED | 0x80 | MF_DEFAULT;

unsafe fn rd<T: Copy>(p: *const u8, off: usize) -> T {
    std::ptr::read_unaligned(p.add(off) as *const T)
}
unsafe fn wr<T: Copy>(p: *mut u8, off: usize, v: T) {
    std::ptr::write_unaligned(p.add(off) as *mut T, v)
}

unsafe fn apply_info(it: &mut Item, info: *const u8, wide: bool) {
    let mask: u32 = rd(info, 4);
    let ty: u32 = rd(info, 8);
    if mask & (MIIM_FTYPE | MIIM_TYPE) != 0 {
        it.flags = (it.flags & !TYPE_BITS) | (ty & TYPE_BITS);
    }
    if mask & MIIM_STATE != 0 {
        let st: u32 = rd(info, 12);
        it.flags = (it.flags & !STATE_BITS) | (st & STATE_BITS);
    }
    if mask & MIIM_ID != 0 {
        it.id = rd(info, 16);
    }
    if mask & MIIM_SUBMENU != 0 {
        it.submenu = rd(info, 24);
        if it.submenu != 0 {
            it.flags |= MF_POPUP;
        } else {
            it.flags &= !MF_POPUP;
        }
    }
    if mask & MIIM_DATA != 0 {
        it.data = rd(info, 48);
    }
    let text_ok = mask & MIIM_STRING != 0 || (mask & MIIM_TYPE != 0 && ty & TYPE_BITS == 0);
    if text_ok {
        let p: usize = rd(info, 56);
        if p != 0 {
            it.text = if wide {
                super::wstr(p as *const u16)
            } else {
                super::cstr(p as *const u8)
            };
        }
    }
}

unsafe fn insert_item(menu: usize, item: u32, by_pos: i32, info: *const u8, wide: bool) -> i32 {
    if info.is_null() {
        return 0;
    }
    let mut it = Item {
        id: 0,
        ..Default::default()
    };
    apply_info(&mut it, info, wide);
    let mut m = lock(menus());
    let at = locate(&m, menu, item, by_pos != 0);
    match at {
        Some((owner, i)) => {
            if let Some(l) = m.menus.get_mut(&owner) {
                l.insert(i, it);
            }
            1
        }
        None => match m.menus.get_mut(&menu) {
            Some(l) => {
                l.push(it);
                1
            }
            None => 0,
        },
    }
}
unsafe extern "win64" fn insert_menu_item_a(
    menu: usize,
    item: u32,
    by_pos: i32,
    info: *const u8,
) -> i32 {
    insert_item(menu, item, by_pos, info, false)
}
unsafe extern "win64" fn insert_menu_item_w(
    menu: usize,
    item: u32,
    by_pos: i32,
    info: *const u8,
) -> i32 {
    insert_item(menu, item, by_pos, info, true)
}
unsafe fn set_item_info(menu: usize, item: u32, by_pos: i32, info: *const u8, wide: bool) -> i32 {
    if info.is_null() {
        return 0;
    }
    let mut m = lock(menus());
    let Some((owner, i)) = locate(&m, menu, item, by_pos != 0) else {
        return 0;
    };
    match m.menus.get_mut(&owner).and_then(|l| l.get_mut(i)) {
        Some(it) => {
            apply_info(it, info, wide);
            1
        }
        None => 0,
    }
}
unsafe extern "win64" fn set_menu_item_info_a(
    menu: usize,
    item: u32,
    by_pos: i32,
    info: *const u8,
) -> i32 {
    set_item_info(menu, item, by_pos, info, false)
}
unsafe extern "win64" fn set_menu_item_info_w(
    menu: usize,
    item: u32,
    by_pos: i32,
    info: *const u8,
) -> i32 {
    set_item_info(menu, item, by_pos, info, true)
}
unsafe fn get_item_info(menu: usize, item: u32, by_pos: i32, info: *mut u8, wide: bool) -> i32 {
    if info.is_null() {
        return 0;
    }
    let it = {
        let m = lock(menus());
        let Some((owner, i)) = locate(&m, menu, item, by_pos != 0) else {
            return 0;
        };
        m.menus[&owner][i].clone()
    };
    let mask: u32 = rd(info, 4);
    if mask & (MIIM_FTYPE | MIIM_TYPE) != 0 {
        wr::<u32>(info, 8, it.flags & TYPE_BITS);
    }
    if mask & MIIM_STATE != 0 {
        wr::<u32>(info, 12, it.flags & STATE_BITS);
    }
    if mask & MIIM_ID != 0 {
        wr::<u32>(info, 16, it.id);
    }
    if mask & MIIM_SUBMENU != 0 {
        wr::<usize>(info, 24, it.submenu);
    }
    if mask & MIIM_DATA != 0 {
        wr::<usize>(info, 48, it.data);
    }
    if mask & (MIIM_STRING | MIIM_TYPE) != 0 {
        let p: usize = rd(info, 56);
        let cap: u32 = rd(info, 64);
        let n = if wide {
            it.text.encode_utf16().count()
        } else {
            it.text.len()
        };
        if p != 0 && cap > 0 {
            if wide {
                super::put_text_w(&it.text, p as *mut u16, cap);
            } else {
                super::put_text_a(&it.text, p as *mut u8, cap);
            }
        }
        wr::<u32>(info, 64, n as u32);
    }
    1
}
unsafe extern "win64" fn get_menu_item_info_a(
    menu: usize,
    item: u32,
    by_pos: i32,
    info: *mut u8,
) -> i32 {
    get_item_info(menu, item, by_pos, info, false)
}
unsafe extern "win64" fn get_menu_item_info_w(
    menu: usize,
    item: u32,
    by_pos: i32,
    info: *mut u8,
) -> i32 {
    get_item_info(menu, item, by_pos, info, true)
}
extern "win64" fn get_menu(hwnd: usize) -> usize {
    lock(menus()).window_menu.get(&hwnd).copied().unwrap_or(0)
}
extern "win64" fn set_menu(hwnd: usize, menu: usize) -> i32 {
    {
        let mut m = lock(menus());
        if menu == 0 {
            m.window_menu.remove(&hwnd);
        } else {
            m.window_menu.insert(hwnd, menu);
        }
    }
    sync_bar(hwnd, None);
    1
}
/// DrawMenuBar : la barre suit les menus ajoutés, renommés ou grisés.
extern "win64" fn draw_menu_bar(hwnd: usize) -> i32 {
    if !crate::dlls::gui::is_window(hwnd) {
        crate::process::set_last_error(1400); // ERROR_INVALID_WINDOW_HANDLE
        return 0;
    }
    sync_bar(hwnd, None);
    1
}

// ---------- Barre de menus d'une fenêtre ----------

/// Hauteur de la barre de menus (SM_CYMENU à 96 ppp).
pub const BAR_HEIGHT: i32 = 20;
/// Marge de part et d'autre d'un libellé de la barre.
const BAR_PAD: i32 = 7;
const WS_CHILD: u32 = 0x4000_0000;
const WM_INITMENU: u32 = 0x0116;

fn bars() -> &'static Mutex<HashMap<usize, Vec<crate::dlls::gui::MenuBarItem>>> {
    static B: OnceLock<Mutex<HashMap<usize, Vec<crate::dlls::gui::MenuBarItem>>>> = OnceLock::new();
    B.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Police de la barre : celle des menus surgissants (DEFAULT_GUI_FONT).
pub fn bar_font() -> crate::dlls::gui::FontSpec {
    crate::dlls::gui::font_spec(crate::dlls::gdi32::get_stock_object(17)).unwrap_or_default()
}

/// Place les libellés du menu de premier niveau de gauche à droite.
fn layout_bar(menu: usize) -> Vec<crate::dlls::gui::MenuBarItem> {
    let font = bar_font();
    let mut x = 0;
    items(menu)
        .unwrap_or_default()
        .iter()
        .filter(|it| it.flags & MF_SEPARATOR == 0)
        .map(|it| {
            let label =
                crate::dlls::controls::strip_prefix(it.text.split('\t').next().unwrap_or(""));
            let (w, _) = crate::dlls::gui::measure_text(&font, &label);
            let item = crate::dlls::gui::MenuBarItem {
                label,
                left: x,
                right: x + w + BAR_PAD * 2,
                enabled: it.flags & (MF_GRAYED | MF_DISABLED) == 0,
            };
            x = item.right;
            item
        })
        .collect()
}

/// Recalcule la barre d'une fenêtre de premier niveau et la transmet à
/// l'affichage ; `hot` surligne le menu ouvert. La zone client commence
/// sous la barre (GetClientRect, WM_SIZE, coordonnées des enfants).
pub fn sync_bar(hwnd: usize, hot: Option<usize>) {
    use crate::dlls::gui;
    let child = gui::window_style(hwnd).is_some_and(|s| s & WS_CHILD != 0)
        && gui::window_parent(hwnd).is_some_and(|p| p != 0);
    let menu = lock(menus()).window_menu.get(&hwnd).copied().unwrap_or(0);
    let (list, height) = if menu != 0 && !child {
        (layout_bar(menu), BAR_HEIGHT)
    } else {
        (Vec::new(), 0)
    };
    let Some(old) = gui::set_menu_bar_height(hwnd, height) else {
        return;
    };
    if list.is_empty() {
        lock(bars()).remove(&hwnd);
    } else {
        lock(bars()).insert(hwnd, list.clone());
    }
    gui::with_backend_public(|b| b.set_menu_bar(hwnd, &list, height, hot));
    if old != height {
        if let Some(c) = gui::window_client_rect(hwnd) {
            let lparam = ((c.height() as u16 as isize) << 16) | (c.width() as u16 as isize);
            gui::post_to_window(hwnd, gui::Msg::new(hwnd, gui::WM_SIZE, 0, lparam));
        }
    }
}

/// Rectangle écran (gauche, haut, droite, bas) de l'élément `pos` de la
/// barre de menus de `hwnd` (GetMenuItemRect). Seule la barre a une place
/// connue hors de son affichage : un menu surgissant fermé ou un séparateur
/// donnent None. La barre se calcule ici même si elle n'est pas encore
/// affichée, car un programme la mesure avant (gVim, #1680).
pub fn bar_item_rect(hwnd: usize, menu: usize, pos: u32) -> Option<[i32; 4]> {
    use crate::dlls::gui;
    if menu == 0 || lock(menus()).window_menu.get(&hwnd).copied() != Some(menu) {
        return None;
    }
    let child = gui::window_style(hwnd).is_some_and(|s| s & WS_CHILD != 0)
        && gui::window_parent(hwnd).is_some_and(|p| p != 0);
    if child {
        return None;
    }
    let all = items(menu)?;
    let entry = all.get(pos as usize)?;
    if entry.flags & MF_SEPARATOR != 0 {
        return None;
    }
    let index = all[..pos as usize]
        .iter()
        .filter(|it| it.flags & MF_SEPARATOR == 0)
        .count();
    let stored = lock(bars()).get(&hwnd).and_then(|b| b.get(index).cloned());
    let slot = match stored {
        Some(s) => s,
        None => layout_bar(menu).get(index)?.clone(),
    };
    let (ox, oy) = gui::content_origin(hwnd)?;
    Some([ox + slot.left, oy, ox + slot.right, oy + BAR_HEIGHT])
}

/// Menu de la barre sous un point écran, par position (None hors barre).
pub fn bar_hit(hwnd: usize, screen_x: i32, screen_y: i32) -> Option<usize> {
    use crate::dlls::gui;
    let (ox, oy) = gui::content_origin(hwnd)?;
    let (x, y) = (screen_x - ox, screen_y - oy);
    if y < 0 || y >= gui::menu_bar_height(hwnd) {
        return None;
    }
    lock(bars())
        .get(&hwnd)?
        .iter()
        .position(|it| x >= it.left && x < it.right)
}

/// Titres de la barre (sans séparateurs), dans l'ordre affiché.
fn bar_entries(hwnd: usize) -> (usize, Vec<Item>) {
    let menu = lock(menus()).window_menu.get(&hwnd).copied().unwrap_or(0);
    let entries = items(menu)
        .unwrap_or_default()
        .into_iter()
        .filter(|it| it.flags & MF_SEPARATOR == 0)
        .collect();
    (menu, entries)
}

/// Titre de la barre dont la lettre soulignée est `ch` (Alt+lettre, #1760).
pub fn bar_mnemonic(hwnd: usize, ch: char) -> Option<usize> {
    let want = ch.to_lowercase().next()?;
    bar_entries(hwnd)
        .1
        .iter()
        .position(|it| crate::dlls::controls::popup::mnemonic(&it.text) == Some(want))
}

/// Clic dans la barre (WM_NCLBUTTONDOWN, HTMENU) : ouvre le sous-menu sous
/// son titre ; le choix arrive en WM_COMMAND comme sous Windows.
pub fn open_bar_menu(hwnd: usize, index: usize) {
    if let Some(back) = open_bar_menus(hwnd, index, false) {
        bar_keyboard_loop(hwnd, back);
    }
}

/// Ouvre le menu `index` de la barre, puis ses voisins tant que Gauche ou
/// Droite y mènent. Rend le titre où revenir quand Échap ferme un menu
/// ouvert au clavier, None quand la boucle des menus est finie.
fn open_bar_menus(hwnd: usize, mut index: usize, mut keyboard: bool) -> Option<usize> {
    use crate::dlls::controls::popup::BarExit;
    use crate::dlls::gui;
    let (menu, entries) = bar_entries(hwnd);
    let n = entries.len();
    if n == 0 {
        return None;
    }
    unsafe {
        crate::dlls::user32::send_message_w(hwnd, WM_INITMENU, menu, 0);
    }
    loop {
        let entry = entries.get(index)?.clone();
        let exit = if entry.flags & (MF_GRAYED | MF_DISABLED) != 0 {
            // Titre grisé : rien ne s'ouvre ; au clavier, il reste choisi.
            if keyboard {
                BarExit::Back
            } else {
                BarExit::Done
            }
        } else if entry.flags & MF_POPUP == 0 {
            // Commande directement dans la barre (« Aide » sans sous-menu).
            gui::post_to_window(hwnd, gui::Msg::new(hwnd, 0x0111, entry.id as usize, 0));
            BarExit::Done
        } else {
            let slot = lock(bars())
                .get(&hwnd)
                .and_then(|b| b.get(index).cloned())?;
            let (ox, oy) = gui::content_origin(hwnd)?;
            sync_bar(hwnd, Some(index));
            let exit = unsafe {
                crate::dlls::controls::popup::track_bar(
                    entry.submenu,
                    ox + slot.left,
                    oy + gui::menu_bar_height(hwnd),
                    hwnd,
                    keyboard,
                )
            };
            sync_bar(hwnd, None);
            exit
        };
        match exit {
            BarExit::Done => return None,
            BarExit::Back => return Some(index),
            BarExit::Move(d) => {
                index = (index as i32 + d).rem_euclid(n as i32) as usize;
                keyboard = true;
            }
        }
    }
}

/// WM_SYSCOMMAND SC_KEYMENU (#1760) : `ch` est la lettre d'Alt+lettre, ou 0
/// pour Alt seul ou F10. Une lettre ouvre le menu de la barre qui la
/// souligne ; 0 choisit le premier titre de la barre, au clavier.
pub fn key_menu(hwnd: usize, ch: u32) {
    let (_, entries) = bar_entries(hwnd);
    if entries.is_empty() || lock(bars()).get(&hwnd).is_none() {
        return;
    }
    if ch == 0 {
        bar_keyboard_loop(hwnd, 0);
        return;
    }
    // Alt+Espace : menu système, qui n'est pas encore affiché.
    let Some(index) = char::from_u32(ch).and_then(|c| bar_mnemonic(hwnd, c)) else {
        return;
    };
    if let Some(back) = open_bar_menus(hwnd, index, true) {
        bar_keyboard_loop(hwnd, back);
    }
}

/// Barre active au clavier, aucun menu ouvert (Alt seul, F10, Échap depuis
/// un menu) : Gauche et Droite changent de titre, Bas, Haut et Entrée
/// ouvrent son menu, une lettre soulignée ouvre le sien, Échap, Alt ou F10
/// quittent. Les touches sont lues dans l'ordre de la file, et le caractère
/// que TranslateMessage tire d'une touche passe avant les touches suivantes
/// (#3072).
fn bar_keyboard_loop(hwnd: usize, start: usize) {
    use crate::dlls::gui;
    use crate::dlls::user32;
    const WM_ENTERMENULOOP: u32 = 0x0211;
    const WM_EXITMENULOOP: u32 = 0x0212;
    let (menu, entries) = bar_entries(hwnd);
    let n = entries.len();
    if n == 0 {
        return;
    }
    gui::reset_menu_key();
    let mut index = start.min(n - 1);
    unsafe {
        user32::send_message_w(hwnd, WM_ENTERMENULOOP, 0, 0);
        user32::send_message_w(hwnd, WM_INITMENU, menu, 0);
    }
    sync_bar(hwnd, Some(index));
    let interactive = gui::backend_is_interactive();
    loop {
        let mut m: gui::Msg = unsafe { std::mem::zeroed() };
        if interactive {
            if unsafe { user32::get_message_w(&mut m, 0, 0, 0) } <= 0 {
                break;
            }
        } else if unsafe { user32::peek_message_w(&mut m, 0, 0, 0, 1) } == 0 {
            // Sans affichage (tests), la file vide termine la boucle.
            break;
        }
        let open = match m.message {
            gui::WM_KEYDOWN | gui::WM_SYSKEYDOWN => match m.wparam as u32 {
                0x25 => {
                    index = (index + n - 1) % n;
                    sync_bar(hwnd, Some(index));
                    None
                }
                0x27 => {
                    index = (index + 1) % n;
                    sync_bar(hwnd, Some(index));
                    None
                }
                0x26 | 0x28 | 0x0D => Some(index),
                // Échap, Alt, F10 : la barre n'est plus active.
                0x1B | 0x12 | 0x79 => break,
                _ => {
                    unsafe { user32::translate_message(&m) };
                    None
                }
            },
            gui::WM_CHAR | gui::WM_SYSCHAR => {
                char::from_u32(m.wparam as u32).and_then(|c| bar_mnemonic(hwnd, c))
            }
            0x0101 | 0x0105 => None,
            // Un clic referme la barre, puis va où il était destiné.
            0x0201 | 0x0204 | 0x0207 | 0x00A1 | 0x00A4 | 0x00A7 => {
                sync_bar(hwnd, None);
                unsafe { user32::dispatch_message_w(&m) };
                break;
            }
            _ => {
                unsafe {
                    user32::translate_message(&m);
                    user32::dispatch_message_w(&m);
                }
                None
            }
        };
        if let Some(i) = open {
            match open_bar_menus(hwnd, i, true) {
                Some(back) => {
                    index = back;
                    sync_bar(hwnd, Some(index));
                }
                None => break,
            }
        }
    }
    sync_bar(hwnd, None);
    unsafe {
        user32::send_message_w(hwnd, WM_EXITMENULOOP, 0, 0);
    }
}

/// Menu système d'une fenêtre (Restaurer, Déplacer… Fermer), créé à la
/// demande ; les programmes y ajoutent leurs propres commandes.
extern "win64" fn get_system_menu(hwnd: usize, revert: i32) -> usize {
    if revert != 0 {
        let old = lock(menus()).system_menu.remove(&hwnd);
        if let Some(h) = old {
            let mut m = lock(menus());
            destroy_tree(&mut m, h);
        }
        return 0;
    }
    if let Some(h) = lock(menus()).system_menu.get(&hwnd).copied() {
        return h;
    }
    let h = create();
    for (id, text) in system_menu_items() {
        if id == 0 {
            append(h, MF_SEPARATOR, 0, None);
        } else {
            append(h, 0, id as usize, Some(text.to_string()));
        }
    }
    lock(menus()).system_menu.insert(hwnd, h);
    h
}
extern "win64" fn get_menu_default_item(menu: usize, by_pos: u32, _flags: u32) -> u32 {
    let m = lock(menus());
    m.menus
        .get(&menu)
        .and_then(|l| {
            l.iter()
                .enumerate()
                .find(|(_, it)| it.flags & MF_DEFAULT != 0)
        })
        .map_or(
            u32::MAX,
            |(i, it)| if by_pos != 0 { i as u32 } else { it.id },
        )
}
extern "win64" fn set_menu_default_item(menu: usize, item: u32, by_pos: u32) -> i32 {
    let mut m = lock(menus());
    let Some(list) = m.menus.get_mut(&menu) else {
        return 0;
    };
    for (i, it) in list.iter_mut().enumerate() {
        let key = if by_pos != 0 { i as u32 } else { it.id };
        if key == item && item != u32::MAX {
            it.flags |= MF_DEFAULT;
        } else {
            it.flags &= !MF_DEFAULT;
        }
    }
    1
}

/// Exports de user32 qui remplacent les versions vides.
pub fn user32_overrides() -> Exports {
    crate::exports! {
        "CreateMenu" => fn create_menu,
        "CreatePopupMenu" => fn create_menu,
        "DestroyMenu" => fn destroy_menu,
        "IsMenu" => fn is_menu,
        "AppendMenuA" => fn append_menu_a,
        "AppendMenuW" => fn append_menu_w,
        "InsertMenuA" => fn insert_menu_a,
        "InsertMenuW" => fn insert_menu_w,
        "ModifyMenuA" => fn modify_menu_a,
        "ModifyMenuW" => fn modify_menu_w,
        "DeleteMenu" => fn delete_menu,
        "RemoveMenu" => fn remove_menu,
        "GetMenuItemCount" => fn get_menu_item_count,
        "GetMenuItemID" => fn get_menu_item_id,
        "GetSubMenu" => fn get_sub_menu,
        "GetMenuState" => fn get_menu_state,
        "CheckMenuItem" => fn check_menu_item,
        "EnableMenuItem" => fn enable_menu_item,
        "CheckMenuRadioItem" => fn check_menu_radio_item,
        "GetMenuStringA" => fn get_menu_string_a,
        "GetMenuStringW" => fn get_menu_string_w,
        "InsertMenuItemA" => fn insert_menu_item_a,
        "InsertMenuItemW" => fn insert_menu_item_w,
        "SetMenuItemInfoA" => fn set_menu_item_info_a,
        "SetMenuItemInfoW" => fn set_menu_item_info_w,
        "GetMenuItemInfoA" => fn get_menu_item_info_a,
        "GetMenuItemInfoW" => fn get_menu_item_info_w,
        "GetMenu" => fn get_menu,
        "SetMenu" => fn set_menu,
        "DrawMenuBar" => fn draw_menu_bar,
        "GetSystemMenu" => fn get_system_menu,
        "GetMenuDefaultItem" => fn get_menu_default_item,
        "SetMenuDefaultItem" => fn set_menu_default_item,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---------- Barre de menus au clavier (#1760) ----------

    static REC: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());
    static KEYS: Mutex<()> = Mutex::new(());

    extern "win64" fn recorder(hwnd: usize, msg: u32, wp: usize, lp: isize) -> isize {
        if matches!(
            msg,
            0x0111 | 0x0112 | 0x0116 | 0x0117 | 0x0211 | 0x0212 | 0x0401
        ) {
            lock(&REC).push((msg, wp));
        }
        if msg == 0x0401 {
            return 0;
        }
        crate::dlls::gui::def_window_proc(hwnd, msg, wp, lp)
    }

    /// Fenêtre à barre : &Fichier, &Edition, &Outils (sous-menus), A&ide
    /// (commande 102). Rend la fenêtre et les trois sous-menus.
    fn keyboard_window() -> (usize, [usize; 3]) {
        use crate::dlls::gui;
        gui::register_class(
            "WinluxTestMenuClavier1760",
            gui::ClassInfo {
                wnd_proc: recorder as *const () as usize,
                background: 0,
                instance: 0,
            },
        );
        let bar = create();
        let subs = [create(), create(), create()];
        for (i, name) in ["&Fichier", "&Edition", "&Outils"].iter().enumerate() {
            append(subs[i], 0, 200 + i, Some(format!("Commande {i}")));
            append(bar, MF_POPUP, subs[i], Some(name.to_string()));
        }
        append(bar, 0, 102, Some("A&ide".into()));
        let class: Vec<u16> = "WinluxTestMenuClavier1760\0".encode_utf16().collect();
        let hwnd = unsafe {
            crate::dlls::user32::create_window_ex_w(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0x00CF_0000,
                100,
                100,
                400,
                300,
                0,
                bar,
                0,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(hwnd, 0);
        drain(hwnd);
        lock(&REC).clear();
        (hwnd, subs)
    }

    fn drain(hwnd: usize) {
        let mut m: crate::dlls::gui::Msg = unsafe { std::mem::zeroed() };
        while unsafe { crate::dlls::user32::peek_message_w(&mut m, hwnd, 0, 0, 1) } != 0 {}
    }

    fn post(hwnd: usize, msg: u32, wp: usize) {
        unsafe { crate::dlls::user32::post_message_w(hwnd, msg, wp, 1) };
    }

    fn popups_opened() -> Vec<usize> {
        lock(&REC)
            .iter()
            .filter(|(m, _)| *m == 0x0117)
            .map(|&(_, w)| w)
            .collect()
    }

    fn dwp(hwnd: usize, msg: u32, wp: usize, lp: isize) {
        crate::dlls::gui::def_window_proc(hwnd, msg, wp, lp);
    }

    /// Alt+lettre : WM_SYSCHAR (Alt tenu) → WM_SYSCOMMAND SC_KEYMENU avec la
    /// lettre → le menu qui la souligne s'ouvre, majuscule ou minuscule. Une
    /// lettre qu'aucun titre ne souligne n'ouvre rien ; sans Alt, rien.
    #[test]
    fn alt_lettre_ouvre_le_menu_qui_la_souligne_1760() {
        let _k = lock(&KEYS);
        let (hwnd, subs) = keyboard_window();
        let alt = 1isize << 29;
        dwp(hwnd, 0x0106, 'o' as usize, alt | 1);
        assert_eq!(popups_opened(), vec![subs[2]]);
        {
            let rec = lock(&REC);
            assert_eq!(rec[0], (0x0112, 0xF100), "SC_KEYMENU d'abord");
            let init = rec.iter().position(|r| r.0 == 0x0116).expect("WM_INITMENU");
            let popup = rec.iter().position(|r| r.0 == 0x0117).unwrap();
            assert!(init < popup, "WM_INITMENU avant WM_INITMENUPOPUP : {rec:?}");
        }
        lock(&REC).clear();
        dwp(hwnd, 0x0106, 'E' as usize, alt | 1);
        assert_eq!(popups_opened(), vec![subs[1]]);
        lock(&REC).clear();
        dwp(hwnd, 0x0106, 'z' as usize, alt | 1);
        dwp(hwnd, 0x0106, 'f' as usize, 1); // pas d'Alt : un caractère ordinaire
        assert!(popups_opened().is_empty());
        // Titre sans sous-menu : sa commande, en WM_COMMAND.
        dwp(hwnd, 0x0106, 'i' as usize, alt | 1);
        let mut m: crate::dlls::gui::Msg = unsafe { std::mem::zeroed() };
        while unsafe { crate::dlls::user32::peek_message_w(&mut m, hwnd, 0, 0, 1) } != 0 {
            unsafe { crate::dlls::user32::dispatch_message_w(&m) };
        }
        assert!(lock(&REC).contains(&(0x0111, 102)));
        unsafe { crate::dlls::user32::destroy_window(hwnd) };
    }

    /// Alt pressé puis relâché seul active la barre. Les touches en file
    /// sont lues dans leur ordre : Droite, Droite, Bas ouvrent le troisième
    /// menu ; Gauche depuis le premier passe au dernier. Un message posté
    /// avant les touches est distribué avant que le menu s'ouvre.
    #[test]
    fn alt_seul_puis_fleches_dans_l_ordre_de_la_file_1760() {
        let _k = lock(&KEYS);
        let (hwnd, subs) = keyboard_window();
        post(hwnd, 0x0401, 7);
        post(hwnd, 0x0100, 0x27);
        post(hwnd, 0x0100, 0x27);
        post(hwnd, 0x0100, 0x28);
        dwp(hwnd, 0x0104, 0x12, 1);
        dwp(hwnd, 0x0105, 0x12, 1 | (3 << 30));
        {
            let rec = lock(&REC).clone();
            let pos = |m: (u32, usize)| rec.iter().position(|r| *r == m);
            let keymenu = pos((0x0112, 0xF100)).expect("SC_KEYMENU");
            let enter = pos((0x0211, 0)).expect("WM_ENTERMENULOOP de la barre");
            let user = pos((0x0401, 7)).expect("message posté distribué");
            let popup = rec.iter().position(|r| r.0 == 0x0117).expect("menu ouvert");
            let exit = pos((0x0212, 0)).expect("WM_EXITMENULOOP de la barre");
            assert!(
                keymenu < enter && enter < user && user < popup && popup < exit,
                "{rec:?}"
            );
        }
        assert_eq!(popups_opened(), vec![subs[2]]);
        lock(&REC).clear();
        drain(hwnd);
        // Gauche, Gauche depuis le premier titre : A&ide puis Outils.
        post(hwnd, 0x0100, 0x25);
        post(hwnd, 0x0100, 0x25);
        post(hwnd, 0x0100, 0x0D);
        dwp(hwnd, 0x0104, 0x12, 1);
        dwp(hwnd, 0x0105, 0x12, 1 | (3 << 30));
        assert_eq!(popups_opened(), vec![subs[2]], "Gauche, Gauche : Outils");
        unsafe { crate::dlls::user32::destroy_window(hwnd) };
    }

    /// Une lettre tapée dans la barre active ouvre son menu avant que les
    /// touches suivantes, déjà en file, soient lues : le caractère de
    /// TranslateMessage passe devant elles (#3072).
    #[test]
    fn lettre_dans_la_barre_avant_les_touches_suivantes_1760() {
        let _k = lock(&KEYS);
        let (hwnd, subs) = keyboard_window();
        post(hwnd, 0x0100, 0x45); // E
        post(hwnd, 0x0100, 0x27);
        post(hwnd, 0x0100, 0x28);
        dwp(hwnd, 0x0104, 0x79, 1); // F10
        dwp(hwnd, 0x0105, 0x79, 1 | (3 << 30));
        assert_eq!(popups_opened(), vec![subs[1]], "Edition, pas Outils");
        drain(hwnd);
        unsafe { crate::dlls::user32::destroy_window(hwnd) };
    }

    /// Alt tenu pendant une autre touche (Alt+F, Alt+Tab…) ne laisse pas la
    /// barre s'activer au relâchement ; Échap, Alt ou F10 la quittent sans
    /// rien ouvrir.
    #[test]
    fn alt_avec_une_autre_touche_puis_echap_1760() {
        let _k = lock(&KEYS);
        let (hwnd, _) = keyboard_window();
        dwp(hwnd, 0x0104, 0x12, 1);
        dwp(hwnd, 0x0104, 0x46, 1 | (1 << 29));
        dwp(hwnd, 0x0105, 0x12, 1 | (3 << 30));
        assert!(!lock(&REC).contains(&(0x0112, 0xF100)));
        for quit in [0x1B, 0x12, 0x79] {
            lock(&REC).clear();
            post(hwnd, 0x0100, quit);
            post(hwnd, 0x0100, 0x28);
            dwp(hwnd, 0x0104, 0x12, 1);
            dwp(hwnd, 0x0105, 0x12, 1 | (3 << 30));
            let rec = lock(&REC).clone();
            assert!(
                rec.contains(&(0x0211, 0)) && rec.contains(&(0x0212, 0)),
                "{rec:?}"
            );
            assert!(
                popups_opened().is_empty(),
                "touche {quit:#x} : rien d'ouvert"
            );
            drain(hwnd);
        }
        unsafe { crate::dlls::user32::destroy_window(hwnd) };
    }

    #[test]
    fn rectangle_d_un_element_de_la_barre_de_menus_1680() {
        use crate::dlls::gui;
        let class: Vec<u16> = "STATIC\0".encode_utf16().collect();
        let hwnd = unsafe {
            crate::dlls::user32::create_window_ex_w(
                0,
                class.as_ptr(),
                std::ptr::null(),
                0x00CF_0000,
                100,
                100,
                400,
                300,
                0,
                0,
                0,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(hwnd, 0);
        let bar = create();
        append(bar, MF_POPUP, create(), Some("&Fichier".into()));
        append(bar, MF_SEPARATOR, 0, None);
        append(bar, MF_POPUP, create(), Some("&Edition".into()));
        assert_eq!(set_menu(hwnd, bar), 1);
        let (ox, oy) = gui::content_origin(hwnd).unwrap();
        let first = bar_item_rect(hwnd, bar, 0).expect("premier titre");
        assert_eq!((first[0], first[1], first[3]), (ox, oy, oy + BAR_HEIGHT));
        assert!(first[2] > first[0]);
        let second = bar_item_rect(hwnd, bar, 2).expect("titre après le séparateur");
        assert_eq!(second[0], first[2], "suit le premier titre");
        assert_eq!(bar_item_rect(hwnd, bar, 1), None, "séparateur");
        assert_eq!(bar_item_rect(hwnd, bar, 3), None, "hors du menu");
        assert_eq!(bar_item_rect(hwnd, create(), 0), None, "pas la barre");
        unsafe { crate::dlls::user32::destroy_window(hwnd) };
    }

    #[test]
    fn vider_un_menu_par_deletemenu_se_termine() {
        let m = create();
        append(m, 0, 10, Some("Nouvelle session".into()));
        append(m, MF_SEPARATOR, 0, None);
        append(m, 0, 11, Some("Copier tout".into()));
        let mut n = 0;
        while delete_menu(m, 0, MF_BYPOSITION) != 0 {
            n += 1;
            assert!(n < 10, "boucle sans fin");
        }
        assert_eq!(n, 3);
        assert_eq!(get_menu_item_count(m), 0);
        assert_eq!(delete_menu(m, 0, MF_BYPOSITION), 0);
        assert_eq!(get_menu_item_count(0xDEAD), -1);
    }

    #[test]
    fn sous_menus_commandes_et_etats() {
        let root = create();
        let sub = create();
        append(sub, 0, 21, Some("Copier".into()));
        append(root, MF_POPUP, sub, Some("Édition".into()));
        append(root, 0, 30, Some("Quitter".into()));
        assert_eq!(get_sub_menu(root, 0), sub);
        assert_eq!(get_menu_item_id(root, 0), u32::MAX);
        assert_eq!(get_menu_item_id(root, 1), 30);
        // Par commande, cherché aussi dans le sous-menu.
        assert_eq!(check_menu_item(root, 21, MF_CHECKED), 0);
        assert_eq!(get_menu_state(root, 21, 0) & MF_CHECKED, MF_CHECKED);
        assert_eq!(enable_menu_item(root, 30, MF_GRAYED), 0);
        assert_eq!(get_menu_state(root, 30, 0) & MF_GRAYED, MF_GRAYED);
        assert_eq!(check_menu_item(root, 99, MF_CHECKED), u32::MAX);
        assert!(insert(root, 30, 0, 29, Some("Avant".into())));
        assert_eq!(get_menu_item_id(root, 1), 29);
        // Supprimer le sous-menu par position le détruit.
        assert_eq!(delete_menu(root, 0, MF_BYPOSITION), 1);
        assert_eq!(is_menu(sub), 0);
    }

    /// Notepad++ traduit les titres de sa barre par ModifyMenu sans
    /// MF_POPUP : chaque titre doit garder son sous-menu (#709).
    #[test]
    fn modifier_le_titre_d_un_menu_garde_son_sous_menu() {
        let root = create();
        let sub = create();
        append(sub, 0, 21, Some("Copy".into()));
        append(root, MF_POPUP, sub, Some("&Edit".into()));
        let fr: Vec<u16> = "&Édition\0".encode_utf16().collect();
        assert_eq!(
            unsafe { modify_menu_w(root, 0, MF_BYPOSITION, 0, fr.as_ptr()) },
            1
        );
        assert_eq!(get_sub_menu(root, 0), sub);
        assert_eq!(get_menu_item_id(root, 0), u32::MAX);
        let mut buf = [0u16; 32];
        let n = unsafe { get_menu_string_w(root, 0, buf.as_mut_ptr(), 32, MF_BYPOSITION) };
        assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "&Édition");

        // Par commande, l'ordre des éléments décide : le « + » de la barre
        // (même commande que Fichier > Nouveau) vient après.
        append(root, 0, 21, Some("+".into()));
        let copie: Vec<u16> = "Copier\0".encode_utf16().collect();
        assert_eq!(unsafe { modify_menu_w(root, 21, 0, 21, copie.as_ptr()) }, 1);
        let n = unsafe { get_menu_string_w(sub, 0, buf.as_mut_ptr(), 32, MF_BYPOSITION) };
        assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "Copier");
        let n = unsafe { get_menu_string_w(root, 1, buf.as_mut_ptr(), 32, MF_BYPOSITION) };
        assert_eq!(String::from_utf16_lossy(&buf[..n as usize]), "+");
    }

    #[test]
    fn menu_systeme_par_fenetre() {
        let h = get_system_menu(0x7777, 0);
        assert!(h != 0);
        assert_eq!(get_system_menu(0x7777, 0), h);
        assert_eq!(get_menu_item_count(h), 7);
        append(h, 0, 0x150, Some("Nouvelle session".into()));
        assert_eq!(get_menu_item_count(h), 8);
        assert_eq!(get_system_menu(0x7777, 1), 0);
        assert_eq!(is_menu(h), 0);
    }
}
