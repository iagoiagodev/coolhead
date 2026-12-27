//! GPU NVIDIA pela NVML, a biblioteca oficial que já vem com o driver.

use std::collections::HashMap;

use nvml_wrapper::enum_wrappers::device::{
    Clock, Sampling, TemperatureSensor, TemperatureThreshold,
};
use nvml_wrapper::enums::device::SampleValue;
use nvml_wrapper::struct_wrappers::device::Sample;
use nvml_wrapper::{Device, Nvml};

use crate::model::{GpuInfo, GpuSample};

pub struct GpuReader {
    nvml: Option<Nvml>,
    /// Horário da última amostra de consumo já usada em cada placa.
    last_power_sample: HashMap<u32, u64>,
}

impl GpuReader {
    pub fn new() -> Self {
        Self {
            nvml: Nvml::init().ok(),
            last_power_sample: HashMap::new(),
        }
    }

    pub fn sample(&mut self) -> Vec<GpuSample> {
        let Some(nvml) = &self.nvml else {
            return Vec::new();
        };
        let last_seen = &mut self.last_power_sample;
        (0..nvml.device_count().unwrap_or(0))
            .filter_map(|index| Some((index, nvml.device_by_index(index).ok()?)))
            .map(|(index, device)| {
                let memory = device.memory_info().ok();
                GpuSample {
                    name: device.name().unwrap_or_else(|_| "GPU NVIDIA".into()),
                    usage_pct: device.utilization_rates().ok().map(|u| f64::from(u.gpu)),
                    temperature_c: device
                        .temperature(TemperatureSensor::Gpu)
                        .ok()
                        .map(f64::from),
                    temperature_max_c: read_max_temperature(&device),
                    core_clock_mhz: device.clock_info(Clock::Graphics).ok().map(f64::from),
                    memory_clock_mhz: device.clock_info(Clock::Memory).ok().map(f64::from),
                    vram_used_bytes: memory.as_ref().map(|m| m.used),
                    vram_total_bytes: memory.as_ref().map(|m| m.total),
                    fan_pct: device.fan_speed(0).ok().map(f64::from),
                    power_w: read_power(&device, last_seen.entry(index).or_default()),
                    power_limit_w: device
                        .enforced_power_limit()
                        .ok()
                        .map(|mw| f64::from(mw) / 1000.0),
                }
            })
            .collect()
    }

    pub fn info(&self) -> Vec<GpuInfo> {
        let Some(nvml) = &self.nvml else {
            return Vec::new();
        };
        let driver = nvml.sys_driver_version().ok();
        (0..nvml.device_count().unwrap_or(0))
            .filter_map(|index| nvml.device_by_index(index).ok())
            .map(|device| GpuInfo {
                name: device.name().ok(),
                driver: driver.clone(),
                vbios: device.vbios_version().ok(),
                cores: device.num_cores().ok(),
                vram_bytes: device.memory_info().ok().map(|m| m.total),
                memory_bus_bits: device.memory_bus_width().ok(),
            })
            .collect()
    }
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
