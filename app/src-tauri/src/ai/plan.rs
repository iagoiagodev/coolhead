//! O plano de ajustes que uma IA propõe. Ela só escolhe da lista do Coolhead e diz o porquê; quem
//! aplica é a pessoa, no cartão.

use pcmon_core::AiPlanItem;
use pcmon_tweaks::{Outcome, Status, Tweak};
use serde::Serialize;
use serde_json::{Value, json};

use super::answers::Privacy;
use super::clean_reason;

/// O que o plano precisa do PC.
pub trait Tuning: Send + Sync {
    /// `None` quando um ajuste está sendo mudado agora.
    fn status(&self) -> Option<Vec<Status>>;
    fn apply(&self, chosen: &[Tweak], turn_on_protection: bool) -> Result<Outcome, String>;
    /// As comparações de FPS com e sem ajuste, já sem dados pessoais.
    fn comparisons(&self, privacy: &Privacy) -> Vec<Value>;
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub tweak: Tweak,
    /// Texto da IA, já limpo.
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Applied {
    pub chosen: Vec<Tweak>,
    pub result: Result<Outcome, String>,
}

/// Nome, o que muda e o cuidado, do jeito que a IA recebe.
fn about(tweak: Tweak) -> [&'static str; 3] {
    match tweak {
        Tweak::GameMode => [
            "Ligar o Modo de Jogo do Windows",
            "O Windows dá prioridade ao jogo aberto",
            "Pode não mudar nada se o PC já está livre",
        ],
        Tweak::BackgroundRecording => [
            "Desligar a gravação em segundo plano",
            "O Xbox Game Bar para de gravar sem a pessoa pedir",
            "Não dá mais para salvar o que já passou no jogo",
        ],
        Tweak::MouseAcceleration => [
            "Desligar a aceleração do mouse",
            "O mesmo movimento da mão anda sempre a mesma distância",
            "A mira muda e leva uns dias para acostumar",
        ],
        Tweak::WindowedGames => [
            "Otimizar jogos em janela",
            "Menos atraso em jogos DirectX 10 e 11 em janela",
            "Só vale depois de fechar e abrir o jogo",
        ],
        Tweak::StartRecommendations => [
            "Tirar recomendações do menu Iniciar",
            "Sugestões somem do menu",
            "Pode esconder também os arquivos recentes. Não muda o desempenho",
        ],
        Tweak::HiddenExtensions => [
            "Mostrar o final do nome dos arquivos",
            "Dá para ver se é .pdf ou .exe antes de abrir",
            "Não muda o desempenho",
        ],
        Tweak::TaskbarEndTask => [
            "Finalizar tarefa pela barra",
            "O botão direito na barra fecha o programa que travou",
            "Fecha sem salvar. Não muda o desempenho",
        ],
        Tweak::Animations => [
            "Desligar as animações do Windows",
            "Janelas e menus aparecem sem efeito",
            "Parece mais rápido, mas não muda o jogo",
        ],
        Tweak::PreferIpv4 => [
            "Preferir o endereço IPv4",
            "O Windows tenta primeiro o IPv4. O IPv6 continua ligado",
            "Só ajuda se o IPv6 da internet da pessoa falha. Precisa reiniciar",
        ],
        Tweak::UpdateSharing => [
            "Não enviar atualizações para outros PCs",
            "O PC só baixa da Microsoft, sem usar a internet para enviar a outros",
            "As atualizações continuam chegando",
        ],
        Tweak::OptionalDiagnostics => [
            "Enviar só os dados de diagnóstico exigidos",
            "Os dados opcionais deixam de ir para a Microsoft",
            "É privacidade, não desempenho",
        ],
        Tweak::ActivityHistory => [
            "Não guardar o histórico de atividades",
            "O Windows para de anotar o que foi aberto",
            "É privacidade, não desempenho. Vale para todas as contas do PC",
        ],
        Tweak::Location => [
            "Desligar a localização",
            "Nenhum aplicativo recebe a localização",
            "Mapas e clima param de saber onde a pessoa está. Vale para todas as contas",
        ],
        Tweak::AdvertisingId => [
            "Desligar o código de anúncios",
            "Os aplicativos deixam de usar um código da pessoa nos anúncios",
            "Os anúncios continuam. É privacidade, não desempenho",
        ],
        Tweak::PowerLimit => ["Limite de energia da placa", "", ""],
        Tweak::ClockCeiling => ["Teto de clock da placa", "", ""],
        Tweak::ClockOffset => ["Clock a mais na placa", "", ""],
        Tweak::FanSpeed => ["Ventoinha da placa", "", ""],
    }
}

fn id(tweak: Tweak) -> String {
    let name = serde_json::to_value(tweak).ok();
    name.and_then(|name| name.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn ids(list: &[Tweak]) -> String {
    let list: Vec<String> = list.iter().map(|tweak| id(*tweak)).collect();
    list.join(", ")
}

/// Por que este ajuste não entra em um plano agora. `None`: entra.
fn obstacle(tweak: Tweak, status: &[Status]) -> Option<&'static str> {
    // O valor da placa é escolha da pessoa, na tela Otimizações.
    if tweak.is_card() {
        return Some("os ajustes da placa de vídeo não entram em planos");
    }
    match status.iter().find(|status| status.tweak == tweak) {
        None => Some("não existe neste PC"),
        Some(status) if status.on => Some("já foi ligado pelo Coolhead"),
        Some(status) if tweak.is_set(status.now) => Some("o Windows já está assim"),
        Some(_) => None,
    }
}

/// O que a IA lê antes de propor.
pub fn list(status: &[Status], comparisons: Vec<Value>) -> String {
    let items: Vec<Value> = Tweak::ALL
        .into_iter()
        .filter(|tweak| !tweak.is_card())
        .map(|tweak| {
            let [name, does, care] = about(tweak);
            json!({
                "ajuste": id(tweak),
                "nome": name,
                "o_que_muda": does,
                "cuidado": care,
                "pode_propor": obstacle(tweak, status).is_none(),
                "por_que_nao": obstacle(tweak, status),
            })
        })
        .collect();
    json!({
        "ajustes": items,
        "comparacoes_de_fps": comparisons,
        "aviso": "Só uma comparação com diferença prova que um ajuste mudou o FPS neste PC. Não prometa ganho. Cada ajuste aplicado tem Desfazer na tela Otimizações.",
    })
    .to_string()
}

/// Confere o plano inteiro. Um item errado recusa tudo: a pessoa não vê um plano pela metade.
pub fn check(items: &[AiPlanItem], status: &[Status]) -> Result<Vec<Item>, String> {
    if items.is_empty() {
        return Err("O plano está vazio. Escolha os ajustes em ver_ajustes.".into());
    }
    if items.len() > Tweak::ALL.len() {
        return Err("O plano tem ajustes demais.".into());
    }
    let mut plan: Vec<Item> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let number = index + 1;
        let refuse = |why: &str| Err(format!("Plano recusado, item {number}: {why}."));
        // O texto da IA não volta na resposta: ele pode ser qualquer coisa.
        let Ok(tweak) = serde_json::from_value::<Tweak>(json!(item.tweak)) else {
            return refuse(
                "não está na lista do Coolhead. Use só os nomes do campo ajuste de ver_ajustes",
            );
        };
        if let Some(why) = obstacle(tweak, status) {
            return refuse(why);
        }
        if plan.iter().any(|item| item.tweak == tweak) {
            return refuse("ajuste repetido");
        }
        let reason = clean_reason(&item.reason);
        if reason.is_empty() {
            return refuse("falta o motivo");
        }
        plan.push(Item { tweak, reason });
    }
    Ok(plan)
}

/// Como acabou, para a IA.
pub fn result_text(items: &[Item], applied: &Applied) -> String {
    let outcome = match &applied.result {
        Ok(outcome) => outcome,
        Err(_) => {
            return "O Coolhead não conseguiu aplicar o plano. A pessoa vê o motivo lá.".into();
        }
    };
    let nothing = |why: &str| format!("A pessoa clicou em Aplicar, mas {why}. Nada mudou.");
    let failed = match outcome {
        Outcome::Done { failed } => failed,
        Outcome::Refused => return nothing("não deu a permissão do Windows"),
        Outcome::ProtectionOff => return nothing("a Proteção do Sistema está desligada"),
        Outcome::NoRestore | Outcome::NoPoint => {
            return nothing("o Windows não criou o ponto de restauração");
        }
        _ => {
            return "O programa de ajustes não terminou. Veja como ficou com ver_ajustes.".into();
        }
    };
    let left_out: Vec<Tweak> = items
        .iter()
        .map(|item| item.tweak)
        .filter(|tweak| !applied.chosen.contains(tweak))
        .collect();
    let done: Vec<Tweak> = applied
        .chosen
        .iter()
        .copied()
        .filter(|tweak| !failed.contains(tweak))
        .collect();
    let mut text = if done.is_empty() {
        "Nenhum ajuste foi aplicado.".to_owned()
    } else {
        format!("A pessoa aplicou: {}.", ids(&done))
    };
    if !left_out.is_empty() {
        text += &format!(" Ela tirou do plano: {}.", ids(&left_out));
    }
    if !failed.is_empty() {
        text += &format!(
            " O Windows não aceitou, e ficou como estava: {}.",
            ids(failed)
        );
    }
    text + " Cada um tem Desfazer na tela Otimizações, e só a pessoa desfaz."
}
