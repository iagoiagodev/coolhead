//! A janela do Windows para escolher o arquivo de um jogo.

use std::path::PathBuf;

use anyhow::{Result, anyhow};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::core::w;

/// Fica aberta até a pessoa responder. `None` se ela desistir. `owner` é a janela que espera.
pub fn pick(owner: Option<isize>) -> Result<Option<PathBuf>> {
    // Uma thread só dela: a janela exige um modo do COM que as outras podem não ter.
    let picking = std::thread::spawn(move || {
        // SAFETY: a thread é nova, e o par só é desfeito depois de a janela ter sido solta.
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
            let picked = show(owner);
            CoUninitialize();
            picked
        }
    });
    let picked = picking
        .join()
        .map_err(|_| anyhow!("a janela de escolha parou"))?;
    Ok(picked?)
}

/// # Safety
/// O COM precisa estar aberto nesta thread.
unsafe fn show(owner: Option<isize>) -> windows::core::Result<Option<PathBuf>> {
    let types = [COMDLG_FILTERSPEC {
        pszName: w!("Programas"),
        pszSpec: w!("*.exe"),
    }];
    let owner = owner.map(|window| HWND(window as *mut _));
    // SAFETY: os textos são fixos, e o caminho é copiado antes de ser devolvido ao Windows.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        dialog.SetFileTypes(&types)?;
        dialog.SetTitle(w!("Escolha o arquivo do jogo"))?;
        dialog.SetOkButtonLabel(w!("Adicionar"))?;
        if let Err(error) = dialog.Show(owner) {
            let cancelled = error.code() == ERROR_CANCELLED.to_hresult();
            return if cancelled { Ok(None) } else { Err(error) };
        }
        let path = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Ok(Some(PathBuf::from(text?)))
    }
}
