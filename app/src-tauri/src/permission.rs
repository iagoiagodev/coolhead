//! Pede permissão de administrador ao Windows: serviço dos sensores e ajustes.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use pcmon_core::{SERVICE_VERSION, hold, installed_service, open_as_user};
use serde::Serialize;
use windows::Win32::Foundation::{ERROR_CANCELLED, HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegDeleteTreeW, RegGetValueW,
};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

use crate::admin::{can_become_admin, is_admin};

const SERVICE_FILE: &str = "coolhead-sensores.exe";
/// SHA-256 dos programas do mesmo pacote que abrem como administrador, postos por
/// `installer/montar.ps1`. Faltam em desenvolvimento.
const SERVICE_HASH: Option<&str> = option_env!("COOLHEAD_SERVICE_HASH");
const TWEAKS_HASH: Option<&str> = option_env!("COOLHEAD_TWEAKS_HASH");
/// Onde o instalador guarda o que a pessoa escolheu.
const CHOICES: PCWSTR = w!(r"Software\Coolhead");
/// O serviço e o PawnIO instalam em segundos. Preso, ele não pode segurar o app.
const SETUP_LIMIT: Duration = Duration::from_secs(180);

static TURNING_ON: AtomicBool = AtomicBool::new(false);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceState {
    Missing,
    /// Funciona, mas o deste pacote lê mais coisas.
    Old,
    Current,
    /// Já foi pedido, mas ainda não terminou.
    TurningOn,
}

/// O Velopack troca o app, mas não o serviço. Um serviço mais novo que o app também serve.
pub fn service_state() -> ServiceState {
    if TURNING_ON.load(Ordering::SeqCst) {
        return ServiceState::TurningOn;
    }
    match installed_service() {
        None => ServiceState::Missing,
        Some(version) if version < SERVICE_VERSION => ServiceState::Old,
        Some(_) => ServiceState::Current,
    }
}

/// Ao desinstalar o app. O serviço fica em Arquivos de Programas, e quem pede a permissão é ele:
/// o Velopack só espera o app por um minuto, e a pessoa pode demorar a responder.
pub fn remove_service() {
    let Some(programs) = std::env::var_os("ProgramFiles") else {
        return;
    };
    let service = Path::new(&programs).join("Coolhead").join(SERVICE_FILE);
    if service.is_file() {
        let _ = Command::new(service).arg("remover").spawn();
    }
}

/// Quem desmarcou a leitura no instalador não ganha o serviço sozinho.
fn is_wanted() -> bool {
    let mut choice = 1u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: o Windows escreve no máximo `size` em `choice`, e os dois vivem durante a chamada.
    let read = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            CHOICES,
            w!("Leitura"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut choice).cast()),
            Some(&mut size),
        )
    };
    read.is_err() || choice != 0
}

/// A escolha do instalador, ao desinstalar.
pub fn forget_choice() {
    // SAFETY: o texto é fixo. Sem a chave, não há o que apagar.
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, CHOICES) };
}

/// Ao abrir, antes da janela: liga o serviço que falta, ou atualiza o antigo. Para quem já é
/// administrador, sem outro pedido. Numa conta comum, é este o pedido, e só enquanto ele faltar.
pub fn prepare_service() {
    let needed = match service_state() {
        ServiceState::Missing => is_wanted() && (is_admin() || !can_become_admin()),
        ServiceState::Old => is_admin(),
        ServiceState::Current | ServiceState::TurningOn => false,
    };
    if !needed || cfg!(debug_assertions) || TURNING_ON.swap(true, Ordering::SeqCst) {
        return;
    }
    let started = start_service_setup();
    std::thread::spawn(move || {
        // Se falhar, o botão "Ligar leitura" continua lá.
        if let Ok(Started::Running(setup)) = started {
            let _ = setup.wait(SETUP_LIMIT);
        }
        TURNING_ON.store(false, Ordering::SeqCst);
    });
}

fn start_service_setup() -> Result<Started> {
    start_as_admin(SERVICE_FILE, "ligar")
}

/// Instala, liga ou atualiza o serviço. `false` quando a pessoa recusa o pedido.
pub fn turn_on_service() -> Result<bool> {
    if TURNING_ON.swap(true, Ordering::SeqCst) {
        // Já está ligando desde a abertura: vale o resultado de lá.
        while TURNING_ON.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(200));
        }
        return match service_state() {
            ServiceState::Current => Ok(true),
            _ => Err(Error::other("o serviço dos sensores não iniciou")),
        };
    }
    let result = start_service_setup().and_then(|started| match started {
        Started::Refused => Ok(false),
        Started::Running(setup) => match setup.wait(SETUP_LIMIT)? {
            Some(0) => Ok(true),
            _ => Err(Error::other("o serviço dos sensores não iniciou")),
        },
    });
    TURNING_ON.store(false, Ordering::SeqCst);
    result
}

/// Abre um programa da pasta do app como administrador e espera ele fechar. Devolve o código de
/// saída, ou `None` quando a pessoa recusa o pedido do Windows.
pub fn run_as_admin(name: &str, args: &str) -> Result<Option<u32>> {
    match start_as_admin(name, args)? {
        Started::Refused => Ok(None),
        Started::Running(process) => process.wait(Duration::MAX),
    }
}

/// O app já pode ser administrador, e aí o Windows não pergunta de novo: o arquivo tem de ser o
/// deste pacote.
pub(crate) fn start_as_admin(name: &str, args: &str) -> Result<Started> {
    let program = std::env::current_exe()?.with_file_name(name);
    if !program.is_file() {
        return Err(Error::new(
            ErrorKind::NotFound,
            format!("falta o arquivo {name}"),
        ));
    }
    let hash = if name == SERVICE_FILE {
        SERVICE_HASH
    } else {
        TWEAKS_HASH
    };
    let file = hold(&program, hash)?;
    Ok(match ask_windows(&program, args, SW_HIDE)? {
        Started::Refused => Started::Refused,
        Started::Running(process) => Started::Running(Running {
            _file: Some(file),
            ..process
        }),
    })
}

pub enum Started {
    Refused,
    Running(Running),
}

pub struct Running {
    process: OwnedHandle,
    _file: Option<File>,
}

impl Running {
    /// O código de saída, ou `None` se ele ainda estiver aberto depois de `limit`.
    pub fn wait(&self, limit: Duration) -> Result<Option<u32>> {
        let handle = HANDLE(self.process.as_raw_handle());
        let limit = limit.as_millis().try_into().unwrap_or(INFINITE);
        let mut code = 1;
        // SAFETY: o processo está aberto e `code` vive durante a chamada.
        unsafe {
            if WaitForSingleObject(handle, limit) != WAIT_OBJECT_0 {
                return Ok(None);
            }
            GetExitCodeProcess(handle, &mut code)?;
        }
        Ok(Some(code))
    }
}

/// Mostra o pedido do Windows e abre o programa. Volta assim que a pessoa responde.
pub fn ask_windows(program: &Path, args: &str, show: SHOW_WINDOW_CMD) -> Result<Started> {
    let file = HSTRING::from(program.as_os_str());
    let args = HSTRING::from(args);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: show.0,
        ..Default::default()
    };
    // SAFETY: a estrutura e os textos vivem durante a chamada.
    if let Err(error) = unsafe { ShellExecuteExW(&mut request) } {
        if error.code() == ERROR_CANCELLED.to_hresult() {
            return Ok(Started::Refused);
        }
        return Err(error.into());
    }
    if request.hProcess.is_invalid() {
        return Err(Error::other("o Windows não abriu o programa"));
    }
    Ok(Started::Running(Running {
        // SAFETY: o handle do processo é novo e só nosso.
        process: unsafe { OwnedHandle::from_raw_handle(request.hProcess.0) },
        _file: None,
    }))
}

/// Uma tela das Configurações do Windows, como a pessoa abriria. O endereço é sempre um dos
/// escritos no código.
pub fn open_settings(address: &str) -> anyhow::Result<()> {
    let windows = std::env::var_os("SystemRoot").ok_or(Error::from(ErrorKind::NotFound))?;
    let windows = Path::new(&windows);
    open_as_user(&windows.join("explorer.exe"), &[address], windows, false).map(drop)
}

/// A Restauração do Sistema do Windows. O pedido de administrador, se houver, é dela.
pub fn open_system_restore() -> Result<()> {
    let windows = std::env::var_os("SystemRoot").ok_or(ErrorKind::NotFound)?;
    open(Path::new(&windows).join(r"System32\rstrui.exe").as_os_str())
}

fn open(address: &OsStr) -> Result<()> {
    let file = HSTRING::from(address);
    let mut request = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: a estrutura e o texto vivem durante a chamada.
    match unsafe { ShellExecuteExW(&mut request) } {
        Err(error) if error.code() != ERROR_CANCELLED.to_hresult() => Err(error.into()),
        _ => Ok(()),
    }
}
