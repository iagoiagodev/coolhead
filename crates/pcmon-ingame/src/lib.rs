//! Parte que roda dentro do jogo. Mede o tempo entre os quadros e desenha o que o Coolhead manda:
//! não lê a memória do jogo, não captura teclas e não acessa arquivos nem rede.

mod draw;
mod layout;

use std::ffi::c_void;
use std::time::{Duration, Instant};

use hudhook::hooks::dx11::ImguiDx11Hooks;
use hudhook::imgui::{Context, Ui};
use hudhook::windows::Win32::Foundation::{HINSTANCE, HMODULE};
use hudhook::windows::Win32::System::LibraryLoader::{
    FreeLibraryAndExitThread, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW,
};
use hudhook::windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use hudhook::windows::core::PCWSTR;
use hudhook::{Hudhook, ImguiRenderLoop, RenderContext, eject};
use pcmon_overlay::{FrameStats, PanelReader, PanelState, View, view};

/// Trocar os números a cada quadro deixaria impossível de ler.
const REFRESH: Duration = Duration::from_millis(500);
const CHECK_CLOSED: Duration = Duration::from_millis(200);

struct Panel {
    reader: PanelReader,
    fonts: draw::Fonts,
    stats: FrameStats,
    state: Option<PanelState>,
    view: View,
    updated: Option<Instant>,
    reset_at: Option<Instant>,
}

impl ImguiRenderLoop for Panel {
    fn initialize(&mut self, context: &mut Context, _: &mut dyn RenderContext) {
        // Sem isto, o imgui cria um arquivo na pasta do jogo.
        context.set_ini_filename(None);
        self.fonts.forget();
    }

    fn before_render(&mut self, context: &mut Context, render_context: &mut dyn RenderContext) {
        let now = Instant::now();
        self.stats.tick(now);
        if let Some(state) = self.reader.read_new() {
            let old = self.state.as_ref();
            if old.is_some_and(|old| old.reset != state.reset) {
                self.stats.reset();
                self.reset_at = Some(now);
                self.updated = None;
            }
            if old.is_none_or(|old| old.config != state.config || old.notice != state.notice) {
                self.updated = None;
            }
            self.state = Some(state);
        }
        let Some(state) = &self.state else {
            return;
        };
        self.fonts.prepare(context, render_context, &state.config);
        if self.updated.is_none_or(|updated| now - updated >= REFRESH) {
            self.updated = Some(now);
            let since_reset = self.reset_at.map(|reset| now - reset);
            self.view = view(
                &state.config,
                &state.readings,
                &self.stats,
                since_reset,
                state.notice.as_ref(),
            );
        }
    }

    fn render(&mut self, ui: &mut Ui) {
        if self.reader.is_closed() {
            return;
        }
        self.reader.set_drawing();
        if let Some(state) = self.state.as_ref().filter(|state| state.visible) {
            draw::draw(ui, &mut self.fonts, &state.config, &self.view, &self.stats);
        }
    }
}

/// Espera o Coolhead fechar o painel e pede para a DLL sair. Fica fora do desenho porque um jogo que
/// carrega o DirectX 11 sem desenhar com ele nunca chama [`Panel::render`].
fn leave_when_closed() {
    let mut module = HMODULE::default();
    // SAFETY: o endereço é desta DLL. A referência extra segura a DLL até esta thread acabar, porque
    // o resto pode sair antes; `FreeLibraryAndExitThread` solta e encerra num passo só.
    unsafe {
        if GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
            PCWSTR(leave_when_closed as *const () as *const u16),
            &mut module,
        )
        .is_err()
        {
            return;
        }
        if let Ok(reader) = PanelReader::open() {
            while !reader.is_closed() {
                std::thread::sleep(CHECK_CLOSED);
            }
        }
        eject();
        FreeLibraryAndExitThread(module, 0);
    }
}

/// O Windows chama ao carregar a DLL. O trabalho vai para outra thread porque aqui quase nada é
/// permitido.
#[unsafe(no_mangle)]
extern "system" fn DllMain(module: HINSTANCE, reason: u32, _: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        let module = module.0 as usize;
        std::thread::spawn(move || {
            // Sem o Coolhead do outro lado, não mexe em nada.
            let Ok(reader) = PanelReader::open() else {
                return;
            };
            let panel = Panel {
                reader,
                fonts: draw::Fonts::default(),
                stats: FrameStats::default(),
                state: None,
                view: View::default(),
                updated: None,
                reset_at: None,
            };
            let hooks = Hudhook::builder()
                .with::<ImguiDx11Hooks>(panel)
                .with_hmodule(HINSTANCE(module as *mut c_void))
                .build();
            // Se falhar, o jogo segue sem painel.
            if hooks.apply().is_ok() {
                leave_when_closed();
            }
        });
    }
    1
}
