//! Ponto de restauração do Windows, criado e conferido. Precisa de administrador.
//! <https://learn.microsoft.com/windows/win32/sr/createrestorepoint-systemrestore>

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows_registry::{Key, LOCAL_MACHINE};
use wmi::WMIConnection;

use crate::Answer;

const NAMESPACE: &str = r"root\default";
const KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
/// Minutos entre um ponto e outro. Sem ele, o Windows pula o pedido se já houver um do mesmo dia.
const FREQUENCY: &str = "SystemRestorePointCreationFrequency";
const NAME: &str = "Coolhead, antes dos ajustes";
/// O ponto entra na lista um pouco depois de o Windows dizer que criou.
const APPEARS_IN: Duration = Duration::from_secs(60);

#[allow(non_snake_case)]
#[derive(Deserialize)]
struct SystemRestore {
    SequenceNumber: u32,
    Description: String,
}

#[allow(non_snake_case)]
#[derive(Serialize)]
struct CreateInput {
    Description: String,
    RestorePointType: i32,
    EventType: i32,
}

#[allow(non_snake_case)]
#[derive(Serialize)]
struct EnableInput {
    Drive: String,
}

#[allow(non_snake_case)]
#[derive(Deserialize)]
struct Output {
    ReturnValue: u32,
}

/// Põe a espera em zero enquanto existir e depois devolve como estava.
struct NoWait(Key, Option<u32>);

impl NoWait {
    fn start() -> windows_registry::Result<Self> {
        let key = LOCAL_MACHINE.options().read().write().open(KEY)?;
        let before = key.get_u32(FREQUENCY).ok();
        key.set_u32(FREQUENCY, 0)?;
        Ok(Self(key, before))
    }
}

impl Drop for NoWait {
    fn drop(&mut self) {
        let _ = match self.1 {
            Some(value) => self.0.set_u32(FREQUENCY, value),
            None => self.0.remove_value(FREQUENCY),
        };
    }
}

fn protection_on() -> bool {
    LOCAL_MACHINE
        .open(KEY)
        .and_then(|key| key.get_u32("RPSessionInterval"))
        .is_ok_and(|value| value != 0)
}

fn points(wmi: &WMIConnection) -> Option<Vec<SystemRestore>> {
    wmi.raw_query("SELECT SequenceNumber, Description FROM SystemRestore")
        .ok()
}

/// Só devolve [`Answer::Done`] depois de ver o ponto novo na lista do Windows.
pub fn create(turn_on_protection: bool) -> Answer {
    let Ok(wmi) = WMIConnection::with_namespace_path(NAMESPACE) else {
        return Answer::NoRestore;
    };
    let Some(before) = points(&wmi) else {
        return Answer::NoRestore;
    };
    if !protection_on() {
        if !turn_on_protection {
            return Answer::ProtectionOff;
        }
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + r"\";
        let enabled =
            wmi.exec_class_method::<SystemRestore, Output>("Enable", EnableInput { Drive: drive });
        if !enabled.is_ok_and(|out| out.ReturnValue == 0) || !protection_on() {
            return Answer::ProtectionOff;
        }
    }
    let Ok(_no_wait) = NoWait::start() else {
        return Answer::NoPoint;
    };
    // Tipo 12: mudança de configuração. 100 começa a mudança e 101 termina.
    for event in [100, 101] {
        let input = CreateInput {
            Description: NAME.into(),
            RestorePointType: 12,
            EventType: event,
        };
        let created = wmi.exec_class_method::<SystemRestore, Output>("CreateRestorePoint", input);
        if !created.is_ok_and(|out| out.ReturnValue == 0) {
            return Answer::NoPoint;
        }
    }
    let last = before.iter().map(|point| point.SequenceNumber).max();
    let start = Instant::now();
    while start.elapsed() < APPEARS_IN {
        let is_new =
            |point: &SystemRestore| Some(point.SequenceNumber) > last && point.Description == NAME;
        if points(&wmi).is_some_and(|list| list.iter().any(is_new)) {
            return Answer::Done;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Answer::NoPoint
}
