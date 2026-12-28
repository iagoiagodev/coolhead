//! Serviço "Coolhead Sensores": lê o processador, os discos e o FPS para o app abrir sem
//! administrador.
//!
//! `coolhead-sensores ligar` instala e inicia; `desligar` para e remove. Os dois pedem administrador.
//! `remover` é para o desinstalador do app: mostra o pedido do Windows e chama `desligar`.
#![windows_subsystem = "windows"]

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::OnceLock;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use pcmon_core::{PRESENTMON, SERVICE_VERSION, Serving, has_hash, is_supported_cpu};
use windows::Win32::Foundation::{ERROR_SERVICE_DOES_NOT_EXIST, NO_ERROR};
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::System::Services::*;
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

const NAME: PCWSTR = w!("CoolheadSensores");
const FILE: &str = "coolhead-sensores.exe";
/// Instalador oficial do PawnIO, sem alteração. Vai ao lado deste programa.
const DRIVER_SETUP: &str = "PawnIO_setup.exe";
const DRIVER_VERSION: [u32; 3] = [2, 2, 0];
const DRIVER_HASH: &str = "1F519A22E47187F70A1379A48CA604981C4FCF694F4E65B734AAA74A9FBA3032";
/// O PresentMon oficial, sem alteração, igual ao de `third_party/presentmon`.
const PRESENTMON_HASH: &str = "809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A";

fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        Some("ligar") => install(),
        Some("desligar") => remove(),
        Some("remover") => ask_to_remove(),
        // O Windows inicia o serviço assim.
        Some("servico") => dispatch(),
        _ => bail_usage(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error:#}");
            ExitCode::FAILURE
        }
    }
}

fn bail_usage() -> Result<()> {
    bail!("use: coolhead-sensores ligar | desligar")
}

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: o handle é só nosso e não é usado depois daqui.
        let _ = unsafe { CloseServiceHandle(self.0) };
    }
}

/// O serviço roda com o maior acesso do Windows, então o arquivo dele precisa ficar numa pasta em
/// que só um administrador escreve.
fn folder() -> Result<PathBuf> {
    // SAFETY: o texto devolvido é copiado e liberado aqui.
    unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None)?;
        let text = path.to_string();
        windows::Win32::System::Com::CoTaskMemFree(Some(path.0.cast()));
        Ok(PathBuf::from(text?).join("Coolhead"))
    }
}

fn manager() -> Result<Handle> {
    // SAFETY: chamada sem ponteiros nossos; o handle é novo.
    let handle =
        unsafe { OpenSCManagerW(None, None, SC_MANAGER_CONNECT | SC_MANAGER_CREATE_SERVICE) };
    Ok(Handle(handle.context("precisa de administrador")?))
}

fn installed(manager: &Handle) -> Result<Option<Handle>> {
    // SAFETY: o gerenciador está aberto e o nome é fixo.
    match unsafe { OpenServiceW(manager.0, NAME, SERVICE_ALL_ACCESS) } {
        Ok(handle) => Ok(Some(Handle(handle))),
        Err(error) if error.code() == ERROR_SERVICE_DOES_NOT_EXIST.to_hresult() => Ok(None),
        Err(error) => Err(error).context("abrir o serviço"),
    }
}

fn wait_for(service: &Handle, wanted: SERVICE_STATUS_CURRENT_STATE) -> Result<()> {
    for _ in 0..50 {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: o serviço está aberto e `status` vive durante a chamada.
        unsafe { QueryServiceStatus(service.0, &mut status)? };
        if status.dwCurrentState == wanted {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    bail!("o serviço não respondeu a tempo")
}

fn stop(service: &Handle) -> Result<()> {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: idem. O erro aqui é o caso comum de já estar parado; `wait_for` confere.
    let _ = unsafe { ControlService(service.0, SERVICE_CONTROL_STOP, &mut status) };
    wait_for(service, SERVICE_STOPPED)
}

fn driver_version() -> Option<[u32; 3]> {
    let mut text = [0u16; 32];
    let mut bytes = size_of_val(&text) as u32;
    // SAFETY: o Windows escreve no máximo `bytes` em `text`, e os dois vivem durante a chamada.
    let result = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO"),
            w!("DisplayVersion"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    };
    if result.is_err() {
        return None;
    }
    let text = String::from_utf16_lossy(&text);
    parse_version(text.trim_end_matches('\0'))
}

fn parse_version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.').map(|part| part.parse().ok());
    Some([parts.next()??, parts.next()??, parts.next()??])
}

/// Põe uma cópia na pasta do serviço, com outro nome, e confere depois de copiar: ali só um
/// administrador escreve, então ninguém troca o arquivo entre a conferência e o uso.
fn stage(source: &Path, target: &Path, hash: Option<&str>) -> Result<PathBuf> {
    let copy = target.with_extension("novo");
    let copied = std::fs::copy(source, &copy)
        .and_then(|_| match hash {
            Some(hash) => has_hash(File::open(&copy)?, hash),
            None => Ok(true),
        })
        .with_context(|| format!("copiar {}", source.display()));
    if !matches!(copied, Ok(true)) {
        let _ = std::fs::remove_file(&copy);
        copied?;
        bail!("arquivo diferente do esperado: {}", source.display());
    }
    Ok(copy)
}

/// O Windows solta um arquivo um pouco depois de o programa fechar.
fn insist(mut act: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 0..10 {
        if act().is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    act()
}

/// Instala o PawnIO se faltar ou se for mais antigo que o nosso. Outros programas também usam.
/// Ele só serve aos processadores que o Coolhead sabe ler.
fn install_driver(source: &Path, folder: &Path) -> Result<()> {
    let setup = source.join(DRIVER_SETUP);
    if !is_supported_cpu()
        || driver_version().is_some_and(|version| version >= DRIVER_VERSION)
        // Sem o instalador por perto, o serviço liga e o app avisa que falta o driver.
        || !setup.is_file()
    {
        return Ok(());
    }
    let copy = stage(&setup, &folder.join(DRIVER_SETUP), Some(DRIVER_HASH))?;
    // O instalador só abre com o nome de programa.
    let program = folder.join(DRIVER_SETUP);
    std::fs::rename(&copy, &program)?;
    let status = Command::new(&program)
        .args(["-install", "-silent"])
        .status();
    let _ = insist(|| std::fs::remove_file(&program));
    // 3010: instalado, mas pede para reiniciar o PC.
    match status?.code() {
        Some(0 | 3010) => Ok(()),
        code => bail!("o PawnIO não instalou (código {code:?})"),
    }
}

/// Também serve para atualizar. O serviço antigo só para com os arquivos novos já conferidos, e
/// volta a rodar se algo falhar daí em diante.
fn install() -> Result<()> {
    let manager = manager()?;
    let program = std::env::current_exe()?;
    let source = program.parent().context("pasta do programa")?;
    let folder = folder()?;
    std::fs::create_dir_all(&folder)?;
    let mut staged = Vec::new();
    if source != folder {
        let meter = folder.join(PRESENTMON);
        let from = source.join("presentmon").join(PRESENTMON);
        staged.push((stage(&from, &meter, Some(PRESENTMON_HASH))?, meter));
        let service = folder.join(FILE);
        staged.push((stage(&program, &service, None)?, service));
        // O FPS e os discos não dependem do driver. O app mostra que ele falta.
        let _ = install_driver(source, &folder);
    }
    let existing = installed(&manager)?;
    let result = existing
        .as_ref()
        .map_or(Ok(()), stop)
        .and_then(|()| replace(&manager, existing.as_ref(), &staged, &folder.join(FILE)));
    if result.is_err() {
        for (copy, _) in &staged {
            let _ = std::fs::remove_file(copy);
        }
        if let Some(service) = &existing {
            // SAFETY: o serviço está aberto. Se ele também não voltar, vale o primeiro erro.
            let _ = unsafe { StartServiceW(service.0, None) };
        }
    }
    result
}

fn replace(
    manager: &Handle,
    existing: Option<&Handle>,
    staged: &[(PathBuf, PathBuf)],
    program: &Path,
) -> Result<()> {
    for (copy, target) in staged {
        insist(|| std::fs::rename(copy, target)).context("trocar o arquivo do serviço")?;
    }
    // A versão fica no comando: qualquer usuário consegue ler.
    let command = format!("\"{}\" servico {SERVICE_VERSION}", program.display());
    let command = HSTRING::from(command);
    let created;
    let service = match existing {
        Some(service) => service,
        None => {
            // SAFETY: o gerenciador está aberto e os textos vivem durante a chamada.
            created = Handle(unsafe {
                CreateServiceW(
                    manager.0,
                    NAME,
                    w!("Coolhead Sensores"),
                    SERVICE_ALL_ACCESS,
                    SERVICE_WIN32_OWN_PROCESS,
                    SERVICE_AUTO_START,
                    SERVICE_ERROR_NORMAL,
                    &command,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
            }?);
            &created
        }
    };
    describe(service)?;
    // SAFETY: o serviço está aberto.
    unsafe { StartServiceW(service.0, None)? };
    wait_for(service, SERVICE_RUNNING)?;
    // Por último: enquanto a troca não deu certo, o app continua oferecendo a atualização.
    // SAFETY: o serviço está aberto e o texto vive durante a chamada.
    unsafe {
        ChangeServiceConfigW(
            service.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            SERVICE_START_TYPE(SERVICE_NO_CHANGE),
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            &command,
            None,
            None,
            None,
            None,
            None,
            None,
        )
    }
    .context("gravar a versão do serviço")
}

/// O texto da lista de serviços do Windows, e voltar sozinho se cair.
fn describe(service: &Handle) -> Result<()> {
    let mut text = HSTRING::from(
        "Lê o processador, os discos e o FPS para o Coolhead. Só envia números e não recebe ordens.",
    )
    .to_vec();
    text.push(0);
    let description = SERVICE_DESCRIPTIONW {
        lpDescription: PWSTR(text.as_mut_ptr()),
    };
    let mut again = [SC_ACTION {
        Type: SC_ACTION_RESTART,
        Delay: 5_000,
    }; 3];
    let recovery = SERVICE_FAILURE_ACTIONSW {
        dwResetPeriod: 24 * 3_600,
        cActions: again.len() as u32,
        lpsaActions: again.as_mut_ptr(),
        ..Default::default()
    };
    // SAFETY: o serviço está aberto; as estruturas e o que elas apontam vivem durante as chamadas.
    unsafe {
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some((&raw const description).cast()),
        )?;
        ChangeServiceConfig2W(
            service.0,
            SERVICE_CONFIG_FAILURE_ACTIONS,
            Some((&raw const recovery).cast()),
        )?;
    }
    Ok(())
}

fn remove() -> Result<()> {
    let manager = manager()?;
    if let Some(service) = installed(&manager)? {
        stop(&service)?;
        // SAFETY: o serviço está aberto com acesso total.
        unsafe { DeleteService(service.0)? };
    }
    let folder = folder()?;
    let meter = folder.join(PRESENTMON);
    if meter.exists() && insist(|| std::fs::remove_file(&meter)).is_err() {
        delete_on_restart(&meter)?;
    }
    let file = folder.join(FILE);
    if std::fs::remove_file(&file).is_err() && file.exists() {
        // É este mesmo programa rodando: o Windows não deixa apagar, mas deixa trocar o nome.
        // Com outro nome, reinstalar antes de reiniciar o PC não perde o arquivo novo.
        let old = folder.join(format!("{}.old", std::process::id()));
        std::fs::rename(&file, &old)?;
        delete_on_restart(&old)?;
        delete_on_restart(&folder)?;
    }
    // Só apaga se estiver vazia.
    let _ = std::fs::remove_dir(folder);
    Ok(())
}

fn delete_on_restart(path: &Path) -> Result<()> {
    let path = HSTRING::from(path);
    // SAFETY: o texto vive durante a chamada.
    unsafe { MoveFileExW(&path, None, MOVEFILE_DELAY_UNTIL_REBOOT) }.context("apagar depois")
}

fn ask_to_remove() -> Result<()> {
    let file = HSTRING::from(std::env::current_exe()?.as_path());
    // SAFETY: os textos vivem durante a chamada.
    let result = unsafe { ShellExecuteW(None, w!("runas"), &file, w!("desligar"), None, SW_HIDE) };
    // Assim o Windows avisa que deu certo: um número maior que 32.
    if result.0 as usize > 32 {
        Ok(())
    } else {
        bail!("permissão recusada")
    }
}

static STATUS: OnceLock<usize> = OnceLock::new();
static STOP: OnceLock<Sender<()>> = OnceLock::new();

fn dispatch() -> Result<()> {
    let mut name: Vec<u16> = "CoolheadSensores\0".encode_utf16().collect();
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: PWSTR(name.as_mut_ptr()),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW::default(),
    ];
    // SAFETY: a tabela termina com uma linha vazia e vive até o serviço parar.
    unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) }.context("só o Windows inicia o serviço")
}

fn report(state: SERVICE_STATUS_CURRENT_STATE, code: u32) {
    let Some(handle) = STATUS.get() else {
        return;
    };
    let status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: if state == SERVICE_RUNNING {
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN
        } else {
            0
        },
        dwWin32ExitCode: code,
        dwWaitHint: if state == SERVICE_STOP_PENDING {
            10_000
        } else {
            0
        },
        ..Default::default()
    };
    // SAFETY: o handle veio do Windows e vale enquanto o processo existir.
    let _ = unsafe { SetServiceStatus(SERVICE_STATUS_HANDLE(*handle as *mut _), &status) };
}

unsafe extern "system" fn control(
    code: u32,
    _: u32,
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
) -> u32 {
    if code == SERVICE_CONTROL_STOP || code == SERVICE_CONTROL_SHUTDOWN {
        report(SERVICE_STOP_PENDING, NO_ERROR.0);
        if let Some(stop) = STOP.get() {
            let _ = stop.send(());
        }
    }
    NO_ERROR.0
}

unsafe extern "system" fn service_main(_: u32, _: *mut PWSTR) {
    // SAFETY: `control` tem a assinatura pedida e existe durante todo o processo.
    let Ok(handle) = (unsafe { RegisterServiceCtrlHandlerExW(NAME, Some(control), None) }) else {
        return;
    };
    let _ = STATUS.set(handle.0 as usize);
    let (stop, stopped) = channel();
    let _ = STOP.set(stop);
    let serving = std::env::current_exe().and_then(|program| {
        let folder = program.parent().unwrap_or(Path::new("")).to_path_buf();
        Serving::start(&folder)
    });
    match serving {
        Ok(serving) => {
            report(SERVICE_RUNNING, NO_ERROR.0);
            let _ = stopped.recv();
            serving.close();
            report(SERVICE_STOPPED, NO_ERROR.0);
        }
        Err(_) => report(SERVICE_STOPPED, 1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_driver_versions() {
        assert_eq!(parse_version("2.2.0.0"), Some([2, 2, 0]));
        assert!(parse_version("2.10.0").unwrap() > DRIVER_VERSION);
        assert!(parse_version("2.1.9").unwrap() < DRIVER_VERSION);
        assert_eq!(parse_version("2.x"), None);
    }

    #[test]
    fn known_files_are_the_ones_in_the_package() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/presentmon");
        let meter = folder.join(PRESENTMON);
        assert!(has_hash(File::open(&meter).unwrap(), PRESENTMON_HASH).unwrap());

        let target = std::env::temp_dir().join("coolhead-teste-copia.exe");
        let copy = stage(&meter, &target, Some(PRESENTMON_HASH)).unwrap();
        std::fs::remove_file(copy).unwrap();
        // Um arquivo trocado não fica nem como cópia.
        assert!(stage(&meter, &target, Some(DRIVER_HASH)).is_err());
        assert!(!target.with_extension("novo").exists());
    }
}
