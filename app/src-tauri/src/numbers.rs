//! O "print dos números": uma imagem com as leituras de agora, sem nada da tela do jogo.

use std::io::BufWriter;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use pcmon_overlay::View;
use windows::Win32::Foundation::{COLORREF, RECT, SIZE, SYSTEMTIME};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET,
    DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DeleteDC, DeleteObject, DrawTextW,
    FillRect, GdiFlush, GetTextExtentPoint32W, HBITMAP, HDC, HGDIOBJ, OUT_DEFAULT_PRECIS,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::core::w;

const WIDTH: i32 = 960;
const SIDE: i32 = 56;
const COLUMN: i32 = (WIDTH - 2 * SIDE) / 4;

type Color = [u8; 3];
const BACK: Color = [0x14, 0x17, 0x1A];
const LINE: Color = [0x34, 0x3B, 0x42];
const TEXT: Color = [0xF4, 0xF6, 0xF7];
const QUIET: Color = [0xA7, 0xB0, 0xB7];
const ACCENT: Color = [0xFF, 0x7F, 0x5C];
const HOT: Color = [0xFF, 0x8F, 0xA3];

pub struct Numbers {
    /// O jogo, ou a janela com o overlay. `None` sem nenhum dos dois.
    pub title: Option<String>,
    pub played_s: Option<f64>,
    pub view: View,
}

impl Numbers {
    /// Cria a pasta se for preciso.
    pub fn save(&self, folder: &Path) -> Result<()> {
        // SAFETY: sem parâmetros.
        let now = unsafe { GetLocalTime() };
        let (width, height, pixels) = self.draw(&now)?;
        std::fs::create_dir_all(folder)?;
        let file = std::fs::File::create(self.file(folder, &now))?;
        let mut image = png::Encoder::new(BufWriter::new(file), width, height);
        image.set_color(png::ColorType::Rgb);
        image.set_depth(png::BitDepth::Eight);
        let mut image = image.write_header()?;
        image.write_image_data(&pixels)?;
        Ok(image.finish()?)
    }

    fn title(&self) -> &str {
        self.title.as_deref().unwrap_or("Este PC")
    }

    fn file(&self, folder: &Path, now: &SYSTEMTIME) -> PathBuf {
        let name: String = self
            .title()
            .chars()
            .filter(|c| !c.is_control() && !r#"<>:"/\|?*"#.contains(*c))
            .take(80)
            .collect();
        folder.join(format!(
            "{} {}-{:02}-{:02} {:02}h{:02}m{:02}.png",
            name.trim().trim_end_matches('.'),
            now.wYear,
            now.wMonth,
            now.wDay,
            now.wHour,
            now.wMinute,
            now.wSecond
        ))
    }

    /// Largura, altura e as cores de cada ponto.
    fn draw(&self, now: &SYSTEMTIME) -> Result<(u32, u32, Vec<u8>)> {
        let rows = self.view.parts.len() + self.view.memories.len();
        let has_fps = self.title.is_some();
        let height = 232 + if has_fps { 148 } else { 0 } + 76 * rows as i32;
        let canvas = Canvas::new(WIDTH, height)?;

        canvas.text((SIDE, 44), 44, 600, TEXT, self.title());
        let mut when = format!(
            "{:02}/{:02}/{}, {:02}:{:02}",
            now.wDay, now.wMonth, now.wYear, now.wHour, now.wMinute
        );
        if let Some(minutes) = self.played_s.map(|played| (played / 60.0) as u64)
            && minutes > 0
        {
            when += &format!(", {minutes} min de jogo");
        }
        canvas.text((SIDE, 102), 22, 400, QUIET, &when);

        let mut y = 152;
        if has_fps {
            let fps = self.view.fps.as_deref().unwrap_or_default();
            let names = ["Média", "1% mais lento", "0,1% mais lento"];
            let averages = self.view.averages.iter().map(|a| a.value.as_str());
            let numbers =
                std::iter::once(("FPS agora", fps)).chain(names.into_iter().zip(averages));
            for (index, (name, value)) in numbers.enumerate() {
                let x = SIDE + COLUMN * index as i32;
                let color = if index == 0 { ACCENT } else { TEXT };
                canvas.text((x, y), 72, 300, color, value);
                canvas.text((x, y + 86), 20, 400, QUIET, name);
            }
            y += 148;
        }
        for part in &self.view.parts {
            let name = if part.label == "GPU" {
                "Placa de vídeo"
            } else {
                "Processador"
            };
            let values = [&part.temperature, &part.usage, &part.power, &part.clock];
            canvas.row(y, name);
            // Os quatro números terminam sempre nas mesmas colunas.
            for (index, value) in values.into_iter().flatten().enumerate() {
                let color = if index == 0 && part.hot { HOT } else { TEXT };
                let right = WIDTH - SIDE - 150 * (3 - index as i32);
                canvas.right((right, y + 20), 28, color, value);
            }
            y += 76;
        }
        for memory in &self.view.memories {
            let name = if memory.label == "VRAM" {
                "Memória da placa"
            } else {
                "Memória RAM"
            };
            canvas.row(y, name);
            canvas.right((WIDTH - SIDE, y + 20), 28, TEXT, &memory.value);
            y += 76;
        }
        canvas.fill((SIDE, y, WIDTH - SIDE, y + 1), LINE);
        canvas.text((SIDE, y + 24), 20, 600, ACCENT, "Coolhead");
        Ok((WIDTH as u32, height as u32, canvas.pixels()))
    }
}

/// Desenho em memória do próprio Windows, de cima para baixo.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    size: (i32, i32),
}

impl Canvas {
    fn new(width: i32, height: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: `info` vale durante a chamada; tudo o que abre aqui é fechado no `drop`.
        unsafe {
            let dc = CreateCompatibleDC(None);
            ensure!(!dc.is_invalid(), "o Windows não abriu o desenho");
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
                .inspect_err(|_| {
                    let _ = DeleteDC(dc);
                })
                .context("sem memória para a imagem")?;
            let old = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            let canvas = Self {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                size: (width, height),
            };
            canvas.fill((0, 0, width, height), BACK);
            Ok(canvas)
        }
    }

    fn fill(&self, (left, top, right, bottom): (i32, i32, i32, i32), color: Color) {
        let area = RECT {
            left,
            top,
            right,
            bottom,
        };
        // SAFETY: o pincel é criado e apagado aqui.
        unsafe {
            let brush = CreateSolidBrush(colorref(color));
            FillRect(self.dc, &area, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// A linha que separa e o nome da peça.
    fn row(&self, y: i32, name: &str) {
        self.fill((SIDE, y, WIDTH - SIDE, y + 1), LINE);
        self.text((SIDE, y + 22), 24, 600, TEXT, name);
    }

    /// Texto que termina em `x`.
    fn right(&self, (x, y): (i32, i32), size: i32, color: Color, text: &str) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let width = self.with_font(size, 400, || {
            let mut taken = SIZE::default();
            // SAFETY: os dois ponteiros valem durante a chamada.
            let _ = unsafe { GetTextExtentPoint32W(self.dc, &wide, &mut taken) };
            taken.cx
        });
        self.text((x - width, y), size, 400, color, text);
    }

    /// `size` é a altura das letras. O que passar da margem vira reticências.
    fn text(&self, (x, y): (i32, i32), size: i32, weight: i32, color: Color, text: &str) {
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let mut area = RECT {
            left: x,
            top: y,
            // Um ponto a mais, para o arredondamento não cortar quem encosta na margem.
            right: WIDTH - SIDE + 1,
            bottom: y + size * 3 / 2,
        };
        self.with_font(size, weight, || {
            // SAFETY: o texto e a área valem durante a chamada; sem DT_MODIFYSTRING ele não cresce.
            unsafe {
                SetTextColor(self.dc, colorref(color));
                let format = DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
                DrawTextW(self.dc, &mut wide, &mut area, format);
            }
        });
    }

    fn with_font<T>(&self, size: i32, weight: i32, work: impl FnOnce() -> T) -> T {
        // SAFETY: a letra é criada, usada e apagada aqui.
        unsafe {
            let font = CreateFontW(
                -size,
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let old = SelectObject(self.dc, font.into());
            let done = work();
            SelectObject(self.dc, old);
            let _ = DeleteObject(font.into());
            done
        }
    }

    fn pixels(&self) -> Vec<u8> {
        let count = self.size.0 as usize * self.size.1 as usize;
        // SAFETY: o Windows reservou 4 bytes por ponto, e o desenho termina antes da leitura.
        let bits = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, count * 4)
        };
        bits.as_chunks::<4>()
            .0
            .iter()
            .flat_map(|[b, g, r, _]| [*r, *g, *b])
            .collect()
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: abertos em `new` e fechados só aqui.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn colorref([r, g, b]: Color) -> COLORREF {
    COLORREF(u32::from_le_bytes([r, g, b, 0]))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use pcmon_overlay::{
        FrameStats, MemoryReadings, Metric, PanelConfig, PanelStyle, PartReadings, Readings, view,
    };

    use super::*;

    fn numbers(title: Option<&str>) -> Numbers {
        let part = |temperature: f64, limit, usage, clock, power| PartReadings {
            temperature_c: Some(temperature),
            temperature_max_c: Some(limit),
            usage_pct: Some(usage),
            clock_mhz: Some(clock),
            power_w: Some(power),
        };
        let memory = |used, total| MemoryReadings {
            used_bytes: Some(used * 1_073_741_824.0),
            total_bytes: Some(total * 1_073_741_824.0),
        };
        let readings = Readings {
            cpu: part(71.0, 90.0, 45.0, 4_420.0, 68.0),
            gpu: part(87.0, 87.0, 97.0, 2_610.0, 115.0),
            vram: memory(6.4, 8.0),
            memory: memory(11.2, 16.0),
        };
        let config = PanelConfig {
            style: PanelStyle::Full,
            items: BTreeMap::from([(PanelStyle::Full, Metric::ALL.to_vec())]),
            ..Default::default()
        };
        let mut stats = FrameStats::default();
        for frame in 0..2_000 {
            stats.add(if frame % 90 == 0 { 14.0 } else { 7.0 });
        }
        Numbers {
            title: title.map(str::to_owned),
            played_s: Some(2_530.0),
            view: view(&config, &readings, &stats, None, None),
        }
    }

    /// Com `COOLHEAD_NUMEROS`, as imagens ficam nessa pasta.
    #[test]
    fn a_picture_is_saved_with_a_name_windows_accepts() {
        let kept = std::env::var_os("COOLHEAD_NUMEROS").map(PathBuf::from);
        let own = std::env::temp_dir().join(format!("coolhead-numeros-{}", std::process::id()));
        let folder = kept.clone().unwrap_or_else(|| own.clone());
        let long = "Um nome de jogo comprido demais para caber na largura da imagem";
        for title in [Some("Jogo: o retorno?"), Some(long), None] {
            numbers(title).save(&folder).unwrap();
        }
        let files: Vec<_> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|file| file.unwrap().path())
            .collect();
        assert!(files.len() >= 3);
        for file in &files {
            let image = std::io::BufReader::new(std::fs::File::open(file).unwrap());
            let mut image = png::Decoder::new(image).read_info().unwrap();
            assert_eq!(image.info().width, WIDTH as u32);
            let mut pixels = vec![0; image.output_buffer_size().unwrap()];
            image.next_frame(&mut pixels).unwrap();
            // Fundo, letras e destaque estão lá.
            let colors = pixels.as_chunks::<3>().0;
            for color in [BACK, TEXT, ACCENT, LINE] {
                assert!(colors.contains(&color), "{color:?}");
            }
        }
        if kept.is_none() {
            std::fs::remove_dir_all(own).unwrap();
        }
    }
}
