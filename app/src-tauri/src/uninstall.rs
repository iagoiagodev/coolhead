//! Ao desinstalar: tira o serviço e a ligação com as IAs, e oferece desfazer os ajustes.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use pcmon_tweaks::{Journal, Outcome, Tweak};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_STYLE,
    MessageBoxW,
};
use windows::core::{HSTRING, w};

use crate::ai::apps::{AiKind, Places};
use crate::tweaks::{HELPER, Pc};
use crate::{autostart, game_mode, permission, single, tray};

const UNDO: &str = "--desfazer-ajustes";
/// A cópia do app que pergunta sobre os ajustes, porque a pasta dele some.
const COPY_FOLDER: &str = "Coolhead-desinstalar";
/// O Velopack espera um minuto por tudo.
const CLOSING: Duration = Duration::from_secs(20);

/// A pasta em que o Tauri guarda os dados. Aqui ele ainda não abriu.
fn data_folder() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    Some(Path::new(&roaming).join(single::APP))
}

/// O Velopack só espera um minuto: o que depende da pessoa roda por fora.
pub fn clean() {
    // Aberto como administrador, o Velopack não consegue fechar o app.
    single::close_admin(CLOSING);
    // O Velopack fecha o app comum à força, e o ícone dele ficaria perto do relógio.
    tray::remove_left();
    autostart::forget();
    permission::forget_choice();
    permission::remove_service();
    let Some(data) = data_folder() else {
        return;
    };
    // Só o plano de energia sobrevive ao app: os programas a pessoa abre como quiser.
    game_mode::undo_left(&data);
    // Sem o aviso, a pessoa ainda tem o valor de antes guardado em `ajustes.json`.
    let _ = offer_undo(&data);
    let command = std::env::current_exe().map(|app| app.with_file_name("coolhead-mcp.exe"));
    if let (Ok(command), Some(places)) = (command, Places::of_user(data.join("copias"))) {
        for kind in [AiKind::Claude, AiKind::Codex, AiKind::ClaudeCode] {
            // Uma ligação para outra cópia do Coolhead não é desta.
            if places.is_configured(kind, &command) {
                let _ = places.disconnect(kind);
            }
        }
    }
}

/// Os ajustes que ainda estão como o Coolhead deixou. O que mudou depois já não é dele.
fn staying(journal: &mut Journal, pc: &mut Pc) -> anyhow::Result<Vec<Tweak>> {
    let status = journal.status(pc)?.into_iter();
    Ok(status
        .filter(|status| status.on && !status.changed)
        .map(|status| status.tweak)
        .collect())
}

fn open(data: &Path) -> anyhow::Result<(Journal, Pc)> {
    let mut pc = Pc::open();
    let (journal, _) = Journal::open(data.join("ajustes.json"), &mut pc)?;
    Ok((journal, pc))
}

fn offer_undo(data: &Path) -> anyhow::Result<()> {
    if !data.join("ajustes.json").is_file() {
        return Ok(());
    }
    let (mut journal, mut pc) = open(data)?;
    if staying(&mut journal, &mut pc)?.is_empty() {
        return Ok(());
    }
    let folder = std::env::temp_dir().join(COPY_FOLDER);
    std::fs::create_dir_all(&folder)?;
    let copy = folder.join("Coolhead.exe");
    let app = std::env::current_exe()?;
    std::fs::copy(&app, &copy)?;
    // Os do PC inteiro só voltam por ele.
    std::fs::copy(app.with_file_name(HELPER), folder.join(HELPER))?;
    Command::new(copy)
        .arg(UNDO)
        .current_dir(std::env::temp_dir())
        .spawn()?;
    Ok(())
}

pub fn asked_to_undo() -> bool {
    std::env::args().nth(1).as_deref() == Some(UNDO)
}

/// Roda na cópia. Só mexe em algo se a pessoa disser sim.
pub fn undo() {
    let result = data_folder()
        .ok_or_else(|| anyhow::anyhow!("falta a pasta do usuário"))
        .and_then(|data| ask(&data));
    if result.is_err() {
        say(
            "Não deu para desfazer os ajustes. Eles ficaram como estavam.",
            MB_ICONINFORMATION,
        );
    }
    forget_copy();
}

fn ask(data: &Path) -> anyhow::Result<()> {
    let (mut journal, mut pc) = open(data)?;
    let list = staying(&mut journal, &mut pc)?;
    if list.is_empty() {
        return Ok(());
    }
    let question = format!(
        "O Coolhead saiu, mas estes ajustes de Otimizações continuam no Windows:\n\n{}\n\n\
         Quer desfazer agora e voltar ao que era antes?",
        names(&list)
    );
    if !say(&question, MB_YESNO | MB_ICONQUESTION) {
        return Ok(());
    }
    let failed = match journal.undo(&mut pc, &list, false)? {
        Outcome::Done { failed } => failed,
        _ => list,
    };
    if failed.is_empty() {
        say("Pronto, tudo voltou ao que era antes.", MB_ICONINFORMATION);
    } else {
        let text = format!("O Windows não deixou desfazer estes:\n\n{}", names(&failed));
        say(&text, MB_ICONINFORMATION);
    }
    Ok(())
}

fn names(list: &[Tweak]) -> String {
    let lines: Vec<String> = list
        .iter()
        .map(|tweak| {
            let name = match tweak {
                Tweak::GameMode => "Modo de Jogo do Windows",
                Tweak::BackgroundRecording => "Gravação em segundo plano",
                Tweak::MouseAcceleration => "Aceleração do mouse",
                Tweak::WindowedGames => "Otimização de jogos em janela",
                Tweak::StartRecommendations => "Recomendações no menu Iniciar",
                Tweak::HiddenExtensions => "Final do nome dos arquivos",
                Tweak::TaskbarEndTask => "Finalizar tarefa na barra",
                Tweak::Animations => "Animações do Windows",
                Tweak::PreferIpv4 => "Preferência pelo endereço IPv4",
                Tweak::UpdateSharing => "Entrega de atualizações para outros PCs",
                Tweak::OptionalDiagnostics => "Dados de diagnóstico opcionais",
                Tweak::ActivityHistory => "Histórico de atividades",
                Tweak::Location => "Localização",
                Tweak::AdvertisingId => "Código de anúncios",
                Tweak::PowerLimit => "Limite de energia da placa de vídeo",
                Tweak::ClockCeiling => "Velocidade máxima da placa de vídeo",
                Tweak::ClockOffset => "Clock a mais na placa de vídeo",
                Tweak::FanSpeed => "Ventoinha da placa de vídeo",
            };
            format!("• {name}")
        })
        .collect();
    lines.join("\n")
}

/// `true` quando a pessoa escolhe Sim.
fn say(text: &str, style: MESSAGEBOX_STYLE) -> bool {
    let text = HSTRING::from(text);
    // SAFETY: os textos vivem durante a chamada, e a caixa não tem janela dona.
    unsafe { MessageBoxW(None, &text, w!("Coolhead"), style | MB_SETFOREGROUND) == IDYES }
}

/// Um programa não apaga o próprio arquivo: quem apaga é o Windows, logo depois de ele fechar.
fn forget_copy() {
    let folder = std::env::temp_dir().join(COPY_FOLDER);
    let running = std::env::current_exe().ok();
    if running.as_deref().and_then(Path::parent) != Some(&folder) {
        return;
    }
    let _ = Command::new("cmd.exe")
        .raw_arg(format!(
            r#"/d /c "ping -n 3 127.0.0.1 >nul & rmdir /s /q "{}"""#,
            folder.display()
        ))
        .creation_flags(CREATE_NO_WINDOW.0)
        .current_dir(std::env::temp_dir())
        .spawn();
}
