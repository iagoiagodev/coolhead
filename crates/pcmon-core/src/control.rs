//! O que o Modo Jogo muda por fora do jogo: prioridade, plano de energia e programas abertos.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE, HLOCAL, LPARAM, LocalFree, WPARAM};
use windows::Win32::System::Power::{
    ACCESS_SCHEME, GetSystemPowerStatus, PowerEnumerate, PowerGetActiveScheme,
    PowerSetActiveScheme, SYSTEM_POWER_STATUS,
};
use windows::Win32::System::Threading::{
    GetPriorityClass, HIGH_PRIORITY_CLASS, OpenProcess, PROCESS_CREATION_FLAGS,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION, REALTIME_PRIORITY_CLASS,
    SetPriorityClass,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
use windows::core::GUID;

use crate::apps::{RunningApp, owner, window_handles};
use crate::library::same_program;

/// Alto desempenho, o `GUID_MIN_POWER_SAVINGS`.
///
/// <https://learn.microsoft.com/windows/win32/power/power-setting-guids>
const HIGH_PERFORMANCE: GUID = GUID::from_u128(0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c);
const CLOSING_TIME: Duration = Duration::from_secs(10);

impl RunningApp {
    /// O mesmo programa de antes, se ainda estiver aberto com este número.
    pub fn again(pid: u32, path: &Path) -> Option<Self> {
        Self::open(pid).filter(|app| same_program(&app.path, path) && !app.has_exited())
    }

    /// Põe em prioridade alta e devolve a de antes. `None`: já estava alta ou mais.
    ///
    /// Tenta uma vez só: um anti-cheat pode recusar, e a recusa vale.
    /// <https://learn.microsoft.com/windows/win32/api/processthreadsapi/nf-processthreadsapi-setpriorityclass>
    pub fn raise_priority(&self, save: impl FnOnce(u32) -> Result<()>) -> Result<bool> {
        let process = self.for_change()?;
        let before = priority(&process)?;
        // Nunca abaixa o que alguém já subiu.
        if before == HIGH_PRIORITY_CLASS.0 || before == REALTIME_PRIORITY_CLASS.0 {
            return Ok(false);
        }
        save(before)?;
        set_priority(&process, HIGH_PRIORITY_CLASS.0)?;
        Ok(true)
    }

    /// Volta à prioridade de antes, se ninguém mudou depois.
    pub fn restore_priority(&self, before: u32) -> Result<()> {
        let process = self.for_change()?;
        if priority(&process)? == HIGH_PRIORITY_CLASS.0 {
            set_priority(&process, before)?;
        }
        Ok(())
    }

    fn for_change(&self) -> Result<OwnedHandle> {
        let access = PROCESS_SET_INFORMATION | PROCESS_QUERY_LIMITED_INFORMATION;
        // SAFETY: o handle devolvido é novo e só nosso. O número não muda de dono: `self` segura.
        unsafe {
            let handle = OpenProcess(access, false, self.pid)?;
            Ok(OwnedHandle::from_raw_handle(handle.0))
        }
    }
}

fn priority(process: &OwnedHandle) -> Result<u32> {
    // SAFETY: o handle está aberto.
    match unsafe { GetPriorityClass(HANDLE(process.as_raw_handle())) } {
        0 => Err(windows::core::Error::from_thread().into()),
        class => Ok(class),
    }
}

fn set_priority(process: &OwnedHandle, class: u32) -> Result<()> {
    // SAFETY: o handle está aberto e com permissão de mudar.
    unsafe {
        SetPriorityClass(
            HANDLE(process.as_raw_handle()),
            PROCESS_CREATION_FLAGS(class),
        )?;
    }
    if priority(process)? != class {
        bail!("o Windows não manteve a prioridade");
    }
    Ok(())
}

/// "No system battery" em `BatteryFlag`.
const NO_BATTERY: u8 = 128;

/// Sem leitura, conta como bateria: na dúvida, não gasta mais energia. PC sem bateria está sempre na tomada.
/// <https://learn.microsoft.com/windows/win32/api/winbase/ns-winbase-system_power_status>
pub fn on_mains() -> bool {
    let mut status = SYSTEM_POWER_STATUS::default();
    // SAFETY: `status` vive durante a chamada.
    unsafe { GetSystemPowerStatus(&mut status) }.is_ok()
        && (status.ACLineStatus == 1 || status.BatteryFlag == NO_BATTERY)
}

/// Um plano de energia do Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerPlan(GUID);

impl PowerPlan {
    pub const HIGH: Self = Self(HIGH_PERFORMANCE);

    pub fn active() -> Result<Self> {
        let mut plan = std::ptr::null_mut();
        // SAFETY: o Windows devolve um GUID que é nosso até o `LocalFree`.
        unsafe {
            PowerGetActiveScheme(None, &mut plan).ok()?;
            let id = *plan;
            LocalFree(Some(HLOCAL(plan.cast())));
            Ok(Self(id))
        }
    }

    /// Muitos notebooks vêm só com o Equilibrado.
    pub fn exists(self) -> bool {
        for index in 0.. {
            let mut id = GUID::zeroed();
            let mut size = size_of::<GUID>() as u32;
            let buffer = (&raw mut id).cast();
            // SAFETY: `id` tem o tamanho dito e vive durante a chamada.
            let read = unsafe {
                PowerEnumerate(
                    None,
                    None,
                    None,
                    ACCESS_SCHEME,
                    index,
                    Some(buffer),
                    &mut size,
                )
            };
            match read {
                ERROR_SUCCESS if id == self.0 => return true,
                ERROR_SUCCESS => {}
                _ => return false,
            }
        }
        false
    }

    /// <https://learn.microsoft.com/windows/win32/api/powersetting/nf-powersetting-powersetactivescheme>
    pub fn activate(self) -> Result<()> {
        // SAFETY: o GUID vive durante a chamada.
        unsafe { PowerSetActiveScheme(None, Some(&self.0)) }.ok()?;
        if Self::active()? != self {
            bail!("o Windows não manteve o plano de energia");
        }
        Ok(())
    }

    pub fn from_text(text: &str) -> Result<Self> {
        let digits = text.replace('-', "");
        let id = u128::from_str_radix(&digits, 16).context("plano de energia inválido")?;
        Ok(Self(GUID::from_u128(id)))
    }
}

impl std::fmt::Display for PowerPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.0)
    }
}

/// Fecha como o X da janela, nunca à força. Devolve se o programa fechou mesmo.
///
/// Quem tem algo sem salvar pergunta à pessoa e continua aberto. Desiste antes se `stop` pedir.
/// <https://learn.microsoft.com/windows/win32/winmsg/wm-close>
pub fn ask_to_close(path: &Path, stop: impl Fn() -> bool) -> bool {
    let apps: Vec<_> = RunningApp::with_window()
        .into_iter()
        .filter(|app| same_program(&app.path, path))
        .collect();
    for window in window_handles() {
        if apps.iter().any(|app| app.pid == owner(window)) {
            // SAFETY: a função aceita uma janela que já fechou. Um programa de administrador recusa.
            let _ = unsafe { PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
    }
    let until = Instant::now() + CLOSING_TIME;
    while !apps.iter().all(RunningApp::has_exited) {
        if stop() || Instant::now() > until {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    true
}

pub fn has_window(path: &Path) -> bool {
    RunningApp::with_window()
        .iter()
        .any(|app| same_program(&app.path, path))
}

/// Abre sem pedir administrador: um programa que exige isso devolve erro.
pub fn reopen(path: &Path) -> Result<()> {
    let folder = path.parent().context("programa sem pasta")?;
    Command::new(path)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_survive_the_file() {
        let text = PowerPlan::HIGH.to_string();
        assert_eq!(text.to_lowercase(), "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c");
        assert_eq!(PowerPlan::from_text(&text).unwrap(), PowerPlan::HIGH);
        assert!(PowerPlan::from_text("nada").is_err());
    }

    /// Só lê o plano deste PC.
    #[test]
    fn the_active_plan_exists() {
        assert!(PowerPlan::active().unwrap().exists());
        assert!(!PowerPlan(GUID::from_u128(1)).exists());
    }

    /// Num processo nosso, sem janela.
    #[test]
    fn priority_goes_up_and_comes_back() {
        let mut child = Command::new("ping.exe")
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let app = RunningApp::open(child.id()).unwrap();
        let mut before = 0;
        let raised = app.raise_priority(|old| {
            before = old;
            Ok(())
        });
        assert!(raised.unwrap());
        assert!(!app.raise_priority(|_| Ok(())).unwrap());
        app.restore_priority(before).unwrap();
        assert_eq!(priority(&app.for_change().unwrap()).unwrap(), before);
        // Se não deu para anotar o valor de antes, não muda.
        assert!(app.raise_priority(|_| bail!("sem disco")).is_err());
        assert_eq!(priority(&app.for_change().unwrap()).unwrap(), before);
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(RunningApp::again(app.pid, &app.path).is_none());
    }
}
