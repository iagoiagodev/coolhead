//! Serviço "Coolhead Sensores": lê a temperatura do processador para o app abrir sem administrador.
//!
//! `coolhead-sensores ligar` instala e inicia; `desligar` para e remove. Os dois pedem administrador.
#![windows_subsystem = "windows"]

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{ERROR_SERVICE_DOES_NOT_EXIST, NO_ERROR};
use windows::Win32::System::Services::*;
use windows::Win32::UI::Shell::{FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const NAME: PCWSTR = w!("CoolheadSensores");
const FILE: &str = "coolhead-sensores.exe";

fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        Some("ligar") => install(),
        Some("desligar") => remove(),
        // O Windows inicia o serviço assim.
        Some("servico") => dispatch(),
        _ => bail_usage(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn bail_usage() -> Result<()> {
    bail!("use: coolhead-sensores ligar | desligar")
}

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: o handle é só nosso e não é usado depois daqui.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

/// O serviço roda com o maior acesso do Windows, então o arquivo dele precisa ficar numa pasta em
/// que só um administrador escreve.
fn folder() -> Result<PathBuf> {
    // SAFETY: o texto devolvido é copiado e liberado aqui.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None)?;
        let text = path.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(text?).join("Coolhead"))
    }
}

fn manager() -> Result<Handle> {
    // SAFETY: chamada sem ponteiros nossos; o handle é novo.
    let handle =
        unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE) };
    Ok(Handle(handle.context("precisa de administrador")?))
}

fn installed(manager: &Handle) -> Result<Option<Handle>> {
    // SAFETY: o gerenciador está aberto e o nome é fixo.
    match unsafe { OpenServiceW(manager.0, NAME, SERVICE_ALL_ACCESS) } {
        Ok(handle) => Ok(Some(Handle(handle))),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
        Err(error) => Err(error).context("abrir o serviço"),
    }
}

fn wait_for(service: &Handle, wanted: SERVICE_STATUS_CURRENT_STATE) -> Result<()> {
    for _ in 0..50 {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: o serviço está aberto e `status` vive durante a chamada.
        unsafe { QueryServiceStatus(service.0, &mut status)? };
        if status.dwCurrentState == wanted {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    bail!("o serviço não respondeu a tempo")
}

fn stop(service: &Handle) -> Result<()> {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: idem. O erro aqui é o caso comum de já estar parado; `wait_for` confere.
    let _ = unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) };
    wait_for(service, SERVICE_STOPPED)
}

/// Também serve para atualizar: para o serviço antigo e troca o arquivo.
fn install() -> Result<()> {
    let manager = manager()?;
    let existing = installed(&manager)?;
    if let Some(service) = &existing {
        stop(service)?;
    }
    let folder = folder()?;
    std::fs::create_dir_all(&folder)?;
    let target = folder.join(FILE);
    let source = std::env::current_exe()?;
    if source != target {
        // O Windows solta o arquivo um pouco depois de o serviço parar.
        let mut tries = 0;
        while let Err(error) = std::fs::copy(&source, &target) {
            tries += 1;
            if tries == 10 {
                return Err(error).context("copiar o serviço");
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    let command = HSTRING::from(format!("\"{}\" servico", target.display()));
    let service = match existing {
        Some(service) => service,
        // SAFETY: o gerenciador está aberto e os textos vivem durante a chamada.
        None => Handle(unsafe {
            CreateServiceW(
                manager.0,
                NAME,
                w!("Coolhead Sensores"),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                &command,
                None,
                None,
                None,
                None,
                None,
            )
        }?),
    };
    let mut text = HSTRING::from(
        "Lê a temperatura e o consumo do processador para o Coolhead. Só lê com o Coolhead aberto.",
    )
    .to_vec();
    text.push(0);
    let description = SERVICE_DESCRIPTIONW {
        lpDescription: PWSTR(text.as_mut_ptr()),
    };
    // SAFETY: o serviço está aberto; a descrição e o texto dela vivem durante a chamada.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some((&raw const description).cast()),
        )?;
        StartServiceW(service.0, None)?;
    }
    wait_for(&service, SERVICE_RUNNING)
}

fn remove() -> Result<()> {
    let manager = manager()?;
    if let Some(service) = installed(&manager)? {
        stop(&service)?;
        // SAFETY: o serviço está aberto com acesso total.
        unsafe { DeleteService(service.0)? };
    }
    // Se este mesmo arquivo estiver rodando, o Windows não deixa apagar: fica só ele, sem serviço.
    let folder = folder()?;
    let _ = std::fs::remove_file(folder.join(FILE));
    let _ = std::fs::remove_dir(folder);
    Ok(())
}

static STATUS: OnceLock<usize> = OnceLock::new();

fn dispatch() -> Result<()> {
    let mut name: Vec<u16> = "CoolheadSensores\0".encode_utf16().collect();
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: a tabela termina com uma linha vazia e vive até o serviço parar.
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }.context("só o Windows inicia o serviço")
}

fn report(state: SERVICE_STATUS_CURRENT_STATE, code: u32) {
    let Some(handle) = STATUS.get() else {
        return;
    };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        dwWin32ExitCode: code,
        ..Default::default()
    };
    // SAFETY: o handle veio do Windows e vale enquanto o processo existir.
    let _ = unsafe { SetServiceStatus(SERVICE_STATUS_HANDLE(*handle as *mut _), &status) };
}

unsafe extern "system" fn control(
    code: u32,
    _: u32,
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
) -> u32 {
    if code == SERVICE_CONTROL_STOP || code == SERVICE_CONTROL_SHUTDOWN {
        // Não há nada a salvar: o Windows encerra o processo e fecha o driver.
        report(SERVICE_STOPPED, NO_ERROR.0);
    }
    NO_ERROR.0
}

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    // SAFETY: `control` tem a assinatura pedida e existe durante todo o processo.
    let Ok(handle) = (unsafe { RegisterServiceCtrlHandlerExW(NAME, Some(control), None) }) else {
        return;
    };
    let _ = STATUS.set(handle.0 as usize);
    report(SERVICE_RUNNING, NO_ERROR.0);
    if pcmon_core::serve_cpu_sensors().is_err() {
        report(SERVICE_STOPPED, 1);
    }
}
