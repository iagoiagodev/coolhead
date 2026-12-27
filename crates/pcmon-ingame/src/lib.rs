//! Parte que roda dentro do jogo. Só desenha o texto que o Coolhead manda: não lê a memória do jogo,
//! não captura teclas e não acessa arquivos nem rede.

use std::ffi::c_void;

use hudhook::hooks::dx11::ImguiDx11Hooks;
use hudhook::imgui::{Condition, Context, Ui};
use hudhook::windows::Win32::Foundation::HINSTANCE;
use hudhook::windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use hudhook::{Hudhook, ImguiRenderLoop, RenderContext, eject};
use pcmon_overlay::PanelReader;

struct Panel {
    reader: PanelReader,
    text: String,
}

impl ImguiRenderLoop for Panel {
    fn initialize(&mut self, context: &mut Context, _: &mut dyn RenderContext) {
        // Sem isto, o imgui cria um arquivo na pasta do jogo.
        context.set_ini_filename(None);
    }

    fn render(&mut self, ui: &mut Ui) {
        if self.reader.is_closed() {
            eject();
            return;
        }
        self.reader.read(&mut self.text);
        if self.text.is_empty() {
            return;
        }
        ui.window("##coolhead")
            .position([16.0, 16.0], Condition::Always)
            .bg_alpha(0.7)
            .no_decoration()
            .no_inputs()
            .always_auto_resize(true)
            .focus_on_appearing(false)
            .build(|| ui.text(&self.text));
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
                text: String::new(),
            };
            let hooks = Hudhook::builder()
                .with::<ImguiDx11Hooks>(panel)
                .with_hmodule(HINSTANCE(module as *mut c_void))
                .build();
            // Se falhar, o jogo segue sem painel.
            let _ = hooks.apply();
        });
    }
    1
}
