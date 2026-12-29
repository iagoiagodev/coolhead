//! Abre programas da pessoa sem a permissão de administrador que o Coolhead possa ter.

use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Security::{
    DuplicateTokenEx, SecurityImpersonation, TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID,
    TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TokenPrimary,
};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, CreateProcessWithTokenW, GetExitCodeProcess,
    OpenProcess, OpenProcessToken, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW, TerminateProcess, WaitForSingleObject,
};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};
use windows::core::{HSTRING, PWSTR};

/// Um programa que abrimos. Soltar não fecha o programa.
pub struct Launched(OwnedHandle);

impl Launched {
    /// O código de saída, ou `None` se ele ainda estiver aberto depois de `limit`.
    pub fn wait(&self, limit: Duration) -> Result<Option<u32>> {
        let handle = HANDLE(self.0.as_raw_handle());
        let mut code = 0;
        // SAFETY: o processo está aberto e `code` vive durante a chamada.
        unsafe {
            if WaitForSingleObject(handle, limit.as_millis() as u32) != WAIT_OBJECT_0 {
                return Ok(None);
            }
            GetExitCodeProcess(handle, &mut code)?;
        }
        Ok(Some(code))
    }

    pub fn kill(&self) {
        // SAFETY: o processo está aberto.
        let _ = unsafe { TerminateProcess(HANDLE(self.0.as_raw_handle()), 1) };
    }
}

/// Abre um programa como usuário comum, mesmo com o Coolhead como administrador. Se não der,
/// devolve erro: nunca abre com permissão. Um programa que exige administrador também dá erro.
pub fn open_as_user(
    program: &Path,
    args: &[&str],
    folder: &Path,
    hidden: bool,
) -> Result<Launched> {
    // SAFETY: sem parâmetros.
    if unsafe { IsUserAnAdmin() }.as_bool() {
        return open_with_shell_token(program, args, folder, hidden);
    }
    let child = Command::new(program)
        .args(args)
        .current_dir(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(if hidden { CREATE_NO_WINDOW.0 } else { 0 })
        .spawn()?;
    Ok(Launched(child.into()))
}

/// A área de trabalho é da pessoa e roda sem permissão: o programa herda o acesso dela.
fn open_with_shell_token(
    program: &Path,
    args: &[&str],
    folder: &Path,
    hidden: bool,
) -> Result<Launched> {
    let token = shell_token().context("não achei a área de trabalho do Windows")?;
    let token = HANDLE(token.as_raw_handle());
    let line = HSTRING::from(command_line(program, args)?);
    // O Windows pode escrever neste texto.
    let mut line: Vec<u16> = line.iter().copied().chain([0]).collect();
    let folder = HSTRING::from(folder);
    let mut flags = CREATE_UNICODE_ENVIRONMENT;
    if hidden {
        flags |= CREATE_NO_WINDOW;
    }
    let startup = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut process = PROCESS_INFORMATION::default();
    let mut environment = std::ptr::null_mut();
    // SAFETY: os textos e as estruturas vivem durante as chamadas; o ambiente é liberado aqui, e os
    // dois handles são novos e só nossos.
    unsafe {
        CreateEnvironmentBlock(&mut environment, Some(token), false)?;
        let created = CreateProcessWithTokenW(
            token,
            Default::default(),
            None,
            Some(PWSTR(line.as_mut_ptr())),
            PROCESS_CREATION_FLAGS(flags.0),
            Some(environment),
            &folder,
            &startup,
            &mut process,
        );
        let _ = DestroyEnvironmentBlock(environment);
        created?;
        drop(OwnedHandle::from_raw_handle(process.hThread.0));
        Ok(Launched(OwnedHandle::from_raw_handle(process.hProcess.0)))
    }
}

fn shell_token() -> Result<OwnedHandle> {
    let mut pid = 0;
    let mut own = HANDLE::default();
    let mut copy = HANDLE::default();
    // SAFETY: as saídas vivem durante as chamadas, e cada handle novo passa a ser só nosso.
    unsafe {
        GetWindowThreadProcessId(GetShellWindow(), Some(&mut pid));
        if pid == 0 {
            bail!("sem área de trabalho");
        }
        let shell = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)?;
        let shell = OwnedHandle::from_raw_handle(shell.0);
        let access = TOKEN_DUPLICATE | TOKEN_QUERY;
        OpenProcessToken(HANDLE(shell.as_raw_handle()), access, &mut own)?;
        let own = OwnedHandle::from_raw_handle(own.0);
        DuplicateTokenEx(
            HANDLE(own.as_raw_handle()),
            TOKEN_QUERY
                | TOKEN_DUPLICATE
                | TOKEN_ASSIGN_PRIMARY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut copy,
        )?;
        Ok(OwnedHandle::from_raw_handle(copy.0))
    }
}

/// Um `.cmd` só abre pelo `cmd.exe`, que daria outro sentido a `%` e às aspas: com eles, recusa.
fn command_line(program: &Path, args: &[&str]) -> Result<String> {
    let program = program.to_str().context("caminho estranho")?;
    let script = [".cmd", ".bat"]
        .iter()
        .any(|end| program.to_ascii_lowercase().ends_with(end));
    let mut line = format!("\"{program}\"");
    for arg in args {
        if arg.contains('"') || arg.ends_with('\\') {
            bail!("argumento estranho");
        }
        line.push_str(&format!(" \"{arg}\""));
    }
    if !script {
        return Ok(line);
    }
    if line.contains('%') {
        bail!("caminho estranho");
    }
    let windows = std::env::var("SystemRoot")?;
    Ok(format!(
        r#""{windows}\System32\cmd.exe" /d /v:off /s /c "{line}""#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_each_argument() {
        let line = command_line(Path::new(r"C:\a b\x.exe"), &["mcp", r"C:\c d\y.exe"]).unwrap();
        assert_eq!(line, r#""C:\a b\x.exe" "mcp" "C:\c d\y.exe""#);
        let script = command_line(Path::new(r"C:\a\x.CMD"), &["oi"]).unwrap();
        assert!(script.ends_with(r#"\System32\cmd.exe" /d /v:off /s /c ""C:\a\x.CMD" "oi"""#));
    }

    #[test]
    fn refuses_what_could_change_the_command() {
        let program = Path::new(r"C:\a\x.exe");
        assert!(command_line(program, &["a\" b"]).is_err());
        assert!(command_line(program, &["a\\"]).is_err());
        assert!(command_line(Path::new(r"C:\%a%\x.cmd"), &[]).is_err());
    }

    #[test]
    fn waits_for_the_exit_code() {
        let windows = std::env::var("SystemRoot").unwrap();
        // O `cmd` lê as aspas do jeito dele; este lê como os outros programas.
        let shell = Path::new(&windows).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        let args = ["-NoProfile", "-Command", "exit 7"];
        let child = open_as_user(&shell, &args, Path::new(&windows), true).unwrap();
        assert_eq!(child.wait(Duration::from_secs(60)).unwrap(), Some(7));
    }
}
