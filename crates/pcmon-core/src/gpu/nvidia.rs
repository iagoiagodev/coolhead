//! Placas NVIDIA pela NVML, a biblioteca oficial que já vem com o driver.

use std::collections::HashMap;

use nvml_wrapper::enum_wrappers::device::{
    Clock, Sampling, TemperatureSensor, TemperatureThreshold,
};
use nvml_wrapper::enums::device::SampleValue;
use nvml_wrapper::struct_wrappers::device::Sample;
use nvml_wrapper::{Device, Nvml};

use super::{Card, NVIDIA};
use crate::model::{GpuInfo, GpuSample};

pub struct NvidiaCards {
    nvml: Option<Nvml>,
    /// Horário da última amostra de consumo já usada em cada placa.
    last_power_sample: HashMap<u32, u64>,
}

impl NvidiaCards {
    pub fn new() -> Self {
        Self {
            nvml: Nvml::init().ok(),
            last_power_sample: HashMap::new(),
        }
    }

    pub fn samples(&mut self) -> Vec<Card<GpuSample>> {
        let last_seen = &mut self.last_power_sample;
        each(self.nvml.as_ref(), |index, device| {
            let memory = device.memory_info().ok();
            GpuSample {
                name: device.name().unwrap_or_else(|_| "GPU NVIDIA".into()),
                integrated: Some(false),
                usage_pct: device.utilization_rates().ok().map(|u| f64::from(u.gpu)),
                temperature_c: device
                    .temperature(TemperatureSensor::Gpu)
                    .ok()
                    .map(f64::from),
                temperature_max_c: read_max_temperature(device),
                core_clock_mhz: device.clock_info(Clock::Graphics).ok().map(f64::from),
                memory_clock_mhz: device.clock_info(Clock::Memory).ok().map(f64::from),
                vram_used_bytes: memory.as_ref().map(|m| m.used),
                vram_total_bytes: memory.as_ref().map(|m| m.total),
                fan_pct: device.fan_speed(0).ok().map(f64::from),
                fan_rpm: device.fan_speed_rpm(0).ok().map(f64::from),
                power_w: read_power(device, last_seen.entry(index).or_default()),
                power_limit_w: device
                    .enforced_power_limit()
                    .ok()
                    .map(|mw| f64::from(mw) / 1000.0),
                ..Default::default()
            }
        })
    }

    pub fn info(&self) -> Vec<Card<GpuInfo>> {
        let driver = self
            .nvml
            .as_ref()
            .and_then(|nvml| nvml.sys_driver_version().ok());
        each(self.nvml.as_ref(), |_, device| GpuInfo {
            name: device.name().ok(),
            integrated: Some(false),
            driver: driver.clone(),
            vbios: device.vbios_version().ok(),
            cores: device.num_cores().ok(),
            vram_bytes: device.memory_info().ok().map(|m| m.total),
            memory_bus_bits: device.memory_bus_width().ok(),
            ..Default::default()
        })
    }
}

fn each<T>(nvml: Option<&Nvml>, mut read: impl FnMut(u32, &Device<'_>) -> T) -> Vec<Card<T>> {
    let Some(nvml) = nvml else {
        return Vec::new();
    };
    (0..nvml.device_count().unwrap_or(0))
        .filter_map(|index| Some((index, nvml.device_by_index(index).ok()?)))
        .map(|(index, device)| {
            let pci = device.pci_info().ok();
            Card {
                vendor: NVIDIA,
                // Os 16 bits de baixo são o fabricante.
                device: pci.as_ref().map(|pci| pci.pci_device_id >> 16),
                board: pci.and_then(|pci| pci.pci_sub_system_id),
                reading: read(index, &device),
            }
        })
        .collect()
}

/// A temperatura em que a placa começa a se segurar: o alvo ajustado nela, que na RTX 4060
/// (83 °C) vem antes do limite de fábrica (90 °C).
fn read_max_temperature(device: &Device<'_>) -> Option<f64> {
    [
        TemperatureThreshold::AcousticCurr,
        TemperatureThreshold::GpuMax,
    ]
    .into_iter()
    .filter_map(|limit| device.temperature_threshold(limit).ok())
    .filter(|celsius| *celsius > 0)
    .min()
    .map(f64::from)
}

/// Consumo direto do sensor. Em algumas placas (como a RTX 4060) o driver não informa
/// esse valor, mas guarda amostras: aí usa a média das que chegaram desde a última leitura.
fn read_power(device: &Device<'_>, last_seen: &mut u64) -> Option<f64> {
    if let Ok(mw) = device.power_usage() {
        return Some(f64::from(mw) / 1000.0);
    }
    let samples = device.samples(Sampling::Power, *last_seen).ok()?;
    *last_seen = samples.iter().map(|s| s.timestamp).max()?;
    average_watts(&samples)
}

/// As amostras vêm em miliwatts.
fn average_watts(samples: &[Sample]) -> Option<f64> {
    let total: f64 = samples
        .iter()
        .map(|sample| match sample.value {
            SampleValue::F64(v) => v,
            SampleValue::U32(v) => f64::from(v),
            SampleValue::U64(v) => v as f64,
            SampleValue::I64(v) => v as f64,
        })
        .sum();
    (!samples.is_empty()).then_some(total / samples.len() as f64 / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_become_average_watts() {
        let sample = |mw| Sample {
            timestamp: 1,
            value: SampleValue::U32(mw),
        };
        assert_eq!(average_watts(&[sample(50_000), sample(70_000)]), Some(60.0));
    }

    #[test]
    fn no_samples_is_no_reading() {
        assert_eq!(average_watts(&[]), None);
    }
}
