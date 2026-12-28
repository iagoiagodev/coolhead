//! Onde cada coisa do overlay fica, em medidas do desenho: tela de 1080 linhas, tamanho médio.

use pcmon_overlay::{Note, PanelStyle, PartView, View};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Medium,
    SemiBold,
    Bold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Face {
    pub size: u8,
    pub weight: Weight,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Text,
    Muted,
    Accent,
    Warning,
    Line,
}

#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub face: Face,
    pub ink: Ink,
    /// Espaço depois de cada letra.
    pub spacing: f32,
}

pub struct Text {
    pub x: f32,
    /// Linha em que as letras se apoiam.
    pub base: f32,
    pub look: Look,
    pub text: String,
}

pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub ink: Ink,
}

/// O símbolo do Coolhead: um disco com a boca aberta para a direita.
pub struct Cunha {
    pub x: f32,
    /// Em cima.
    pub y: f32,
    pub size: f32,
    /// Morde uma vez por segundo.
    pub bites: bool,
}

#[derive(Default)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub outline: bool,
    pub texts: Vec<Text>,
    pub rects: Vec<Rect>,
    /// Canto de baixo, à esquerda, de cada triângulo de aviso.
    pub warnings: Vec<[f32; 2]>,
    pub cunhas: Vec<Cunha>,
    /// Lugar do gráfico do tempo por quadro.
    pub chart: Option<Rect>,
}

pub const WARNING_WIDTH: f32 = 13.0;
const WARNING_GAP: f32 = 5.0;
const NOTE_MARK: f32 = 11.0;
const NOTE_GAP: f32 = 7.0;
/// Temperatura, uso, clock e watts, com letras de 16.
const COLUMNS: [f32; 4] = [52.0, 52.0, 76.0, 60.0];
/// Em °F a temperatura é mais larga, e o uso fica mais longe dela.
const COLUMNS_FAHRENHEIT: [f32; 4] = [64.0, 60.0, 76.0, 60.0];
/// O contorno alarga as letras: sem isto, "100%" e "212 W" encostam na coluna do lado.
const OUTLINED_USAGE: f32 = 56.0;
const OUTLINED_POWER: f32 = 64.0;
/// Espaço sempre guardado na Linha e na Barra: elas não mudam de largura entre 9 e 999 FPS.
const THREE_DIGITS: &str = "000";

/// Gráfico no canto do Compacto.
const SMALL_CHART: [f32; 2] = [72.0, 24.0];

/// Altura da Figtree acima e abaixo da base, em relação ao tamanho.
pub const ASCENT: f32 = 0.95;
pub const DESCENT: f32 = 0.25;

fn mark_size(number: u8) -> f32 {
    if number > 30 { 22.0 } else { 15.0 }
}

fn line_height(size: u8) -> f32 {
    (f32::from(size) * 1.3).round()
}

fn above(size: u8) -> f32 {
    let size = f32::from(size);
    ((size * 1.3).round() - size * (ASCENT + DESCENT)) / 2.0 + size * ASCENT
}

/// Altura e base de uma linha com letras de vários tamanhos apoiadas na mesma base.
fn line(sizes: &[u8]) -> (f32, f32) {
    let base = sizes.iter().map(|size| above(*size)).fold(0.0, f32::max);
    let below = sizes
        .iter()
        .map(|size| line_height(*size) - above(*size))
        .fold(0.0, f32::max);
    (base + below, base)
}

/// `measure` devolve a largura do texto sem o espaço extra entre as letras.
pub fn layout(view: &View, measure: &dyn Fn(Face, &str) -> f32) -> Layout {
    let page = Page {
        measure,
        out: Layout {
            outline: view.outline,
            ..Default::default()
        },
        mark: view.mark,
    };
    match view.style {
        PanelStyle::Line => page.line_style(view),
        PanelStyle::Bar => page.bar_style(view),
        PanelStyle::Compact | PanelStyle::Text | PanelStyle::Full => page.card_style(view),
    }
}

struct Page<'a> {
    measure: &'a dyn Fn(Face, &str) -> f32,
    out: Layout,
    /// A Cunha no lugar da palavra FPS.
    mark: bool,
}

/// Uma leitura de uma peça. Só a temperatura pode estar no limite.
struct Reading<'a> {
    text: &'a str,
    hot: bool,
    /// Posição em `COLUMNS`.
    column: usize,
}

fn part_readings(part: &PartView) -> Vec<Reading<'_>> {
    [&part.temperature, &part.usage, &part.clock, &part.power]
        .into_iter()
        .enumerate()
        .filter_map(|(column, text)| {
            Some(Reading {
                text: text.as_deref()?,
                hot: column == 0 && part.hot,
                column,
            })
        })
        .collect()
}

impl Page<'_> {
    fn look(&self, size: u8, weight: Weight, ink: Ink) -> Look {
        let outline = self.out.outline;
        Look {
            face: Face {
                size,
                weight: if outline { Weight::Bold } else { weight },
            },
            ink: match ink {
                Ink::Muted if outline => Ink::Text,
                ink => ink,
            },
            spacing: if outline { f32::from(size) * 0.06 } else { 0.0 },
        }
    }

    fn label(&self, size: u8) -> Look {
        self.look(size, Weight::Medium, Ink::Muted)
    }

    fn value(&self, size: u8) -> Look {
        self.look(size, Weight::SemiBold, Ink::Text)
    }

    fn width(&self, look: Look, text: &str) -> f32 {
        (self.measure)(look.face, text) + look.spacing * text.chars().count() as f32
    }

    /// Devolve onde o texto termina.
    fn text(&mut self, x: f32, base: f32, look: Look, text: &str) -> f32 {
        self.out.texts.push(Text {
            x,
            base,
            look,
            text: text.to_owned(),
        });
        x + self.width(look, text)
    }

    fn text_right(&mut self, right: f32, base: f32, look: Look, text: &str) {
        self.text(right - self.width(look, text), base, look, text);
    }

    fn rule(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.out.rects.push(Rect {
            x,
            y,
            width,
            height,
            ink: Ink::Line,
        });
    }

    fn reading_width(&self, look: Look, reading: &Reading<'_>) -> f32 {
        let warning = if reading.hot {
            WARNING_WIDTH + WARNING_GAP
        } else {
            0.0
        };
        warning + self.width(look, reading.text)
    }

    fn reading(&mut self, mut x: f32, base: f32, mut look: Look, reading: &Reading<'_>) -> f32 {
        if reading.hot {
            self.out.warnings.push([x, base]);
            x += WARNING_WIDTH + WARNING_GAP;
            look.ink = Ink::Warning;
        }
        self.text(x, base, look, reading.text)
    }

    fn frame_look(&self) -> Look {
        self.look(16, Weight::Medium, Ink::Text)
    }

    fn fps_looks(&self, [number, word]: [u8; 2]) -> [Look; 2] {
        let weight = if number > 30 {
            Weight::Medium
        } else {
            Weight::Bold
        };
        let mut look = self.look(number, weight, Ink::Text);
        look.spacing = f32::from(number) * if self.out.outline { 0.02 } else { -0.03 };
        [look, self.look(word, Weight::SemiBold, Ink::Accent)]
    }

    fn fps_width(&self, sizes: [u8; 2], value: &str) -> f32 {
        let [number, word] = self.fps_looks(sizes);
        let word = if self.mark {
            mark_size(sizes[0])
        } else {
            self.width(word, "FPS")
        };
        self.width(number, value) + 6.0 + word
    }

    /// A Cunha apoiada na linha das letras.
    fn cunha(&mut self, x: f32, base: f32, size: f32, bites: bool) -> f32 {
        self.out.cunhas.push(Cunha {
            x,
            y: base - size,
            size,
            bites,
        });
        x + size
    }

    fn note_width(&self, note: &Note) -> f32 {
        let mark = if note.recording {
            NOTE_MARK + NOTE_GAP
        } else {
            0.0
        };
        mark + self.width(self.label(14), &note.text)
    }

    fn note(&mut self, mut x: f32, base: f32, note: &Note) -> f32 {
        if note.recording {
            x = self.cunha(x, base, NOTE_MARK, true) + NOTE_GAP;
        }
        let ink = if note.quiet { Ink::Muted } else { Ink::Text };
        self.text(x, base, self.look(14, Weight::Medium, ink), &note.text)
    }

    /// `reserved` é o texto que sempre cabe no espaço do número.
    fn fps(&mut self, x: f32, base: f32, sizes: [u8; 2], value: &str, reserved: &str) -> f32 {
        let [number, word] = self.fps_looks(sizes);
        let free = self.width(number, reserved) - self.width(number, value);
        let x = self.text(x + free.max(0.0), base, number, value) + 6.0;
        if self.mark {
            return self.cunha(x, base, mark_size(sizes[0]), false);
        }
        self.text(x, base, word, "FPS")
    }

    fn finish(mut self, width: f32, height: f32, radius: f32, empty: bool) -> Layout {
        if empty {
            return Layout::default();
        }
        self.out.width = width;
        self.out.height = height;
        self.out.radius = radius;
        self.out
    }

    /// Uma linha só.
    fn line_style(mut self, view: &View) -> Layout {
        const HEIGHT: f32 = 40.0;
        const PADDING: f32 = 14.0;
        const GAP: f32 = 16.0;
        let centered = |sizes: &[u8]| {
            let (height, base) = line(sizes);
            (HEIGHT - height) / 2.0 + base
        };
        let base = centered(&[14, 16]);
        let (label, value) = (self.label(14), self.value(16));
        let mut x = PADDING;
        if let Some(fps) = &view.fps {
            x = self.fps(x, centered(&[21, 14]), [21, 14], fps, THREE_DIGITS) + GAP;
        }
        if let Some(time) = &view.frame_time {
            let look = self.look(16, Weight::Medium, Ink::Text);
            x = self.text(x, base, look, time) + GAP;
            self.out.chart = Some(Rect {
                x,
                y: 9.0,
                width: 120.0,
                height: 22.0,
                ink: Ink::Accent,
            });
            x += 120.0 + GAP;
        }
        for average in &view.averages {
            x = self.text(x, base, label, average.label) + 6.0;
            let width = self
                .width(value, &average.value)
                .max(self.width(value, THREE_DIGITS));
            self.text_right(x + width, base, value, &average.value);
            x += width + GAP;
        }
        if x > PADDING && !(view.parts.is_empty() && view.memories.is_empty()) {
            self.rule(x, (HEIGHT - 18.0) / 2.0, 1.0, 18.0);
            x += 1.0 + GAP;
        }
        for part in &view.parts {
            x = self.text(x, base, label, part.label) + 6.0;
            for reading in part_readings(part) {
                x = self.reading(x, base, value, &reading) + 8.0;
            }
            x += GAP - 8.0;
        }
        for memory in &view.memories {
            x = self.text(x, base, label, memory.label) + 6.0;
            x = self.text(x, base, value, &memory.value) + GAP;
        }
        let empty = x == PADDING;
        if let Some(note) = &view.note {
            x = self.note(x, base, note) + GAP;
        }
        self.finish(x - GAP + PADDING, HEIGHT, 12.0, empty)
    }

    /// Faixa larga, com o nome em cima do valor.
    fn bar_style(mut self, view: &View) -> Layout {
        const HEIGHT: f32 = 60.0;
        const PADDING: f32 = 18.0;
        const GAP: f32 = 18.0;
        let content = line_height(14) + line_height(17);
        let top = (HEIGHT - content) / 2.0;
        let (label_base, value_base) = (top + above(14), top + line_height(14) + above(17));
        let (label, value) = (self.label(14), self.value(17));
        let mut x = PADDING;
        if let Some(fps) = &view.fps {
            let (height, base) = line(&[32, 14]);
            x = self.fps(
                x,
                (HEIGHT - height) / 2.0 + base,
                [32, 14],
                fps,
                THREE_DIGITS,
            ) + GAP;
        }
        if view.frame_time.is_some() {
            self.out.chart = Some(Rect {
                x,
                y: (HEIGHT - 32.0) / 2.0,
                width: 120.0,
                height: 32.0,
                ink: Ink::Accent,
            });
            x += 120.0 + GAP;
        }
        let averages = view.averages.iter().map(|average| {
            let width = if average.label == "0,1% low" {
                57.0
            } else {
                46.0
            };
            (average.label, average.value.as_str(), width)
        });
        let memories = view.memories.iter().map(|memory| {
            let width = if memory.label == "VRAM" { 56.0 } else { 66.0 };
            (memory.label, memory.value.as_str(), width)
        });
        x = self.fields(x, [label_base, value_base], [label, value], averages, GAP);
        for part in &view.parts {
            if x > PADDING {
                self.rule(x, top, 1.0, content);
                x += 1.0 + GAP;
            }
            let name_end = self.text(x, label_base, label, part.label);
            for reading in part_readings(part) {
                let look = if reading.column == 0 {
                    value
                } else {
                    self.look(17, Weight::Medium, Ink::Text)
                };
                x = self.reading(x, value_base, look, &reading) + 10.0;
            }
            x = (x - 10.0).max(name_end) + GAP;
        }
        if !view.memories.is_empty() && x > PADDING {
            self.rule(x, top, 1.0, content);
            x += 1.0 + GAP;
        }
        x = self.fields(x, [label_base, value_base], [label, value], memories, GAP);
        let empty = x == PADDING;
        if let Some(note) = &view.note {
            let base = (HEIGHT - line_height(14)) / 2.0 + above(14);
            x = self.note(x, base, note) + GAP;
        }
        self.finish(x - GAP + PADDING, HEIGHT, 16.0, empty)
    }

    fn fields<'t>(
        &mut self,
        mut x: f32,
        [label_base, value_base]: [f32; 2],
        [label, value]: [Look; 2],
        fields: impl Iterator<Item = (&'t str, &'t str, f32)>,
        gap: f32,
    ) -> f32 {
        const BETWEEN: f32 = 12.0;
        let start = x;
        for (name, text, width) in fields {
            self.text(x, label_base, label, name);
            self.text(x, value_base, value, text);
            let width = width
                .max(self.width(label, name))
                .max(self.width(value, text));
            x += width + BETWEEN;
        }
        if x == start { x } else { x - BETWEEN + gap }
    }

    /// Cartão. `Text` é o mesmo cartão sem fundo e com uma informação por linha.
    fn card_style(mut self, view: &View) -> Layout {
        let full = view.style == PanelStyle::Full;
        let plain = view.style == PanelStyle::Text;
        let [padding_x, padding_y] = if plain { [0.0, 0.0] } else { [16.0, 14.0] };
        let gap = if plain { 5.0 } else { 12.0 };
        let (label, value) = if plain {
            (self.label(19), self.value(19))
        } else {
            (self.label(15), self.value(16))
        };
        let zoom = f32::from(value.face.size) / 16.0;
        let mut columns = if view.fahrenheit {
            COLUMNS_FAHRENHEIT
        } else {
            COLUMNS
        };
        if view.outline {
            columns[1] = columns[1].max(OUTLINED_USAGE);
            columns[3] = OUTLINED_POWER;
        }
        let columns = columns.map(|width| width * zoom);

        // Duas temperaturas cabem lado a lado; mais que isso, uma linha por peça.
        let compact = view.style == PanelStyle::Compact;
        let side_by_side = compact
            && view.parts.iter().all(|part| {
                part_readings(part)
                    .iter()
                    .all(|reading| reading.column == 0)
            });
        let columns_used: f32 = (0..4)
            .filter(|column| {
                view.parts
                    .iter()
                    .any(|part| part_readings(part).iter().any(|r| r.column == *column))
            })
            .map(|column| columns[column])
            .sum();
        let base_width = match view.style {
            PanelStyle::Full => 316.0,
            PanelStyle::Text => 172.0,
            _ => 228.0,
        };
        let mut width = f32::max(base_width, 2.0 * padding_x + 44.0 * zoom + columns_used);
        if compact && let (Some(fps), Some(time)) = (&view.fps, &view.frame_time) {
            // Com 1000 FPS ou mais, o número encostaria no gráfico.
            let corner = SMALL_CHART[0].max(self.width(self.frame_look(), time));
            let used = self.fps_width([40, 16], fps) + gap + corner;
            width = width.max(2.0 * padding_x + used);
        }
        if let Some(note) = &view.note {
            width = width.max(2.0 * padding_x + self.note_width(note));
        }
        let (left, right) = (padding_x, width - padding_x);
        // O próximo bloco começa em `y`; o espaço entre blocos já está somado.
        let mut y = padding_y;

        if compact && let Some(time) = &view.frame_time {
            let [chart_width, chart_height] = SMALL_CHART;
            let corner = line_height(16) + 3.0 + chart_height;
            let (height, base) = line(&[40, 16]);
            let row = if let Some(fps) = &view.fps {
                let row = corner.max(height);
                self.fps(left, y + (row - height) / 2.0 + base, [40, 16], fps, "");
                row
            } else {
                corner
            };
            let top = y + (row - corner) / 2.0;
            self.text_right(right, top + above(16), self.frame_look(), time);
            self.out.chart = Some(Rect {
                x: right - chart_width,
                y: top + line_height(16) + 3.0,
                width: chart_width,
                height: chart_height,
                ink: Ink::Accent,
            });
            y += row + gap;
        } else if view.fps.is_some() || view.frame_time.is_some() {
            let sizes = match view.style {
                PanelStyle::Full => [44, 16],
                PanelStyle::Text => [44, 20],
                _ => [40, 16],
            };
            let (height, base) = if view.fps.is_some() {
                line(&sizes)
            } else {
                line(&[16])
            };
            if let Some(fps) = &view.fps {
                self.fps(left, y + base, sizes, fps, "");
            }
            if let Some(time) = &view.frame_time {
                self.text_right(right, y + base, self.frame_look(), time);
            }
            y += height + gap;
        }
        if view.frame_time.is_some() && !compact {
            self.out.chart = Some(Rect {
                x: left,
                y,
                width: right - left,
                height: 44.0,
                ink: Ink::Accent,
            });
            y += 44.0 + gap;
        }
        if plain {
            for average in &view.averages {
                let base = y + above(19);
                self.text(left, base, label, average.label);
                self.text_right(right, base, value, &average.value);
                y += line_height(19) + gap;
            }
        } else if !view.averages.is_empty() {
            let size = if full { 22 } else { 18 };
            let (number, name) = (self.value(size), self.label(14));
            let widths: Vec<f32> = view
                .averages
                .iter()
                .map(|average| {
                    self.width(number, &average.value)
                        .max(self.width(name, average.label))
                })
                .collect();
            let free = right - left - widths.iter().sum::<f32>();
            let between = free / (widths.len() - 1).max(1) as f32;
            let mut x = left;
            for (average, width) in view.averages.iter().zip(widths) {
                self.text(x, y + above(size), number, &average.value);
                self.text(x, y + line_height(size) + above(14), name, average.label);
                x += width + between;
            }
            y += line_height(size) + line_height(14) + gap;
        }

        let has_rows = !(view.parts.is_empty() && view.memories.is_empty());
        if has_rows && !plain && y > padding_y {
            self.rule(left, y, right - left, 1.0);
            y += 1.0 + if full { 12.0 } else { 10.0 };
        }
        let row_gap = match view.style {
            PanelStyle::Text => gap,
            PanelStyle::Compact => 4.0,
            _ => 6.0,
        };
        if side_by_side && !view.parts.is_empty() {
            let (height, base) = line(&[15, 17]);
            let look = self.value(17);
            for (index, part) in view.parts.iter().enumerate() {
                let readings = part_readings(part);
                let widths: f32 = readings.iter().map(|r| self.reading_width(look, r)).sum();
                let whole = self.width(label, part.label) + 8.0 + widths;
                let x = if index == 0 { left } else { right - whole };
                let x = self.text(x, y + base, label, part.label) + 8.0;
                for reading in &readings {
                    self.reading(x, y + base, look, reading);
                }
            }
            y += height + row_gap;
        } else {
            for part in &view.parts {
                let (height, base) = line(&[label.face.size, value.face.size]);
                self.text(left, y + base, label, part.label);
                let mut column_right = right;
                let readings = part_readings(part);
                for column in (0..4).rev() {
                    let used = view
                        .parts
                        .iter()
                        .any(|part| part_readings(part).iter().any(|r| r.column == column));
                    if let Some(reading) = readings.iter().find(|r| r.column == column) {
                        let x = column_right - self.reading_width(value, reading);
                        self.reading(x, y + base, value, reading);
                    }
                    if used {
                        column_right -= columns[column];
                    }
                }
                y += height + row_gap;
            }
        }
        for memory in &view.memories {
            let (height, base) = line(&[label.face.size, value.face.size]);
            self.text(left, y + base, label, memory.label);
            self.text_right(right, y + base, value, &memory.value);
            let (bar_left, bar_right) = (left + 58.0, right - 116.0);
            if full && let Some(used) = memory.used {
                let bar = |width, ink| Rect {
                    x: bar_left,
                    y: y + height / 2.0 - 2.0,
                    width,
                    height: 4.0,
                    ink,
                };
                self.out.rects.push(bar(bar_right - bar_left, Ink::Line));
                let used = (bar_right - bar_left) * used as f32;
                self.out.rects.push(bar(used, Ink::Text));
            }
            y += height + row_gap;
        }
        if has_rows {
            y += gap - row_gap;
        }
        let empty = y == padding_y;
        if let Some(note) = &view.note {
            self.note(left, y + above(14), note);
            y += line_height(14) + gap;
        }
        self.finish(width, y - gap + padding_y, 18.0, empty)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use pcmon_overlay::{FrameStats, Metric, Notice, PanelConfig, Readings, view};

    use super::*;

    fn size(style: PanelStyle, metrics: Option<&[Metric]>) -> [f32; 2] {
        let mut config = PanelConfig {
            style,
            ..Default::default()
        };
        if let Some(metrics) = metrics {
            config.items.insert(style, metrics.to_vec());
        }
        let note = metrics.is_none().then_some(Duration::ZERO);
        let view = view(
            &config,
            &Readings::default(),
            &FrameStats::default(),
            note,
            None,
        );
        let layout = layout(&view, &|face, text| {
            f32::from(face.size) * 0.5 * text.chars().count() as f32
        });
        for text in &layout.texts {
            let end = text.x + f32::from(text.look.face.size) * 0.5;
            assert!(
                text.x >= 0.0 && end <= layout.width,
                "{style:?} {}",
                text.text
            );
            assert!(text.base <= layout.height, "{style:?} {}", text.text);
        }
        [layout.width, layout.height]
    }

    #[test]
    fn hidden_items_shrink_every_style() {
        for style in PanelStyle::ALL {
            let default = size(style, None);
            let less = size(style, Some(&[Metric::Fps, Metric::CpuTemperature]));
            assert!(less[0] < default[0] || less[1] < default[1], "{style:?}");
            size(style, Some(&Metric::ALL));
            assert_eq!(size(style, Some(&[])), [0.0, 0.0]);
        }
    }

    #[test]
    fn cards_have_the_designed_size() {
        let base = [
            Metric::Fps,
            Metric::Average,
            Metric::Low1,
            Metric::Low01,
            Metric::CpuTemperature,
            Metric::GpuTemperature,
        ];
        assert_eq!(size(PanelStyle::Compact, Some(&base))[0], 228.0);
        assert_eq!(size(PanelStyle::Compact, Some(&Metric::ALL))[0], 316.0);
        assert_eq!(size(PanelStyle::Full, Some(&Metric::ALL))[0], 316.0);
        // Só números tem contorno: letra 19 e colunas mais largas.
        assert_eq!(size(PanelStyle::Text, Some(&Metric::ALL))[0], 346.75);
        let fahrenheit = PanelConfig {
            style: PanelStyle::Full,
            fahrenheit: true,
            ..Default::default()
        };
        let stats = FrameStats::default();
        let view = view(&fahrenheit, &Readings::default(), &stats, None, None);
        assert_eq!(layout(&view, &|_, _| 0.0).width, 336.0);
        assert_eq!(size(PanelStyle::Line, Some(&base))[1], 40.0);
        assert_eq!(size(PanelStyle::Bar, Some(&Metric::ALL))[1], 60.0);
    }

    #[test]
    fn compact_keeps_the_chart_in_the_corner() {
        let make = |change: &dyn Fn(&mut PanelConfig), fps: Option<&str>| {
            let mut config = PanelConfig::default();
            change(&mut config);
            let stats = FrameStats::default();
            let mut view = view(&config, &Readings::default(), &stats, None, None);
            view.fps = view.fps.and(fps.map(Into::into));
            layout(&view, &|face, text| {
                f32::from(face.size) * 0.56 * text.chars().count() as f32
            })
        };
        let usual = make(&|_| {}, Some("142"));
        assert_eq!([usual.width, usual.height], [228.0, 252.0]);
        // Sem FPS, o tempo e o gráfico continuam na linha de cima.
        for layout in [&usual, &make(&|_| {}, None)] {
            let chart = layout.chart.as_ref().unwrap();
            assert_eq!(chart.x + chart.width, 212.0);
            assert!(chart.y < 45.0);
        }
        assert_eq!(
            make(&|config| config.fahrenheit = true, Some("142")).width,
            228.0
        );
        let fast = make(&|_| {}, Some("1000"));
        let word = fast.texts.iter().find(|text| text.text == "FPS").unwrap();
        let end = word.x + 16.0 * 0.56 * 3.0;
        assert!(end + 11.9 <= fast.chart.as_ref().unwrap().x);
    }

    #[test]
    fn line_and_bar_keep_their_width() {
        for style in [PanelStyle::Line, PanelStyle::Bar] {
            for opacity_pct in [86, 80] {
                let config = PanelConfig {
                    style,
                    opacity_pct,
                    ..Default::default()
                };
                let stats = FrameStats::default();
                let mut view = view(&config, &Readings::default(), &stats, None, None);
                let mut width = |number: &str| {
                    view.fps = Some(number.into());
                    for average in &mut view.averages {
                        average.value = number.into();
                    }
                    let measure = |face: Face, text: &str| {
                        f32::from(face.size) * 0.62 * text.chars().count() as f32
                    };
                    layout(&view, &measure).width
                };
                let usual = width("144");
                for number in ["—", "9", "60"] {
                    assert!((width(number) - usual).abs() < 0.01, "{style:?} {number}");
                }
                assert!(width("1000") > usual);
            }
        }
    }

    #[test]
    fn the_cunha_takes_the_place_of_the_word() {
        for style in PanelStyle::ALL {
            let config = PanelConfig {
                style,
                mark: true,
                ..Default::default()
            };
            let notice = Notice {
                text: "Gravando 2:14".into(),
                recording: true,
            };
            let stats = FrameStats::default();
            let view = view(&config, &Readings::default(), &stats, None, Some(&notice));
            let layout = layout(&view, &|_, _| 10.0);
            assert!(layout.texts.iter().all(|text| text.text != "FPS"));
            let bites: Vec<bool> = layout.cunhas.iter().map(|cunha| cunha.bites).collect();
            assert_eq!(bites, [false, true], "{style:?}");
        }
    }
}
