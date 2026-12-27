//! Pede permissão ao Windows para instalar o serviço dos sensores.

use std::io::{Error, ErrorKind, Result};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, w};

const SERVICE_FILE: &str = "coolhead-sensores.exe";

/// `false` quando o usuário recusa o pedido.
pub fn turn_on_service() -> Result<bool> {
    let service = std::env::current_exe()?.with_file_name(SERVICE_FILE);
    if !service.is_file() {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!("falta o arquivo {SERVICE_FILE}"),
        ));
    }
    let file = HSTRING::from(service.as_os_str());
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: w!("ligar"),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: a estrutura e os textos vivem durante a chamada.
    if let Err(error) = unsafe { ShellExecuteExW(&mut request) } {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            return Ok(false);
        }
        return Err(error.into());
    }
    if request.hProcess.is_invalid() {
        return Err(Error::other("o Windows não iniciou a instalação"));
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
    if code == 0 {
        Ok(true)
    } else {
        Err(Error::other("o serviço dos sensores não iniciou"))
    }
}
