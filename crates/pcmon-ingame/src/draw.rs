//! Letras e desenho do overlay. As medidas vêm de `layout` e crescem junto com a resolução.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Duration;

use hudhook::RenderContext;
use hudhook::imgui::{
    Context, DrawListMut, FontConfig, FontGlyphRanges, FontId, FontSource, TextureId, Ui,
};
use pcmon_overlay::{FrameStats, PanelConfig, Position, Readings, View, rgb, view};

use crate::layout::{ASCENT, DESCENT, Face, Ink, Layout, WARNING_WIDTH, Weight, layout};

const MEDIUM: &[u8] = include_bytes!("../../../third_party/figtree/Figtree-Medium.ttf");
const SEMIBOLD: &[u8] = include_bytes!("../../../third_party/figtree/Figtree-SemiBold.ttf");
const BOLD: &[u8] = include_bytes!("../../../third_party/figtree/Figtree-Bold.ttf");
/// Só as letras que aparecem: a imagem fica pequena até em 4K.
const GLYPHS: &[u32] = &[
    0x20, 0x7A, 0xB0, 0xB0, 0xE1, 0xE1, 0xE3, 0xE3, 0xE9, 0xE9, 0x2014, 0x2014, 0,
];
const MARGIN: f32 = 24.0;
const OUTLINE: f32 = 2.5;
const CHART_LINE: f32 = 1.8;
const CHART_POINTS: usize = 120;

type Color = [f32; 4];
type Widths = HashMap<(usize, char), f32>;

const fn color(rgb: [u8; 3], alpha: f32) -> Color {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
        alpha,
    ]
}
const BACKGROUND: [u8; 3] = [0x10, 0x13, 0x16];
const TEXT: Color = color([0xF4, 0xF6, 0xF7], 1.0);
const MUTED: Color = color([0xA7, 0xB0, 0xB7], 1.0);
const WARNING: Color = color([0xFF, 0xC4, 0x6B], 1.0);
const DARK: Color = color([0x0B, 0x0D, 0x0F], 1.0);
const LINE: Color = [1.0, 1.0, 1.0, 0.16];
const BORDER: Color = [1.0, 1.0, 1.0, 0.10];

#[derive(PartialEq)]
struct Made {
    /// Quanto uma medida de 1080 linhas vale nesta tela.
    scale: f32,
    /// Na ordem em que o imgui guarda as letras.
    faces: Vec<Face>,
}

#[derive(Default)]
pub struct Fonts {
    /// Altura da tela e escolhas da última conta.
    asked: Option<(f32, PanelConfig)>,
    made: Option<Made>,
    /// Largura de cada letra, em pixels, com o número da fonte.
    widths: Widths,
    /// Uma por tamanho: a biblioteca não apaga imagens, então cada uma é usada de novo.
    textures: HashMap<(u32, u32), TextureId>,
}

impl Fonts {
    /// Refaz as letras quando a tela, o tamanho ou os itens mudam, para nunca esticar a imagem.
    pub fn prepare(
        &mut self,
        context: &mut Context,
        render_context: &mut dyn RenderContext,
        config: &PanelConfig,
    ) {
        let height = context.io().display_size[1];
        let asked = self.asked.as_ref();
        if height < 1.0 || asked.is_some_and(|(at, old)| *at == height && old == config) {
            return;
        }
        self.asked = Some((height, config.clone()));
        let made = Made {
            scale: (height / 1080.0 * f32::from(config.scale_pct) / 100.0).clamp(0.4, 6.0),
            faces: faces(config),
        };
        if self.made.as_ref() == Some(&made) {
            return;
        }
        self.made = None;
        self.widths.clear();

        let fonts = context.fonts();
        fonts.clear();
        for face in &made.faces {
            fonts.add_font(&[FontSource::TtfData {
                data: match face.weight {
                    Weight::Medium => MEDIUM,
                    Weight::SemiBold => SEMIBOLD,
                    Weight::Bold => BOLD,
                },
                // O imgui mede a letra pela altura da linha inteira.
                size_pixels: f32::from(face.size) * made.scale * (ASCENT + DESCENT),
                config: Some(FontConfig {
                    glyph_ranges: FontGlyphRanges::from_slice(GLYPHS),
                    ..Default::default()
                }),
            }]);
        }
        let image = fonts.build_rgba32_texture();
        let size = (image.width, image.height);
        let id = match self.textures.get(&size) {
            Some(id) => render_context
                .replace_texture(*id, image.data, size.0, size.1)
                .map(|()| *id),
            None => render_context.load_texture(image.data, size.0, size.1),
        };
        // Sem imagem não há letras: não desenha nada.
        if let Ok(id) = id {
            self.textures.insert(size, id);
            fonts.tex_id = id;
            self.made = Some(made);
        }
    }

    /// O jogo criou uma tela nova: o que havia na antiga não vale mais.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

/// Tamanhos de letra que estas escolhas pedem, já com o recado.
fn faces(config: &PanelConfig) -> Vec<Face> {
    let stats = FrameStats::default();
    let view = view(
        config,
        &Readings::default(),
        &stats,
        Some(Duration::ZERO),
        None,
    );
    let mut faces = Vec::new();
    for text in &layout(&view, &|_, _| 0.0).texts {
        if !faces.contains(&text.look.face) {
            faces.push(text.look.face);
        }
    }
    faces
}

struct Pen<'a> {
    ui: &'a Ui,
    faces: &'a [Face],
    ids: Vec<FontId>,
    widths: RefCell<Widths>,
    scale: f32,
}

impl Pen<'_> {
    /// Chama `each` com a posição e a largura de cada letra, em pixels, e devolve o total.
    fn letters(
        &self,
        face: Face,
        text: &str,
        spacing: f32,
        mut each: impl FnMut(f32, &str),
    ) -> f32 {
        /// O imgui arredonda a medida para cima: medir muitas de uma vez dilui o erro.
        const COPIES: usize = 64;
        let index = self.faces.iter().position(|known| *known == face);
        let Some((index, id)) = index.and_then(|index| Some((index, self.ids.get(index)?))) else {
            return 0.0;
        };
        let _font = self.ui.push_font(*id);
        let mut widths = self.widths.borrow_mut();
        let mut width = |letter: char| {
            *widths.entry((index, letter)).or_insert_with(|| {
                let copies = String::from_iter([letter; COPIES]);
                self.ui.calc_text_size(copies)[0] / COPIES as f32
            })
        };
        // Todo algarismo ocupa o mesmo espaço: o overlay não treme quando o número muda.
        // O do 4 é o que a Figtree usa nos números de largura fixa.
        let digit = width('4');
        let mut bytes = [0; 4];
        let mut x = 0.0;
        for letter in text.chars() {
            let own = width(letter);
            let space = if letter.is_ascii_digit() { digit } else { own };
            each(x + (space - own) / 2.0, letter.encode_utf8(&mut bytes));
            x += space + spacing;
        }
        x
    }
}

pub fn draw(ui: &Ui, fonts: &mut Fonts, config: &PanelConfig, view: &View, stats: &FrameStats) {
    let Some(made) = &fonts.made else {
        return;
    };
    let scale = made.scale;
    let pen = Pen {
        ui,
        faces: &made.faces,
        ids: ui.fonts().fonts(),
        widths: RefCell::new(std::mem::take(&mut fonts.widths)),
        scale,
    };
    let layout = layout(view, &|face, text| {
        pen.letters(face, text, 0.0, |_, _| ()) / scale
    });
    if layout.width == 0.0 {
        return;
    }
    let size = [layout.width * scale, layout.height * scale];
    let origin = origin(ui.io().display_size, size, config.position);
    let list = ui.get_foreground_draw_list();
    background(&list, config, origin, size, layout.radius * scale, scale);

    let accent = color(rgb(&config.accent).unwrap_or([255; 3]), 1.0);
    let ink = |ink| match ink {
        Ink::Text => TEXT,
        Ink::Muted => MUTED,
        Ink::Accent => accent,
        Ink::Warning => WARNING,
        Ink::Line => LINE,
    };
    for rect in &layout.rects {
        let from = [origin[0] + rect.x * scale, origin[1] + rect.y * scale].map(f32::round);
        let size = [rect.width * scale, rect.height * scale].map(|side| side.round().max(1.0));
        list.add_rect(from, [from[0] + size[0], from[1] + size[1]], ink(rect.ink))
            .rounding(size[0].min(size[1]) / 2.0)
            .filled(true)
            .build();
    }
    chart(&list, &layout, origin, scale, accent, stats);
    warnings(&list, &layout, origin, scale);
    cunhas(&list, &layout, origin, scale, accent, ui.time());
    texts(&list, &pen, &layout, origin, &ink);
    fonts.widths = pen.widths.into_inner();
}

fn origin(screen: [f32; 2], size: [f32; 2], position: Position) -> [f32; 2] {
    use Position::*;
    let margin = MARGIN * screen[1] / 1080.0;
    let far = [0, 1].map(|axis| (screen[axis] - margin - size[axis]).max(0.0));
    let x = match position {
        TopLeft | BottomLeft => margin,
        TopCenter | BottomCenter => ((screen[0] - size[0]) / 2.0).max(0.0),
        TopRight | BottomRight => far[0],
    };
    let y = match position {
        TopLeft | TopCenter | TopRight => margin,
        BottomLeft | BottomCenter | BottomRight => far[1],
    };
    [x.round(), y.round()]
}

fn background(
    list: &DrawListMut<'_>,
    config: &PanelConfig,
    origin: [f32; 2],
    size: [f32; 2],
    radius: f32,
    scale: f32,
) {
    let opacity = f32::from(config.background_pct()) / 100.0;
    if opacity == 0.0 {
        return;
    }
    let end = [origin[0] + size[0], origin[1] + size[1]];
    list.add_rect(origin, end, color(BACKGROUND, opacity))
        .rounding(radius)
        .filled(true)
        .build();
    list.add_rect(origin, end, BORDER)
        .rounding(radius)
        .thickness(scale.max(1.0))
        .build();
}

fn chart(
    list: &DrawListMut<'_>,
    layout: &Layout,
    origin: [f32; 2],
    scale: f32,
    accent: Color,
    stats: &FrameStats,
) {
    let Some(place) = &layout.chart else {
        return;
    };
    let (left, top) = (origin[0] + place.x * scale, origin[1] + place.y * scale);
    let (width, height) = (place.width * scale, place.height * scale);
    let floor = (top + height).round();
    list.add_line([left, floor], [left + width, floor], LINE)
        .thickness(scale.max(1.0))
        .build();
    let times: Vec<f32> = stats.chart().collect();
    if times.len() < 2 {
        return;
    }
    let average = times.iter().sum::<f32>() / times.len() as f32;
    // No mínimo o dobro da média: um jogo estável aparece como linha reta, não como serra.
    let highest = times.iter().copied().fold(average * 2.0, f32::max);
    let first = CHART_POINTS.saturating_sub(times.len());
    let points: Vec<[f32; 2]> = times
        .iter()
        .enumerate()
        .map(|(index, ms)| {
            let part = (first + index) as f32 / (CHART_POINTS - 1) as f32;
            [left + width * part, top + height * (1.0 - ms / highest)]
        })
        .collect();
    if layout.outline {
        list.add_polyline(points.clone(), DARK)
            .thickness((CHART_LINE + 2.0 * OUTLINE) * scale)
            .build();
    }
    list.add_polyline(points, accent)
        .thickness(CHART_LINE * scale)
        .build();
}

fn warnings(list: &DrawListMut<'_>, layout: &Layout, origin: [f32; 2], scale: f32) {
    for [x, base] in &layout.warnings {
        let point = |right: f32, up: f32| {
            [
                origin[0] + (x + right) * scale,
                origin[1] + (base - up) * scale,
            ]
        };
        let corners = [
            point(WARNING_WIDTH / 2.0, 11.5),
            point(WARNING_WIDTH - 0.2, 0.5),
            point(0.2, 0.5),
        ];
        if layout.outline {
            list.add_triangle(corners[0], corners[1], corners[2], DARK)
                .thickness(2.0 * OUTLINE * scale)
                .build();
        }
        list.add_triangle(corners[0], corners[1], corners[2], WARNING)
            .filled(true)
            .build();
    }
}

/// Quanto a boca abre para cada lado, em graus.
const MOUTH: f32 = 34.6;

fn cunhas(
    list: &DrawListMut<'_>,
    layout: &Layout,
    origin: [f32; 2],
    scale: f32,
    accent: Color,
    time: f64,
) {
    /// Duração da mordida, em segundos.
    const BITE: f32 = 0.3;
    const STEPS: u8 = 20;
    for cunha in &layout.cunhas {
        let unit = cunha.size * scale / 20.0;
        let (left, top) = (origin[0] + cunha.x * scale, origin[1] + cunha.y * scale);
        let second = time.fract() as f32;
        let closed = if cunha.bites && second < BITE {
            (second / BITE * std::f32::consts::PI).sin()
        } else {
            0.0
        };
        let mouth = MOUTH * (1.0 - 0.9 * closed);
        let tip = [left + 10.6 * unit, top + 10.0 * unit];
        // Duas metades com sobra no meio: o imgui só preenche formas sem reentrância.
        let half = |from: f32, to: f32| {
            let mut points = vec![tip];
            points.extend((0..=STEPS).map(|step| {
                let angle = from + (to - from) * f32::from(step) / f32::from(STEPS);
                let (sin, cos) = angle.to_radians().sin_cos();
                [
                    left + (9.66 + 9.6 * cos) * unit,
                    top + (10.0 + 9.6 * sin) * unit,
                ]
            }));
            points.push(tip);
            points
        };
        let halves = [half(mouth, 190.0), half(170.0, 360.0 - mouth)];
        if layout.outline {
            for points in &halves {
                list.add_polyline(points.clone(), DARK)
                    .thickness(2.0 * OUTLINE * scale)
                    .build();
            }
        }
        for mut points in halves {
            points.pop();
            list.add_polyline(points, accent).filled(true).build();
        }
    }
}

fn texts(
    list: &DrawListMut<'_>,
    pen: &Pen<'_>,
    layout: &Layout,
    origin: [f32; 2],
    ink: &dyn Fn(Ink) -> Color,
) {
    let scale = pen.scale;
    let write = |offset: [f32; 2], dark: bool| {
        for text in &layout.texts {
            let look = text.look;
            let color = if dark { DARK } else { ink(look.ink) };
            let left = origin[0] + text.x * scale;
            let top = (text.base - f32::from(look.face.size) * ASCENT) * scale;
            let y = (origin[1] + top).round() + offset[1];
            pen.letters(look.face, &text.text, look.spacing * scale, |x, letter| {
                list.add_text([(left + x).round() + offset[0], y], color, letter);
            });
        }
    };
    if layout.outline {
        // Todos os contornos vêm antes, para nenhum cobrir a letra do lado.
        for step in 0..16u8 {
            let (sin, cos) = (f32::from(step) * std::f32::consts::PI / 8.0).sin_cos();
            write([cos * OUTLINE * scale, sin * OUTLINE * scale], true);
        }
    }
    write([0.0, 0.0], false);
}
