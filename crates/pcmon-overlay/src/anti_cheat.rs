//! Jogos em que o painel de dentro não entra. Na dúvida, recusa: o custo do erro é a conta da pessoa.

use std::path::Path;

use windows::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatus, SC_MANAGER_CONNECT,
    SERVICE_QUERY_STATUS, SERVICE_STATUS, SERVICE_STOPPED,
};
use windows::core::HSTRING;

/// O driver continua ativo mesmo com o programa do anti-cheat fechado.
const SERVICES: &[&str] = &[
    "vgk",
    "vgc",
    "BEDaisy",
    "BEService",
    "EasyAntiCheat",
    "EasyAntiCheat_EOS",
    "FACEIT",
    "FACEITService",
    "xhunter1",
    "xhunter2",
];

/// Trechos de nomes de arquivos, pastas, módulos e processos de anti-cheats.
const TRACES: &[&str] = &[
    "easyanticheat",
    "battleye",
    "faceit",
    "vanguard",
    "equ8",
    "punkbuster",
    "pnkbstr",
    "gameguard",
    "xigncode",
    "ricochet",
    "nprotect",
    "anticheat",
    "anti-cheat",
];

/// Curtos demais para procurar no meio do nome: "WindscribeService" contém "beservice".
const TRACE_STARTS: &[&str] = &["beservice", "beclient", "vgc.exe", "vgtray"];

/// Jogos on-line cuja proteção não deixa um arquivo com nome conhecido na pasta.
const GAMES: &[&str] = &[
    "cs2.exe",
    "csgo.exe",
    "dota2.exe",
    "tf_win64.exe",
    "cod.exe",
    "overwatch.exe",
    "robloxplayerbeta.exe",
    "leagueclient.exe",
    "league of legends.exe",
    "valorant-win64-shipping.exe",
];

/// Jogos on-line sem anti-cheat conhecido, mas com regras que proíbem programas mexendo no
/// cliente. Neles o overlay só fica por cima da janela, sem entrar no jogo.
const ONLY_ABOVE: &[&str] = &["pxgme.exe", "pxgme32.exe"];

pub fn is_only_above(exe: &Path) -> bool {
    exe.file_name().is_some_and(|name| {
        ONLY_ABOVE
            .iter()
            .any(|game| name.eq_ignore_ascii_case(game))
    })
}

pub fn is_trace(name: &str) -> bool {
    let name = name.to_lowercase();
    TRACES.iter().any(|trace| name.contains(trace))
        || TRACE_STARTS.iter().any(|start| name.starts_with(start))
}

pub fn active_service() -> windows::core::Result<Option<&'static str>> {
    for name in SERVICES {
        if is_active(name)? {
            return Ok(Some(name));
        }
    }
    Ok(None)
}

fn is_active(service: &str) -> windows::core::Result<bool> {
    // SAFETY: os handles são abertos e fechados aqui; o nome e `status` vivem durante as chamadas.
    unsafe {
        let manager = OpenSCManagerW(None, None, SC_MANAGER_CONNECT)?;
        // Não abrir é o caso comum: o serviço não existe neste PC.
        let active = OpenServiceW(manager, &HSTRING::from(service), SERVICE_QUERY_STATUS)
            .is_ok_and(|handle| {
                let mut status = SERVICE_STATUS::default();
                let read = QueryServiceStatus(handle, &mut status);
                let _ = CloseServiceHandle(handle);
                // Existe mas não respondeu: na dúvida, conta como ativo.
                read.is_err() || status.dwCurrentState != SERVICE_STOPPED
            });
        let _ = CloseServiceHandle(manager);
        Ok(active)
    }
}

/// Pastas de todos os programas: um anti-cheat instalado ali não diz nada sobre os vizinhos.
fn is_shared(folder: &Path) -> bool {
    const SHARED: [&str; 5] = [
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramW6432",
        "LOCALAPPDATA",
        "APPDATA",
    ];
    folder.parent().is_none()
        || SHARED
            .iter()
            .filter_map(std::env::var_os)
            .any(|shared| folder.as_os_str().eq_ignore_ascii_case(&shared))
}

/// O que foi achado no jogo ou nas pastas dele, até três níveis acima do `.exe`.
pub fn find_in_game(exe: &Path) -> Option<String> {
    let name = exe.file_name()?.to_string_lossy().into_owned();
    if GAMES.iter().any(|game| name.eq_ignore_ascii_case(game)) {
        return Some(name);
    }
    exe.ancestors()
        .skip(1)
        .take(4)
        .take_while(|folder| !is_shared(folder))
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .find(|name| is_trace(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_services_are_seen() {
        // O RPC está sempre ativo no Windows.
        assert!(is_active("RpcSs").unwrap());
        assert!(!is_active("coolhead-nao-existe").unwrap());
    }

    #[test]
    fn protected_games_are_found() {
        let root = std::env::temp_dir().join(format!("coolhead-ac-{}", std::process::id()));
        let exe = root.join(r"Jogo\Binaries\Win64\jogo.exe");
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        assert_eq!(find_in_game(&exe), None);
        std::fs::create_dir(root.join(r"Jogo\EasyAntiCheat")).unwrap();
        assert_eq!(find_in_game(&exe).as_deref(), Some("EasyAntiCheat"));
        std::fs::remove_dir_all(root).unwrap();

        let programs = std::env::var("ProgramFiles").unwrap();
        assert!(is_shared(Path::new(&programs.to_uppercase())));
        assert!(!is_shared(&Path::new(&programs).join("Jogo")));

        assert!(find_in_game(Path::new(r"X:\nada\CS2.exe")).is_some());
        assert!(is_only_above(Path::new(r"X:\nada\PXGme.exe")));
        assert!(!is_only_above(Path::new(r"X:\nada\jogo.exe")));
        for name in ["BEService_x64.exe", "BEClient_x64.dll", "vgc.exe"] {
            assert!(is_trace(name), "{name}");
        }
        for name in ["explorer.exe", "WindscribeService.exe"] {
            assert!(!is_trace(name), "{name}");
        }
    }
}
