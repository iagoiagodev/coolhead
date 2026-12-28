//! O que o DirectX 11 e o Vulkan têm em comum: o imgui, o painel e o relógio dele.

use std::time::{Duration, Instant};

use hudhook::imgui::{BackendFlags, Context, DrawData};
use hudhook::{ImguiRenderLoop, RenderContext};

use crate::Panel;

/// Com duas janelas ao mesmo tempo, desenha só na primeira.
pub const OTHER_WINDOW: Duration = Duration::from_secs(1);

pub struct Drawing {
    context: Context,
    panel: Panel,
    /// Quando saiu o último quadro com painel.
    pub last: Instant,
}

impl Drawing {
    pub fn new(panel: Panel) -> Self {
        let mut context = Context::create();
        context.set_ini_filename(None);
        context.io_mut().backend_flags |= BackendFlags::RENDERER_HAS_VTX_OFFSET;
        Self {
            context,
            panel,
            last: Instant::now(),
        }
    }

    /// Prepara para peças novas da placa.
    pub fn start(&mut self, engine: &mut dyn RenderContext) {
        self.panel.initialize(&mut self.context, engine);
        // O imgui não abre um quadro sem letras, e as nossas só vêm com o primeiro recado.
        let fonts = self.context.fonts();
        let image = fonts.build_rgba32_texture();
        if let Ok(id) = engine.load_texture(image.data, image.width, image.height) {
            fonts.tex_id = id;
        }
    }

    pub fn frame(
        &mut self,
        size: [f32; 2],
        now: Instant,
        engine: &mut dyn RenderContext,
    ) -> &DrawData {
        let io = self.context.io_mut();
        io.display_size = size;
        io.update_delta_time(now - self.last);
        self.last = now;
        self.panel.before_render(&mut self.context, engine);
        self.panel.render(self.context.frame());
        self.context.render()
    }
}
