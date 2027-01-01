//! `regsvr32.exe` intégré au runtime, comme msiexec et reg : charge une
//! DLL et appelle sa fonction d'inscription (`DllRegisterServer`, ou
//! `DllUnregisterServer` avec `/u`, `DllInstall` avec `/i`). Les clés
//! qu'elle écrit vont dans le registre de Winlux.
//!
//! Les installateurs l'appellent pour inscrire des objets COM : OBS Studio
//! inscrit ainsi sa caméra virtuelle (#913), qui était sautée faute
//! d'outil. Options et codes de sortie d'après la documentation publique de
//! regsvr32 (Microsoft Learn) ; messages rédigés par Winlux, sur la sortie
//! d'erreur (aucune boîte de dialogue, `/s` ne change donc rien).

use std::path::{Path, PathBuf};

/// Codes de sortie de regsvr32.
const FAIL_ARGS: i32 = 1;
const FAIL_LOAD: i32 = 3;
const FAIL_ENTRY: i32 = 4;
const FAIL_CALL: i32 = 5;

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub unregister: bool,
    /// `/i[:ligne]` : DllInstall, avec sa ligne de commande.
    pub install: Option<String>,
    /// `/n` : pas de DllRegisterServer (seulement avec `/i`).
    pub no_register: bool,
    pub dlls: Vec<String>,
}

/// Vrai si `exe` désigne regsvr32 (nom seul ou chemin Windows/Linux).
pub fn is_regsvr32(exe: &Path) -> bool {
    let text = exe.to_string_lossy();
    let name = text.rsplit(['/', '\\']).next().unwrap_or("");
    name.eq_ignore_ascii_case("regsvr32.exe") || name.eq_ignore_ascii_case("regsvr32")
}

/// Options de la ligne de commande (`/` ou `-`, sans casse).
pub fn parse(args: &[String]) -> Result<Options, String> {
    let mut o = Options {
        unregister: false,
        install: None,
        no_register: false,
        dlls: Vec::new(),
    };
    for a in args {
        // Un chemin Linux (`/home/…/x.dll`) n'est pas une option.
        let linux_path = a.starts_with('/') && a[1..].contains('/');
        let opt = if linux_path {
            None
        } else {
            a.strip_prefix('/').or_else(|| a.strip_prefix('-'))
        };
        match opt {
            Some(opt) => {
                let lower = opt.to_ascii_lowercase();
                match lower.as_str() {
                    "s" => {}
                    "u" => o.unregister = true,
                    "n" => o.no_register = true,
                    "i" => o.install = Some(String::new()),
                    _ if lower.starts_with("i:") => o.install = Some(opt[2..].to_string()),
                    _ => return Err(format!("option inconnue : {a}")),
                }
            }
            None => o.dlls.push(a.clone()),
        }
    }
    if o.dlls.is_empty() {
        return Err("aucune DLL à inscrire".into());
    }
    if o.no_register && o.install.is_none() {
        return Err("/n ne s'emploie qu'avec /i".into());
    }
    Ok(o)
}

/// Fonctions à appeler, dans l'ordre (DllInstall après l'inscription, et
/// avant la désinscription, comme le décrit la documentation).
pub fn entries(o: &Options) -> Vec<&'static str> {
    let mut v = Vec::new();
    if o.unregister {
        if o.install.is_some() {
            v.push("DllInstall");
        }
        if !o.no_register {
            v.push("DllUnregisterServer");
        }
    } else {
        if !o.no_register {
            v.push("DllRegisterServer");
        }
        if o.install.is_some() {
            v.push("DllInstall");
        }
    }
    v
}

/// regsvr32 is usually started by an installer, not by the user: the DLL
/// path goes through the personal-folder guard like any guest path.
fn dll_path(name: &str) -> PathBuf {
    let p = crate::paths::launch_path(name.as_ref());
    if !p.exists() {
        return crate::paths::to_linux(name);
    }
    if crate::permissions::path_allowed(&p) {
        p
    } else {
        crate::permissions::denied_path(&p)
    }
}

/// `winlux regsvr32.exe [/s] [/u] [/n] [/i[:ligne]] DLL…` : ne revient pas.
pub fn main(args: &[String]) -> ! {
    let code = run(args);
    crate::dlls::kernel32::flush_and_exit(code)
}

fn run(args: &[String]) -> i32 {
    let o = match parse(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("regsvr32 : {e}");
            eprintln!("usage : regsvr32 [/s] [/u] [/n] [/i[:ligne]] fichier.dll");
            return FAIL_ARGS;
        }
    };
    // Une DLL par processus : un appel suffit aux installateurs, qui en
    // lancent un par fichier. Les suivantes sont confiées à un nouveau
    // processus, chacun avec son propre chargeur.
    let (first, rest) = o.dlls.split_first().expect("au moins une DLL");
    if !rest.is_empty() {
        let flags: Vec<String> = args
            .iter()
            .filter(|a| a.starts_with('/') || a.starts_with('-'))
            .cloned()
            .collect();
        for dll in rest {
            let status = std::env::current_exe().ok().and_then(|exe| {
                std::process::Command::new(exe)
                    .arg("regsvr32.exe")
                    .args(&flags)
                    .arg(dll)
                    .status()
                    .ok()
            });
            let code = status.and_then(|s| s.code()).unwrap_or(FAIL_LOAD);
            if code != 0 {
                return code;
            }
        }
    }
    register(first, &o)
}

fn register(dll: &str, o: &Options) -> i32 {
    let path = dll_path(dll);
    let source = std::fs::read(&path).unwrap_or_default();
    let pe = crate::pe::PeImage::parse(&source).ok();
    let x86 = pe.as_ref().is_some_and(|pe| pe.x86);
    if x86 {
        crate::wow32::reexec_if_needed(&path);
    }
    crate::paths::install_windows_env();
    crate::wow32::apply_env(x86);
    if let Some(pe) = &pe {
        if pe.x86 {
            crate::wow32::init(pe.characteristics & 0x0020 != 0);
        }
    }
    let image = match crate::loader::load(&path, true) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("regsvr32 : {dll} n'a pas pu être chargée : {e}");
            return FAIL_LOAD;
        }
    };
    let names = entries(o);
    let mut exports = Vec::new();
    for name in &names {
        match crate::loader::export_by_name(&image, name) {
            Some(e) => exports.push((*name, e)),
            None => {
                eprintln!("regsvr32 : {dll} n'a pas de fonction {name}");
                return FAIL_ENTRY;
            }
        }
    }
    crate::dlls::kernel32::init();
    crate::process::init_process(&image, &[]);
    for (name, export) in exports {
        let hr = if name == "DllInstall" {
            // DllInstall(BOOL bInstall, PCWSTR pszCmdLine).
            let line = o.install.clone().unwrap_or_default();
            let wide: Vec<u16> = line.encode_utf16().chain(Some(0)).collect();
            let text = if line.is_empty() {
                0
            } else if crate::wow32::active() {
                // Un pointeur 32 bits vers notre tas n'est pas garanti.
                eprintln!("regsvr32 : /i:ligne n'est pas pris en charge pour une DLL 32 bits");
                return FAIL_CALL;
            } else {
                wide.as_ptr() as u64
            };
            crate::process::call_dll_export(
                image.clone(),
                export,
                &[u64::from(!o.unregister), text],
            )
        } else {
            crate::process::call_dll_export(image.clone(), export, &[])
        };
        match hr {
            Some(0) | Some(1) => {} // S_OK, S_FALSE
            Some(hr) => {
                eprintln!("regsvr32 : {name} de {dll} a échoué (code {hr:#010x})");
                return FAIL_CALL;
            }
            None => {
                eprintln!("regsvr32 : l'initialisation de {dll} a échoué");
                return FAIL_LOAD;
            }
        }
    }
    eprintln!("regsvr32 : {} réussi pour {dll}", names.join(" puis "));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn recognises_its_names() {
        assert!(is_regsvr32(Path::new("regsvr32.exe")));
        assert!(is_regsvr32(Path::new(
            "C:\\windows\\syswow64\\REGSVR32.EXE"
        )));
        assert!(is_regsvr32(Path::new("/x/regsvr32")));
        assert!(!is_regsvr32(Path::new("regsvr.exe")));
    }

    #[test]
    fn options_choose_the_functions() {
        let o = parse(&args(&["/s", "C:\\a.dll"])).unwrap();
        assert_eq!(entries(&o), ["DllRegisterServer"]);
        let o = parse(&args(&["/u", "/S", "a.dll"])).unwrap();
        assert_eq!(entries(&o), ["DllUnregisterServer"]);
        let o = parse(&args(&["/i:user", "a.dll"])).unwrap();
        assert_eq!(o.install.as_deref(), Some("user"));
        assert_eq!(entries(&o), ["DllRegisterServer", "DllInstall"]);
        let o = parse(&args(&["/n", "/i", "a.dll"])).unwrap();
        assert_eq!(entries(&o), ["DllInstall"]);
        let o = parse(&args(&["/u", "/i", "a.dll"])).unwrap();
        assert_eq!(entries(&o), ["DllInstall", "DllUnregisterServer"]);
    }

    #[test]
    fn bad_command_lines_are_refused() {
        assert!(parse(&args(&["/s"])).is_err());
        assert!(parse(&args(&["/n", "a.dll"])).is_err());
        assert!(parse(&args(&["/x", "a.dll"])).is_err());
    }

    #[test]
    fn linux_paths_are_dlls_not_options() {
        let o = parse(&args(&["/s", "/opt/obs/obs-virtualcam-module64.dll"])).unwrap();
        assert_eq!(o.dlls, ["/opt/obs/obs-virtualcam-module64.dll"]);
    }
}
