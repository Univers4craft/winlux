//! Pages web (http, https) du contrôle navigateur : le moteur web maison de
//! Winlux (scripts/winlux-webview.py, WebKitGTK), le même que celui de
//! WebView2, placé dans la fenêtre du contrôle (Forgejo #547).
//!
//! OneDrive y ouvre la connexion au compte Microsoft (login.live.com) et
//! suit la navigation par BeforeNavigate2 et NavigateComplete2 jusqu'à
//! l'adresse de retour qui porte le code d'autorisation.

use crate::dlls::webview2::{helper_available, helper_command, json_escape, parse_flat, Val};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::Mutex;

/// Message posté à la fenêtre du contrôle quand le moteur a parlé.
pub const WM_ENGINE: u32 = 0x8000 + 0x2229;

/// Moteur lancé pour une fenêtre de contrôle.
pub struct Engine {
    input: Mutex<Option<std::process::ChildStdin>>,
    child: Mutex<Option<std::process::Child>>,
}

/// Événements reçus, en attente du fil de la fenêtre : (fenêtre, événement).
static EVENTS: Mutex<Vec<(usize, HashMap<String, Val>)>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    /// Lance le moteur dans `hwnd` (fenêtre du contrôle), sur toute sa zone.
    pub fn start(hwnd: usize) -> Option<Engine> {
        if !helper_available() {
            crate::log_warn!(
                "webbrowser",
                "moteur web absent (winlux-webview introuvable)"
            );
            return None;
        }
        let mut rect = crate::dlls::gui::Rect::default();
        unsafe { crate::dlls::user32::get_client_rect(hwnd, &mut rect) };
        let cmd = helper_command();
        let mut child = std::process::Command::new(&cmd[0])
            .args(&cmd[1..])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .env_remove(crate::dlls::inherit::ENV)
            .env_remove(crate::dlls::handle_broker::ENV)
            .spawn()
            .map_err(|e| crate::log_warn!("webbrowser", "lancement du moteur web impossible : {e}"))
            .ok()?;
        let input = child.stdin.take();
        let output = child.stdout.take()?;
        std::thread::Builder::new()
            .name("winlux-webbrowser".into())
            .spawn(move || {
                for line in std::io::BufReader::new(output).lines() {
                    let Ok(line) = line else { break };
                    let Some(ev) = parse_flat(&line) else {
                        continue;
                    };
                    lock(&EVENTS).push((hwnd, ev));
                    unsafe { crate::dlls::user32::post_message_w(hwnd, WM_ENGINE, 0, 0) };
                }
            })
            .ok()?;
        let engine = Engine {
            input: Mutex::new(input),
            child: Mutex::new(Some(child)),
        };
        let xid = crate::dlls::gui::native_window(hwnd).unwrap_or(0);
        engine.send(&format!(
            "{{\"op\":\"create\",\"parent\":{xid},\"x\":0,\"y\":0,\"w\":{},\"h\":{},\"visible\":true}}",
            (rect.right - rect.left).max(1),
            (rect.bottom - rect.top).max(1)
        ));
        Some(engine)
    }

    pub fn send(&self, line: &str) {
        if let Some(i) = lock(&self.input).as_mut() {
            let _ = i.write_all(line.as_bytes());
            let _ = i.write_all(b"\n");
            let _ = i.flush();
        }
    }

    pub fn navigate(&self, url: &str) {
        self.send(&format!(
            "{{\"op\":\"navigate\",\"uri\":{}}}",
            json_escape(url)
        ));
    }

    /// Affiche un document HTML écrit par l'hôte (document.write).
    pub fn html(&self, html: &str) {
        self.send(&format!(
            "{{\"op\":\"html\",\"html\":{}}}",
            json_escape(html)
        ));
    }

    pub fn resize(&self, w: i32, h: i32) {
        self.send(&format!(
            "{{\"op\":\"bounds\",\"x\":0,\"y\":0,\"w\":{},\"h\":{}}}",
            w.max(1),
            h.max(1)
        ));
    }

    pub fn stop(&self) {
        self.send("{\"op\":\"stop\"}");
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.send("{\"op\":\"close\"}");
        *lock(&self.input) = None;
        if let Some(mut c) = lock(&self.child).take() {
            std::thread::spawn(move || {
                for _ in 0..30 {
                    if matches!(c.try_wait(), Ok(Some(_))) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
                let _ = c.kill();
                let _ = c.wait();
            });
        }
    }
}

/// Événements en attente pour `hwnd`, dans l'ordre d'arrivée.
pub fn take_events(hwnd: usize) -> Vec<HashMap<String, Val>> {
    let mut all = lock(&EVENTS);
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut *all)
        .into_iter()
        .partition(|(h, _)| *h == hwnd);
    *all = rest;
    mine.into_iter().map(|(_, e)| e).collect()
}

/// Champ texte d'un événement.
pub fn text(ev: &HashMap<String, Val>, key: &str) -> String {
    match ev.get(key) {
        Some(Val::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

/// Champ vrai/faux d'un événement.
pub fn flag(ev: &HashMap<String, Val>, key: &str) -> bool {
    matches!(ev.get(key), Some(Val::Bool(true)))
}
