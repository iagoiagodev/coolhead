//! O programa que a IA abre para falar com o Coolhead (MCP pela entrada e saída padrão).
//!
//! Não lê sensor, não começa teste, não aplica ajuste e não abre porta de rede: só repassa a pergunta ao Coolhead
//! aberto e devolve a resposta dele.

use std::collections::HashMap;
use std::io::IsTerminal;
use std::time::Duration;

use pcmon_core::{
    AiAnswer, AiCall, AiClient, AiPlanItem, AiQuestion, AiTestPart, ai_pipe, ask_app,
};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock};
use rmcp::service::RequestContext;
use rmcp::transport::stdio;
use rmcp::{RoleServer, ServerHandler, ServiceExt, schemars, tool, tool_handler, tool_router};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

const CLOSED: &str =
    "O Coolhead está fechado. Peça para a pessoa abrir o Coolhead e tente de novo.";
/// Quantas vezes, de segundo em segundo, os andamentos olham antes de responder. Fica bem
/// abaixo do prazo que as IAs dão a uma ferramenta.
const PROGRESS_CHECKS: u32 = 20;

#[derive(Debug, Clone, Copy, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
enum Part {
    Processador,
    PlacaDeVideo,
    Memoria,
    Disco,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
struct TestRequest {
    /// Peças a testar. Vazio testa todas.
    #[serde(default)]
    pecas: Vec<Part>,
    /// Por que o teste ajuda, em uma frase curta, sem links. A pessoa lê este texto entre aspas.
    motivo: String,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
struct PlanItem {
    /// O nome do campo `ajuste` de ver_ajustes.
    ajuste: String,
    /// Por que este ajuste ajuda esta pessoa, em uma frase de até 200 letras, sem links. Ela lê
    /// este texto entre aspas.
    motivo: String,
}

#[derive(Debug, serde::Deserialize, schemars::JsonSchema)]
struct Plan {
    /// Cada ajuste aparece uma vez.
    itens: Vec<PlanItem>,
}

/// O app recusa a mais que isto. Assim a pergunta também cabe no canal.
const PLAN_ITEMS: usize = 17;

struct Coolhead {
    from_openbot: bool,
}

#[tool_router]
impl Coolhead {
    #[tool(
        description = "Temperatura, uso, clock e consumo das peças do PC agora, com a média e o máximo dos últimos minutos. Valor nulo significa sem leitura, não zero.",
        annotations(title = "Ver sensores", read_only_hint = true, open_world_hint = false)
    )]
    async fn ver_sensores(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        self.ask(&context, AiQuestion::Sensors).await
    }

    #[tool(
        description = "Peças do PC: processador, placa de vídeo, memória, discos, placa-mãe e versão do Windows.",
        annotations(title = "Ver peças", read_only_hint = true, open_world_hint = false)
    )]
    async fn ver_pecas(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        self.ask(&context, AiQuestion::Parts).await
    }

    #[tool(
        description = "Programas com janela aberta e quanto cada um usa de processador, memória e placa de vídeo.",
        annotations(
            title = "Ver programas abertos",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn ver_programas(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        self.ask(&context, AiQuestion::Programs).await
    }

    #[tool(
        description = "Resultados salvos dos testes de desempenho do Coolhead, do mais novo para o mais antigo. Os pontos só valem para comparar testes do Coolhead da mesma versão.",
        annotations(
            title = "Ver resultados dos testes",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn ver_testes(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        self.ask(&context, AiQuestion::TestResults).await
    }

    #[tool(
        description = "Partidas e gravações de jogos guardadas neste PC, da mais nova para a mais antiga: FPS médio, 1% mais lento, temperaturas mais altas, tempo e anotação. Compare só o mesmo jogo, e lembre que trechos diferentes mudam o FPS. Valor nulo significa sem leitura, não zero.",
        annotations(
            title = "Ver partidas e gravações",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn ver_partidas(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        self.ask(&context, AiQuestion::Sessions).await
    }

    #[tool(
        description = "Pede um teste de desempenho, que usa o PC no máximo por alguns minutos. Só começa se a pessoa permitir dentro do Coolhead em até 2 minutos. Responde na hora; depois use andamento_do_teste. Se ela recusar, não insista.",
        annotations(
            title = "Pedir teste de desempenho",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn pedir_teste(
        &self,
        Parameters(request): Parameters<TestRequest>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let parts = request
            .pecas
            .into_iter()
            .map(|part| match part {
                Part::Processador => AiTestPart::Cpu,
                Part::PlacaDeVideo => AiTestPart::Gpu,
                Part::Memoria => AiTestPart::Memory,
                Part::Disco => AiTestPart::Disk,
            })
            .collect();
        let question = AiQuestion::RequestTest {
            parts,
            reason: request.motivo.chars().take(1000).collect(),
        };
        self.ask(&context, question).await
    }

    #[tool(
        description = "Diz se a pessoa já respondeu ao último pedido de teste, como o teste está indo e o resultado quando acaba. Espera até 20 segundos por uma novidade.",
        annotations(
            title = "Ver andamento do teste",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn andamento_do_teste(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        self.follow(&context, AiQuestion::TestProgress).await
    }

    #[tool(
        description = "Lista fechada dos ajustes do Windows que o Coolhead sabe fazer, como cada um está, se dá para propor agora, e as comparações de FPS com e sem ajuste já feitas neste PC.",
        annotations(title = "Ver ajustes", read_only_hint = true, open_world_hint = false)
    )]
    async fn ver_ajustes(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        self.ask(&context, AiQuestion::Tweaks).await
    }

    #[tool(
        description = "Propõe um plano com ajustes de ver_ajustes. Só mostra um cartão no Coolhead: nada muda até a pessoa clicar em Aplicar lá, em até 10 minutos, e ela pode tirar itens. Leia ver_ajustes antes e proponha só o que ajuda no que ela pediu, sem prometer FPS. Responde na hora; depois use andamento_do_plano. Se ela recusar, não insista.",
        annotations(
            title = "Propor plano de ajustes",
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = false
        )
    )]
    async fn propor_plano(
        &self,
        Parameters(plan): Parameters<Plan>,
        context: RequestContext<RoleServer>,
    ) -> CallToolResult {
        let items = plan.itens.into_iter().take(PLAN_ITEMS);
        let items = items.map(|item| AiPlanItem {
            tweak: item.ajuste.chars().take(40).collect(),
            reason: item.motivo.chars().take(210).collect(),
        });
        let question = AiQuestion::ProposePlan {
            items: items.collect(),
        };
        self.ask(&context, question).await
    }

    #[tool(
        description = "Diz se a pessoa já respondeu ao último plano, o que ela aplicou e o que tirou. Espera até 20 segundos por uma novidade.",
        annotations(
            title = "Ver andamento do plano",
            read_only_hint = true,
            open_world_hint = false
        )
    )]
    async fn andamento_do_plano(&self, context: RequestContext<RoleServer>) -> CallToolResult {
        self.follow(&context, AiQuestion::PlanProgress).await
    }
}

#[tool_handler(
    name = "coolhead",
    instructions = "Lê o Coolhead, o monitor deste PC: temperaturas, peças, programas abertos, testes de desempenho e ajustes do Windows. Lê, pede testes e propõe ajustes de uma lista fechada; quem começa um teste, aplica ou desfaz é a pessoa, dentro do Coolhead. Explique em palavras simples, e diga quando um sensor está sem leitura em vez de supor um valor."
)]
impl ServerHandler for Coolhead {}

impl Coolhead {
    /// Espera um pouco por uma novidade antes de responder.
    async fn follow(
        &self,
        context: &RequestContext<RoleServer>,
        question: AiQuestion,
    ) -> CallToolResult {
        let mut answer = self.answer(context, question.clone()).await;
        for _ in 0..PROGRESS_CHECKS {
            if !answer.pending || context.ct.is_cancelled() {
                break;
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
            answer = self.answer(context, question.clone()).await;
        }
        result(answer)
    }

    async fn ask(
        &self,
        context: &RequestContext<RoleServer>,
        question: AiQuestion,
    ) -> CallToolResult {
        result(self.answer(context, question).await)
    }

    async fn answer(&self, context: &RequestContext<RoleServer>, question: AiQuestion) -> AiAnswer {
        let name = context
            .peer
            .peer_info()
            .map(|info| info.client_info.name.clone())
            .unwrap_or_default();
        let call = AiCall {
            client: AiClient {
                name,
                from_openbot: self.from_openbot,
            },
            question,
        };
        let failed = |text: String| AiAnswer {
            ok: false,
            text,
            pending: false,
        };
        let asked = tokio::task::spawn_blocking(move || ask_app(&ai_pipe()?, &call)).await;
        match asked {
            Ok(Ok(Some(answer))) => answer,
            Ok(Ok(None)) => failed(CLOSED.into()),
            Ok(Err(error)) => failed(format!("Não consegui falar com o Coolhead: {error}.")),
            Err(_) => failed("Não consegui falar com o Coolhead.".into()),
        }
    }
}

fn result(answer: AiAnswer) -> CallToolResult {
    let content = vec![ContentBlock::text(answer.text)];
    if answer.ok {
        CallToolResult::success(content)
    } else {
        CallToolResult::error(content)
    }
}

/// O OpenBot usa outras IAs por dentro, então só o nome que ela diz não basta.
fn opened_by_openbot() -> bool {
    let mut processes = HashMap::new();
    // SAFETY: a lista é nossa, a estrutura leva o próprio tamanho e a lista é fechada no fim.
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return false;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(list, &mut entry).is_ok();
        while more {
            let length = entry.szExeFile.iter().position(|c| *c == 0);
            let name = String::from_utf16_lossy(&entry.szExeFile[..length.unwrap_or(0)]);
            processes.insert(entry.th32ProcessID, (entry.th32ParentProcessID, name));
            more = Process32NextW(list, &mut entry).is_ok();
        }
        let _ = CloseHandle(list);
    }
    has_openbot_above(std::process::id(), &processes)
}

fn has_openbot_above(mut id: u32, processes: &HashMap<u32, (u32, String)>) -> bool {
    // O limite evita uma volta sem fim: o Windows reaproveita os números.
    for _ in 0..16 {
        let Some((parent, name)) = processes.get(&id) else {
            return false;
        };
        if name.eq_ignore_ascii_case("OpenBot.exe") {
            return true;
        }
        id = *parent;
    }
    false
}

fn main() -> anyhow::Result<()> {
    if std::io::stdin().is_terminal() {
        eprintln!("Quem abre este programa é a sua IA. No Coolhead, veja Ajustes, Conectar IA.");
        return Ok(());
    }
    let server = Coolhead {
        from_openbot: opened_by_openbot(),
    };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            server.serve(stdio()).await?.waiting().await?;
            Ok(())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openbot_is_found_above_the_ai() {
        let mut processes = HashMap::from([
            (4, (3, "coolhead-mcp.exe".to_owned())),
            (3, (2, "claude.exe".to_owned())),
            (2, (1, "OpenBot.exe".to_owned())),
        ]);
        assert!(has_openbot_above(4, &processes));
        processes.insert(2, (3, "cmd.exe".into()));
        assert!(!has_openbot_above(4, &processes));
    }
}
