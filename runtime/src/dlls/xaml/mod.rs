//! Couche XAML de Winlux (Forgejo #46) : `Windows.UI.Xaml`, pour le vrai
//! client OneDrive (React Native pour Windows posé sur des îlots XAML).
//!
//! Le cadre compte 855 classes et 8 589 méthodes. Plutôt que d'écrire
//! chaque vtable, un moteur générique sert tous les objets à partir de
//! `table.txt`, générée par `scripts/xaml-table.py` depuis les métadonnées
//! publiques du SDK :
//!
//! - toutes les vtables pointent vers les mêmes trampolins, un par rang
//!   (`winlux_xaml_stubs`) : le rang et les registres d'appel arrivent à
//!   [`dispatch`], qui retrouve l'interface par le morceau d'objet
//!   (« tear-off ») sur lequel l'appel est fait, puis la méthode et ses
//!   paramètres dans la table ;
//! - `get_X` / `put_X` lisent et écrivent un sac de propriétés, `add_X` /
//!   `remove_X` tiennent les gestionnaires d'événements, les interfaces
//!   `IVector<T>` / `IIterable<T>` sont servies par une liste ;
//! - les méthodes propres (démarrage, mise en page…) sont écrites dans
//!   [`classes`] ; toute autre méthode est notée une fois au journal et
//!   rend E_NOTIMPL, ce qui montre exactement ce que le programme utilise.
//!
//! Classes composables (Learn, « Composable classes ») : un objet créé avec
//! un objet extérieur (`outer`) lui renvoie QueryInterface, AddRef et
//! Release, sauf par son IInspectable « intérieur », non délégant.

// Une partie des accesseurs sert aux étapes suivantes (rendu, événements).
#![allow(dead_code)]

pub mod classes;
pub mod colors;
pub mod reader;
pub mod render;
pub mod storage;
pub mod table;
pub mod theme;

use crate::dlls::comobj::{
    guid_str, Guid, E_INVALIDARG, E_NOINTERFACE, E_NOTIMPL, E_POINTER, S_OK,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Rang d'interface des morceaux « interface privée inconnue ».
const OPAQUE: usize = usize::MAX - 1;

/// Nombre de trampolins : au-delà de la plus longue interface de la table
/// (129 méthodes) plus les 6 d'IInspectable.
const STUBS: usize = 160;

core::arch::global_asm!(
    ".text",
    ".globl winlux_xaml_stubs",
    ".p2align 4",
    "winlux_xaml_stubs:",
    ".set winlux_xaml_i, 0",
    ".rept 160",
    // mov eax, imm32 ; jmp rel32 (octets écrits à la main : la syntaxe
    // Intel prendrait le symbole pour une adresse mémoire).
    ".byte 0xB8",
    ".long winlux_xaml_i",
    ".byte 0xE9",
    ".long winlux_xaml_common - . - 4",
    ".p2align 4",
    ".set winlux_xaml_i, winlux_xaml_i + 1",
    ".endr",
    "winlux_xaml_common:",
    "push rbp",
    "mov rbp, rsp",
    "sub rsp, 112",
    "mov qword ptr [rsp+32], rcx",
    "mov qword ptr [rsp+40], rdx",
    "mov qword ptr [rsp+48], r8",
    "mov qword ptr [rsp+56], r9",
    "movq qword ptr [rsp+64], xmm0",
    "movq qword ptr [rsp+72], xmm1",
    "movq qword ptr [rsp+80], xmm2",
    "movq qword ptr [rsp+88], xmm3",
    // Cinquième argument et suivants : au-dessus de l'adresse de retour et
    // des 32 octets réservés par l'appelant.
    "lea r10, [rbp+48]",
    "mov qword ptr [rsp+96], r10",
    "mov ecx, eax",
    "lea rdx, [rsp+32]",
    "call {dispatch}",
    "leave",
    "ret",
    dispatch = sym dispatch,
);

extern "C" {
    static winlux_xaml_stubs: u8;
}

/// Registres et pile de l'appel, recopiés par le trampolin.
#[repr(C)]
pub struct Frame {
    int: [u64; 4],
    xmm: [u64; 4],
    stack: *const u64,
}

impl Frame {
    /// Position d'ABI `p` (0 = this) lue comme entier.
    pub fn int(&self, p: usize) -> u64 {
        if p < 4 {
            self.int[p]
        } else {
            unsafe { *self.stack.add(p - 4) }
        }
    }
    /// Position d'ABI `p` lue comme flottant (bits bruts).
    pub fn float_bits(&self, p: usize) -> u64 {
        if p < 4 {
            self.xmm[p]
        } else {
            unsafe { *self.stack.add(p - 4) }
        }
    }
}

fn vtable() -> usize {
    static V: OnceLock<usize> = OnceLock::new();
    *V.get_or_init(|| {
        let base = unsafe { &winlux_xaml_stubs as *const u8 as usize };
        let v: Vec<usize> = (0..STUBS).map(|k| base + 16 * k).collect();
        Box::leak(v.into_boxed_slice()).as_ptr() as usize
    })
}

/// Morceau d'objet : ce que voit le programme comme pointeur d'interface.
#[repr(C)]
pub struct Tear {
    vtbl: usize,
    obj: *const Obj,
    /// Rang de l'interface dans la table, ou `usize::MAX` pour IInspectable.
    iface: usize,
    /// IInspectable intérieur (non délégant) d'un objet composé.
    inner: bool,
}

/// Morceau d'une interface hors table : le morceau, puis son IID.
#[repr(C)]
struct NativeTear {
    tear: Tear,
    iid: Guid,
}

/// Valeur d'une propriété ou d'un élément de liste.
pub enum Val {
    Raw(Vec<u8>),
    /// HSTRING possédée (dupliquée).
    Str(usize),
    /// Objet COM retenu (AddRef).
    Obj(usize),
}

impl Drop for Val {
    fn drop(&mut self) {
        unsafe {
            match *self {
                Val::Str(h) if h != 0 => {
                    crate::dlls::electron_win32::WindowsDeleteString(h);
                }
                Val::Obj(p) if p != 0 => {
                    release(p);
                }
                _ => {}
            }
        }
    }
}

impl Val {
    pub fn clone_val(&self) -> Val {
        unsafe {
            match *self {
                Val::Raw(ref b) => Val::Raw(b.clone()),
                Val::Str(h) => Val::Str(dup_hstring(h)),
                Val::Obj(p) => {
                    if p != 0 {
                        add_ref(p);
                    }
                    Val::Obj(p)
                }
            }
        }
    }
    pub fn as_obj(&self) -> usize {
        match *self {
            Val::Obj(p) => p,
            _ => 0,
        }
    }
    pub fn as_raw_u64(&self) -> Option<u64> {
        match self {
            Val::Raw(b) if b.len() <= 8 => {
                let mut a = [0u8; 8];
                a[..b.len()].copy_from_slice(b);
                Some(u64::from_le_bytes(a))
            }
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Val::Raw(b) if b.len() == 8 => Some(f64::from_le_bytes(b[..8].try_into().ok()?)),
            Val::Raw(b) if b.len() == 4 => Some(f32::from_le_bytes(b[..4].try_into().ok()?) as f64),
            _ => None,
        }
    }
    pub fn text(&self) -> String {
        match *self {
            Val::Str(h) => unsafe {
                String::from_utf16_lossy(crate::dlls::electron_win32::hstring_slice(h))
            },
            _ => String::new(),
        }
    }
}

#[derive(Default)]
pub struct State {
    pub props: HashMap<String, Val>,
    /// (jeton, événement, gestionnaire retenu).
    pub events: Vec<(i64, String, usize)>,
    pub items: Vec<Val>,
    /// Entrées d'un `IMap<K, V>`, dans l'ordre d'insertion.
    pub map: Vec<(Val, Val)>,
    /// Position d'un itérateur.
    pub cursor: usize,
}

pub struct Obj {
    refs: AtomicU32,
    /// Nom de classe Windows Runtime (`factory:Nom` pour une fabrique).
    pub class: String,
    /// IUnknown contrôlant d'un objet composé, 0 sinon.
    pub outer: usize,
    tears: Vec<Tear>,
    inner_tear: Tear,
    /// Morceaux des interfaces COM hors table (interopérabilité,
    /// IWeakReferenceSource), dérivées d'IUnknown seul : servies par
    /// `classes::native_call`. Un par IID, à adresse fixe : la boîte garde
    /// l'adresse quand le vecteur grandit.
    #[allow(clippy::vec_box)]
    natives: Mutex<Vec<Box<NativeTear>>>,
    /// Cible des références faibles de l'objet, créée à la première
    /// demande.
    pub weak: OnceLock<std::sync::Arc<crate::dlls::weak_ref::WeakControl>>,
    pub state: Mutex<State>,
}

pub(crate) unsafe fn vfn(p: usize, slot: usize) -> usize {
    *((*(p as *const usize)) as *const usize).add(slot)
}

pub unsafe fn add_ref(p: usize) -> u32 {
    let f: unsafe extern "win64" fn(usize) -> u32 = std::mem::transmute(vfn(p, 1));
    f(p)
}

pub unsafe fn release(p: usize) -> u32 {
    let f: unsafe extern "win64" fn(usize) -> u32 = std::mem::transmute(vfn(p, 2));
    f(p)
}

pub unsafe fn query(p: usize, iid: &Guid) -> Option<usize> {
    let f: unsafe extern "win64" fn(usize, *const Guid, *mut usize) -> i32 =
        std::mem::transmute(vfn(p, 0));
    let mut out = 0usize;
    (f(p, iid, &mut out) >= 0 && out != 0).then_some(out)
}

pub unsafe fn dup_hstring(h: usize) -> usize {
    let mut out = 0usize;
    crate::dlls::electron_win32::WindowsDuplicateString(h, &mut out);
    out
}

pub unsafe fn new_hstring(s: &str) -> usize {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut out = 0usize;
    crate::dlls::electron_win32::WindowsCreateString(w.as_ptr(), w.len() as u32, &mut out);
    out
}

const IID_IUNKNOWN: Guid = crate::dlls::comobj::IID_IUNKNOWN;
const IID_IINSPECTABLE: Guid = crate::dlls::comobj::guid(
    0xAF86_E2E0,
    0xB12D,
    0x4C6A,
    [0x9C, 0x5A, 0xD7, 0xAA, 0x65, 0x10, 0x1E, 0x90],
);
const IID_IAGILEOBJECT: Guid = crate::dlls::comobj::guid(
    0x94EA_2B94,
    0xE9CC,
    0x49E0,
    [0xC0, 0xFF, 0xEE, 0x64, 0xCA, 0x8F, 0x5B, 0x90],
);

/// Crée un objet de la classe `class` (ou d'une liste d'interfaces
/// donnée), composé avec `outer` s'il n'est pas nul. Rend l'objet ; le
/// programme reçoit `default_ptr` (une référence).
pub fn new_object(class: &str, ifaces: Vec<usize>, outer: usize) -> &'static Obj {
    let obj = Box::leak(Box::new(Obj {
        refs: AtomicU32::new(1),
        class: class.to_string(),
        outer,
        tears: Vec::with_capacity(ifaces.len().max(1)),
        inner_tear: Tear {
            vtbl: 0,
            obj: std::ptr::null(),
            iface: usize::MAX,
            inner: true,
        },
        natives: Mutex::new(Vec::new()),
        weak: OnceLock::new(),
        state: Mutex::new(State::default()),
    }));
    let p = obj as *const Obj;
    let v = vtable();
    obj.inner_tear.vtbl = v;
    obj.inner_tear.obj = p;
    if ifaces.is_empty() {
        obj.tears.push(Tear {
            vtbl: v,
            obj: p,
            iface: usize::MAX,
            inner: false,
        });
    }
    for i in ifaces {
        obj.tears.push(Tear {
            vtbl: v,
            obj: p,
            iface: i,
            inner: false,
        });
    }
    obj
}

/// Objet d'une classe de la table.
pub fn new_instance(class: &str, outer: usize) -> &'static Obj {
    let t = table::get();
    new_object(class, t.class_ifaces(class), outer)
}

impl Obj {
    /// Pointeur d'interface par défaut (sans AddRef).
    pub fn default_ptr(&self) -> usize {
        &self.tears[0] as *const Tear as usize
    }
    /// Pointeur « interface privée inconnue » pour `iid`.
    pub fn opaque_ptr(&self, iid: &Guid) -> usize {
        let mut n = self.natives.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = n.iter().find(|t| t.iid == *iid) {
            return &**t as *const NativeTear as usize;
        }
        let t = Box::new(NativeTear {
            tear: Tear {
                vtbl: vtable(),
                obj: self as *const Obj,
                iface: OPAQUE,
                inner: false,
            },
            iid: *iid,
        });
        let p = &*t as *const NativeTear as usize;
        n.push(t);
        p
    }
    pub fn inner_ptr(&self) -> usize {
        &self.inner_tear as *const Tear as usize
    }
    /// Pointeur sur l'interface `name` de l'objet, s'il l'a (sans AddRef).
    pub fn iface_ptr(&self, name: &str) -> Option<usize> {
        let t = table::get();
        let idx = *t.iface_by_name.get(name)?;
        self.tears
            .iter()
            .find(|x| x.iface == idx)
            .map(|x| x as *const Tear as usize)
    }
    fn find_iid(&self, iid: &Guid) -> Option<usize> {
        if *iid == IID_IUNKNOWN || *iid == IID_IINSPECTABLE || *iid == IID_IAGILEOBJECT {
            return Some(self.default_ptr());
        }
        let t = table::get();
        self.tears
            .iter()
            .find(|x| x.iface != usize::MAX && t.ifaces[x.iface].iid == *iid)
            .map(|x| x as *const Tear as usize)
    }
    pub fn refs(&self) -> &AtomicU32 {
        &self.refs
    }
    pub fn add_ref_self(&self) -> u32 {
        self.refs.fetch_add(1, Ordering::AcqRel) + 1
    }
    pub fn release_self(&self) -> u32 {
        let n = self.refs.fetch_sub(1, Ordering::AcqRel) - 1;
        if n == 0 {
            if let Some(w) = self.weak.get() {
                if !w.release_last(&self.refs) {
                    return 0;
                }
            }
            // L'objet lui-même reste alloué (un pointeur égaré ne lira pas
            // de mémoire rendue) ; ses valeurs sont libérées.
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.props.clear();
            s.items.clear();
            s.map.clear();
            let events = std::mem::take(&mut s.events);
            drop(s);
            for (_, _, h) in events {
                unsafe { release(h) };
            }
        }
        n
    }
    pub fn prop(&self, name: &str) -> Option<Val> {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.props.get(name).map(|v| v.clone_val())
    }
    pub fn set_prop(&self, name: &str, v: Val) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.props.insert(name.to_string(), v);
    }
    /// Gestionnaires (retenus) de l'événement `name`.
    pub fn handlers(&self, name: &str) -> Vec<usize> {
        let s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        s.events
            .iter()
            .filter(|e| e.1 == name)
            .map(|e| {
                unsafe { add_ref(e.2) };
                e.2
            })
            .collect()
    }
}

/// Objet derrière un pointeur d'interface du moteur, s'il en est un.
pub unsafe fn obj_of(p: usize) -> Option<&'static Obj> {
    if p == 0 || *(p as *const usize) != vtable() {
        return None;
    }
    let t = &*(p as *const Tear);
    Some(&*t.obj)
}

/// Objet du moteur derrière `p`, même quand `p` est l'extérieur d'un objet
/// composé (une vue de React Native) : QueryInterface vers
/// IDependencyObject, que l'extérieur délègue à l'intérieur.
pub unsafe fn engine_obj(p: usize) -> Option<&'static Obj> {
    if let Some(o) = obj_of(p) {
        return Some(o);
    }
    if p == 0 {
        return None;
    }
    let iid = table::get().iface("Windows.UI.Xaml.IDependencyObject")?.iid;
    let q = query(p, &iid)?;
    let o = obj_of(q);
    release(q);
    o
}

/// Note une fois au journal qu'une méthode n'est pas encore servie.
pub fn not_served(iface: &str, method: &str, class: &str) {
    static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let key = format!("{iface}.{method}");
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if !seen.contains(&key) {
        seen.push(key);
        crate::log_warn!(
            "xaml",
            "Windows.UI.Xaml : {iface}.{method} pas encore servie (objet {class})"
        );
    }
}

/// Appel en cours : arguments décodés selon la table.
pub struct Call<'a> {
    pub frame: &'a Frame,
    pub obj: &'static Obj,
    pub this: usize,
    pub iface: &'static table::Iface,
    pub method: &'static table::Method,
    /// Position d'ABI de chaque paramètre.
    pos: Vec<usize>,
}

impl Call<'_> {
    pub fn param(&self, i: usize) -> &table::Param {
        &self.method.params[i]
    }
    /// Valeur entière brute du paramètre `i`.
    pub fn raw(&self, i: usize) -> u64 {
        self.frame.int(self.pos[i])
    }
    /// Second mot d'un paramètre tableau (pointeur).
    pub fn raw2(&self, i: usize) -> u64 {
        self.frame.int(self.pos[i] + 1)
    }
    pub fn f64(&self, i: usize) -> f64 {
        let b = self.frame.float_bits(self.pos[i]);
        if self.param(i).code == b'f' {
            f32::from_bits(b as u32) as f64
        } else {
            f64::from_bits(b)
        }
    }
    /// Valeur d'entrée du paramètre `i`, retenue (chaîne dupliquée, objet
    /// AddRef).
    pub fn value(&self, i: usize) -> Val {
        let p = self.param(i);
        unsafe {
            match p.code {
                b's' => Val::Str(dup_hstring(self.raw(i) as usize)),
                b'o' => {
                    let o = self.raw(i) as usize;
                    if o != 0 {
                        add_ref(o);
                    }
                    Val::Obj(o)
                }
                b'f' | b'd' => Val::Raw(match p.code {
                    b'f' => (self.f64(i) as f32).to_le_bytes().to_vec(),
                    _ => self.f64(i).to_le_bytes().to_vec(),
                }),
                _ if p.by_pointer() => {
                    let src = self.raw(i) as *const u8;
                    if src.is_null() {
                        Val::Raw(vec![0; p.size])
                    } else {
                        Val::Raw(std::slice::from_raw_parts(src, p.size).to_vec())
                    }
                }
                _ => Val::Raw(self.raw(i).to_le_bytes()[..p.size.min(8)].to_vec()),
            }
        }
    }
    /// Écrit `v` dans le paramètre de sortie `i` (référence donnée à
    /// l'appelant). Rend E_POINTER si le pointeur est nul.
    pub fn out(&self, i: usize, v: Option<&Val>) -> i32 {
        let p = *self.param(i);
        let dst = self.raw(i) as *mut u8;
        if dst.is_null() {
            return E_POINTER;
        }
        unsafe {
            match (p.code, v) {
                (b's', Some(Val::Str(h))) => *(dst as *mut usize) = dup_hstring(*h),
                // L'ABI WinRT veut un pointeur de l'interface déclarée (par
                // défaut pour une classe) : FromElement rend un
                // AutomationPeer, appelé ensuite par les entrées de
                // IAutomationPeer (Forgejo #486). Sinon, tel quel.
                (b'o', Some(Val::Obj(o))) => {
                    let q = if *o != 0 {
                        declared_iid(p.ty).and_then(|iid| query(*o, &iid))
                    } else {
                        None
                    };
                    match q {
                        Some(q) => *(dst as *mut usize) = q,
                        None => {
                            if *o != 0 {
                                add_ref(*o);
                            }
                            *(dst as *mut usize) = *o;
                        }
                    }
                }
                (_, Some(Val::Raw(b))) if !matches!(p.code, b's' | b'o') => {
                    std::ptr::write_bytes(dst, 0, p.size);
                    std::ptr::copy_nonoverlapping(b.as_ptr(), dst, b.len().min(p.size));
                }
                _ => std::ptr::write_bytes(dst, 0, p.size),
            }
        }
        S_OK
    }
    pub fn out_obj(&self, i: usize, ptr: usize) -> i32 {
        // `ptr` est rendu avec une référence en plus.
        let v = Val::Obj(ptr);
        let r = self.out(i, Some(&v));
        std::mem::forget(v);
        r
    }
    pub fn out_raw(&self, i: usize, bytes: &[u8]) -> i32 {
        self.out(i, Some(&Val::Raw(bytes.to_vec())))
    }
}

/// IID de l'interface que l'ABI attend pour un paramètre objet de type
/// `ty` : l'interface par défaut d'une classe, l'interface elle-même, rien
/// pour Object.
fn declared_iid(ty: &str) -> Option<Guid> {
    let t = table::get();
    let name = match t.classes.get(ty) {
        Some(c) => c.default,
        None => ty,
    };
    t.iface(name).map(|i| i.iid)
}

/// Point d'entrée de tous les trampolins.
extern "win64" fn dispatch(slot: u32, frame: *const Frame) -> i32 {
    let frame = unsafe { &*frame };
    let this = frame.int[0] as usize;
    if this == 0 {
        return E_POINTER;
    }
    let tear = unsafe { &*(this as *const Tear) };
    let obj = unsafe { &*tear.obj };
    let slot = slot as usize;
    // IUnknown : un objet composé délègue à l'extérieur, sauf par
    // l'IInspectable intérieur.
    if slot < 3 && obj.outer != 0 && !tear.inner {
        unsafe {
            let f: unsafe extern "win64" fn(usize, u64, u64) -> i32 =
                std::mem::transmute(vfn(obj.outer, slot));
            return f(obj.outer, frame.int[1], frame.int[2]);
        }
    }
    // Interface privée : peut-être dérivée d'IUnknown seul, ses entrées
    // 3 à 5 ne sont alors pas celles d'IInspectable. Rien n'est écrit.
    if tear.iface == OPAQUE && slot >= 3 {
        let iid = unsafe { (*(this as *const NativeTear)).iid };
        if let Some(hr) = classes::native_call(obj, &iid, slot, frame) {
            return hr;
        }
        not_served(&guid_str(&iid), &format!("entrée {slot}"), &obj.class);
        return E_NOTIMPL;
    }
    match slot {
        0 => unsafe {
            let iid = frame.int[1] as *const Guid;
            let out = frame.int[2] as *mut usize;
            if out.is_null() {
                return E_POINTER;
            }
            *out = 0;
            if iid.is_null() {
                return E_INVALIDARG;
            }
            let iid = &*iid;
            // L'intérieur répond IUnknown/IInspectable par lui-même.
            if tear.inner && (*iid == IID_IUNKNOWN || *iid == IID_IINSPECTABLE) {
                obj.add_ref_self();
                *out = this;
                return S_OK;
            }
            match obj.find_iid(iid).or_else(|| classes::extra_iface(obj, iid)) {
                Some(p) => {
                    // Un morceau d'objet composé délègue AddRef et Release à
                    // l'extérieur : la référence rendue est donc celle de
                    // l'extérieur, même demandée par l'intérieur.
                    if obj.outer != 0 {
                        add_ref(obj.outer);
                    } else {
                        obj.add_ref_self();
                    }
                    *out = p;
                    S_OK
                }
                None => {
                    log_no_iface(&obj.class, iid);
                    E_NOINTERFACE
                }
            }
        },
        1 => obj.add_ref_self() as i32,
        2 => obj.release_self() as i32,
        // IInspectable::GetIids
        3 => unsafe {
            let count = frame.int[1] as *mut u32;
            let out = frame.int[2] as *mut usize;
            if count.is_null() || out.is_null() {
                return E_POINTER;
            }
            let t = table::get();
            let iids: Vec<Guid> = obj
                .tears
                .iter()
                .filter(|x| x.iface != usize::MAX)
                .map(|x| t.ifaces[x.iface].iid)
                .collect();
            let mem = crate::dlls::ole32::co_task_mem_alloc(iids.len().max(1) * 16) as *mut Guid;
            if !mem.is_null() {
                std::ptr::copy_nonoverlapping(iids.as_ptr(), mem, iids.len());
            }
            *count = iids.len() as u32;
            *out = mem as usize;
            S_OK
        },
        // IInspectable::GetRuntimeClassName
        4 => unsafe {
            let out = frame.int[1] as *mut usize;
            if out.is_null() {
                return E_POINTER;
            }
            *out = new_hstring(obj.class.trim_start_matches("factory:"));
            S_OK
        },
        // IInspectable::GetTrustLevel : BaseTrust.
        5 => unsafe {
            let out = frame.int[1] as *mut u32;
            if !out.is_null() {
                *out = 0;
            }
            S_OK
        },
        _ => {
            if tear.iface == usize::MAX {
                return E_NOTIMPL;
            }
            let t = table::get();
            let iface = &t.ifaces[tear.iface];
            let Some(method) = iface.methods.get(slot - 6) else {
                return E_NOTIMPL;
            };
            let mut pos = Vec::with_capacity(method.params.len());
            let mut p = 1;
            for prm in &method.params {
                pos.push(p);
                p += prm.slots();
            }
            let call = Call {
                frame,
                obj,
                this,
                iface,
                method,
                pos,
            };
            let hr = classes::call(&call);
            if render::changes_tree(method.name) {
                render::mark_dirty();
            }
            if trace_on() {
                // Nom de la propriété de dépendance en premier argument.
                let dp = match method.params.first() {
                    Some(p) if p.code == b'o' && p.dir == b'>' => {
                        unsafe { obj_of(frame.int(1) as usize) }
                            .filter(|o| o.class == "Windows.UI.Xaml.DependencyProperty")
                            .and_then(|o| o.prop("Name"))
                            .map(|v| format!(" ({})", v.text()))
                            .unwrap_or_default()
                    }
                    _ => String::new(),
                };
                eprintln!(
                    "winlux[xaml] {} {}.{}{dp} -> {:#x}",
                    obj.class, iface.name, method.name, hr as u32
                );
            }
            hr
        }
    }
}

/// WINLUX_XAML_TRACE=1 : chaque appel servi par le moteur est écrit sur
/// la sortie d'erreur.
pub(crate) fn trace_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("WINLUX_XAML_TRACE").is_some_and(|v| v != "0"))
}

fn log_no_iface(class: &str, iid: &Guid) {
    static SEEN: Mutex<Vec<(String, Guid)>> = Mutex::new(Vec::new());
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.iter().any(|(c, g)| c == class && g == iid) {
        return;
    }
    seen.push((class.to_string(), *iid));
    let t = table::get();
    let name = t
        .iface_by_iid
        .get(iid)
        .map(|&i| t.ifaces[i].name)
        .unwrap_or("?");
    crate::log_warn!(
        "xaml",
        "Windows.UI.Xaml : {class} n'a pas l'interface {} ({name})",
        guid_str(iid)
    );
}

/// Comportement générique d'une méthode : propriétés, événements, listes.
pub fn generic(c: &Call) -> i32 {
    let name = c.method.name;
    let params = &c.method.params;
    // Les collections d'abord : leur get_Size n'est pas une propriété.
    if let Some(r) = collection(c) {
        return r;
    }
    if let Some(prop) = name.strip_prefix("get_") {
        if params.len() == 1 && params[0].dir == b'<' {
            let mut v = c.obj.prop(prop);
            if v.is_none() && params[0].code == b'o' {
                // Les propriétés collections (Resources, Children…) ne sont
                // jamais nulles : la collection est créée à la première
                // lecture.
                if let Some(p) = default_collection(params[0].ty) {
                    c.obj.set_prop(prop, Val::Obj(p));
                    v = c.obj.prop(prop);
                }
            }
            return c.out(0, v.as_ref());
        }
    }
    if let Some(prop) = name.strip_prefix("put_") {
        if params.len() == 1 && params[0].dir == b'>' {
            c.obj.set_prop(prop, c.value(0));
            return S_OK;
        }
    }
    if let Some(ev) = name.strip_prefix("add_") {
        if params.len() == 2 && params[0].code == b'o' {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let token = NEXT.fetch_add(1, Ordering::Relaxed) as i64;
            let h = c.raw(0) as usize;
            if h != 0 {
                unsafe { add_ref(h) };
                let mut s = c.obj.state.lock().unwrap_or_else(|e| e.into_inner());
                s.events.push((token, ev.to_string(), h));
            }
            return c.out_raw(1, &token.to_le_bytes());
        }
    }
    if name.starts_with("remove_") && params.len() == 1 {
        let token = c.raw(0) as i64;
        let mut s = c.obj.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = s.events.iter().position(|e| e.0 == token) {
            let (_, _, h) = s.events.remove(i);
            drop(s);
            unsafe { release(h) };
        }
        return S_OK;
    }
    // Méthode sans sortie (InvalidateMeasure, UpdateLayout, Focus…) :
    // acceptée sans effet, notée une fois. Rendre E_NOTIMPL ferait lever
    // une exception au programme pour une action sans résultat.
    if params.iter().all(|p| p.dir == b'>' || p.dir == b'[') {
        not_served(
            c.iface.name,
            name,
            &format!("{}, acceptée sans effet", c.obj.class),
        );
        return S_OK;
    }
    not_served(c.iface.name, name, &c.obj.class);
    // Les sorties restent définies : zéro, chaîne vide, objet nul.
    for (i, p) in params.iter().enumerate() {
        if p.dir == b'<' {
            c.out(i, None);
        }
    }
    E_NOTIMPL
}

/// Collection neuve (une référence) pour une propriété de type `ty`, si ce
/// type est une collection : classe de la table qui implémente `IVector`,
/// `IMap` ou `IObservableVector`, ou l'une de ces interfaces.
fn default_collection(ty: &str) -> Option<usize> {
    const KINDS: [&str; 3] = [
        "Windows.Foundation.Collections.IVector`1<",
        "Windows.Foundation.Collections.IMap`2<",
        "Windows.Foundation.Collections.IObservableVector`1<",
    ];
    let t = table::get();
    if KINDS.iter().any(|k| ty.starts_with(k)) {
        let mut ifaces = Vec::new();
        if let Some(&i) = t.iface_by_name.get(ty) {
            ifaces.push(i);
        }
        // L'IIterable qui va avec.
        let iter = if let Some(e) = ty
            .strip_prefix("Windows.Foundation.Collections.IMap`2<")
            .and_then(|r| r.strip_suffix('>'))
        {
            format!("Windows.Foundation.Collections.IIterable`1<Windows.Foundation.Collections.IKeyValuePair`2<{e}>>")
        } else {
            let e = ty.split_once('<')?.1.strip_suffix('>')?;
            if ty.contains("IObservableVector") {
                if let Some(&i) = t
                    .iface_by_name
                    .get(format!("Windows.Foundation.Collections.IVector`1<{e}>").as_str())
                {
                    ifaces.push(i);
                }
            }
            format!("Windows.Foundation.Collections.IIterable`1<{e}>")
        };
        if let Some(&i) = t.iface_by_name.get(iter.as_str()) {
            ifaces.push(i);
        }
        return Some(new_object(ty, ifaces, 0).default_ptr());
    }
    let class = t.classes.get(ty)?;
    let is_collection = t.class_ifaces(ty).iter().any(|&i| {
        let n = t.ifaces[i].name;
        KINDS.iter().any(|k| n.starts_with(k))
    });
    if !is_collection || class.name.is_empty() {
        return None;
    }
    Some(new_instance(ty, 0).default_ptr())
}

/// Clé comparable d'une valeur d'`IMap` : texte d'une chaîne emballée
/// (IPropertyValue), sinon identité de l'objet.
pub(crate) fn map_key(v: &Val) -> String {
    match *v {
        Val::Str(_) => format!("s:{}", v.text()),
        Val::Raw(ref b) => format!("r:{b:?}"),
        Val::Obj(p) => unsafe { boxed_text(p) }
            .map(|t| format!("s:{t}"))
            .unwrap_or_else(|| format!("o:{:x}", unsafe { identity(p) })),
    }
}

/// IPropertyValue {4BD682DD-7554-40E9-9A9B-82654EDE7E62} de type String
/// (12) : son texte.
unsafe fn boxed_text(p: usize) -> Option<String> {
    const IID_IPROPERTYVALUE: Guid = crate::dlls::comobj::guid(
        0x4BD6_82DD,
        0x7554,
        0x40E9,
        [0x9A, 0x9B, 0x82, 0x65, 0x4E, 0xDE, 0x7E, 0x62],
    );
    if p == 0 {
        return None;
    }
    let pv = query(p, &IID_IPROPERTYVALUE)?;
    let get_type: unsafe extern "win64" fn(usize, *mut i32) -> i32 =
        std::mem::transmute(vfn(pv, 6));
    let mut ty = 0;
    let mut out = None;
    if get_type(pv, &mut ty) >= 0 && ty == 12 {
        // GetString : 20e entrée (après les 12 lectures scalaires).
        let get_string: unsafe extern "win64" fn(usize, *mut usize) -> i32 =
            std::mem::transmute(vfn(pv, 19));
        let mut h = 0usize;
        if get_string(pv, &mut h) >= 0 {
            out = Some(String::from_utf16_lossy(
                crate::dlls::electron_win32::hstring_slice(h),
            ));
            crate::dlls::electron_win32::WindowsDeleteString(h);
        }
    }
    release(pv);
    out
}

/// IUnknown canonique d'un objet (pour comparer deux pointeurs).
pub(crate) unsafe fn identity(p: usize) -> usize {
    if p == 0 {
        return 0;
    }
    match query(p, &IID_IUNKNOWN) {
        Some(u) => {
            release(u);
            u
        }
        None => p,
    }
}

/// `IMap<K, V>` et `IMapView<K, V>` sur les entrées de l'objet.
fn map(c: &Call) -> Option<i32> {
    let iface = c.iface.name;
    let kv = iface
        .strip_prefix("Windows.Foundation.Collections.IMap`2<")
        .or_else(|| iface.strip_prefix("Windows.Foundation.Collections.IMapView`2<"))?
        .strip_suffix('>')?;
    let obj = c.obj;
    let lock = || obj.state.lock().unwrap_or_else(|e| e.into_inner());
    let find = |k: &Val| {
        let key = map_key(k);
        lock().map.iter().position(|(x, _)| map_key(x) == key)
    };
    Some(match c.method.name {
        "get_Size" => {
            let n = lock().map.len() as u32;
            c.out_raw(0, &n.to_le_bytes())
        }
        "HasKey" => {
            let found = find(&c.value(0)).is_some();
            c.out_raw(1, &[found as u8])
        }
        "Lookup" => match find(&c.value(0)) {
            Some(i) => {
                let v = lock().map[i].1.clone_val();
                c.out(1, Some(&v))
            }
            None => {
                let k = c.value(0);
                if obj.class == "Windows.UI.Xaml.ResourceDictionary" {
                    let name = map_key(&k).strip_prefix("s:").unwrap_or("").to_string();
                    if let Some(v) = theme::system_resource(&name) {
                        // Gardée dans le dictionnaire : la même ressource à
                        // chaque recherche.
                        let r = c.out(1, Some(&v));
                        lock().map.push((k, v));
                        return Some(r);
                    }
                    if trace_on() {
                        eprintln!("winlux[xaml] ressource absente : « {name} »");
                    }
                }
                c.out(1, None);
                0x8000_000Bu32 as i32 // E_BOUNDS : clé absente
            }
        },
        "Insert" => {
            let k = c.value(0);
            let v = c.value(1);
            let replaced = match find(&k) {
                Some(i) => {
                    let old = std::mem::replace(&mut lock().map[i].1, v);
                    drop(old);
                    true
                }
                None => {
                    lock().map.push((k, v));
                    false
                }
            };
            c.out_raw(2, &[replaced as u8])
        }
        "Remove" => match find(&c.value(0)) {
            Some(i) => {
                let old = lock().map.remove(i);
                drop(old);
                S_OK
            }
            None => 0x8000_000Bu32 as i32,
        },
        "Clear" => {
            let old = std::mem::take(&mut lock().map);
            drop(old);
            S_OK
        }
        "GetView" => {
            let t = table::get();
            let view = format!("Windows.Foundation.Collections.IMapView`2<{kv}>");
            let iter = format!("Windows.Foundation.Collections.IIterable`1<Windows.Foundation.Collections.IKeyValuePair`2<{kv}>>");
            let ifaces = [view.as_str(), iter.as_str()]
                .iter()
                .filter_map(|n| t.iface_by_name.get(n).copied())
                .collect();
            let o = new_object(&view, ifaces, 0);
            let entries: Vec<(Val, Val)> = lock()
                .map
                .iter()
                .map(|(k, v)| (k.clone_val(), v.clone_val()))
                .collect();
            o.state.lock().unwrap_or_else(|e| e.into_inner()).map = entries;
            c.out_obj(0, o.default_ptr())
        }
        "Split" => {
            c.out(0, None);
            c.out(1, None);
            S_OK
        }
        _ => return None,
    })
}

/// Paires clé-valeur (objets `IKeyValuePair`) des entrées d'un `IMap`.
fn pairs(src: &Obj, elem: &str) -> Vec<Val> {
    let t = table::get();
    let ifaces: Vec<usize> = t.iface_by_name.get(elem).copied().into_iter().collect();
    let s = src.state.lock().unwrap_or_else(|e| e.into_inner());
    s.map
        .iter()
        .map(|(k, v)| {
            let o = new_object(elem, ifaces.clone(), 0);
            o.set_prop("Key", k.clone_val());
            o.set_prop("Value", v.clone_val());
            Val::Obj(o.default_ptr())
        })
        .collect()
}

/// `IVector<T>`, `IVectorView<T>`, `IIterable<T>`, `IIterator<T>` sur la
/// liste de l'objet.
fn collection(c: &Call) -> Option<i32> {
    if let Some(r) = map(c) {
        return Some(r);
    }
    let iface = c.iface.name;
    let generic_of = |prefix: &str| -> Option<&str> {
        iface.strip_prefix(prefix).and_then(|r| r.strip_suffix('>'))
    };
    let elem = generic_of("Windows.Foundation.Collections.IVector`1<")
        .or_else(|| generic_of("Windows.Foundation.Collections.IVectorView`1<"))
        .or_else(|| generic_of("Windows.Foundation.Collections.IIterable`1<"))
        .or_else(|| generic_of("Windows.Foundation.Collections.IIterator`1<"))?;
    let obj = c.obj;
    let lock = || obj.state.lock().unwrap_or_else(|e| e.into_inner());
    Some(match c.method.name {
        "get_Size" => {
            let n = lock().items.len() as u32;
            c.out_raw(0, &n.to_le_bytes())
        }
        "GetAt" => {
            let i = c.raw(0) as u32 as usize;
            let s = lock();
            match s.items.get(i) {
                Some(v) => {
                    let v = v.clone_val();
                    drop(s);
                    c.out(1, Some(&v))
                }
                None => {
                    c.out(1, None);
                    0x8000_000Bu32 as i32 // E_BOUNDS
                }
            }
        }
        "IndexOf" => {
            let wanted = c.value(0);
            let s = lock();
            let found = s.items.iter().position(|v| same(v, &wanted));
            drop(s);
            c.out_raw(1, &(found.unwrap_or(0) as u32).to_le_bytes());
            c.out_raw(2, &[found.is_some() as u8])
        }
        "SetAt" | "InsertAt" => {
            let i = c.raw(0) as u32 as usize;
            let v = c.value(1);
            let mut s = lock();
            if c.method.name == "SetAt" {
                if i >= s.items.len() {
                    return Some(0x8000_000Bu32 as i32);
                }
                s.items[i] = v;
            } else {
                if i > s.items.len() {
                    return Some(0x8000_000Bu32 as i32);
                }
                s.items.insert(i, v);
            }
            S_OK
        }
        "RemoveAt" => {
            let i = c.raw(0) as u32 as usize;
            let mut s = lock();
            if i >= s.items.len() {
                return Some(0x8000_000Bu32 as i32);
            }
            let old = s.items.remove(i);
            drop(s);
            drop(old);
            S_OK
        }
        "Append" => {
            let v = c.value(0);
            lock().items.push(v);
            S_OK
        }
        "RemoveAtEnd" => {
            let old = lock().items.pop();
            drop(old);
            S_OK
        }
        "Clear" => {
            let old = std::mem::take(&mut lock().items);
            drop(old);
            S_OK
        }
        "GetView" => {
            let view = new_list(
                &format!("Windows.Foundation.Collections.IVectorView`1<{elem}>"),
                elem,
                obj,
            );
            c.out_obj(0, view)
        }
        "First" => {
            let it = new_list(
                &format!("Windows.Foundation.Collections.IIterator`1<{elem}>"),
                elem,
                obj,
            );
            if elem.starts_with("Windows.Foundation.Collections.IKeyValuePair`2<") {
                let items = pairs(obj, elem);
                if let Some(o) = unsafe { obj_of(it) } {
                    o.state.lock().unwrap_or_else(|e| e.into_inner()).items = items;
                }
            }
            c.out_obj(0, it)
        }
        "get_Current" => {
            let s = lock();
            match s.items.get(s.cursor) {
                Some(v) => {
                    let v = v.clone_val();
                    drop(s);
                    c.out(0, Some(&v))
                }
                None => {
                    drop(s);
                    c.out(0, None);
                    0x8000_000Bu32 as i32
                }
            }
        }
        "get_HasCurrent" => {
            let s = lock();
            let has = s.cursor < s.items.len();
            drop(s);
            c.out_raw(0, &[has as u8])
        }
        "MoveNext" => {
            let mut s = lock();
            s.cursor += 1;
            let has = s.cursor < s.items.len();
            drop(s);
            c.out_raw(0, &[has as u8])
        }
        "GetMany" => {
            // GetMany(start, {T}) pour un vecteur ; GetMany({T}) pour un
            // itérateur.
            let (start, arr) = if c.method.params.len() == 3 {
                (c.raw(0) as usize, 1)
            } else {
                (lock().cursor, 0)
            };
            let cap = c.raw(arr) as u32 as usize;
            let dst = c.raw2(arr) as *mut u8;
            let p = *c.param(arr);
            let s = lock();
            let mut n = 0;
            for v in s.items.iter().skip(start).take(cap) {
                unsafe {
                    let at = dst.add(n * p.size);
                    match v {
                        Val::Obj(o) => {
                            if *o != 0 {
                                add_ref(*o);
                            }
                            *(at as *mut usize) = *o;
                        }
                        Val::Str(h) => *(at as *mut usize) = dup_hstring(*h),
                        Val::Raw(b) => {
                            std::ptr::copy_nonoverlapping(b.as_ptr(), at, b.len().min(p.size))
                        }
                    }
                }
                n += 1;
            }
            drop(s);
            if c.method.params.len() == 2 {
                lock().cursor += n;
            }
            c.out_raw(arr + 1, &(n as u32).to_le_bytes())
        }
        "ReplaceAll" => {
            let count = c.raw(0) as u32 as usize;
            let src = c.raw2(0) as *const u8;
            let p = *c.param(0);
            let mut items = Vec::with_capacity(count);
            for k in 0..count {
                unsafe {
                    let at = src.add(k * p.size);
                    items.push(match p.code {
                        b'o' => {
                            let o = *(at as *const usize);
                            if o != 0 {
                                add_ref(o);
                            }
                            Val::Obj(o)
                        }
                        b's' => Val::Str(dup_hstring(*(at as *const usize))),
                        _ => Val::Raw(std::slice::from_raw_parts(at, p.size).to_vec()),
                    });
                }
            }
            let old = std::mem::replace(&mut lock().items, items);
            drop(old);
            S_OK
        }
        _ => return None,
    })
}

fn same(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (Val::Obj(x), Val::Obj(y)) => {
            x == y
                || (*x != 0
                    && *y != 0
                    && unsafe {
                        // Même objet vu par deux interfaces.
                        match (query(*x, &IID_IUNKNOWN), query(*y, &IID_IUNKNOWN)) {
                            (Some(p), Some(q)) => {
                                release(p);
                                release(q);
                                p == q
                            }
                            (p, q) => {
                                p.map(|v| release(v));
                                q.map(|v| release(v));
                                false
                            }
                        }
                    })
        }
        (Val::Str(_), Val::Str(_)) => a.text() == b.text(),
        (Val::Raw(x), Val::Raw(y)) => x == y,
        _ => false,
    }
}

/// Vue ou itérateur (copie de la liste) sur les éléments de `src`.
fn new_list(iface: &str, elem: &str, src: &Obj) -> usize {
    let t = table::get();
    let mut ifaces = Vec::new();
    for name in [
        iface.to_string(),
        format!("Windows.Foundation.Collections.IIterable`1<{elem}>"),
    ] {
        if let Some(&i) = t.iface_by_name.get(name.as_str()) {
            if !ifaces.contains(&i) {
                ifaces.push(i);
            }
        }
    }
    let obj = new_object(iface, ifaces, 0);
    let items: Vec<Val> = src
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .items
        .iter()
        .map(|v| v.clone_val())
        .collect();
    obj.state.lock().unwrap_or_else(|e| e.into_inner()).items = items;
    obj.default_ptr()
}

/// Fabrique d'une classe XAML (RoGetActivationFactory).
/// `Windows.UI.Xaml.dll` intégrée : ses deux exports publics
/// (DllGetActivationFactory, DllCanUnloadNow). Elle doit aussi exister pour
/// GetModuleHandleW : React Native n'appelle Application.Current que si
/// cette DLL est chargée, et sans application il ne prépare pas ses
/// dimensions d'écran (Forgejo #307).
pub fn all() -> Vec<(&'static str, crate::dlls::Exports)> {
    vec![(
        "windows.ui.xaml",
        crate::exports! {
            "DllGetActivationFactory" => fn dll_get_activation_factory,
            "DllCanUnloadNow" => fn dll_can_unload_now,
        },
    )]
}

unsafe extern "win64" fn dll_get_activation_factory(class: usize, out: *mut usize) -> i32 {
    let name = String::from_utf16_lossy(crate::dlls::electron_win32::hstring_slice(class));
    let iid = crate::dlls::comobj::guid(0x0000_0035, 0, 0, [0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    activation_factory(&name, &iid as *const Guid as *const u8, out)
        .unwrap_or(0x8004_0111u32 as i32) // CLASS_E_CLASSNOTAVAILABLE
}

extern "win64" fn dll_can_unload_now() -> i32 {
    1 // S_FALSE : la DLL reste chargée.
}

pub fn activation_factory(name: &str, iid: *const u8, out: *mut usize) -> Option<i32> {
    // Toute classe de la table : Windows.UI.Xaml.*, Windows.UI.Core.*,
    // AccessibilitySettings, et Microsoft.UI.Xaml.* — les classes WinUI 2
    // qu'un programme livre avec lui sont servies ici plutôt que par sa
    // propre DLL, qui a besoin des données internes des objets de Windows
    // (Forgejo #109).
    let t = table::get();
    let class = t.classes.get(name)?;
    let mut ifaces = Vec::new();
    // Constructeur sans argument, ou classe composable : son
    // ActivateInstance fait un objet non composé (RoActivateInstance sur
    // ComboBox, par le module Picker de React Native).
    if class.activatable.iter().any(|a| a.is_empty()) || !class.composable.is_empty() {
        if let Some(&i) = t.iface_by_name.get(classes::ACTIVATION_FACTORY) {
            ifaces.push(i);
        }
    }
    for n in class
        .activatable
        .iter()
        .chain(&class.statics)
        .chain(&class.composable)
    {
        if let Some(&i) = t.iface_by_name.get(n) {
            ifaces.push(i);
        }
    }
    let factory = classes::factory(name, ifaces);
    if out.is_null() || iid.is_null() {
        return Some(E_POINTER);
    }
    let iid = unsafe { &*(iid as *const Guid) };
    unsafe {
        match query(factory, iid) {
            Some(p) => {
                *out = p;
                Some(S_OK)
            }
            None => {
                *out = 0;
                Some(E_NOINTERFACE)
            }
        }
    }
}

#[cfg(test)]
mod tests;
