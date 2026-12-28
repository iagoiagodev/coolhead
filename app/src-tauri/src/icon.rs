//! O ícone da janela, no tamanho em que o Windows mostra.
//!
//! O Tauri entrega só o maior desenho do `icon.ico`, e o Windows encolhe. Os pequenos têm desenho
//! próprio, então cada tamanho sai direto do programa.

use tauri::WebviewWindow;
use windows::Win32::Foundation::{HINSTANCE, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

/// Número que o `tauri-build` dá ao ícone dentro do programa.
pub const ICON: PCWSTR = PCWSTR(32512 as *const u16);

/// Chamar de novo quando a escala da tela muda.
pub fn fit(window: &WebviewWindow) -> tauri::Result<()> {
    let window = window.hwnd()?;
    // SAFETY: a janela é do próprio app e `LR_SHARED` deixa o ícone por conta do Windows.
    unsafe {
        let dpi = GetDpiForWindow(window).max(96);
        let program = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
        for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            // Sem o desenho, fica o ícone que o Tauri já colocou.
            if let Ok(icon) = LoadImageW(Some(program), ICON, IMAGE_ICON, size, size, LR_SHARED) {
                let (kind, icon) = (WPARAM(kind as usize), LPARAM(icon.0 as isize));
                SendMessageW(window, WM_SETICON, Some(kind), Some(icon));
            }
        }
    }
    Ok(())
}
