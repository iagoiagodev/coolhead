//! O overlay por cima da janela que a pessoa escolheu.
//!
//! É uma janela transparente do próprio app, que deixa o clique passar e anda junto com a outra.
//! Nada entra no programa escolhido.

use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use pcmon_core::{AppWindow, Area};
use pcmon_overlay::Position;
use serde::Serialize;
use tauri::{AppHandle, Emitter, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::panel::Panel;

/// Enquanto a janela anda, para o overlay não ficar para trás.
const MOVING: Duration = Duration::from_millis(8);
const STILL: Duration = Duration::from_millis(33);
const SETTLE: Duration = Duration::from_millis(500);
const RETRY: Duration = Duration::from_secs(5);
/// Distância da borda, como nos jogos.
const MARGIN: f64 = 16.0;
/// Menor que isso não dá para ler nada.
const SMALLEST: f64 = 48.0;

/// Em pixels da página, que o Windows aumenta conforme a escala da tela.
#[derive(Clone, Copy, PartialEq, Default, Serialize)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

/// Uma janela por vez. Fica fora da thread da interface e não segura o app na hora de fechar.
pub fn run(app: &AppHandle, panel: &Panel, chosen: &Receiver<()>) {
    let mut opened = 0u32;
    while chosen.recv().is_ok() {
        while let Some(target) = panel.window() {
            opened += 1;
            // O nome muda porque o anterior ainda pode estar fechando.
            match open(app, &format!("overlay-{opened}")) {
                Ok((window, handle)) => {
                    follow(&window, handle, panel, &target);
                    panel.set_floating_size(None);
                    let _ = window.destroy();
                }
                Err(_) => std::thread::sleep(RETRY),
            }
        }
    }
}

fn open(app: &AppHandle, label: &str) -> tauri::Result<(WebviewWindow, HWND)> {
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App("overlay.html".into()))
        .title("Coolhead: overlay")
        .inner_size(1.0, 1.0)
        .decorations(false)
        .shadow(false)
        .transparent(true)
        .resizable(false)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?;
    window.set_ignore_cursor_events(true)?;
    let handle = window.hwnd()?;
    // Sem isto, o Windows ainda desenha moldura e botões por trás do fundo transparente.
    // SAFETY: só muda o estilo de uma janela do próprio app.
    unsafe {
        let frame = WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
        let style = GetWindowLongW(handle, GWL_STYLE) as u32 & !frame.0 | WS_POPUP.0;
        SetWindowLongW(handle, GWL_STYLE, style as i32);
    }
    Ok((window, handle))
}

/// Volta quando a pessoa tira o overlay desta janela ou ela fecha.
fn follow(window: &WebviewWindow, overlay: HWND, panel: &Panel, target: &Arc<AppWindow>) {
    let above = HWND(target.id() as *mut _);
    let mut last_place = None;
    let mut last_room = Size::default();
    let mut moved = Instant::now();
    while panel
        .window()
        .is_some_and(|current| Arc::ptr_eq(&current, target))
        && target.is_open()
    {
        // SAFETY: consulta simples. A escala é a da tela em que o overlay está.
        let scale = f64::from(unsafe { GetDpiForWindow(overlay) }.max(96)) / 96.0;
        let (shown, position, size) = panel.floating_place();
        let area = target.area().filter(|_| shown);
        if let Some(area) = area {
            let room = Size {
                width: f64::from(area.width()) / scale - 2.0 * MARGIN,
                height: f64::from(area.height()) / scale - 2.0 * MARGIN,
            };
            if room != last_room {
                last_room = room;
                panel.set_room(room);
                let _ = window.emit("room", room);
            }
        }
        let place = area
            .zip(size)
            .filter(|_| last_room.width >= SMALLEST && last_room.height >= SMALLEST)
            .map(|(area, size)| place(area, size, position, scale));
        if place != last_place {
            last_place = place;
            moved = Instant::now();
            put(overlay, place);
        }
        if place.is_some() {
            keep_above(overlay, above);
        }
        std::thread::sleep(if moved.elapsed() < SETTLE {
            MOVING
        } else {
            STILL
        });
    }
}

/// Canto da janela onde o overlay fica.
fn place(area: Area, size: Size, position: Position, scale: f64) -> Area {
    use Position::*;
    let width = (size.width * scale).ceil() as i32;
    let height = (size.height * scale).ceil() as i32;
    let margin = (MARGIN * scale).round() as i32;
    let left = match position {
        TopLeft | BottomLeft => area.left + margin,
        TopCenter | BottomCenter => area.left + (area.width() - width) / 2,
        TopRight | BottomRight => area.right - margin - width,
    };
    let top = match position {
        TopLeft | TopCenter | TopRight => area.top + margin,
        BottomLeft | BottomCenter | BottomRight => area.bottom - margin - height,
    };
    Area {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

/// Sem esperar a thread da interface: na hora de fechar o app, ela espera por outras.
const QUIET: SET_WINDOW_POS_FLAGS =
    SET_WINDOW_POS_FLAGS(SWP_NOACTIVATE.0 | SWP_ASYNCWINDOWPOS.0 | SWP_NOOWNERZORDER.0);

fn put(overlay: HWND, place: Option<Area>) {
    // SAFETY: a janela é do próprio app. Se ela já fechou, a chamada só devolve erro.
    let _ = unsafe {
        match place {
            Some(place) => SetWindowPos(
                overlay,
                None,
                place.left,
                place.top,
                place.width(),
                place.height(),
                QUIET | SWP_NOZORDER | SWP_SHOWWINDOW,
            ),
            None => SetWindowPos(
                overlay,
                None,
                0,
                0,
                0,
                0,
                QUIET | SWP_NOZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW,
            ),
        }
    };
}

/// Logo acima da janela escolhida, e não de todas: outra janela na frente cobre as duas.
fn keep_above(overlay: HWND, target: HWND) {
    // SAFETY: só consultas, e a ordem de uma janela do próprio app.
    unsafe {
        let is_topmost = |window| GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        let topmost = is_topmost(target);
        let next = GetWindow(target, GW_HWNDPREV).ok();
        if next == Some(overlay) && is_topmost(overlay) == topmost {
            return;
        }
        let order = |after| {
            let _ = SetWindowPos(
                overlay,
                Some(after),
                0,
                0,
                0,
                0,
                QUIET | SWP_NOMOVE | SWP_NOSIZE,
            );
        };
        match next {
            Some(next) if next != overlay && is_topmost(next) == topmost => order(next),
            // A escolhida é a primeira do grupo dela. Sair das "sempre visíveis" põe o overlay
            // na frente das comuns, o que `HWND_TOP` nem sempre faz de fora do programa em uso.
            _ => {
                order(HWND_TOPMOST);
                if !topmost {
                    order(HWND_NOTOPMOST);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stays_in_the_chosen_corner() {
        let area = Area {
            left: 100,
            top: 50,
            right: 1100,
            bottom: 650,
        };
        let size = Size {
            width: 200.0,
            height: 80.0,
        };
        let corner = |position, scale| {
            let place = place(area, size, position, scale);
            (place.left, place.top)
        };
        assert_eq!(corner(Position::TopLeft, 1.0), (116, 66));
        assert_eq!(corner(Position::TopCenter, 1.0), (500, 66));
        assert_eq!(corner(Position::BottomRight, 1.0), (884, 554));
        // Tela em 150%.
        assert_eq!(corner(Position::BottomRight, 1.5), (776, 506));
    }
}
