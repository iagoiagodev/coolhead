//! Temperatura e saúde dos discos, só com pedidos de leitura documentados pela Microsoft.
//!
//! NVMe: página de saúde do próprio disco. SATA: tabela SMART. O número de série nunca é lido.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::Storage::FileSystem::{BusTypeAta, BusTypeNvme, BusTypeSata, STORAGE_BUS_TYPE};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::*;
use windows::Win32::System::Power::GetDevicePowerState;

use crate::model::{DiskHealth, DiskHealthState};

/// O Windows numera os discos a partir de zero e pode pular números.
const MOST_DISKS: u32 = 32;
const HEALTH_LOG: u32 = 2;
const LOG_BYTES: usize = 512;
const KELVIN: i32 = 273;
/// Fora disto é erro do disco, não temperatura.
const PLAUSIBLE_C: std::ops::RangeInclusive<i32> = 1..=125;
/// Mais de 50 anos ligado: o fabricante usa outra unidade.
const MOST_HOURS: u128 = 450_000;

/// Número de cada disco e a saúde dele.
pub(crate) fn read_all() -> Vec<(u32, DiskHealth)> {
    (0..MOST_DISKS)
        .filter_map(|number| Some((number, read(&open(number, false)?, number))))
        .collect()
}

fn open(number: u32, writable: bool) -> Option<File> {
    let mut options = OpenOptions::new();
    if writable {
        options.read(true).write(true);
    } else {
        // Sem acesso aos dados: basta para perguntar sobre o aparelho.
        options.access_mode(0);
    }
    options.open(format!(r"\\.\PhysicalDrive{number}")).ok()
}

fn read(disk: &File, number: u32) -> DiskHealth {
    // Perguntar acordaria um disco que o Windows desligou para poupar energia.
    let mut on = true.into();
    // SAFETY: o disco está aberto e `on` vive durante a chamada.
    if unsafe { GetDevicePowerState(HANDLE(disk.as_raw_handle()), &mut on) }.as_bool()
        && !on.as_bool()
    {
        return DiskHealth::without(DiskHealthState::Asleep);
    }
    match bus(disk) {
        Some(bus) if bus == BusTypeNvme => nvme(disk),
        Some(bus) if bus == BusTypeSata || bus == BusTypeAta => sata(disk, number),
        Some(_) => temperature(disk).map_or_else(
            |_| DiskHealth::without(DiskHealthState::NotReported),
            |celsius| DiskHealth {
                state: DiskHealthState::Ready,
                temperature_c: Some(celsius),
                ..Default::default()
            },
        ),
        None => DiskHealth::without(DiskHealthState::Failed),
    }
}

/// Manda um pedido ao disco. Devolve quantos bytes voltaram em `answer`.
fn ask(
    disk: &File,
    code: u32,
    question: &[u8],
    answer: &mut [u8],
) -> Result<usize, DiskHealthState> {
    let mut size = 0;
    let input = (!question.is_empty()).then_some(question.as_ptr().cast::<c_void>());
    // SAFETY: a pergunta e a resposta vivem durante a chamada, com os tamanhos informados, e o
    // disco foi aberto em modo síncrono.
    let result = unsafe {
        DeviceIoControl(
            HANDLE(disk.as_raw_handle()),
            code,
            input,
            question.len() as u32,
            Some(answer.as_mut_ptr().cast()),
            answer.len() as u32,
            Some(&mut size),
            None,
        )
    };
    match result {
        Ok(()) => Ok(size as usize),
        Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
            Err(DiskHealthState::NeedsService)
        }
        Err(_) => Err(DiskHealthState::NotReported),
    }
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Pergunta de propriedade: qual e, quando há, os parâmetros dela.
fn property(id: STORAGE_PROPERTY_ID, parameters: &[u32]) -> Vec<u8> {
    let head = [id.0 as u32, PropertyStandardQuery.0 as u32];
    let mut bytes: Vec<u8> = head
        .iter()
        .chain(parameters)
        .flat_map(|word| word.to_le_bytes())
        .collect();
    bytes.resize(bytes.len().max(size_of::<STORAGE_PROPERTY_QUERY>()), 0);
    bytes
}

fn bus(disk: &File) -> Option<STORAGE_BUS_TYPE> {
    // O começo basta: o resto traz textos do disco, entre eles o número de série.
    let mut answer = [0; size_of::<STORAGE_DEVICE_DESCRIPTOR>()];
    let question = property(StorageDeviceProperty, &[]);
    let size = ask(disk, IOCTL_STORAGE_QUERY_PROPERTY, &question, &mut answer).ok()?;
    let at = std::mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR, BusType);
    Some(STORAGE_BUS_TYPE(u32_at(&answer[..size], at)? as i32))
}

/// Pela propriedade de temperatura do Windows, que serve para mais de um tipo de disco.
fn temperature(disk: &File) -> Result<f64, DiskHealthState> {
    let mut answer = [0; 512];
    let question = property(StorageDeviceTemperatureProperty, &[]);
    let size = ask(disk, IOCTL_STORAGE_QUERY_PROPERTY, &question, &mut answer)?;
    parse_temperature(&answer[..size]).ok_or(DiskHealthState::NotReported)
}

fn parse_temperature(answer: &[u8]) -> Option<f64> {
    let count = std::mem::offset_of!(STORAGE_TEMPERATURE_DATA_DESCRIPTOR, InfoCount);
    if *answer.get(count)? == 0 {
        return None;
    }
    let at = std::mem::offset_of!(STORAGE_TEMPERATURE_DATA_DESCRIPTOR, TemperatureInfo)
        + std::mem::offset_of!(STORAGE_TEMPERATURE_INFO, Temperature);
    plausible(i16::from_le_bytes(answer.get(at..at + 2)?.try_into().ok()?).into())
}

fn plausible(celsius: i32) -> Option<f64> {
    PLAUSIBLE_C.contains(&celsius).then(|| celsius.into())
}

fn nvme(disk: &File) -> DiskHealth {
    let data_bytes = size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() as u32;
    let question = property(
        StorageDeviceProtocolSpecificProperty,
        &[
            ProtocolTypeNvme.0 as u32,
            NVMeDataTypeLogPage.0 as u32,
            HEALTH_LOG,
            0,
            data_bytes,
            LOG_BYTES as u32,
            0,
            0,
            0,
            0,
        ],
    );
    let mut answer = [0; 1024];
    let log = ask(disk, IOCTL_STORAGE_QUERY_PROPERTY, &question, &mut answer)
        .and_then(|size| health_log(&answer[..size]).ok_or(DiskHealthState::NotReported));
    match log {
        Ok(log) => parse_nvme(log),
        // Alguns controladores só respondem a temperatura.
        Err(state) => temperature(disk).map_or_else(
            |_| DiskHealth::without(state),
            |celsius| DiskHealth {
                state: DiskHealthState::Ready,
                temperature_c: Some(celsius),
                ..Default::default()
            },
        ),
    }
}

/// Acha a página de saúde dentro da resposta, conferindo os tamanhos que o Windows informa.
fn health_log(answer: &[u8]) -> Option<&[u8; LOG_BYTES]> {
    let head = size_of::<STORAGE_PROTOCOL_DATA_DESCRIPTOR>() as u32;
    let data = std::mem::offset_of!(STORAGE_PROTOCOL_DATA_DESCRIPTOR, ProtocolSpecificData);
    let field = |offset| u32_at(answer, data + offset);
    let offset = field(std::mem::offset_of!(
        STORAGE_PROTOCOL_SPECIFIC_DATA,
        ProtocolDataOffset
    ))?;
    let length = field(std::mem::offset_of!(
        STORAGE_PROTOCOL_SPECIFIC_DATA,
        ProtocolDataLength
    ))?;
    if u32_at(answer, 0)? != head
        || u32_at(answer, 4)? != head
        || (offset as usize) < size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>()
        || (length as usize) < LOG_BYTES
    {
        return None;
    }
    let start = data.checked_add(offset as usize)?;
    answer
        .get(start..start.checked_add(LOG_BYTES)?)?
        .try_into()
        .ok()
}

fn parse_nvme(log: &[u8; LOG_BYTES]) -> DiskHealth {
    let wide = |at: usize| u128::from_le_bytes(log[at..at + 16].try_into().unwrap());
    // Uma página toda zerada é um controlador que não sabe responder.
    if log.iter().all(|byte| *byte == 0) {
        return DiskHealth::without(DiskHealthState::NotReported);
    }
    let kelvin = i32::from(u16::from_le_bytes([log[1], log[2]]));
    DiskHealth {
        state: DiskHealthState::Ready,
        temperature_c: plausible(kelvin - KELVIN),
        // Pode passar de 100: o disco já gravou mais do que o fabricante previu.
        used_pct: Some(log[5].into()),
        spare_pct: (log[3] <= 100).then(|| log[3].into()),
        power_on_hours: hours(wide(128)),
        // Cada unidade são mil blocos de 512 bytes.
        written_bytes: u64::try_from(wide(48).saturating_mul(512_000)).ok(),
        // Bit 0: pouca reserva; 2: perdeu confiança; 3: só leitura. O bit 1 é só temperatura.
        failing: Some(log[0] & 0b1101 != 0),
    }
}

fn hours(value: u128) -> Option<u64> {
    (value <= MOST_HOURS).then_some(value as u64)
}

fn sata(disk: &File, number: u32) -> DiskHealth {
    let mut answer = [0; size_of::<STORAGE_PREDICT_FAILURE>()];
    let predicted = ask(disk, IOCTL_STORAGE_PREDICT_FAILURE, &[], &mut answer)
        .ok()
        .filter(|size| *size == answer.len());
    let failing = predicted.and_then(|_| Some(u32_at(&answer, 0)? != 0));
    let table = predicted
        .and_then(|_| Smart::parse(&answer[4..]))
        .map_or_else(|| smart(number), Ok);
    let celsius = temperature(disk).ok();
    let (state, table) = match table {
        Ok(table) => (DiskHealthState::Ready, Some(table)),
        Err(_) if celsius.is_some() || failing.is_some() => (DiskHealthState::Ready, None),
        Err(state) => (state, None),
    };
    DiskHealth {
        state,
        temperature_c: celsius.or_else(|| table.as_ref()?.temperature_c()),
        power_on_hours: table.as_ref().and_then(Smart::power_on_hours),
        failing,
        // Desgaste, reserva e total gravado mudam de sentido em cada fabricante.
        ..Default::default()
    }
}

/// Lê a tabela SMART. O Windows exige o disco aberto com escrita, mas o pedido é só de leitura.
fn smart(number: u32) -> Result<Smart, DiskHealthState> {
    let disk = open(number, true).ok_or(DiskHealthState::NeedsService)?;
    let mut question = [0; size_of::<SENDCMDINPARAMS>()];
    question[..4].copy_from_slice(&(LOG_BYTES as u32).to_le_bytes());
    // Registradores do comando, na ordem de `IDEREGS`.
    question[4..11].copy_from_slice(&[
        READ_ATTRIBUTES as u8,
        1,
        1,
        SMART_CYL_LOW as u8,
        SMART_CYL_HI as u8,
        0xA0,
        SMART_CMD as u8,
    ]);
    let head = std::mem::offset_of!(SENDCMDOUTPARAMS, bBuffer);
    let mut answer = [0; size_of::<SENDCMDOUTPARAMS>() - 1 + LOG_BYTES];
    let size = ask(&disk, SMART_RCV_DRIVE_DATA, &question, &mut answer)?;
    answer[..size]
        .get(head..)
        .and_then(Smart::parse)
        .ok_or(DiskHealthState::NotReported)
}

struct Smart([u8; LOG_BYTES]);

impl Smart {
    /// A soma dos 512 bytes dá zero quando a tabela é mesmo a SMART.
    fn parse(bytes: &[u8]) -> Option<Self> {
        let table: [u8; LOG_BYTES] = bytes.get(..LOG_BYTES)?.try_into().ok()?;
        let sum = table.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        (sum == 0 && table.iter().any(|byte| *byte != 0)).then_some(Self(table))
    }

    /// Os seis bytes do valor bruto de um atributo.
    fn raw(&self, id: u8) -> Option<[u8; 6]> {
        self.0[2..362]
            .as_chunks::<12>()
            .0
            .iter()
            .find(|attribute| attribute[0] == id)?
            .get(5..11)?
            .try_into()
            .ok()
    }

    fn temperature_c(&self) -> Option<f64> {
        // Os outros bytes guardam a mínima e a máxima.
        let celsius = |id| plausible(self.raw(id)?[0].into());
        celsius(194).or_else(|| celsius(190))
    }

    fn power_on_hours(&self) -> Option<u64> {
        let raw = self.raw(9)?;
        hours(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]).into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log() -> [u8; LOG_BYTES] {
        let mut log = [0; LOG_BYTES];
        log[1..3].copy_from_slice(&(273u16 + 41).to_le_bytes());
        log[3] = 100;
        log[5] = 7;
        log[48..64].copy_from_slice(&2_000_000u128.to_le_bytes());
        log[128..144].copy_from_slice(&8_760u128.to_le_bytes());
        log
    }

    fn table(attributes: &[(u8, [u8; 6])]) -> [u8; LOG_BYTES] {
        let mut table = [0; LOG_BYTES];
        table[0] = 16;
        for (index, (id, raw)) in attributes.iter().enumerate() {
            let at = 2 + index * 12;
            table[at] = *id;
            table[at + 5..at + 11].copy_from_slice(raw);
        }
        let sum = table.iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
        table[511] = sum.wrapping_neg();
        table
    }

    #[test]
    fn nvme_log_becomes_plain_numbers() {
        let health = parse_nvme(&log());
        assert_eq!(health.temperature_c, Some(41.0));
        assert_eq!(
            (health.used_pct, health.spare_pct),
            (Some(7.0), Some(100.0))
        );
        assert_eq!(health.power_on_hours, Some(8_760));
        assert_eq!(health.written_bytes, Some(1_024_000_000_000));
        assert_eq!(health.failing, Some(false));
    }

    #[test]
    fn only_real_trouble_is_a_failure_warning() {
        let mut log = log();
        log[0] = 0b10;
        assert_eq!(parse_nvme(&log).failing, Some(false));
        log[0] = 0b100;
        assert_eq!(parse_nvme(&log).failing, Some(true));
    }

    #[test]
    fn empty_answers_are_not_readings() {
        let empty = parse_nvme(&[0; LOG_BYTES]);
        assert_eq!(empty, DiskHealth::without(DiskHealthState::NotReported));
        let mut cold = log();
        cold[1..3].fill(0);
        assert_eq!(parse_nvme(&cold).temperature_c, None);
        assert_eq!(parse_temperature(&[0; 40]), None);
        assert!(Smart::parse(&[0; LOG_BYTES]).is_none());
    }

    #[test]
    fn log_is_found_only_with_the_right_sizes() {
        let mut answer = vec![0; 8 + 40 + LOG_BYTES];
        let put = |answer: &mut Vec<u8>, at: usize, value: u32| {
            answer[at..at + 4].copy_from_slice(&value.to_le_bytes());
        };
        put(&mut answer, 0, 48);
        put(&mut answer, 4, 48);
        put(&mut answer, 8 + 16, 40);
        put(&mut answer, 8 + 20, 512);
        answer[48..].copy_from_slice(&log());
        assert_eq!(health_log(&answer), Some(&log()));
        put(&mut answer, 8 + 16, 4_000);
        assert_eq!(health_log(&answer), None);
        put(&mut answer, 8 + 16, 40);
        put(&mut answer, 8 + 20, 16);
        assert_eq!(health_log(&answer), None);
        assert_eq!(health_log(&answer[..20]), None);
    }

    #[test]
    fn temperature_property_is_signed_celsius() {
        let mut answer = [0; 40];
        answer[12] = 1;
        answer[26..28].copy_from_slice(&38i16.to_le_bytes());
        assert_eq!(parse_temperature(&answer), Some(38.0));
        answer[26..28].copy_from_slice(&i16::MIN.to_le_bytes());
        assert_eq!(parse_temperature(&answer), None);
    }

    #[test]
    fn smart_table_gives_temperature_and_hours() {
        let bytes = table(&[
            (9, [0x10, 0x27, 0, 0, 0, 0]),
            (190, [40, 0, 0, 0, 0, 0]),
            (194, [33, 0, 18, 0, 51, 0]),
        ]);
        let smart = Smart::parse(&bytes).unwrap();
        assert_eq!(smart.temperature_c(), Some(33.0));
        assert_eq!(smart.power_on_hours(), Some(10_000));
        let mut broken = bytes;
        broken[100] ^= 1;
        assert!(Smart::parse(&broken).is_none());
    }

    /// Lê os discos de verdade deste PC. Sem administrador, alguns só respondem ao serviço.
    #[test]
    fn real_disks_answer_or_say_why() {
        let disks = read_all();
        println!("{disks:#?}");
        assert!(!disks.is_empty());
        for (_, health) in disks {
            assert!(health.state == DiskHealthState::Ready || health.temperature_c.is_none());
        }
    }
}
