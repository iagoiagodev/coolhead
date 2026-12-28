//! Disco: leitura e gravação em sequência, sem o cache do Windows, com oito pedidos de 1 MB ao
//! mesmo tempo. O arquivo é nosso e o Windows apaga quando ele fecha, mesmo se o app travar.

use std::fs::{File, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Component, Path};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{ERROR_IO_PENDING, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_NO_BUFFERING, FILE_FLAG_OVERLAPPED, GetDiskFreeSpaceExW,
    ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
};
use windows::Win32::System::Threading::CreateEventW;
use windows::core::HSTRING;

use crate::Score;
use crate::cpu::Random;
use crate::probe::{CHART_POINTS, Phase, Probe};

const BLOCK: usize = 1 << 20;
const DEPTH: usize = 8;
const FILE_BYTES: u64 = 1 << 30;
/// Teto do que é gravado, para não gastar o SSD à toa.
const WRITE_BYTES: u64 = 2 << 30;
/// Teto do que é lido. Lendo sem parar, um SSD sem dissipador fica lento e continua assim por minutos.
const READ_BYTES: u64 = 4 << 30;
/// Sobra que o teste deixa livre no disco.
const SPARE_BYTES: u64 = 4 << 30;

#[repr(align(4096))]
#[derive(Clone)]
struct Page([u8; 4096]);

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Read,
    Write,
}

pub fn run(probe: &Probe, folder: &Path, each: Duration) -> Result<Score> {
    let mut free = 0;
    // SAFETY: o caminho e o número vivem durante a chamada.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut free), None, None) }
        .context("ver o espaço livre do disco")?;
    if free < FILE_BYTES + SPARE_BYTES {
        bail!("falta espaço livre no disco; o teste precisa de 5 GB");
    }
    measure(probe, folder, each, FILE_BYTES)
}

/// Modelo do disco onde fica a pasta. Só pergunta o nome, então não pede administrador.
pub fn model(folder: &Path) -> Option<String> {
    let Some(Component::Prefix(drive)) = folder.components().next() else {
        return None;
    };
    let drive = drive.as_os_str().to_str()?;
    let disk = OpenOptions::new()
        .access_mode(0)
        .open(format!(r"\\.\{drive}"))
        .ok()?;
    let query = STORAGE_PROPERTY_QUERY::default();
    let mut answer = [0u32; 256];
    let mut size = 0;
    // SAFETY: a pergunta e a resposta vivem durante a chamada, com os tamanhos informados.
    unsafe {
        DeviceIoControl(
            HANDLE(disk.as_raw_handle()),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            size_of_val(&query) as u32,
            Some(answer.as_mut_ptr().cast()),
            size_of_val(&answer) as u32,
            Some(&mut size),
            None,
        )
    }
    .ok()?;
    let bytes: Vec<u8> = answer.iter().flat_map(|word| word.to_le_bytes()).collect();
    let at = std::mem::offset_of!(STORAGE_DEVICE_DESCRIPTOR, ProductIdOffset);
    let start = u32::from_le_bytes(bytes[at..at + 4].try_into().ok()?) as usize;
    let name = bytes.get(start..size as usize)?.split(|b| *b == 0).next()?;
    let name = String::from_utf8_lossy(name).trim().to_owned();
    (start > 0 && !name.is_empty()).then_some(name)
}

fn measure(probe: &Probe, folder: &Path, each: Duration, bytes: u64) -> Result<Score> {
    probe.begin(Phase::Preparing);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags((FILE_FLAG_NO_BUFFERING | FILE_FLAG_OVERLAPPED | FILE_FLAG_DELETE_ON_CLOSE).0)
        .open(folder.join(format!("teste-de-disco-{}.tmp", std::process::id())))
        .context("criar o arquivo do teste")?;
    file.set_len(bytes)?;
    let mut queue = Queue::new(&file)?;
    // A primeira gravação só ocupa o arquivo: o Windows faz essa parte mais devagar. Num disco
    // lento, o teste usa só o pedaço que deu tempo de ocupar.
    let ready = queue.pass(probe, Kind::Write, bytes, bytes, each * 2)?.0;
    let area = ready.max(BLOCK as u64);

    probe.begin(Phase::Write);
    let limit = WRITE_BYTES.min(bytes * 2);
    let write_mb_s = queue.pass(probe, Kind::Write, area, limit, each)?.1;
    probe.begin(Phase::Read);
    let read_mb_s = queue.pass(probe, Kind::Read, area, READ_BYTES, each)?.1;
    Ok(Score::Disk {
        read_mb_s,
        write_mb_s,
    })
}

struct Slot {
    pages: Vec<Page>,
    /// Em caixa, porque o Windows guarda o endereço até o pedido acabar.
    request: Box<OVERLAPPED>,
    event: OwnedHandle,
    pending: bool,
}

struct Queue<'a> {
    file: &'a File,
    slots: Vec<Slot>,
}

impl<'a> Queue<'a> {
    fn new(file: &'a File) -> Result<Self> {
        let mut random = Random(0x6C07_8965);
        let slots = (0..DEPTH)
            .map(|_| {
                // Dados sorteados: há SSD que compacta zeros e pareceria mais rápido.
                let pages = (0..BLOCK / 4096)
                    .map(|_| {
                        let mut page = Page([0; 4096]);
                        for word in page.0.as_chunks_mut::<4>().0 {
                            word.copy_from_slice(&random.next().to_le_bytes());
                        }
                        page
                    })
                    .collect();
                // SAFETY: cria um evento novo, só nosso.
                let event = unsafe {
                    OwnedHandle::from_raw_handle(CreateEventW(None, true, false, None)?.0)
                };
                Ok(Slot {
                    pages,
                    request: Box::default(),
                    event,
                    pending: false,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self { file, slots })
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.file.as_raw_handle())
    }

    /// Dá voltas na área até o limite de bytes ou de tempo. Devolve os bytes e os MB/s da melhor
    /// volta: no meio do teste, um SSD pode ficar mais lento para arrumar o próprio cache, e a
    /// média mudaria muito de um teste para o outro. Sem volta completa, vale a média.
    fn pass(
        &mut self,
        probe: &Probe,
        kind: Kind,
        area: u64,
        limit: u64,
        time: Duration,
    ) -> Result<(u64, f64)> {
        let start = Instant::now();
        let mut point = (start, 0);
        let (mut lap, mut best) = (start, 0f64);
        let (mut sent, mut done) = (0u64, 0u64);
        let mut turn = 0;
        loop {
            if self.slots[turn].pending {
                done += self.finish(turn)?;
                if done.is_multiple_of(area) {
                    best = best.max(area as f64 / 1e6 / lap.elapsed().as_secs_f64());
                    lap = Instant::now();
                }
            }
            let elapsed = point.0.elapsed();
            if elapsed >= time / CHART_POINTS || done - point.1 >= limit / u64::from(CHART_POINTS) {
                probe.add((done - point.1) as f64 / 1e6 / elapsed.as_secs_f64());
                point = (Instant::now(), done);
            }
            if probe.stopped() || sent >= limit || start.elapsed() >= time {
                break;
            }
            self.send(turn, kind, sent % area)?;
            sent += BLOCK as u64;
            turn = (turn + 1) % DEPTH;
        }
        for slot in 0..DEPTH {
            if self.slots[slot].pending {
                done += self.finish(slot)?;
            }
        }
        if kind == Kind::Write {
            self.file.sync_all()?;
        }
        probe.check()?;
        let average = done as f64 / 1e6 / start.elapsed().as_secs_f64();
        Ok((done, if best > 0.0 { best } else { average }))
    }

    fn send(&mut self, slot: usize, kind: Kind, offset: u64) -> Result<()> {
        let handle = self.handle();
        let slot = &mut self.slots[slot];
        *slot.request = OVERLAPPED::default();
        slot.request.hEvent = HANDLE(slot.event.as_raw_handle());
        slot.request.Anonymous.Anonymous.Offset = offset as u32;
        slot.request.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
        let request: *mut OVERLAPPED = &mut *slot.request;
        // SAFETY: as páginas têm BLOCK bytes, alinhadas em 4096. Elas e o pedido ficam parados na
        // memória até `finish`, que o `Drop` também garante.
        let result = unsafe {
            let bytes = slot.pages.as_mut_ptr().cast::<u8>();
            match kind {
                Kind::Read => ReadFile(
                    handle,
                    Some(std::slice::from_raw_parts_mut(bytes, BLOCK)),
                    None,
                    Some(request),
                ),
                Kind::Write => WriteFile(
                    handle,
                    Some(std::slice::from_raw_parts(bytes, BLOCK)),
                    None,
                    Some(request),
                ),
            }
        };
        match result {
            Err(error) if error.code() != ERROR_IO_PENDING.to_hresult() => {
                Err(error).context("usar o arquivo do teste")
            }
            _ => {
                slot.pending = true;
                Ok(())
            }
        }
    }

    fn finish(&mut self, slot: usize) -> Result<u64> {
        let handle = self.handle();
        let slot = &mut self.slots[slot];
        let mut bytes = 0;
        // SAFETY: o pedido foi enviado para este arquivo e espera até ele acabar.
        let result = unsafe { GetOverlappedResult(handle, &*slot.request, &mut bytes, true) };
        slot.pending = false;
        result.context("esperar o disco")?;
        Ok(u64::from(bytes))
    }
}

impl Drop for Queue<'_> {
    /// O Windows ainda pode escrever nas páginas de um pedido em aberto.
    fn drop(&mut self) {
        if self.slots.iter().any(|slot| slot.pending) {
            // SAFETY: cancela só os pedidos deste arquivo.
            let _ = unsafe { CancelIoEx(self.handle(), None) };
        }
        for slot in 0..self.slots.len() {
            if self.slots[slot].pending {
                let _ = self.finish(slot);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_file_is_measured_and_removed() {
        let folder = std::env::temp_dir().join(format!("coolhead-disco-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let probe = Probe::default();
        let score = measure(&probe, &folder, Duration::from_millis(100), 16 << 20).unwrap();
        let Score::Disk {
            read_mb_s,
            write_mb_s,
        } = score
        else {
            panic!()
        };
        assert!(read_mb_s > 0.0 && write_mb_s > 0.0);
        assert!(!probe.live().chart.is_empty());

        probe.stop();
        assert!(measure(&probe, &folder, Duration::from_millis(100), 16 << 20).is_err());
        assert!(model(&folder).is_some_and(|name| !name.is_empty()));
        assert_eq!(model(Path::new("sem-letra")), None);
        // Só remove se estiver vazia: prova que o arquivo do teste sumiu.
        std::fs::remove_dir(&folder).unwrap();
    }
}
