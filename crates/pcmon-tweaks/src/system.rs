//! Ajustes que valem para o PC inteiro: só o `coolhead-ajustes` escreve.
//!
//! Fora o IPv4, são políticas do Windows. Enquanto uma vale, o Windows trava a opção igual nas
//! Configurações e diz que ela é gerenciada pela organização.
//!
//! - <https://learn.microsoft.com/troubleshoot/windows-server/networking/configure-ipv6-in-windows>
//! - <https://learn.microsoft.com/windows/client-management/mdm/policy-csp-deliveryoptimization#dodownloadmode>
//! - <https://learn.microsoft.com/windows/client-management/mdm/policy-csp-system#allowtelemetry>
//! - <https://learn.microsoft.com/windows/client-management/mdm/policy-csp-privacy#publishuseractivities>
//! - <https://learn.microsoft.com/windows/client-management/mdm/policy-csp-system#allowlocation>
//! - <https://learn.microsoft.com/windows/client-management/mdm/policy-csp-privacy#disableadvertisingid>
//! - <https://learn.microsoft.com/windows/client-management/mdm/policy-csp-newsandinterests>

use anyhow::{Context, Result, ensure};
use windows_registry::LOCAL_MACHINE;

use crate::user::{FIRST_WINDOWS_11, existing, windows_build};
use crate::{Tweak, Value};

/// Vale depois de reiniciar. O IPv6 continua ligado.
const PREFER_IPV4: u32 = 0x20;

/// A pasta e o nome no registro.
fn place(tweak: Tweak) -> Option<(&'static str, &'static str)> {
    Some(match tweak {
        Tweak::PreferIpv4 => (
            r"SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters",
            "DisabledComponents",
        ),
        Tweak::UpdateSharing => (
            r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization",
            "DODownloadMode",
        ),
        Tweak::OptionalDiagnostics => (
            r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
            "AllowTelemetry",
        ),
        Tweak::ActivityHistory => (
            r"SOFTWARE\Policies\Microsoft\Windows\System",
            "PublishUserActivities",
        ),
        Tweak::Location => (
            r"SOFTWARE\Policies\Microsoft\Windows\LocationAndSensors",
            "DisableLocation",
        ),
        Tweak::AdvertisingId => (
            r"SOFTWARE\Policies\Microsoft\Windows\AdvertisingInfo",
            "DisabledByGroupPolicy",
        ),
        Tweak::Widgets => (r"SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests"),
        _ => return None,
    })
}

/// O valor que liga o ajuste. Quem já está assim, ou mais fechado, fica como está.
pub(crate) fn target(tweak: Tweak, before: Value) -> Option<Value> {
    let before = match before {
        Value::Number(before) => Some(before),
        _ => None,
    };
    Some(Value::Number(match (tweak, before) {
        // Sem mexer nas outras opções de rede que já estavam lá.
        (Tweak::PreferIpv4, before) => before.unwrap_or(0) | PREFER_IPV4,
        // 0: só dos servidores da Microsoft. 99 também não usa outros PCs.
        (Tweak::UpdateSharing, Some(99)) => 99,
        // 1: só o obrigatório. 0 existe nas edições de empresa e envia menos ainda.
        (Tweak::OptionalDiagnostics, Some(0)) => 0,
        (Tweak::UpdateSharing | Tweak::ActivityHistory | Tweak::Widgets, _) => 0,
        (Tweak::OptionalDiagnostics | Tweak::Location | Tweak::AdvertisingId, _) => 1,
        _ => return None,
    }))
}

/// O que pode ter existido antes de o Coolhead ligar o ajuste.
pub(crate) fn could_be_before(tweak: Tweak, value: Value) -> bool {
    !matches!(value, Value::Mouse(_)) && target(tweak, value).is_some_and(|after| after != value)
}

/// `None` quando o ajuste não existe neste Windows.
pub fn read(tweak: Tweak) -> Result<Option<Value>> {
    let (path, name) = place(tweak).context("não é ajuste do PC inteiro")?;
    if tweak == Tweak::Widgets && windows_build() < FIRST_WINDOWS_11 {
        return Ok(None);
    }
    let number = match existing(LOCAL_MACHINE.open(path))? {
        Some(key) => existing(key.get_u32(name))?,
        None => None,
    };
    Ok(Some(number.map_or(Value::Missing, Value::Number)))
}

pub fn apply(tweak: Tweak) -> Result<()> {
    let before = read(tweak)?.context("este ajuste não existe neste PC")?;
    write(tweak, target(tweak, before).context("valor fora da lista")?)
}

pub fn undo(tweak: Tweak, before: Value) -> Result<()> {
    ensure!(could_be_before(tweak, before), "valor fora da lista");
    write(tweak, before)
}

fn write(tweak: Tweak, value: Value) -> Result<()> {
    let (path, name) = place(tweak).context("não é ajuste do PC inteiro")?;
    let key = LOCAL_MACHINE.create(path)?;
    match value {
        Value::Number(value) => key.set_u32(name, value)?,
        _ if existing(key.get_u32(name))?.is_some() => key.remove_value(name)?,
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_already_closed_stays() {
        let after = |tweak, before| target(tweak, Value::Number(before)).unwrap();
        assert_eq!(after(Tweak::PreferIpv4, 0x01), Value::Number(0x21));
        assert_eq!(after(Tweak::PreferIpv4, 0x20), Value::Number(0x20));
        assert_eq!(after(Tweak::UpdateSharing, 3), Value::Number(0));
        assert_eq!(after(Tweak::UpdateSharing, 99), Value::Number(99));
        assert_eq!(after(Tweak::OptionalDiagnostics, 3), Value::Number(1));
        assert_eq!(after(Tweak::OptionalDiagnostics, 0), Value::Number(0));
        assert!(undo(Tweak::PreferIpv4, Value::Number(0x21)).is_err());
        assert!(undo(Tweak::Widgets, Value::Number(0)).is_err());
        assert!(undo(Tweak::Location, Value::Mouse([0; 3])).is_err());
        assert!(undo(Tweak::GameMode, Value::Missing).is_err());
    }

    #[test]
    fn every_machine_tweak_has_a_place_and_a_target() {
        for tweak in Tweak::ALL {
            let machine = tweak.needs_admin() && !tweak.is_card();
            assert_eq!(place(tweak).is_some(), machine);
            assert_eq!(target(tweak, Value::Missing).is_some(), machine);
            // Só lê.
            assert_eq!(read(tweak).is_ok(), machine, "{tweak:?}");
        }
    }
}
