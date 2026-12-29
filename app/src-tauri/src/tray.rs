//! O ícone perto do relógio, para onde o Coolhead vai ao minimizar.
//!
//! O ícone tem janela e thread próprias. A da interface pode estar ocupada, e a janela dela vai
//! sumir da barra de tarefas: sem um ícone confirmado pelo Windows, ela só minimiza.

use std::cell::{Cell, OnceCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::JoinHandle;

use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{GUID, HSTRING, PCWSTR, w};

use crate::icon::ICON;
use crate::panel::Panel;

/// O Windows chama o ícone por este nome, então quem desinstala consegue tirar o que ficou de um
/// Coolhead fechado à força.
const NAME: GUID = GUID::from_u128(0x11520766_9122_469d_b7a2_edc5747e15ac);
/// Quando o Windows não aceita o nome, por exemplo com o app em outra pasta, vale este número.
const NUMBER: u32 = 1;
const CLASS: PCWSTR = w!("CoolheadBandeja");

/// Recado do ícone: clique, menu e aviso.
const CALLED: u32 = WM_APP + 1;
/// A janela principal minimizou.
const MINIMIZED: u32 = WM_APP + 2;
const LEAVE: u32 = WM_APP + 3;
/// Ela se escondeu pela primeira vez.
const FIRST: u32 = WM_APP + 4;
/// Uma partida acabou.
const PLAYED: u32 = WM_APP + 5;

/// Enter ou espaço com o ícone escolhido pelo teclado. O `windows` não traz este número.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

/// Um Explorer que acabou de abrir pode perder o ícone sem avisar, então ele é conferido sempre.
const WATCH: usize = 1;
const WATCH_MS: u32 = 3_000;
/// Depois destas conferências sem ícone, a janela volta para a barra de tarefas.
const PATIENCE: u32 = 4;

const OPEN: u32 = 1;
const OVERLAY: u32 = 2;
const QUIT: u32 = 3;

/// Existe depois do primeiro aviso.
const TOLD: &str = "bandeja-avisada";

#[derive(Default)]
pub struct Tray {
    /// A janela do ícone. Zero se ela não abriu.
    window: AtomicIsize,
    /// A janela principal está só na bandeja.
    away: AtomicBool,
    /// Título e texto do resumo que falta mostrar.
    summary: Mutex<Option<(String, String)>>,
}

impl Tray {
    fn send(&self, message: u32) {
        let window = HWND(self.window.load(Ordering::SeqCst) as *mut _);
        if !window.is_invalid() {
            // SAFETY: sem ponteiros, e uma janela que já fechou só devolve erro.
            let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
        }
    }

    /// Um aviso do Windows com o resumo da partida. O clique abre a tela Jogos.
    pub fn tell_played(&self, title: String, text: String) {
        *self.summary.lock().unwrap() = Some((title, text));
        self.send(PLAYED);
    }

    /// Aberto junto com o Windows: a janela nasce escondida, e só o ícone aparece.
    pub fn start_away(&self, window: &WebviewWindow) {
        self.away.store(true, Ordering::SeqCst);
        let _ = AsRef::<tauri::Webview>::as_ref(window).hide();
    }

    /// Tira o ícone e encerra a thread dele.
    pub fn close(&self) {
        self.send(LEAVE);
    }
}

struct Icon {
    app: AppHandle,
    tray: Arc<Tray>,
    panel: Arc<Panel>,
    told: PathBuf,
    window: HWND,
    /// "A barra de tarefas nasceu": o Explorer reiniciou ou a escala mudou.
    taskbar: u32,
    picture: Cell<HICON>,
    named: Cell<bool>,
    missing: Cell<u32>,
    /// O último aviso é o resumo de uma partida.
    played: Cell<bool>,
}

thread_local! {
    static CURRENT: OnceCell<Icon> = const { OnceCell::new() };
}

/// `data` é a pasta que guarda se o primeiro aviso já apareceu.
pub fn start(app: AppHandle, panel: Arc<Panel>, data: PathBuf) -> (Arc<Tray>, JoinHandle<()>) {
    let tray = Arc::new(Tray::default());
    let shared = Arc::clone(&tray);
    let (ready, opened) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        let window = open_window();
        shared.window.store(
            window.map_or(0, |window| window.0 as isize),
            Ordering::SeqCst,
        );
        let _ = ready.send(());
        let Some(window) = window else { return };
        let icon = Icon {
            app,
            tray: shared,
            panel,
            told: data.join(TOLD),
            window,
            // SAFETY: o texto é fixo.
            taskbar: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
            picture: Cell::default(),
            named: Cell::new(true),
            missing: Cell::new(0),
            played: Cell::new(false),
        };
        icon.accept_messages();
        CURRENT.with(|current| {
            let icon = current.get_or_init(|| icon);
            icon.ensure();
            // SAFETY: a janela é desta thread.
            unsafe { SetTimer(Some(window), WATCH, WATCH_MS, None) };
        });
        let mut message = MSG::default();
        // SAFETY: a mensagem vive durante o laço, que é da thread dona da janela.
        while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            unsafe { DispatchMessageW(&message) };
        }
    });
    // Sem isto, fechar logo ao abrir não acharia a janela para encerrar a thread.
    let _ = opened.recv();
    (tray, thread)
}

/// Uma janela que nunca aparece. Não pode ser só de mensagens: essas não ouvem o Explorer voltar.
fn open_window() -> Option<HWND> {
    // SAFETY: a classe e os textos são fixos, e a janela é desta thread.
    unsafe {
        let program = HINSTANCE(GetModuleHandleW(None).ok()?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(answer),
            hInstance: program,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("Coolhead: bandeja"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(program),
            None,
        )
        .ok()
    }
}

extern "system" fn answer(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let handled = CURRENT.with(|current| {
        current
            .get()
            .is_some_and(|icon| icon.receive(message, w, l))
    });
    if handled {
        return LRESULT(0);
    }
    // SAFETY: repassa o que o Windows mandou.
    unsafe { DefWindowProcW(window, message, w, l) }
}

impl Icon {
    /// Como administrador, o Windows barra os recados do Explorer, que é um programa comum.
    fn accept_messages(&self) {
        for message in [self.taskbar, CALLED] {
            // SAFETY: a janela é nossa. Se falhar, o app comum continua recebendo.
            let _ =
                unsafe { ChangeWindowMessageFilterEx(self.window, message, MSGFLT_ALLOW, None) };
        }
    }

    fn receive(&self, message: u32, w: WPARAM, l: LPARAM) -> bool {
        match message {
            CALLED => match l.0 as u32 & 0xffff {
                NIN_SELECT | NIN_KEYSELECT => show(&self.app),
                NIN_BALLOONUSERCLICK => {
                    if self.played.take() {
                        let _ = self.app.emit("open-games", ());
                    }
                    show(&self.app);
                }
                WM_CONTEXTMENU => self.menu(point(w.0)),
                _ => {}
            },
            MINIMIZED => self.minimized(),
            FIRST => self.tell_first(),
            PLAYED => self.tell_played(),
            LEAVE => {
                self.remove();
                // SAFETY: a janela é desta thread.
                unsafe {
                    let _ = DestroyWindow(self.window);
                    PostQuitMessage(0);
                }
            }
            // Quem fecha é o app: de fora, o ícone sumiria com ele ainda aberto.
            WM_CLOSE => {}
            WM_DISPLAYCHANGE | WM_DPICHANGED => {
                self.ensure();
            }
            WM_TIMER if w.0 == WATCH => self.watch(),
            _ if message == self.taskbar => {
                self.ensure();
            }
            _ => return false,
        }
        true
    }

    fn data(&self) -> NOTIFYICONDATAW {
        let mut data = identity(self.window, self.named.get());
        data.uFlags |= NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CALLED;
        data.hIcon = self.picture.get();
        copy(&mut data.szTip, "Coolhead");
        data
    }

    /// Desenha no tamanho certo e confirma com o Windows que o ícone está lá.
    fn ensure(&self) -> bool {
        let old = self.picture.replace(picture().unwrap_or_default());
        let placed = tell(NIM_MODIFY, &self.data()) || self.add();
        if !old.is_invalid() {
            // SAFETY: este desenho é nosso e o Windows já trocou pelo novo.
            let _ = unsafe { DestroyIcon(old) };
        }
        placed
    }

    fn add(&self) -> bool {
        // Um Coolhead fechado à força deixa o dele, e o Windows não aceita dois com o mesmo nome.
        remove_left();
        let placed = [true, false].into_iter().any(|named| {
            self.named.set(named);
            tell(NIM_ADD, &self.data())
        });
        if placed {
            let mut data = self.data();
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            tell(NIM_SETVERSION, &data);
        }
        placed
    }

    fn remove(&self) {
        tell(NIM_DELETE, &identity(self.window, self.named.get()));
    }

    fn watch(&self) {
        if tell(NIM_MODIFY, &identity(self.window, self.named.get())) || self.ensure() {
            return self.missing.set(0);
        }
        self.missing.set(self.missing.get() + 1);
        if self.missing.get() == PATIENCE {
            show_in_taskbar(&self.app);
        }
    }

    fn minimized(&self) {
        if !self.ensure() {
            return;
        }
        let tray = Arc::clone(&self.tray);
        let (app, told) = (self.app.clone(), self.told.clone());
        let _ = self.app.run_on_main_thread(move || {
            if hide(&app, &tray) && !told.exists() {
                tray.send(FIRST);
            }
        });
    }

    fn tell_first(&self) {
        let told = self.balloon(
            "O Coolhead continua aberto",
            "Ele fica perto do relógio. Se não aparecer, clique na setinha ao lado. Para abrir de \
             novo, clique no ícone.",
        );
        if told {
            self.played.set(false);
            let _ = std::fs::write(&self.told, "");
        }
    }

    fn tell_played(&self) {
        let summary = self.tray.summary.lock().unwrap().take();
        if let Some((title, text)) = summary
            && self.balloon(&title, &text)
        {
            self.played.set(true);
        }
    }

    /// Um aviso do Windows, sem som.
    fn balloon(&self, title: &str, text: &str) -> bool {
        let mut data = identity(self.window, self.named.get());
        data.uFlags |= NIF_INFO;
        data.dwInfoFlags = NIIF_USER | NIIF_NOSOUND;
        copy(&mut data.szInfoTitle, title);
        copy(&mut data.szInfo, text);
        tell(NIM_MODIFY, &data)
    }

    fn menu(&self, at: POINT) {
        let overlay = if self.panel.is_on() {
            "Esconder overlay"
        } else {
            "Mostrar overlay"
        };
        match choose(self.window, at, overlay) {
            OPEN => show(&self.app),
            OVERLAY => self.panel.toggle(),
            QUIT => self.app.exit(0),
            _ => {}
        }
    }
}

/// Mostra o menu e espera a escolha. Zero se a pessoa clicar fora.
fn choose(window: HWND, at: POINT, overlay: &str) -> u32 {
    // SAFETY: o menu é criado e destruído aqui, e os textos vivem durante as chamadas.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        for (id, text) in [
            (OPEN, "Abrir o Coolhead"),
            (OVERLAY, overlay),
            (0, ""),
            (QUIT, "Sair"),
        ] {
            let kind = if id == 0 { MF_SEPARATOR } else { MF_STRING };
            let _ = AppendMenuW(menu, kind, id as usize, &HSTRING::from(text));
        }
        let _ = SetMenuDefaultItem(menu, OPEN, 0);
        // Sem a frente, o menu não fecha quando a pessoa clica fora dele.
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN;
        let chosen = TrackPopupMenuEx(menu, flags.0, at.x, at.y, window, None);
        let _ = DestroyMenu(menu);
        chosen.0 as u32
    }
}

fn identity(window: HWND, named: bool) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: NUMBER,
        ..Default::default()
    };
    if named {
        data.uFlags = NIF_GUID;
        data.guidItem = NAME;
    }
    data
}

fn tell(message: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: a estrutura vive durante a chamada.
    unsafe { Shell_NotifyIconW(message, data) }.as_bool()
}

/// Tira o ícone de um Coolhead que não fechou direito.
pub fn remove_left() {
    tell(NIM_DELETE, &identity(HWND::default(), true));
}

/// O desenho próprio do tamanho pequeno, na escala da tela em que está a barra de tarefas.
fn picture() -> Option<HICON> {
    // SAFETY: os textos são fixos e o recurso é do próprio programa.
    unsafe {
        let dpi = FindWindowW(w!("Shell_TrayWnd"), None)
            .map_or(0, |taskbar| GetDpiForWindow(taskbar))
            .max(96);
        let size = GetSystemMetricsForDpi(SM_CXSMICON, dpi);
        let program = HINSTANCE(GetModuleHandleW(None).ok()?.0);
        let image = LoadImageW(
            Some(program),
            ICON,
            IMAGE_ICON,
            size,
            size,
            IMAGE_FLAGS::default(),
        );
        Some(HICON(image.ok()?.0))
    }
}

/// O texto entra com o zero do fim, cortado se não couber.
fn copy(into: &mut [u16], text: &str) {
    let room = into.len() - 1;
    into.fill(0);
    for (place, unit) in into.iter_mut().zip(text.encode_utf16().take(room)) {
        *place = unit;
    }
}

/// Os dois números de 16 bits, com sinal: à esquerda da tela principal eles são negativos.
fn point(packed: usize) -> POINT {
    POINT {
        x: (packed as u16 as i16).into(),
        y: ((packed >> 16) as u16 as i16).into(),
    }
}

fn is_minimized(window: &WebviewWindow) -> bool {
    // SAFETY: só pergunta pela janela do próprio app.
    window
        .hwnd()
        .is_ok_and(|window| unsafe { IsIconic(window) }.as_bool())
}

/// Ao nascer escondida, ela também muda de tamanho.
fn is_visible(window: &WebviewWindow) -> bool {
    // SAFETY: só pergunta pela janela do próprio app.
    window
        .hwnd()
        .is_ok_and(|window| unsafe { IsWindowVisible(window) }.as_bool())
}

fn place(window: &WebviewWindow, how: SHOW_WINDOW_CMD) {
    if let Ok(window) = window.hwnd() {
        // Direto ao Windows: o Tauri restauraria a janela, e ela perderia o "maximizada".
        // SAFETY: a janela é do próprio app.
        let _ = unsafe { ShowWindow(window, how) };
    }
}

/// Roda na thread da interface, sempre que a janela principal muda de tamanho.
pub fn resized(window: &WebviewWindow) {
    let Some(tray) = window.try_state::<Arc<Tray>>() else {
        return;
    };
    if is_minimized(window) {
        tray.send(MINIMIZED);
    } else if is_visible(window) {
        reveal(window, &tray);
    }
}

/// Some da barra de tarefas e para de desenhar. Devolve `false` se ela já voltou nesse meio tempo.
fn hide(app: &AppHandle, tray: &Tray) -> bool {
    let Some(window) = app.get_webview_window("main") else {
        return false;
    };
    if !is_minimized(&window) {
        return false;
    }
    place(&window, SW_HIDE);
    tray.away.store(true, Ordering::SeqCst);
    // A página escondida não anima nem pinta, mas continua recebendo as leituras.
    let _ = AsRef::<tauri::Webview>::as_ref(&window).hide();
    true
}

fn reveal(window: &WebviewWindow, tray: &Tray) {
    if tray.away.swap(false, Ordering::SeqCst) {
        let _ = AsRef::<tauri::Webview>::as_ref(window).show();
    }
}

fn on_main(app: &AppHandle, act: impl FnOnce(&WebviewWindow, Option<&Tray>) + Send + 'static) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = handle.get_webview_window("main") {
            let tray = handle.try_state::<Arc<Tray>>();
            act(&window, tray.as_ref().map(|tray| tray.as_ref()));
        }
    });
}

/// Traz a janela de volta para a frente, no lugar e no tamanho de antes.
pub fn show(app: &AppHandle) {
    on_main(app, |window, tray| {
        if let Some(tray) = tray {
            reveal(window, tray);
        }
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    });
}

/// Volta só para a barra de tarefas, sem passar na frente de nada.
pub fn show_in_taskbar(app: &AppHandle) {
    on_main(app, |window, tray| {
        if let Some(tray) = tray
            && tray.away.load(Ordering::SeqCst)
        {
            reveal(window, tray);
            place(window, SW_SHOWMINNOACTIVE);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_can_be_left_of_the_main_screen() {
        let packed = (1040usize << 16) | (-300i16 as u16 as usize);
        assert_eq!(point(packed), POINT { x: -300, y: 1040 });
    }

    #[test]
    fn text_always_ends_with_zero() {
        let mut small = [9u16; 4];
        copy(&mut small, "ação longa");
        let expected: Vec<u16> = "açã\0".encode_utf16().collect();
        assert_eq!(small[..], expected);
    }
}
