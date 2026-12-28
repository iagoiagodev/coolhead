//! O pedido de administrador logo ao abrir, antes de qualquer janela.
//!
//! O programa em si não exige a permissão: o Velopack e o instalador precisam abrir o app sem ela.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER,
    TokenElevationType, TokenElevationTypeLimited, TokenUser,
};
use windows::Win32::System::Threading::{CreateEventW, GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{HSTRING, PWSTR};

use crate::permission::{self, Started};

/// Marca quem já veio do pedido, seguida da conta que pediu. Assim ninguém pede duas vezes.
const ASKED: &str = "--como-administrador";
/// O código de saída quando o pedido foi aceito com a senha de outra conta.
const OTHER_ACCOUNT: u32 = 3;
/// Quanto esperar por esse aviso antes de sair e deixar o novo no lugar.
const HANDOVER: Duration = Duration::from_secs(3);

#[derive(Debug, PartialEq, Eq)]
pub enum Start {
    Open,
    Close,
}

pub fn is_admin() -> bool {
    // SAFETY: sem parâmetros.
    unsafe { IsUserAnAdmin() }.as_bool()
}

/// Numa conta de administrador, o Windows abre tudo sem a permissão e a entrega depois do sim.
/// Numa conta comum, o sim é de outra conta, com outras configurações: ali o app fica como está.
pub fn can_become_admin() -> bool {
    let kind = token_information(TokenElevationType)
        // SAFETY: para esta pergunta, o Windows devolve um `TOKEN_ELEVATION_TYPE`.
        .map(|data| unsafe {
            data.as_ptr()
                .cast::<TOKEN_ELEVATION_TYPE>()
                .read_unaligned()
        });
    kind == Some(TokenElevationTypeLimited)
}

/// Pede a permissão e passa o lugar para o Coolhead com ela. Se a pessoa recusar, este abre.
pub fn ask(app: &str) -> Start {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, account] = args.as_slice()
        && flag == ASKED
    {
        if is_admin() && account_id().as_ref() != Some(account) {
            std::process::exit(OTHER_ACCOUNT as i32);
        }
        return Start::Open;
    }
    // No desenvolvimento, o app reaberto sairia do controle de quem o abriu.
    if cfg!(debug_assertions) || is_admin() || !can_become_admin() {
        return Start::Open;
    }
    let Some(_asking) = first_to_ask(app) else {
        return Start::Close;
    };
    let Some(account) = account_id() else {
        return Start::Open;
    };
    // SAFETY: sem ponteiros. Sem isto, a janela nova só piscaria na barra de tarefas.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let started = std::env::current_exe().and_then(|program| {
        permission::ask_windows(&program, &format!("{ASKED} {account}"), SW_SHOWNORMAL)
    });
    let Ok(Started::Running(process)) = started else {
        return Start::Open;
    };
    match process.wait(HANDOVER) {
        Ok(None | Some(0)) => Start::Close,
        // Outra conta, ou ele caiu ao abrir.
        _ => Start::Open,
    }
}

/// Dois cliques no atalho mostram um pedido só. Vale enquanto o evento existir.
fn first_to_ask(app: &str) -> Option<OwnedHandle> {
    let name = HSTRING::from(format!(r"Local\{app}-pedindo"));
    // SAFETY: o nome vive durante a chamada, o erro é lido antes de outra, e o handle é só nosso.
    unsafe {
        let event = CreateEventW(None, false, false, &name);
        let existed = GetLastError() == ERROR_ALREADY_EXISTS;
        let event = OwnedHandle::from_raw_handle(event.ok()?.0);
        (!existed).then_some(event)
    }
}

/// O número da conta (SID), que não muda com a permissão.
fn account_id() -> Option<String> {
    let data = token_information(TokenUser)?;
    let mut text = PWSTR::null();
    // SAFETY: o Windows devolve um `TOKEN_USER` que aponta para dentro de `data`, e o texto novo é
    // copiado e liberado aqui.
    unsafe {
        let user = data.as_ptr().cast::<TOKEN_USER>().read_unaligned();
        ConvertSidToStringSidW(user.User.Sid, &mut text).ok()?;
        let id = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.0.cast())));
        id
    }
}

fn token_information(class: TOKEN_INFORMATION_CLASS) -> Option<Vec<u8>> {
    let mut token = HANDLE::default();
    let mut size = 0;
    // SAFETY: o handle é novo e só nosso, e o Windows escreve no máximo o tamanho informado.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let token = OwnedHandle::from_raw_handle(token.0);
        let token = HANDLE(token.as_raw_handle());
        // A primeira chamada só diz o tamanho.
        let _ = GetTokenInformation(token, class, None, 0, &mut size);
        let mut data = vec![0u8; size as usize];
        GetTokenInformation(
            token,
            class,
            Some(data.as_mut_ptr().cast()),
            size,
            &mut size,
        )
        .ok()?;
        Some(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_own_account() {
        assert!(account_id().unwrap().starts_with("S-1-5-"));
        assert!(!(is_admin() && can_become_admin()));
    }

    #[test]
    fn only_one_asks() {
        let name = format!("coolhead-pedido-{}", std::process::id());
        let first = first_to_ask(&name).unwrap();
        assert!(first_to_ask(&name).is_none());
        drop(first);
        assert!(first_to_ask(&name).is_some());
    }
}
