//! Preferir o endereço IPv4. É do PC inteiro, então só o `coolhead-ajustes` escreve.
//!
//! <https://learn.microsoft.com/troubleshoot/windows-server/networking/configure-ipv6-in-windows>

use anyhow::{Result, ensure};
use windows_registry::LOCAL_MACHINE;

use crate::Value;
use crate::user::existing;

const PARAMETERS: &str = r"SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters";
const COMPONENTS: &str = "DisabledComponents";
/// Vale depois de reiniciar. O IPv6 continua ligado.
const PREFER_IPV4: u32 = 0x20;

pub fn read() -> Result<Value> {
    let key = LOCAL_MACHINE.open(PARAMETERS)?;
    Ok(existing(key.get_u32(COMPONENTS))?.map_or(Value::Missing, Value::Number))
}

/// O valor com a preferência ligada, sem mexer nas outras opções que já estavam lá.
pub(crate) fn preferring(before: Value) -> Value {
    match before {
        Value::Number(before) => Value::Number(before | PREFER_IPV4),
        _ => Value::Number(PREFER_IPV4),
    }
}

/// O que pode ter existido antes de o Coolhead ligar a preferência.
pub(crate) fn could_be_before(value: Value) -> bool {
    match value {
        Value::Missing => true,
        Value::Number(value) => value & PREFER_IPV4 == 0,
        Value::Mouse(_) => false,
    }
}

pub fn prefer_ipv4() -> Result<()> {
    write(preferring(read()?))
}

pub fn undo(before: Value) -> Result<()> {
    ensure!(could_be_before(before), "valor fora da lista");
    write(before)
}

fn write(value: Value) -> Result<()> {
    let key = LOCAL_MACHINE.options().read().write().open(PARAMETERS)?;
    match value {
        Value::Number(value) => key.set_u32(COMPONENTS, value)?,
        _ => {
            if existing(key.get_u32(COMPONENTS))?.is_some() {
                key.remove_value(COMPONENTS)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_network_options_stay() {
        assert_eq!(preferring(Value::Missing), Value::Number(0x20));
        assert_eq!(preferring(Value::Number(0x01)), Value::Number(0x21));
        assert_eq!(preferring(Value::Number(0x20)), Value::Number(0x20));
        assert!(undo(Value::Number(0x21)).is_err());
        assert!(undo(Value::Mouse([0; 3])).is_err());
    }
}
