use std::ffi::c_void;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, PROCESSENTRY32W,
    Process32FirstW, Process32NextW, TH32CS_SNAPMODULE, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx,
};
use windows::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_UNKNOWN;
use windows::Win32::System::Threading::{
    CreateRemoteThread, IsWow64Process2, OpenProcess, PROCESS_CREATE_THREAD, PROCESS_NAME_WIN32,
    PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE,
    QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::core::{PWSTR, s, w};

use crate::PanelWriter;
use crate::anti_cheat::{active_service, find_in_game, is_trace};

const LOAD_TIMEOUT_MS: u32 = 10_000;

/// Põe o painel dentro do jogo. Solte o [`PanelWriter`] para tirar.
///
/// Só DirectX 11 de 64 bits por enquanto. Recusa qualquer sinal de anti-cheat, no jogo ou no PC.
pub fn attach(pid: u32, dll: &Path) -> Result<PanelWriter> {
    let dll = std::path::absolute(dll)?;
    if !dll.is_file() {
        bail!("não achei {}", dll.display());
    }
    if let Some(found) = processes()?.into_iter().find(|name| is_trace(name)) {
        bail!("anti-cheat aberto no PC ({found}): o painel dentro do jogo fica desligado");
    }
    if let Some(found) = active_service()? {
        bail!("anti-cheat ativo no PC ({found}): o painel dentro do jogo fica desligado");
    }
    // SAFETY: o handle devolvido é novo e só nosso.
    let process = unsafe {
        let access = PROCESS_CREATE_THREAD
            | PROCESS_QUERY_INFORMATION
            | PROCESS_VM_OPERATION
            | PROCESS_VM_READ
            | PROCESS_VM_WRITE;
        let handle = OpenProcess(access, false, pid)
            .context("o Windows não deixou entrar neste programa")?;
        OwnedHandle::from_raw_handle(handle.0)
    };
    let handle = HANDLE(process.as_raw_handle());
    if let Some(found) = find_in_game(&exe_path(handle)?) {
        bail!("jogo protegido ({found}): o painel dentro dele pode dar banimento");
    }
    if !is_64_bit(handle)? {
        bail!("jogo de 32 bits ainda não é aceito");
    }
    let modules = modules(pid)?;
    if let Some(found) = modules.iter().find(|name| is_trace(name)) {
        bail!("jogo protegido ({found}): o painel dentro dele pode dar banimento");
    }
    if !modules
        .iter()
        .any(|name| name.eq_ignore_ascii_case("d3d11.dll"))
    {
        bail!("este programa não usa DirectX 11");
    }

    let writer = PanelWriter::create(pid)?;
    load(handle, &dll)?;
    // O fim da carga não diz se deu certo: o endereço de 64 bits não cabe na resposta.
    let file = dll.file_name().unwrap_or_default().to_string_lossy();
    if !self::modules(pid)?
        .iter()
        .any(|name| name.eq_ignore_ascii_case(&file))
    {
        bail!("o jogo não aceitou o painel");
    }
    Ok(writer)
}

/// Pede ao próprio jogo que chame `LoadLibraryW` com o caminho da DLL.
fn load(process: HANDLE, dll: &Path) -> Result<()> {
    let path: Vec<u16> = dll.as_os_str().encode_wide().chain([0]).collect();
    let bytes = size_of_val(path.as_slice());
    // SAFETY: `process` está aberto com os acessos necessários. A memória pedida lá tem `bytes`, o
    // mesmo que é copiado. `LoadLibraryW` fica no mesmo endereço em todo processo de 64 bits e
    // recebe um ponteiro, como a função de uma thread.
    unsafe {
        let loader = GetProcAddress(GetModuleHandleW(w!("kernel32.dll"))?, s!("LoadLibraryW"))
            .context("LoadLibraryW")?;
        let loader = std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            unsafe extern "system" fn(*mut c_void) -> u32,
        >(loader);
        let remote = VirtualAllocEx(
            process,
            None,
            bytes,
            MEM_RESERVE | MEM_COMMIT,
            PAGE_READWRITE,
        );
        if remote.is_null() {
            return Err(windows::core::Error::from_thread()).context("reservar memória no jogo");
        }
        let started = WriteProcessMemory(process, remote, path.as_ptr().cast(), bytes, None)
            .and_then(|()| {
                CreateRemoteThread(process, None, 0, Some(loader), Some(remote), 0, None)
            });
        let finished = started.map(|thread| {
            let thread = OwnedHandle::from_raw_handle(thread.0);
            WaitForSingleObject(HANDLE(thread.as_raw_handle()), LOAD_TIMEOUT_MS) == WAIT_OBJECT_0
        });
        // Se a carga ainda não acabou, o jogo pode estar lendo o caminho: melhor deixar lá.
        if !matches!(finished, Ok(false)) {
            let _ = VirtualFreeEx(process, remote, 0, MEM_RELEASE);
        }
        if !finished.context("entrar no jogo")? {
            bail!("o jogo não respondeu a tempo");
        }
    }
    Ok(())
}

fn exe_path(process: HANDLE) -> Result<PathBuf> {
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    // SAFETY: `length` é o tamanho do buffer, que vive durante a chamada.
    unsafe {
        QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        )?;
    }
    Ok(String::from_utf16_lossy(&buffer[..length as usize]).into())
}

fn is_64_bit(process: HANDLE) -> Result<bool> {
    let mut machine = Default::default();
    // SAFETY: `machine` vive durante a chamada.
    unsafe { IsWow64Process2(process, &mut machine, None)? };
    Ok(machine == IMAGE_FILE_MACHINE_UNKNOWN)
}

fn processes() -> Result<Vec<String>> {
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut names = Vec::new();
    // SAFETY: a lista é nova e só nossa; `entry` informa o próprio tamanho.
    unsafe {
        let list = OwnedHandle::from_raw_handle(CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?.0);
        let handle = HANDLE(list.as_raw_handle());
        let mut next = Process32FirstW(handle, &mut entry);
        while next.is_ok() {
            names.push(text(&entry.szExeFile));
            next = Process32NextW(handle, &mut entry);
        }
    }
    Ok(names)
}

fn modules(pid: u32) -> Result<Vec<String>> {
    let mut entry = MODULEENTRY32W {
        dwSize: size_of::<MODULEENTRY32W>() as u32,
        ..Default::default()
    };
    let mut names = Vec::new();
    // SAFETY: idem.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid)
            .context("ver o que o jogo carregou")?;
        let list = OwnedHandle::from_raw_handle(list.0);
        let handle = HANDLE(list.as_raw_handle());
        let mut next = Module32FirstW(handle, &mut entry);
        while next.is_ok() {
            names.push(text(&entry.szModule));
            next = Module32NextW(handle, &mut entry);
        }
    }
    Ok(names)
}

fn text(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|unit| *unit == 0);
    String::from_utf16_lossy(&buffer[..end.unwrap_or(buffer.len())])
}
