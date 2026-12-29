//! Parte que roda dentro do jogo. Mede o tempo entre os quadros e desenha o que o Coolhead manda:
//! não lê a memória do jogo, não captura teclas e não acessa arquivos nem rede.

mod draw;
mod drawing;
mod dx11;
mod hook;
mod layout;
mod probe;
mod vulkan;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use dx11::Dx11;
use hudhook::hooks::dx12::ImguiDx12Hooks;
use hudhook::imgui::{Context, Ui};
use hudhook::windows::Win32::Foundation::{HINSTANCE, HMODULE};
use hudhook::windows::Win32::System::LibraryLoader::{
    FreeLibraryAndExitThread, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GetModuleHandleExW,
};
use hudhook::windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use hudhook::windows::core::PCWSTR;
use hudhook::{Hudhook, ImguiRenderLoop, RenderContext, eject};
use pcmon_overlay::{FrameStats, PanelReader, PanelState, View, view};
use probe::DxgiProbe;
use vulkan::Vulkan;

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

impl Panel {
    fn open() -> anyhow::Result<Self> {
        Ok(Self {
            reader: PanelReader::open()?,
            fonts: draw::Fonts::default(),
            stats: FrameStats::default(),
            state: None,
            view: View::default(),
            updated: None,
            reset_at: None,
        })
    }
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

/// Quando mais de um tipo aparece, espera um pouco para ver todos antes de escolher.
const LOOK: Duration = Duration::from_millis(500);

enum Found {
    Dx11,
    Dx12,
    Vulkan(Box<Vulkan>),
}

/// Olha com o que o jogo desenha. `None`: o painel fechou antes de aparecer um quadro, ou entrar
/// derrubaria o jogo.
fn look(reader: &PanelReader) -> Option<Found> {
    let mut vulkan = None;
    let mut vulkan_tried = false;
    let dxgi = DxgiProbe::start();
    let mut seen_at: Option<Instant> = None;
    while !reader.is_closed() {
        if vulkan.is_none() && Vulkan::clashes() {
            return None;
        }
        // O jogo pode carregar o Vulkan só depois.
        if !vulkan_tried && Vulkan::is_loaded() {
            vulkan_tried = true;
            vulkan = Vulkan::start();
        }
        let dx12 = dxgi.as_ref().is_some_and(DxgiProbe::saw_dx12);
        let dx11 = dxgi.as_ref().is_some_and(DxgiProbe::saw_dx11);
        let in_vulkan = vulkan.as_ref().is_some_and(Vulkan::saw_frames);
        if dx12 || dx11 || in_vulkan {
            let seen_at = *seen_at.get_or_insert_with(Instant::now);
            if seen_at.elapsed() >= LOOK {
                // A placa pode mostrar o Vulkan por uma tela do DirectX: o Vulkan ganha.
                return Some(match vulkan {
                    Some(vulkan) if in_vulkan => Found::Vulkan(Box::new(vulkan)),
                    _ if dx12 => Found::Dx12,
                    _ => Found::Dx11,
                });
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

fn wait_closed(reader: &PanelReader) {
    while !reader.is_closed() {
        std::thread::sleep(CHECK_CLOSED);
    }
}

/// Fica no jogo até o Coolhead fechar o painel. Se algo falhar, o jogo segue sem painel.
fn stay(module: HMODULE) {
    // Sem o Coolhead do outro lado, não mexe em nada.
    let (Ok(reader), Ok(panel)) = (PanelReader::open(), Panel::open()) else {
        return;
    };
    if !hook::start() {
        return;
    }
    // Os desvios de olhar saem antes de os de desenhar entrarem.
    match look(&reader) {
        None => return hook::stop(),
        Some(Found::Dx11) => {
            if let Some(dx11) = Dx11::start(panel) {
                wait_closed(&reader);
                dx11.leave();
            }
            return hook::stop();
        }
        Some(Found::Vulkan(vulkan)) => {
            vulkan.draw(panel);
            wait_closed(&reader);
            vulkan.leave();
            return hook::stop();
        }
        Some(Found::Dx12) => {}
    }
    // A hudhook solta esta segunda referência quando sai, no próximo quadro do jogo.
    if hold(module).is_none() {
        return hook::stop();
    }
    // Ela para com pânico quando não consegue montar a tela provisória.
    let applied = catch_unwind(AssertUnwindSafe(|| {
        let builder = Hudhook::builder().with_hmodule(HINSTANCE(module.0));
        let builder = builder.with::<ImguiDx12Hooks>(panel);
        builder.build().apply().is_ok()
    }));
    if matches!(applied, Ok(true)) {
        wait_closed(&reader);
        eject();
    }
}

/// Mais uma referência a esta DLL, para ela não sair antes da hora.
fn hold(module: HMODULE) -> Option<HMODULE> {
    let mut held = HMODULE::default();
    let address = PCWSTR(module.0.cast_const().cast());
    // SAFETY: o endereço é do começo desta DLL, que está carregada.
    unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, address, &mut held) }
        .ok()?;
    Some(held)
}

/// O Windows chama ao carregar a DLL. O trabalho vai para outra thread porque aqui quase nada é
/// permitido.
#[unsafe(no_mangle)]
extern "system" fn DllMain(module: HINSTANCE, reason: u32, _: *mut c_void) -> i32 {
    if reason == DLL_PROCESS_ATTACH {
        let module = module.0 as usize;
        std::thread::spawn(move || {
            let module = HMODULE(module as *mut c_void);
            stay(module);
            // SAFETY: solta a referência de quem carregou a DLL e encerra esta thread num passo só.
            // Quem ainda desenha segura a própria.
            unsafe { FreeLibraryAndExitThread(module, 0) };
        });
    }
    1
}
