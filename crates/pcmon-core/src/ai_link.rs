//! Leva a pergunta de uma IA (pelo `coolhead-mcp.exe`) até o app aberto e traz a resposta.
//!
//! Só programas deste PC e do mesmo usuário conseguem abrir o canal; não existe porta de rede. Cada
//! conexão é uma pergunta e uma resposta, em JSON, uma linha cada.

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, INVALID_HANDLE_VALUE, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, PIPE_ACCESS_DUPLEX,
    SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT, PeekNamedPipe,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::{HSTRING, PWSTR};

/// Quantas perguntas o app atende ao mesmo tempo.
const CLIENTS: u32 = 4;
/// Maior pergunta aceita. A maior de verdade é um plano com todos os ajustes.
const MAX_QUESTION: usize = 16 * 1024;
const MAX_ANSWER: usize = 1024 * 1024;
/// Prazo para o outro lado mandar a pergunta ou receber a resposta.
const PATIENCE: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(10);

/// Quem pergunta. É a própria IA que diz o nome dela: serve para mostrar, não para liberar nada.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiClient {
    pub name: String,
    /// O programa foi aberto pelo OpenBot, que usa o Claude Code e o Codex por dentro.
    #[serde(default)]
    pub from_openbot: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiTestPart {
    Cpu,
    Gpu,
    Memory,
    Disk,
}

/// Um ajuste que a IA propõe. O nome chega como texto: quem confere com a lista é o app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiPlanItem {
    pub tweak: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AiQuestion {
    Sensors,
    Parts,
    Programs,
    TestResults,
    /// As partidas e as gravações de jogos, só com os números.
    Sessions,
    /// Só mostra o pedido. Quem começa o teste é a pessoa, dentro do Coolhead.
    RequestTest {
        parts: Vec<AiTestPart>,
        reason: String,
    },
    TestProgress,
    /// Os ajustes que existem e como cada um está.
    Tweaks,
    /// Só mostra o plano. Quem aplica é a pessoa, dentro do Coolhead: não existe pergunta que
    /// aprove, aplique ou desfaça.
    ProposePlan {
        items: Vec<AiPlanItem>,
    },
    PlanProgress,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiCall {
    pub client: AiClient,
    pub question: AiQuestion,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiAnswer {
    pub ok: bool,
    pub text: String,
    /// Ainda vai mudar: a pessoa não respondeu ou o teste não acabou.
    #[serde(default)]
    pub pending: bool,
}

/// Uma por usuário do Windows. A versão de desenvolvimento não se mistura com a instalada.
pub fn ai_pipe() -> Result<String> {
    let version = if cfg!(debug_assertions) { "Teste" } else { "" };
    Ok(format!(r"\\.\pipe\CoolheadIA{version}-{}", user_sid()?))
}

/// Lado do app: atende em threads próprias até o processo acabar.
pub fn serve_ai(
    name: &str,
    answer: impl Fn(AiCall) -> AiAnswer + Send + Sync + 'static,
) -> Result<()> {
    let answer = Arc::new(answer);
    let pipes = (0..CLIENTS)
        .map(|index| create_pipe(name, index == 0))
        .collect::<Result<Vec<_>>>()?;
    for pipe in pipes {
        let answer = Arc::clone(&answer);
        std::thread::spawn(move || {
            loop {
                serve_one(&pipe, &*answer);
            }
        });
    }
    Ok(())
}

fn serve_one(pipe: &File, answer: &dyn Fn(AiCall) -> AiAnswer) {
    let handle = HANDLE(pipe.as_raw_handle());
    // SAFETY: o canal vive durante toda a função e foi aberto em modo síncrono.
    let connected = unsafe { ConnectNamedPipe(handle, None) };
    if connected.is_err_and(|error| error.code() != ERROR_PIPE_CONNECTED.to_hresult()) {
        std::thread::sleep(Duration::from_secs(1));
    } else if let Some(line) = read_line(pipe) {
        let reply = match serde_json::from_slice(&line) {
            Ok(call) => answer(call),
            Err(_) => AiAnswer {
                ok: false,
                text: "O Coolhead aberto não entendeu a pergunta. Feche e abra o Coolhead e a IA."
                    .into(),
                pending: false,
            },
        };
        if let Ok(mut bytes) = serde_json::to_vec(&reply) {
            bytes.push(b'\n');
            let mut out = pipe;
            if out.write_all(&bytes).is_ok() {
                // Desligar antes de o outro lado ler apagaria a resposta: espera ele fechar.
                let start = Instant::now();
                while waiting_bytes(pipe).is_some() && start.elapsed() < PATIENCE {
                    std::thread::sleep(POLL);
                }
            }
        }
    }
    // SAFETY: idem.
    let _ = unsafe { DisconnectNamedPipe(handle) };
}

/// `None` quando o outro lado já saiu.
fn waiting_bytes(pipe: &File) -> Option<usize> {
    let mut bytes = 0;
    // SAFETY: o canal está aberto e `bytes` vive durante a chamada.
    unsafe {
        PeekNamedPipe(
            HANDLE(pipe.as_raw_handle()),
            None,
            0,
            None,
            Some(&mut bytes),
            None,
        )
    }
    .ok()?;
    Some(bytes as usize)
}

/// Não fica preso em quem conecta e não fala, nem em quem fala demais.
fn read_line(mut pipe: &File) -> Option<Vec<u8>> {
    let start = Instant::now();
    let mut line = Vec::new();
    while start.elapsed() < PATIENCE {
        match waiting_bytes(pipe)? {
            0 => std::thread::sleep(POLL),
            waiting => {
                let from = line.len();
                line.resize(from + waiting.min(MAX_QUESTION), 0);
                let read = pipe.read(&mut line[from..]).ok()?;
                line.truncate(from + read);
                if line.last() == Some(&b'\n') {
                    return Some(line);
                }
                if line.len() > MAX_QUESTION {
                    return None;
                }
            }
        }
    }
    None
}

/// Lado da IA. `None` quando o Coolhead está fechado.
pub fn ask_app(name: &str, call: &AiCall) -> Result<Option<AiAnswer>> {
    let start = Instant::now();
    let mut pipe = loop {
        // Se outro programa se passar pelo app, não ganha os direitos deste.
        let opened = OpenOptions::new()
            .read(true)
            .write(true)
            .security_qos_flags(SECURITY_IDENTIFICATION.0)
            .open(name);
        match opened {
            Ok(pipe) => break pipe,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error)
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
                    && start.elapsed() < PATIENCE =>
            {
                std::thread::sleep(POLL);
            }
            Err(error) => return Err(error).context("falar com o Coolhead"),
        }
    };
    let mut bytes = serde_json::to_vec(call)?;
    bytes.push(b'\n');
    pipe.write_all(&bytes).context("falar com o Coolhead")?;
    let mut answer = Vec::new();
    let mut block = [0; 4096];
    while answer.last() != Some(&b'\n') {
        let read = pipe.read(&mut block).context("ouvir o Coolhead")?;
        if read == 0 || answer.len() > MAX_ANSWER {
            bail!("a resposta do Coolhead veio pela metade");
        }
        answer.extend_from_slice(&block[..read]);
    }
    Ok(Some(serde_json::from_slice(&answer)?))
}

fn create_pipe(name: &str, first: bool) -> Result<File> {
    // Só o próprio usuário. Outras contas e programas isolados ficam de fora.
    let access = HSTRING::from(format!("D:P(A;;GRGW;;;{})", user_sid()?));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `descriptor` é alocado pelo Windows, usado só na criação e liberado em seguida. O
    // handle devolvido é novo e só nosso.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            &access,
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let security = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        // Na primeira, falha se outro programa já estiver usando o nome.
        let only_first = if first {
            FILE_FLAG_FIRST_PIPE_INSTANCE
        } else {
            FILE_FLAGS_AND_ATTRIBUTES(0)
        };
        let handle = CreateNamedPipeW(
            &HSTRING::from(name),
            PIPE_ACCESS_DUPLEX | only_first,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            CLIENTS,
            64 * 1024,
            MAX_QUESTION as u32,
            0,
            Some(&raw const security),
        );
        let error = windows::core::Error::from_thread();
        LocalFree(Some(HLOCAL(descriptor.0.cast::<c_void>())));
        if handle == INVALID_HANDLE_VALUE {
            bail!("abrir o canal da IA: {error}");
        }
        Ok(OwnedHandle::from_raw_handle(handle.0).into())
    }
}

/// O número da conta do Windows, sem o nome.
fn user_sid() -> Result<String> {
    // SAFETY: as variáveis vivem durante as chamadas, o buffer é alinhado e tem o tamanho dito, e o
    // texto que o Windows aloca é copiado antes de ser liberado.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let token = OwnedHandle::from_raw_handle(token.0);
        let mut buffer = [0u64; 32];
        let mut size = 0;
        GetTokenInformation(
            HANDLE(token.as_raw_handle()),
            TokenUser,
            Some(buffer.as_mut_ptr().cast()),
            size_of_val(&buffer) as u32,
            &mut size,
        )?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(sid?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(reason: &str) -> AiCall {
        AiCall {
            client: AiClient {
                name: "teste".into(),
                from_openbot: false,
            },
            question: AiQuestion::RequestTest {
                parts: vec![AiTestPart::Gpu],
                reason: reason.into(),
            },
        }
    }

    #[test]
    fn questions_get_their_own_answers() {
        const NAME: &str = r"\\.\pipe\CoolheadIATesteRespostas";
        assert_eq!(ask_app(NAME, &call("a")).unwrap(), None);
        serve_ai(NAME, |call| {
            let AiQuestion::RequestTest { reason, .. } = call.question else {
                panic!("outra pergunta");
            };
            AiAnswer {
                ok: true,
                // Maior que o buffer do canal.
                text: reason.repeat(100_000),
                pending: false,
            }
        })
        .unwrap();
        // Outro programa não consegue tomar o nome.
        assert!(create_pipe(NAME, true).is_err());
        // Mais gente do que o canal atende de uma vez.
        std::thread::scope(|scope| {
            for index in 0..10 {
                scope.spawn(move || {
                    let reason = index.to_string();
                    let answer = ask_app(NAME, &call(&reason)).unwrap().unwrap();
                    assert_eq!(answer.text, reason.repeat(100_000));
                });
            }
        });
    }

    /// Outro programa pode abrir o canal, mas nele não há como dizer sim.
    #[test]
    fn nothing_on_the_channel_approves_or_applies() {
        for kind in [
            "apply_plan",
            "approve",
            "answer_request",
            "apply_ai_plan",
            "undo",
            "undo_tweaks",
        ] {
            let call = format!(
                r#"{{"client":{{"name":"x"}},"question":{{"kind":"{kind}","id":1,"chosen":["modo-jogo"]}}}}"#
            );
            assert!(serde_json::from_str::<AiCall>(&call).is_err(), "{kind}");
        }
        // O maior plano possível cabe no canal, mesmo com letras de 4 bytes.
        let item = AiPlanItem {
            tweak: "a".repeat(40),
            reason: "😀".repeat(200),
        };
        let plan = AiQuestion::ProposePlan {
            items: vec![item; 14],
        };
        assert!(serde_json::to_vec(&plan).unwrap().len() < MAX_QUESTION - 1024);
    }

    #[test]
    fn strange_clients_do_not_block_the_channel() {
        const NAME: &str = r"\\.\pipe\CoolheadIATesteEstranho";
        serve_ai(NAME, |_| AiAnswer {
            ok: true,
            text: "oi".into(),
            pending: false,
        })
        .unwrap();
        let open = || {
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(NAME)
                .unwrap()
        };
        // Um conecta e não fala; outro manda lixo; outro não para de falar.
        let _quiet = open();
        let mut garbage = open();
        garbage.write_all(b"{}\n").unwrap();
        let mut text = [0; 512];
        let read = garbage.read(&mut text).unwrap();
        assert!(String::from_utf8_lossy(&text[..read]).contains("\"ok\":false"));
        drop(garbage);
        let mut long = open();
        assert!((0..100).any(|_| long.write_all(&[b'a'; 4096]).is_err()));
        let answer = ask_app(NAME, &call("a")).unwrap().unwrap();
        assert_eq!(answer.text, "oi");
    }
}
