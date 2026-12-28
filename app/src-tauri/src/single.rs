//! Um Coolhead por vez. Dois abertos dividiam o mesmo arquivo de escolhas, e um desfazia o que a
//! pessoa mudava no outro.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent, WaitForMultipleObjects,
};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
use windows::core::{HSTRING, w};

use crate::admin::is_admin;

/// O `identifier` de `tauri.conf.json`, antes de o Tauri abrir.
pub const APP: &str = "local.pcmon.desktop";
/// Quanto o outro pode levar para sair dos jogos e fechar, quando pedimos.
const CLOSING: Duration = Duration::from_secs(10);
/// Se o outro já estava fechando, este ainda abre.
const ALREADY_CLOSING: Duration = Duration::from_secs(4);
const STEP: Duration = Duration::from_millis(100);

pub struct Single {
    show: OwnedHandle,
    /// No comum, quem pede é um novo como administrador, que toma o lugar. No administrador, é o
    /// instalador ou o desinstalador, que não conseguem fechar o app de outro jeito.
    close: Option<OwnedHandle>,
}

/// `None` quando já há um Coolhead aberto: ele vem para a frente e este deve fechar. Aberto como
/// administrador, este toma o lugar do comum, senão a pessoa continuaria sem o que pediu.
pub fn enter(app: &str) -> Option<Single> {
    let show = HSTRING::from(format!(r"Local\{app}-mostrar"));
    let close = HSTRING::from(format!(r"Local\{app}-fechar"));
    let leave = HSTRING::from(format!(r"Local\{app}-sair"));
    let admin = is_admin();
    let first = || {
        create(&show).map(|show| Single {
            show,
            close: create(if admin { &leave } else { &close }),
        })
    };
    if let Some(single) = first() {
        return Some(single);
    }
    let wait = if admin && signal(&close) {
        CLOSING
    } else {
        // SAFETY: sem ponteiros. Sem isto, o outro só piscaria na barra de tarefas.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        signal(&show);
        ALREADY_CLOSING
    };
    let start = Instant::now();
    while start.elapsed() < wait {
        std::thread::sleep(STEP);
        if let Some(single) = first() {
            return Some(single);
        }
    }
    None
}

/// Já há um Coolhead aberto como administrador? Então só ele aparece, sem outro pedido do Windows
/// nem atualização por baixo dele.
pub fn show_admin(app: &str) -> bool {
    if is_admin() || !exists(&HSTRING::from(format!(r"Local\{app}-sair"))) {
        return false;
    }
    // SAFETY: sem ponteiros. Sem isto, o outro só piscaria na barra de tarefas.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    signal(&HSTRING::from(format!(r"Local\{app}-mostrar")))
}

/// Pede ao Coolhead aberto como administrador para fechar, e espera.
pub fn close_admin(limit: Duration) {
    let leave = HSTRING::from(format!(r"Local\{APP}-sair"));
    let start = Instant::now();
    if signal(&leave) {
        while exists(&leave) && start.elapsed() < limit {
            std::thread::sleep(STEP);
        }
    }
}

fn exists(name: &HSTRING) -> bool {
    // SAFETY: o nome vive durante a chamada e o handle é novo e só nosso.
    unsafe {
        OpenEventW(EVENT_MODIFY_STATE, false, name)
            .map(|event| OwnedHandle::from_raw_handle(event.0))
            .is_ok()
    }
}

/// `None` se já existe.
fn create(name: &HSTRING) -> Option<OwnedHandle> {
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // O aberto pode ser administrador e o novo não: o novo só pode dar o sinal.
    // SAFETY: os textos e as estruturas vivem durante as chamadas, e o erro é lido antes de outra.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:(A;;GA;;;OW)(A;;GA;;;BA)(A;;0x100002;;;IU)S:(ML;;NW;;;ME)"),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )
        .ok()?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let event = CreateEventW(Some(&raw const security), false, false, name);
        let existed = GetLastError() == ERROR_ALREADY_EXISTS;
        LocalFree(Some(HLOCAL(descriptor.0)));
        let event = OwnedHandle::from_raw_handle(event.ok()?.0);
        (!existed).then_some(event)
    }
}

fn signal(name: &HSTRING) -> bool {
    // SAFETY: o nome vive durante a chamada e o handle é novo e só nosso.
    unsafe {
        OpenEventW(EVENT_MODIFY_STATE, false, name).is_ok_and(|event| {
            let owned = OwnedHandle::from_raw_handle(event.0);
            SetEvent(HANDLE(owned.as_raw_handle())).is_ok()
        })
    }
}

impl Single {
    /// Atende quem abrir o Coolhead de novo.
    pub fn listen(self, app: AppHandle) {
        std::thread::spawn(move || {
            let events: Vec<HANDLE> = [Some(&self.show), self.close.as_ref()]
                .into_iter()
                .flatten()
                .map(|event| HANDLE(event.as_raw_handle()))
                .collect();
            loop {
                // SAFETY: os eventos vivem em `self`, que é desta thread.
                match unsafe { WaitForMultipleObjects(&events, false, INFINITE) }.0 {
                    0 => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.unminimize();
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    1 => return app.exit(0),
                    _ => return,
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_at_a_time() {
        let name = format!("coolhead-teste-{}", std::process::id());
        let first = enter(&name).unwrap();
        assert!(create(&HSTRING::from(format!(r"Local\{name}-mostrar"))).is_none());
        assert!(signal(&HSTRING::from(format!(r"Local\{name}-mostrar"))));
        drop(first);
        assert!(enter(&name).is_some());
    }
}
