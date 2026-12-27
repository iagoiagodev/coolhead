//! Serviço "Coolhead Sensores": lê a temperatura do processador para o app abrir sem administrador.
//!
//! `coolhead-sensores ligar` instala e inicia; `desligar` para e remove. Os dois pedem administrador.
//! `remover` é para o desinstalador do app: mostra o pedido do Windows e chama `desligar`.
#![windows_subsystem = "windows"]

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{ERROR_SERVICE_DOES_NOT_EXIST, NO_ERROR};
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Services::*;
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const NAME: PCWSTR = w!("CoolheadSensores");
const FILE: &str = "coolhead-sensores.exe";
/// Instalador oficial do PawnIO, sem alteração. Vai ao lado deste programa.
const DRIVER_SETUP: &str = "PawnIO_setup.exe";
const DRIVER_VERSION: [u32; 3] = [2, 2, 0];

fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        Some("ligar") => install(),
        Some("desligar") => remove(),
        Some("remover") => ask_to_remove(),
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

fn driver_version() -> Option<[u32; 3]> {
    let mut text = [0u16; 32];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: o Windows escreve no máximo `bytes` em `text`, e os dois vivem durante a chamada.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO"),
            w!("DisplayVersion"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if result.is_err() {
        return None;
    }
    let text = String::from_utf16_lossy(&text);
    parse_version(text.trim_end_matches('\0'))
}

fn parse_version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.').map(|part| part.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

/// Instala o PawnIO se faltar ou se for mais antigo que o nosso. Outros programas também usam.
fn install_driver(folder: &Path) -> Result<()> {
    if driver_version().is_some_and(|version| version >= DRIVER_VERSION) {
        return Ok(());
    }
    let setup = folder.join(DRIVER_SETUP);
    if !setup.is_file() {
        // Sem o instalador por perto, o serviço liga e o app avisa que falta o driver.
        return Ok(());
    }
    let status = Command::new(setup).args(["-install", "-silent"]).status()?;
    // 3010: instalado, mas pede para reiniciar o PC.
    match status.code() {
        Some(0 | 3010) => Ok(()),
        code => bail!("o PawnIO não instalou (código {code:?})"),
    }
}

/// Também serve para atualizar: para o serviço antigo e troca o arquivo.
fn install() -> Result<()> {
    let manager = manager()?;
    let source = std::env::current_exe()?;
    install_driver(source.parent().context("pasta do programa")?)?;
    let existing = installed(&manager)?;
    if let Some(service) = &existing {
        stop(service)?;
    }
    let folder = folder()?;
    std::fs::create_dir_all(&folder)?;
    let target = folder.join(FILE);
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
    let folder = folder()?;
    let file = folder.join(FILE);
    if std::fs::remove_file(&file).is_err() && file.exists() {
        // É este mesmo programa rodando: o Windows não deixa apagar, mas deixa trocar o nome.
        // Com outro nome, reinstalar antes de reiniciar o PC não perde o arquivo novo.
        let old = folder.join(format!("{}.old", std::process::id()));
        std::fs::rename(&file, &old)?;
        delete_on_restart(&old)?;
        delete_on_restart(&folder)?;
    }
    // Só apaga se estiver vazia.
    let _ = std::fs::remove_dir(folder);
    Ok(())
}

fn delete_on_restart(path: &Path) -> Result<()> {
    let path = HSTRING::from(path);
    // SAFETY: o texto vive durante a chamada.
    unsafe { MoveFileExW(&path, None, MOVEFILE_DELAY_UNTIL_REBOOT) }.context("apagar depois")
}

fn ask_to_remove() -> Result<()> {
    let file = HSTRING::from(std::env::current_exe()?.as_path());
    // SAFETY: os textos vivem durante a chamada.
    let result = unsafe { ShellExecuteW(None, w!("runas"), &file, w!("desligar"), None, SW_HIDE) };
    // Assim o Windows avisa que deu certo: um número maior que 32.
    if result.0 as usize > 32 {
        Ok(())
    } else {
        bail!("permissão recusada")
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_driver_versions() {
        assert_eq!(parse_version("2.2.0.0"), Some([2, 2, 0]));
        assert!(parse_version("2.10.0").unwrap() > DRIVER_VERSION);
        assert!(parse_version("2.1.9").unwrap() < DRIVER_VERSION);
        assert_eq!(parse_version("2.x"), None);
    }
}
