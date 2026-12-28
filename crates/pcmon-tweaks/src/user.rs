//! Ajustes do próprio usuário. Não precisam de administrador.

use std::ffi::c_void;

use anyhow::{Result, bail};
use windows::Media::Capture::AppCaptureManager;
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETMOUSE, SPI_SETMOUSE, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_ACTION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

use crate::{Tweak, Value};

/// <https://learn.microsoft.com/windows/apps/develop/settings/settings-windows-11>
const GAME_BAR: &str = r"Software\Microsoft\GameBar";
const GAME_MODE: &str = "AutoGameModeEnabled";
/// O Windows guarda aqui as opções padrão de vídeo, como `Nome=1;Outro=0;`.
const DIRECTX: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
const DIRECTX_VALUE: &str = "DirectXUserGlobalSettings";
const WINDOWED: &str = "SwapEffectUpgradeEnable";
const FIRST_WINDOWS_11: u32 = 22000;

/// `None` quando o ajuste não existe neste PC.
pub fn read(tweak: Tweak) -> Result<Option<Value>> {
    Ok(match tweak {
        Tweak::GameMode => Some(read_game_mode()?),
        // Edição do Windows sem gravação de jogos: a chamada nem existe.
        Tweak::BackgroundRecording => AppCaptureManager::GetCurrentSettings()
            .and_then(|settings| settings.IsHistoricalCaptureEnabled())
            .ok()
            .map(|on| Value::Number(on.into())),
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
        Tweak::PowerLimit | Tweak::ClockCeiling => bail!("não é ajuste do usuário"),
    })
}

pub fn write(tweak: Tweak, value: Value) -> Result<()> {
    match (tweak, value) {
        (Tweak::GameMode, Value::Number(on @ 0..=1)) => {
            CURRENT_USER.create(GAME_BAR)?.set_u32(GAME_MODE, on)?;
        }
        (Tweak::GameMode, Value::Missing) => {
            if read_game_mode()? != Value::Missing {
                CURRENT_USER.create(GAME_BAR)?.remove_value(GAME_MODE)?;
            }
        }
        (Tweak::BackgroundRecording, Value::Number(on @ 0..=1)) => {
            let settings = AppCaptureManager::GetCurrentSettings()?;
            settings.SetIsHistoricalCaptureEnabled(on == 1)?;
            AppCaptureManager::ApplySettings(&settings)?;
        }
        (Tweak::MouseAcceleration, Value::Mouse(mut mouse)) => {
            mouse_info(
                SPI_SETMOUSE,
                &mut mouse,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )?;
        }
        (Tweak::WindowedGames, Value::Number(on @ 0..=1)) => write_directx(Some(on))?,
        (Tweak::WindowedGames, Value::Missing) => write_directx(None)?,
        _ => bail!("valor fora da lista"),
    }
    Ok(())
}

/// Não existir é um valor; qualquer outra falha é erro.
fn existing<T>(result: windows_registry::Result<T>) -> Result<Option<T>> {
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

fn read_game_mode() -> Result<Value> {
    Ok(read_from(GAME_BAR, |key| key.get_u32(GAME_MODE))?.map_or(Value::Missing, Value::Number))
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
    // SAFETY: as duas ações usam três inteiros, que vivem durante a chamada.
    unsafe { SystemParametersInfoW(action, 0, Some(mouse.as_mut_ptr().cast::<c_void>()), flags)? };
    Ok(())
}

fn windows_build() -> u32 {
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
        ] {
            assert!(write(tweak, value).is_err());
        }
    }

    /// Só lê.
    #[test]
    fn reads_this_pc() {
        for tweak in Tweak::ALL.into_iter().filter(|tweak| !tweak.is_card()) {
            println!("{tweak:?}: {:?}", read(tweak).unwrap());
        }
    }
}
