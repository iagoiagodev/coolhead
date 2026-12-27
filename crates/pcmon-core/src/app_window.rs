//! Janelas abertas, para a pessoa escolher uma e o overlay ir junto com ela.
//!
//! Só pergunta ao Windows o lugar e o nome da janela. Não entra no programa.

use std::path::Path;

use serde::Serialize;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GetAncestor, GetClientRect, GetForegroundWindow, GetWindowTextW, IsIconic,
    IsWindow, IsWindowVisible,
};

use crate::apps::{RunningApp, is_app_window, is_cloaked, owner, window_handles, window_pid};

/// Em pixels da tela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Area {
    pub fn width(self) -> i32 {
        self.right - self.left
    }

    pub fn height(self) -> i32 {
        self.bottom - self.top
    }

    fn common(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }
}

pub struct AppWindow {
    /// O `HWND`. Como número, pode ir de uma thread para outra.
    id: isize,
    /// O Windows reaproveita o número de janelas fechadas: o processo confirma que é a mesma.
    frame: u32,
    app: RunningApp,
}

impl AppWindow {
    /// As que aparecem na barra de tarefas, com a da frente primeiro. Sem as do próprio app.
    pub fn all() -> Vec<Self> {
        window_handles().into_iter().filter_map(Self::new).collect()
    }

    /// A que a pessoa está usando agora.
    pub fn foreground() -> Option<Self> {
        // SAFETY: consultas simples; sem janela na frente, vem nulo. Um aviso ou uma caixa
        // aberta leva à janela principal dela.
        Self::new(unsafe { GetAncestor(GetForegroundWindow(), GA_ROOTOWNER) })
    }

    pub fn find(id: isize) -> Option<Self> {
        Self::new(HWND(id as *mut _))
    }

    fn new(window: HWND) -> Option<Self> {
        if window.is_invalid() || !is_app_window(window) {
            return None;
        }
        let app = RunningApp::open(owner(window))?;
        (app.pid != std::process::id()).then(|| Self {
            id: window.0 as isize,
            frame: window_pid(window),
            app,
        })
    }

    fn handle(&self) -> HWND {
        HWND(self.id as *mut _)
    }

    pub fn id(&self) -> isize {
        self.id
    }

    pub fn pid(&self) -> u32 {
        self.app.pid
    }

    pub fn path(&self) -> &Path {
        &self.app.path
    }

    pub fn title(&self) -> String {
        let mut text = [0u16; 256];
        // SAFETY: o texto vive durante a chamada. Não espera um programa travado.
        let length = unsafe { GetWindowTextW(self.handle(), &mut text) };
        String::from_utf16_lossy(&text[..length.max(0) as usize])
    }

    pub fn is_open(&self) -> bool {
        // SAFETY: consulta simples.
        let exists = unsafe { IsWindow(Some(self.handle())).as_bool() };
        exists && window_pid(self.handle()) == self.frame
    }

    /// A parte de dentro da janela. `None` quando ela não está na tela: minimizada, escondida ou
    /// em outra área de trabalho.
    pub fn area(&self) -> Option<Area> {
        let window = self.handle();
        let (mut inside, mut corner) = (RECT::default(), POINT::default());
        let mut frame = RECT::default();
        // SAFETY: só consultas; as variáveis vivem durante as chamadas e o tamanho é o dela.
        unsafe {
            if !IsWindowVisible(window).as_bool()
                || IsIconic(window).as_bool()
                || is_cloaked(window)
            {
                return None;
            }
            GetClientRect(window, &mut inside).ok()?;
            ClientToScreen(window, &mut corner).ok().ok()?;
            DwmGetWindowAttribute(
                window,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                (&raw mut frame).cast(),
                size_of_val(&frame) as u32,
            )
            .ok()?;
        }
        // Janelas com a barra desenhada por elas contam a borda invisível como parte de dentro.
        let area = Area {
            left: corner.x,
            top: corner.y,
            right: corner.x + inside.right,
            bottom: corner.y + inside.bottom,
        }
        .common(Area {
            left: frame.left,
            top: frame.top,
            right: frame.right,
            bottom: frame.bottom,
        });
        (area.width() > 0 && area.height() > 0).then_some(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_visible_part_counts() {
        let area = |left, top, right, bottom| Area {
            left,
            top,
            right,
            bottom,
        };
        // Maximizada, a janela passa 8 pixels de cada lado da tela.
        let common = area(-8, 0, 1928, 1048).common(area(0, 0, 1920, 1040));
        assert_eq!(common, area(0, 0, 1920, 1040));
        assert_eq!((common.width(), common.height()), (1920, 1040));
    }

    #[test]
    fn open_windows_can_be_found_again() {
        assert!(AppWindow::find(0).is_none());
        for window in AppWindow::all() {
            assert_ne!(window.pid(), std::process::id());
            // Uma janela pode fechar no meio do teste.
            if let Some(same) = AppWindow::find(window.id()) {
                assert_eq!(same.path(), window.path());
            }
        }
    }
}
