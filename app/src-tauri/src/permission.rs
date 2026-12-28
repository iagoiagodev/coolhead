//! Pede permissão de administrador ao Windows: serviço dos sensores e ajustes.

use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Result};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::Command;

use pcmon_core::{SERVICE_VERSION, has_hash, installed_service};
use serde::Serialize;
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

const SERVICE_FILE: &str = "coolhead-sensores.exe";
/// SHA-256 do serviço do mesmo pacote, posto por `installer/montar.ps1`. Falta em desenvolvimento.
const SERVICE_HASH: Option<&str> = option_env!("COOLHEAD_SERVICE_HASH");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Missing,
    /// Funciona, mas o deste pacote lê mais coisas.
    Old,
    Current,
}

/// O Velopack troca o app, mas não o serviço. Um serviço mais novo que o app também serve.
pub fn service_state() -> ServiceState {
    match installed_service() {
        None => ServiceState::Missing,
        Some(version) if version < SERVICE_VERSION => ServiceState::Old,
        Some(_) => ServiceState::Current,
    }
}

/// Ao desinstalar o app. O serviço fica em Arquivos de Programas, e quem pede a permissão é ele:
/// o Velopack só espera o app por um minuto, e a pessoa pode demorar a responder.
pub fn remove_service() {
    let Some(programs) = std::env::var_os("ProgramFiles") else {
        return;
    };
    let service = Path::new(&programs).join("Coolhead").join(SERVICE_FILE);
    if service.is_file() {
        let _ = Command::new(service).arg("remover").spawn();
    }
}

/// Enquanto o arquivo fica aberto assim, ninguém troca nem apaga.
fn hold(program: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ.0)
        .open(program)
}

/// Instala, liga ou atualiza o serviço. `false` quando o usuário recusa o pedido.
pub fn turn_on_service() -> Result<bool> {
    let file = hold(&std::env::current_exe()?.with_file_name(SERVICE_FILE))?;
    if let Some(hash) = SERVICE_HASH
        && !has_hash(&file, hash)?
    {
        return Err(Error::other(format!(
            "o arquivo {SERVICE_FILE} não é o original. Instale o Coolhead de novo"
        )));
    }
    match run_as_admin(SERVICE_FILE, "ligar")? {
        None => Ok(false),
        Some(0) => Ok(true),
        Some(_) => Err(Error::other("o serviço dos sensores não iniciou")),
    }
}

/// Abre um programa da pasta do app como administrador e espera ele fechar. Devolve o código de
/// saída, ou `None` quando a pessoa recusa o pedido do Windows.
pub fn run_as_admin(name: &str, args: &str) -> Result<Option<u32>> {
    let program = std::env::current_exe()?.with_file_name(name);
    if !program.is_file() {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!("falta o arquivo {name}"),
        ));
    }
    let file = HSTRING::from(program.as_os_str());
    let args = HSTRING::from(args);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: a estrutura e os textos vivem durante a chamada.
    if let Err(error) = unsafe { ShellExecuteExW(&mut request) } {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            return Ok(None);
        }
        return Err(error.into());
    }
    if request.hProcess.is_invalid() {
        return Err(Error::other(format!("o Windows não abriu o {name}")));
    }
    // SAFETY: o handle do processo é novo e só nosso.
    let process = unsafe { OwnedHandle::from_raw_handle(request.hProcess.0) };
    let handle = HANDLE(process.as_raw_handle());
    let mut code = 1;
    // SAFETY: o processo está aberto e `code` vive durante a chamada.
    unsafe {
        WaitForSingleObject(handle, INFINITE);
        GetExitCodeProcess(handle, &mut code)?;
    }
    Ok(Some(code))
}

/// A Restauração do Sistema do Windows. O pedido de administrador, se houver, é dela.
pub fn open_system_restore() -> Result<()> {
    let windows = std::env::var_os("SystemRoot").ok_or(ErrorKind::NotFound)?;
    open(Path::new(&windows).join(r"System32\rstrui.exe").as_os_str())
}

/// Abre um programa ou uma tela do Windows. Quem chama só passa endereços escritos no código.
pub fn open(address: &OsStr) -> Result<()> {
    let file = HSTRING::from(address);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: a estrutura e o texto vivem durante a chamada.
    match unsafe { ShellExecuteExW(&mut request) } {
        Err(error) if error.code() != ERROR_CANCELLED.to_hresult() => Err(error.into()),
        _ => Ok(()),
    }
}
