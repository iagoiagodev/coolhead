//! Ajustes do próprio usuário. Não precisam de administrador.

use std::ffi::c_void;
use std::sync::Mutex;

use anyhow::{Result, bail};
use windows::Media::Capture::{AppCaptureManager, AppCaptureSettings, IAppCaptureManagerStatics};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_GETMOUSE, SPI_SETCLIENTAREAANIMATION, SPI_SETMOUSE,
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_ACTION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{AgileReference, Interface, Type, factory};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

use crate::{Tweak, Value};

const GAME_BAR: &str = r"Software\Microsoft\GameBar";
const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const TASKBAR: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings";
/// O Windows guarda aqui as opções padrão de vídeo, como `Nome=1;Outro=0;`.
const DIRECTX: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const DIRECTX_VALUE: &str = "DirectXUserGlobalSettings";
const WINDOWED: &str = "SwapEffectUpgradeEnable";
pub(crate) const FIRST_WINDOWS_11: u32 = 22000;
const WINDOWS_11_22H2: u32 = 22621;
const WINDOWS_11_23H2: u32 = 22631;

/// A ligação com o serviço do Windows que cuida das gravações. Fica guardada:
/// soltar a cada leitura faz o serviço desligar e ligar sem parar, e ele trava.
static CAPTURE: Mutex<Option<AgileReference<IAppCaptureManagerStatics>>> = Mutex::new(None);

/// O serviço se encerra sozinho depois de uns 5 minutos, e a ligação guardada
/// (a de `AppCaptureManager::` também) passa a falhar para sempre. Aí liga de novo.
fn with_capture<T>(
    work: impl Fn(&IAppCaptureManagerStatics) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    let mut kept = CAPTURE.lock().unwrap_or_else(|error| error.into_inner());
    if let Some(Ok(done)) = kept.as_ref().map(|kept| work(&kept.resolve()?)) {
        return Ok(done);
    }
    *kept = None;
    let manager = factory::<AppCaptureManager, IAppCaptureManagerStatics>()?;
    let done = work(&manager)?;
    *kept = Some(AgileReference::new(&manager)?);
    Ok(done)
}

fn capture_settings(
    manager: &IAppCaptureManagerStatics,
) -> windows::core::Result<AppCaptureSettings> {
    let mut settings = std::ptr::null_mut();
    // SAFETY: `manager` está vivo durante a chamada, e o Windows só devolve
    // sucesso com um objeto que passa a ser nosso.
    unsafe {
        (Interface::vtable(manager).GetCurrentSettings)(Interface::as_raw(manager), &mut settings)
            .and_then(|| Type::from_abi(settings))
    }
}

fn set_recording(manager: &IAppCaptureManagerStatics, on: bool) -> windows::core::Result<()> {
    let settings = capture_settings(manager)?;
    settings.SetIsHistoricalCaptureEnabled(on)?;
    // SAFETY: os dois objetos estão vivos durante a chamada.
    unsafe {
        (Interface::vtable(manager).ApplySettings)(
            Interface::as_raw(manager),
            Interface::as_raw(&settings),
        )
    }
    .ok()
}

/// Os que são um 0 ou 1 no registro: pasta, nome e o primeiro Windows que tem.
///
/// - <https://learn.microsoft.com/windows/apps/develop/settings/settings-windows-11>
/// - <https://learn.microsoft.com/openspecs/windows_protocols/ms-gppref/3c837e92-016e-4148-86e5-b4f0381a757f>
/// - <https://github.com/microsoft/WindowsDeveloperConfig>, para finalizar tarefa
fn switch(tweak: Tweak) -> Option<(&'static str, &'static str, u32)> {
    Some(match tweak {
        Tweak::GameMode => (GAME_BAR, "AutoGameModeEnabled", 0),
        Tweak::StartRecommendations => (EXPLORER, "Start_IrisRecommendations", WINDOWS_11_22H2),
        Tweak::HiddenExtensions => (EXPLORER, "HideFileExt", 0),
        Tweak::TaskbarEndTask => (TASKBAR, "TaskbarEndTask", WINDOWS_11_23H2),
        _ => return None,
    })
}

/// `None` quando o ajuste não existe neste PC.
pub fn read(tweak: Tweak) -> Result<Option<Value>> {
    if let Some((path, name, first_build)) = switch(tweak) {
        if windows_build() < first_build {
            return Ok(None);
        }
        return read_switch(path, name).map(Some);
    }
    Ok(match tweak {
        // Edição do Windows sem gravação de jogos: a chamada nem existe.
        Tweak::BackgroundRecording => {
            with_capture(|manager| capture_settings(manager)?.IsHistoricalCaptureEnabled())
                .ok()
                .map(|on| Value::Number(on.into()))
        }
        Tweak::MouseAcceleration => {
            let mut mouse = [0; 3];
            mouse_info(SPI_GETMOUSE, &mut mouse, Default::default())?;
            Some(Value::Mouse(mouse))
        }
        Tweak::WindowedGames if windows_build() < FIRST_WINDOWS_11 => None,
        Tweak::WindowedGames => Some(match token(&read_directx()?.unwrap_or_default()) {
            Some(value) => Value::Number(value),
            None => Value::Missing,
        }),
        Tweak::Animations => {
            let mut on = 0;
            let slot = (&raw mut on).cast::<c_void>();
            system_parameter(SPI_GETCLIENTAREAANIMATION, slot, Default::default())?;
            Some(Value::Number((on != 0).into()))
        }
        _ => bail!("não é ajuste do usuário"),
    })
}

pub fn write(tweak: Tweak, value: Value) -> Result<()> {
    if let Some((path, name, _)) = switch(tweak) {
        match value {
            Value::Number(on @ 0..=1) => CURRENT_USER.create(path)?.set_u32(name, on)?,
            Value::Missing if read_switch(path, name)? == Value::Missing => {}
            Value::Missing => CURRENT_USER.create(path)?.remove_value(name)?,
            _ => bail!("valor fora da lista"),
        }
        if tweak == Tweak::HiddenExtensions {
            // SAFETY: sem ponteiros. Pede às pastas abertas para se redesenharem.
            unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
        }
        return Ok(());
    }
    match (tweak, value) {
        (Tweak::BackgroundRecording, Value::Number(on @ 0..=1)) => {
            with_capture(|manager| set_recording(manager, on == 1))?;
        }
        (Tweak::MouseAcceleration, Value::Mouse(mut mouse)) => {
            mouse_info(
                SPI_SETMOUSE,
                &mut mouse,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )?;
        }
        // Aqui o Windows recebe o valor no lugar do ponteiro.
        (Tweak::Animations, Value::Number(on @ 0..=1)) => system_parameter(
            SPI_SETCLIENTAREAANIMATION,
            std::ptr::without_provenance_mut(on as usize),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )?,
        (Tweak::WindowedGames, Value::Number(on @ 0..=1)) => write_directx(Some(on))?,
        (Tweak::WindowedGames, Value::Missing) => write_directx(None)?,
        _ => bail!("valor fora da lista"),
    }
    Ok(())
}

/// Não existir é um valor; qualquer outra falha é erro.
pub(crate) fn existing<T>(result: windows_registry::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code().0 == ERROR_FILE_NOT_FOUND.to_hresult().0 => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn read_from<T>(
    path: &str,
    get: impl FnOnce(&Key) -> windows_registry::Result<T>,
) -> Result<Option<T>> {
    match existing(CURRENT_USER.open(path))? {
        Some(key) => existing(get(&key)),
        None => Ok(None),
    }
}

fn read_switch(path: &str, name: &str) -> Result<Value> {
    Ok(read_from(path, |key| key.get_u32(name))?.map_or(Value::Missing, Value::Number))
}

fn read_directx() -> Result<Option<String>> {
    read_from(DIRECTX, |key| key.get_string(DIRECTX_VALUE))
}

/// Troca só a nossa parte do texto e apaga o valor se não sobrar nada nele.
fn write_directx(on: Option<u32>) -> Result<()> {
    let before = read_directx()?;
    let after = with_token(before.as_deref().unwrap_or_default(), on);
    if !after.is_empty() {
        CURRENT_USER
            .create(DIRECTX)?
            .set_string(DIRECTX_VALUE, after)?;
    } else if before.is_some() {
        CURRENT_USER.create(DIRECTX)?.remove_value(DIRECTX_VALUE)?;
    }
    Ok(())
}

fn token(text: &str) -> Option<u32> {
    text.split(';')
        .filter_map(|part| part.split_once('='))
        .find(|(name, _)| *name == WINDOWED)
        .and_then(|(_, value)| value.parse().ok())
}

fn with_token(text: &str, on: Option<u32>) -> String {
    let ours = on.map(|on| format!("{WINDOWED}={on}"));
    let name = |part: &str| part.split('=').next() == Some(WINDOWED);
    let mut parts: Vec<&str> = text.split(';').filter(|part| !part.is_empty()).collect();
    match (parts.iter().position(|part| name(part)), &ours) {
        (Some(at), Some(ours)) => parts[at] = ours,
        (None, Some(ours)) => parts.push(ours),
        (_, None) => parts.retain(|part| !name(part)),
    }
    parts.iter().map(|part| format!("{part};")).collect()
}

fn mouse_info(
    action: SYSTEM_PARAMETERS_INFO_ACTION,
    mouse: &mut [i32; 3],
    flags: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
) -> Result<()> {
    system_parameter(action, mouse.as_mut_ptr().cast(), flags)
}

/// <https://learn.microsoft.com/windows/win32/api/winuser/nf-winuser-systemparametersinfow>
fn system_parameter(
    action: SYSTEM_PARAMETERS_INFO_ACTION,
    value: *mut c_void,
    flags: SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
) -> Result<()> {
    // SAFETY: cada ação recebe daqui de dentro o tipo que pede, vivo durante a chamada.
    unsafe { SystemParametersInfoW(action, 0, Some(value), flags)? };
    Ok(())
}

pub(crate) fn windows_build() -> u32 {
    LOCAL_MACHINE
        .open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion")
        .and_then(|key| key.get_string("CurrentBuildNumber"))
        .ok()
        .and_then(|build| build.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_directx_options_stay() {
        let others = "VRROptimizeEnable=1;AutoHDREnable=0;";
        let on = with_token(others, Some(1));
        assert_eq!(on, format!("{others}SwapEffectUpgradeEnable=1;"));
        assert_eq!(token(&on), Some(1));
        assert_eq!(with_token(&on, None), others);
        assert_eq!(
            with_token("SwapEffectUpgradeEnable=0;A=2;", Some(1)),
            "SwapEffectUpgradeEnable=1;A=2;"
        );
        assert_eq!(with_token("SwapEffectUpgradeEnable=1;", None), "");
        assert_eq!(token("Outro=1"), None);
    }

    #[test]
    fn values_outside_the_list_are_refused() {
        for (tweak, value) in [
            (Tweak::GameMode, Value::Number(2)),
            (Tweak::MouseAcceleration, Value::Number(0)),
            (Tweak::BackgroundRecording, Value::Missing),
            (Tweak::PowerLimit, Value::Number(100_000)),
            (Tweak::PreferIpv4, Value::Number(0x20)),
            (Tweak::Animations, Value::Missing),
            (Tweak::HiddenExtensions, Value::Number(2)),
        ] {
            assert!(write(tweak, value).is_err());
        }
    }

    /// Só lê.
    #[test]
    fn reads_this_pc() {
        for tweak in Tweak::ALL.into_iter().filter(|tweak| !tweak.needs_admin()) {
            println!("{tweak:?}: {:?}", read(tweak).unwrap());
        }
    }

    /// Só lê. Demora 6 minutos: o Windows encerra a parte das gravações aos 5.
    #[test]
    #[ignore = "demora 6 minutos"]
    fn recording_still_answers_after_windows_closes_its_side() {
        let before = read(Tweak::BackgroundRecording).unwrap();
        assert!(before.is_some(), "este Windows não grava jogos");
        std::thread::sleep(std::time::Duration::from_secs(360));
        assert_eq!(read(Tweak::BackgroundRecording).unwrap(), before);
    }
}
