//! Placas de vídeo. O Windows diz quais existem, e a biblioteca oficial de cada fabricante, que vem
//! com o driver, dá as leituras. Sem ela, o uso e a memória vêm do próprio Windows.

mod amd;
mod intel;
mod library;
mod nvidia;
mod windows;

use std::cmp::Reverse;
use std::sync::{Mutex, PoisonError};

use crate::model::{GpuInfo, GpuSample, GpuSource, GpuVendor};
use nvidia::NvidiaCards;
use windows::{Adapter, WindowsCards};

/// Os números que cada fabricante recebeu para usar em placas PCI.
const NVIDIA: u32 = 0x10DE;
const AMD: u32 = 0x1002;
const INTEL: u32 = 0x8086;

/// A placa que a pessoa escolheu como principal. Vale para o app inteiro.
static CHOICE: Mutex<Option<String>> = Mutex::new(None);

/// Põe uma placa na frente das outras. `None` volta para a escolha automática.
pub fn set_main_gpu(id: Option<String>) {
    *CHOICE.lock().unwrap_or_else(PoisonError::into_inner) = id;
}

pub fn main_gpu() -> Option<String> {
    CHOICE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Uma placa que a biblioteca do fabricante leu, com o que serve para achá-la na lista do Windows.
struct Card<T> {
    vendor: u32,
    device: Option<u32>,
    /// Quem montou a placa: distingue duas com o mesmo chip.
    board: Option<u32>,
    reading: T,
}

pub struct GpuReader {
    windows: WindowsCards,
    nvidia: NvidiaCards,
}

impl GpuReader {
    pub fn new() -> Self {
        Self {
            windows: WindowsCards::new(),
            nvidia: NvidiaCards::new(),
        }
    }

    pub fn sample(&mut self) -> Vec<GpuSample> {
        let adapters = self.windows.adapters();
        let mut cards = self.nvidia.samples();
        if has(&adapters, AMD) {
            cards.extend(amd::samples());
        }
        if has(&adapters, INTEL) {
            cards.extend(intel::samples());
        }
        let mut found: Vec<_> = pair(&adapters, cards)
            .into_iter()
            .map(|(id, adapter, card)| (sample_of(id, adapter, card), adapter))
            .collect();
        if found.iter().any(|(gpu, adapter)| {
            adapter.is_some() && (gpu.usage_pct.is_none() || gpu.vram_used_bytes.is_none())
        }) {
            let load = self.windows.load();
            for (gpu, adapter) in &mut found {
                if let Some(adapter) = adapter {
                    fill(gpu, load.usage_pct(adapter.luid), load.memory(adapter.luid));
                }
            }
        }
        let mut gpus: Vec<_> = found.into_iter().map(|(gpu, _)| plausible(gpu)).collect();
        main_first(&mut gpus, main_gpu().as_deref(), |gpu| {
            (&gpu.id, gpu.integrated, gpu.vram_total_bytes)
        });
        gpus
    }

    pub fn info(&mut self) -> Vec<GpuInfo> {
        let adapters = self.windows.adapters();
        let mut cards = self.nvidia.info();
        if has(&adapters, AMD) {
            cards.extend(amd::info());
        }
        if has(&adapters, INTEL) {
            cards.extend(intel::info());
        }
        let mut gpus: Vec<_> = pair(&adapters, cards)
            .into_iter()
            .map(|(id, adapter, card)| info_of(id, adapter, card))
            .collect();
        main_first(&mut gpus, main_gpu().as_deref(), |gpu| {
            (&gpu.id, gpu.integrated, gpu.vram_bytes)
        });
        gpus
    }
}

fn has(adapters: &[Adapter], vendor: u32) -> bool {
    adapters.iter().any(|adapter| adapter.vendor == vendor)
}

fn vendor_of(id: u32) -> GpuVendor {
    match id {
        NVIDIA => GpuVendor::Nvidia,
        AMD => GpuVendor::Amd,
        INTEL => GpuVendor::Intel,
        _ => GpuVendor::Other,
    }
}

/// Fabricante e identificação que não mudam quando o PC reinicia.
struct Id {
    vendor: GpuVendor,
    text: String,
}

/// Junta cada placa da lista do Windows com a leitura do fabricante. Uma placa que só um dos dois
/// conhece também entra.
fn pair<T>(adapters: &[Adapter], cards: Vec<Card<T>>) -> Vec<(Id, Option<&Adapter>, Option<T>)> {
    let mut cards: Vec<_> = cards.into_iter().map(Some).collect();
    let mut found = Vec::new();
    for adapter in adapters {
        let same_chip = |card: &Option<Card<T>>| {
            card.as_ref().is_some_and(|card| {
                card.vendor == adapter.vendor && card.device == Some(adapter.device)
            })
        };
        let same_board = |card: &Option<Card<T>>| {
            same_chip(card)
                && card
                    .as_ref()
                    .is_some_and(|card| card.board == Some(adapter.board))
        };
        let at = cards
            .iter()
            .position(same_board)
            .or_else(|| cards.iter().position(same_chip));
        let card = at.and_then(|at| cards[at].take());
        let key = (adapter.vendor, adapter.device, adapter.board);
        found.push((key, Some(adapter), card.map(|card| card.reading)));
    }
    for card in cards.into_iter().flatten() {
        let key = (
            card.vendor,
            card.device.unwrap_or(0),
            card.board.unwrap_or(0),
        );
        found.push((key, None, Some(card.reading)));
    }
    let keys: Vec<_> = found.iter().map(|(key, ..)| *key).collect();
    found
        .into_iter()
        .enumerate()
        .map(|(index, (key, adapter, card))| {
            // Duas placas iguais ganham números diferentes.
            let twin = keys[..index].iter().filter(|other| **other == key).count();
            let (vendor, device, board) = key;
            let id = Id {
                vendor: vendor_of(vendor),
                text: format!("{vendor:04x}:{device:04x}:{board:08x}:{twin}"),
            };
            (id, adapter, card)
        })
        .collect()
}

fn sample_of(id: Id, adapter: Option<&Adapter>, card: Option<GpuSample>) -> GpuSample {
    let source = if card.is_some() {
        GpuSource::Driver
    } else {
        GpuSource::Windows
    };
    let mut gpu = card.unwrap_or_default();
    gpu.id = id.text;
    gpu.vendor = id.vendor;
    gpu.source = source;
    if let Some(adapter) = adapter {
        if gpu.name.is_empty() {
            gpu.name.clone_from(&adapter.name);
        }
        gpu.integrated = gpu.integrated.or(adapter.integrated);
        gpu.vram_total_bytes = gpu.vram_total_bytes.or(adapter.own_memory(gpu.integrated));
    }
    gpu
}

fn info_of(id: Id, adapter: Option<&Adapter>, card: Option<GpuInfo>) -> GpuInfo {
    let mut gpu = card.unwrap_or_default();
    gpu.id = id.text;
    gpu.vendor = id.vendor;
    if let Some(adapter) = adapter {
        gpu.name = gpu.name.or_else(|| Some(adapter.name.clone()));
        gpu.driver = gpu.driver.or_else(|| adapter.driver.clone());
        gpu.integrated = gpu.integrated.or(adapter.integrated);
        gpu.vram_bytes = gpu.vram_bytes.or(adapter.own_memory(gpu.integrated));
    }
    gpu
}

/// Completa com o Windows só o que o fabricante não informou.
fn fill(gpu: &mut GpuSample, usage_pct: Option<f64>, memory: Option<u64>) {
    gpu.usage_pct = gpu.usage_pct.or(usage_pct);
    // A integrada usa a memória do PC: a parte reservada para ela diria pouco.
    if gpu.integrated != Some(true) && gpu.vram_total_bytes.is_some() {
        gpu.vram_used_bytes = gpu.vram_used_bytes.or(memory);
    }
}

/// Um valor impossível é falha do sensor, então vira falta de leitura.
fn plausible(mut gpu: GpuSample) -> GpuSample {
    let keep = |value: &mut Option<f64>, min: f64, max: f64| {
        *value = value.filter(|value| (min..=max).contains(value));
    };
    keep(&mut gpu.usage_pct, 0.0, 100.0);
    keep(&mut gpu.fan_pct, 0.0, 200.0);
    keep(&mut gpu.fan_rpm, 0.0, 20_000.0);
    keep(&mut gpu.temperature_c, 1.0, 150.0);
    keep(&mut gpu.temperature_max_c, 40.0, 150.0);
    keep(&mut gpu.core_clock_mhz, 0.0, 50_000.0);
    keep(&mut gpu.memory_clock_mhz, 0.0, 50_000.0);
    keep(&mut gpu.power_w, 0.0, 1500.0);
    keep(&mut gpu.power_limit_w, 1.0, 1500.0);
    gpu.vram_total_bytes = gpu.vram_total_bytes.filter(|total| *total > 0);
    if let (Some(used), Some(total)) = (gpu.vram_used_bytes, gpu.vram_total_bytes)
        && used > total
    {
        gpu.vram_used_bytes = None;
    }
    gpu
}

/// Primeiro a escolhida. Sem escolha, ou se ela saiu do PC, a dedicada com mais memória.
fn main_first<T>(
    gpus: &mut [T],
    choice: Option<&str>,
    about: impl Fn(&T) -> (&String, Option<bool>, Option<u64>),
) {
    gpus.sort_by_key(|gpu| {
        let (id, integrated, memory) = about(gpu);
        let kind = match integrated {
            Some(false) => 0,
            None => 1,
            Some(true) => 2,
        };
        (Some(id.as_str()) != choice, kind, Reverse(memory))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(vendor: u32, device: u32, luid: i64) -> Adapter {
        Adapter {
            luid,
            vendor,
            device,
            board: 7,
            name: format!("Placa {device:x}"),
            driver: Some("1.2.3.4".into()),
            memory: 8 << 30,
            integrated: None,
        }
    }

    fn card(vendor: u32, device: u32, name: &str) -> Card<GpuSample> {
        Card {
            vendor,
            device: Some(device),
            board: None,
            reading: GpuSample {
                name: name.into(),
                usage_pct: Some(5.0),
                ..Default::default()
            },
        }
    }

    fn samples(adapters: &[Adapter], cards: Vec<Card<GpuSample>>) -> Vec<GpuSample> {
        pair(adapters, cards)
            .into_iter()
            .map(|(id, adapter, card)| sample_of(id, adapter, card))
            .collect()
    }

    fn order(gpus: &[GpuSample], choice: Option<&str>) -> Vec<String> {
        let mut gpus = gpus.to_vec();
        main_first(&mut gpus, choice, |gpu| {
            (&gpu.id, gpu.integrated, gpu.vram_total_bytes)
        });
        gpus.into_iter().map(|gpu| gpu.name).collect()
    }

    #[test]
    fn card_without_vendor_library_still_shows() {
        let gpus = samples(&[adapter(AMD, 1, 1)], vec![]);
        assert_eq!(gpus.len(), 1);
        assert_eq!(gpus[0].name, "Placa 1");
        assert_eq!(gpus[0].vendor, GpuVendor::Amd);
        assert_eq!(gpus[0].source, GpuSource::Windows);
        assert_eq!(gpus[0].temperature_c, None);
        assert_eq!(gpus[0].usage_pct, None);
    }

    #[test]
    fn card_windows_does_not_list_still_shows() {
        let gpus = samples(&[], vec![card(NVIDIA, 1, "Sem tela")]);
        assert_eq!(gpus[0].name, "Sem tela");
        assert_eq!(gpus[0].source, GpuSource::Driver);
    }

    #[test]
    fn readings_go_to_the_right_card() {
        let adapters = [adapter(INTEL, 1, 1), adapter(AMD, 1, 2)];
        let gpus = samples(&adapters, vec![card(AMD, 1, "Radeon")]);
        assert_eq!(gpus[0].source, GpuSource::Windows);
        assert_eq!(
            (gpus[1].name.as_str(), gpus[1].usage_pct),
            ("Radeon", Some(5.0))
        );
    }

    #[test]
    fn twin_cards_have_different_ids() {
        let adapters = [adapter(AMD, 1, 1), adapter(AMD, 1, 2)];
        let gpus = samples(&adapters, vec![card(AMD, 1, "A"), card(AMD, 1, "B")]);
        assert_eq!((gpus[0].name.as_str(), gpus[1].name.as_str()), ("A", "B"));
        assert_ne!(gpus[0].id, gpus[1].id);
    }

    #[test]
    fn same_board_wins_over_same_chip() {
        let mut second = card(AMD, 1, "Certa");
        second.board = Some(7);
        let gpus = samples(
            &[adapter(AMD, 1, 1)],
            vec![card(AMD, 1, "Outra marca"), second],
        );
        assert_eq!(gpus[0].name, "Certa");
        assert_eq!(gpus.len(), 2);
    }

    #[test]
    fn dedicated_card_comes_first_and_the_choice_wins() {
        let mut adapters = [
            adapter(INTEL, 1, 1),
            adapter(AMD, 2, 2),
            adapter(NVIDIA, 3, 3),
        ];
        adapters[0].integrated = Some(true);
        adapters[1].integrated = Some(false);
        adapters[2].integrated = Some(false);
        adapters[2].memory = 12 << 30;
        let gpus = samples(&adapters, vec![]);
        assert_eq!(order(&gpus, None), ["Placa 3", "Placa 2", "Placa 1"]);
        assert_eq!(
            order(&gpus, Some(&gpus[0].id)),
            ["Placa 1", "Placa 3", "Placa 2"]
        );
        assert_eq!(
            order(&gpus, Some("saiu do PC")),
            ["Placa 3", "Placa 2", "Placa 1"]
        );
    }

    #[test]
    fn integrated_card_has_no_memory_of_its_own() {
        let mut pc = adapter(INTEL, 1, 1);
        pc.integrated = Some(true);
        let mut gpu = samples(&[pc], vec![]).remove(0);
        fill(&mut gpu, Some(12.0), Some(1 << 20));
        assert_eq!(gpu.usage_pct, Some(12.0));
        assert_eq!((gpu.vram_used_bytes, gpu.vram_total_bytes), (None, None));
    }

    #[test]
    fn windows_only_fills_what_is_missing() {
        let mut gpu = samples(&[adapter(AMD, 1, 1)], vec![card(AMD, 1, "Radeon")]).remove(0);
        fill(&mut gpu, Some(90.0), Some(1 << 20));
        assert_eq!(gpu.usage_pct, Some(5.0));
        assert_eq!(gpu.vram_used_bytes, Some(1 << 20));
    }

    #[test]
    fn absurd_values_are_no_reading() {
        let gpu = plausible(GpuSample {
            usage_pct: Some(3200.0),
            temperature_c: Some(0.0),
            core_clock_mhz: Some(-1.0),
            power_w: Some(f64::NAN),
            fan_rpm: Some(65_535.0),
            fan_pct: Some(0.0),
            vram_used_bytes: Some(9),
            vram_total_bytes: Some(8),
            ..Default::default()
        });
        assert_eq!(gpu.usage_pct, None);
        assert_eq!(gpu.temperature_c, None);
        assert_eq!(gpu.core_clock_mhz, None);
        assert_eq!(gpu.power_w, None);
        assert_eq!(gpu.fan_rpm, None);
        // Ventoinha parada é leitura de verdade.
        assert_eq!(gpu.fan_pct, Some(0.0));
        assert_eq!((gpu.vram_used_bytes, gpu.vram_total_bytes), (None, Some(8)));
    }

    /// Lê as placas de verdade deste PC, se houver.
    #[test]
    fn real_cards_match_between_sample_and_info() {
        let mut reader = GpuReader::new();
        let ids = |gpus: Vec<GpuSample>| gpus.into_iter().map(|gpu| gpu.id).collect::<Vec<_>>();
        let first = ids(reader.sample());
        let info: Vec<_> = reader.info().into_iter().map(|gpu| gpu.id).collect();
        assert_eq!(first, info);
    }
}
