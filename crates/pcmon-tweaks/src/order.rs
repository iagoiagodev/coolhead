//! O que o app pode pedir ao programa com permissão de administrador, e o que ele responde.

use crate::watch::Wish;
use crate::{SYSTEM, Tweak, Value, system};

/// Nada além disto é aceito: nem chave, nem arquivo, nem comando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    /// Cria e confere o ponto de restauração. Só depois faz os ajustes pedidos.
    Apply {
        turn_on_protection: bool,
        /// Os que valem para o PC inteiro.
        system: Vec<Tweak>,
        power_mw: Option<u32>,
        clock_mhz: Option<u32>,
        /// Os que só valem com o Coolhead aberto. O programa liga, testa e continua aberto.
        watch: Option<Watch>,
    },
    /// Devolve cada um ao que era. `clock` solta o teto da placa; `offset` e `fan`, o que ficou
    /// sem ninguém tomando conta.
    Undo {
        system: Vec<(Tweak, Value)>,
        power_mw: Option<u32>,
        clock: bool,
        offset: bool,
        fan: bool,
    },
    /// Liga ou desliga um programa que abre com o Windows em todas as contas. O programa tem de
    /// estar na lista de [`crate::startup`]. `None` apaga a chave.
    Startup { id: String, value: Option<Vec<u8>> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watch {
    pub wish: Wish,
    /// O processo do Coolhead: quando ele fecha, a placa volta ao de fábrica.
    pub app: u32,
}

const APPLY: &str = "aplicar";
const UNDO: &str = "voltar";
const STARTUP: &str = "inicializacao";
const PROTECTION: &str = "ligar-protecao";
const MISSING: &str = "apagar";
const POWER: &str = "placa-energia=";
const CLOCK: &str = "placa-clock=";
const FREE: &str = "placa-clock=livre";
const OFFSET: &str = "placa-nucleo=";
const FREE_OFFSET: &str = "placa-nucleo=livre";
const FAN: &str = "placa-ventoinha=";
const FREE_FAN: &str = "placa-ventoinha=livre";
const APP: &str = "vigia=";

impl Order {
    /// Mexe na placa de vídeo.
    pub fn is_card(&self) -> bool {
        match self {
            Self::Apply {
                power_mw,
                clock_mhz,
                ..
            } => power_mw.is_some() || clock_mhz.is_some() || self.is_watched(),
            Self::Undo {
                power_mw, clock, ..
            } => power_mw.is_some() || *clock || self.is_watched(),
            Self::Startup { .. } => false,
        }
    }

    /// Mexe no clock a mais ou na ventoinha.
    pub fn is_watched(&self) -> bool {
        match self {
            Self::Apply { watch, .. } => watch.is_some(),
            Self::Undo { offset, fan, .. } => *offset || *fan,
            Self::Startup { .. } => false,
        }
    }

    pub fn to_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        match self {
            Self::Apply {
                turn_on_protection,
                system,
                power_mw,
                clock_mhz,
                watch,
            } => {
                args.push(APPLY.into());
                if *turn_on_protection {
                    args.push(PROTECTION.into());
                }
                args.extend(system.iter().map(|tweak| name(*tweak).into()));
                args.extend(power_mw.map(|mw| format!("{POWER}{mw}")));
                args.extend(clock_mhz.map(|mhz| format!("{CLOCK}{mhz}")));
                if let Some(Watch { wish, app }) = watch {
                    args.extend(wish.offset.map(|mhz| format!("{OFFSET}{mhz}")));
                    args.extend(wish.fan.map(|percent| format!("{FAN}{percent}")));
                    args.push(format!("{APP}{app}"));
                }
            }
            Self::Undo {
                system,
                power_mw,
                clock,
                offset,
                fan,
            } => {
                args.push(UNDO.into());
                args.extend(system.iter().map(|(tweak, before)| match before {
                    Value::Number(before) => format!("{}={before}", name(*tweak)),
                    _ => format!("{}={MISSING}", name(*tweak)),
                }));
                args.extend(power_mw.map(|mw| format!("{POWER}{mw}")));
                let free = [(clock, FREE), (offset, FREE_OFFSET), (fan, FREE_FAN)];
                let free = free.into_iter().filter(|(wanted, _)| **wanted);
                args.extend(free.map(|(_, arg)| arg.into()));
            }
            // Em números, um nome com espaço ou aspas não vira outro pedido.
            Self::Startup { id, value } => args.extend([
                STARTUP.into(),
                to_hex(id.as_bytes()),
                value.as_deref().map_or(MISSING.into(), to_hex),
            ]),
        }
        args
    }

    /// `None` se houver qualquer coisa fora da lista, repetida ou faltando.
    pub fn parse(args: &[String]) -> Option<Self> {
        let (verb, rest) = args.split_first()?;
        let mut order = match verb.as_str() {
            APPLY => Self::Apply {
                turn_on_protection: false,
                system: Vec::new(),
                power_mw: None,
                clock_mhz: None,
                watch: None,
            },
            UNDO if !rest.is_empty() => Self::Undo {
                system: Vec::new(),
                power_mw: None,
                clock: false,
                offset: false,
                fan: false,
            },
            STARTUP => {
                let [id, value] = rest else { return None };
                return Some(Self::Startup {
                    id: String::from_utf8(from_hex(id)?).ok()?,
                    value: match value.as_str() {
                        MISSING => None,
                        value => Some(from_hex(value)?),
                    },
                });
            }
            _ => return None,
        };
        let (mut wish, mut app) = (Wish::default(), None);
        for arg in rest {
            let number = |prefix| arg.strip_prefix(prefix)?.parse::<u32>().ok();
            match &mut order {
                Self::Apply {
                    turn_on_protection, ..
                } if arg == PROTECTION && !*turn_on_protection => *turn_on_protection = true,
                Self::Apply {
                    power_mw: slot @ None,
                    ..
                }
                | Self::Undo {
                    power_mw: slot @ None,
                    ..
                } if number(POWER).is_some() => *slot = number(POWER),
                Self::Apply {
                    clock_mhz: slot @ None,
                    ..
                } if number(CLOCK).is_some() => *slot = number(CLOCK),
                Self::Apply { .. } if wish.offset.is_none() && number(OFFSET).is_some() => {
                    wish.offset = number(OFFSET);
                }
                Self::Apply { .. } if wish.fan.is_none() && number(FAN).is_some() => {
                    wish.fan = number(FAN);
                }
                Self::Apply { .. } if app.is_none() && number(APP).is_some() => app = number(APP),
                Self::Undo { clock, .. } if arg == FREE && !*clock => *clock = true,
                Self::Undo { offset, .. } if arg == FREE_OFFSET && !*offset => *offset = true,
                Self::Undo { fan, .. } if arg == FREE_FAN && !*fan => *fan = true,
                Self::Apply { system, .. } => {
                    let tweak = tweak(arg)?;
                    if system.contains(&tweak) {
                        return None;
                    }
                    system.push(tweak);
                }
                Self::Undo { system, .. } => {
                    let (tweak, before) = before(arg)?;
                    if system.iter().any(|(other, _)| *other == tweak) {
                        return None;
                    }
                    system.push((tweak, before));
                }
                Self::Startup { .. } => return None,
            }
        }
        if let Self::Apply { watch, .. } = &mut order {
            // Sem alguém para vigiar não há ajuste, e o contrário também não.
            *watch = match app {
                Some(app) if wish != Wish::default() => Some(Watch { wish, app }),
                None if wish == Wish::default() => None,
                _ => return None,
            };
        }
        Some(order)
    }
}

fn name(tweak: Tweak) -> &'static str {
    let found = SYSTEM.iter().find(|(other, _)| *other == tweak);
    found.map_or("", |(_, name)| name)
}

fn tweak(name: &str) -> Option<Tweak> {
    let found = SYSTEM.iter().find(|(_, other)| *other == name);
    found.map(|(tweak, _)| *tweak)
}

/// Um ajuste e o valor que ele tinha, como `ipv4=1` ou `atividades=apagar`.
fn before(arg: &str) -> Option<(Tweak, Value)> {
    let (name, value) = arg.split_once('=')?;
    let tweak = tweak(name)?;
    let value = match value {
        MISSING => Value::Missing,
        value => Value::Number(value.parse().ok()?),
    };
    system::could_be_before(tweak, value).then_some((tweak, value))
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<_>> = text.chars().map(|digit| digit.to_digit(16)).collect();
    let digits = digits.filter(|digits| !digits.is_empty() && digits.len().is_multiple_of(2))?;
    let (pairs, _) = digits.as_chunks::<2>();
    Some(pairs.iter().map(|[a, b]| (a * 16 + b) as u8).collect())
}

/// O código de saída do programa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Answer {
    Done = 0,
    /// Ordem fora da lista.
    BadOrder = 2,
    /// A Proteção do Sistema está desligada no disco do Windows. Nada mudou.
    ProtectionOff = 10,
    /// Este Windows não tem ponto de restauração. Nada mudou.
    NoRestore = 11,
    /// O ponto foi pedido e não apareceu na lista do Windows. Nada mudou.
    NoPoint = 12,
    /// Não achei a placa. Nada mudou nela.
    CardRefused = 13,
    /// O Windows não aceitou a troca de um programa que abre com ele.
    StartupRefused = 14,
    /// O limite de energia não entrou ou passa dos nossos limites. A placa voltou ao que era.
    PowerRefused = 15,
    /// O mesmo, com o teto de clock.
    ClockRefused = 16,
    /// Não deu para anotar o teto no Windows, e sem isso não há Desfazer. A placa voltou ao que era.
    NoteFailed = 17,
    /// O clock a mais não entrou ou passa dos nossos limites. A placa voltou ao de fábrica.
    OffsetRefused = 18,
    /// O mesmo, com a ventoinha.
    FanRefused = 19,
    /// Outro programa já mexe na placa.
    CardBusy = 20,
    TooHot = 21,
    /// A placa errou ou falhou no teste. Voltou ao de fábrica.
    Unstable = 22,
    /// A placa falhou no teste antes de qualquer ajuste. Nada mudou nela.
    TestFailed = 23,
    /// A pessoa parou o teste, ou o PC dormiu. A placa voltou ao de fábrica.
    Stopped = 24,
    /// Não deu para tomar conta da placa. Ela ficou no de fábrica.
    WatchFailed = 25,
    /// O Windows não abriu o programa, a pessoa recusou, ou ele caiu no meio.
    Refused = 100,
    Crashed = 101,
}

impl Answer {
    pub fn from_code(code: u32) -> Self {
        [
            Self::Done,
            Self::BadOrder,
            Self::ProtectionOff,
            Self::NoRestore,
            Self::NoPoint,
            Self::CardRefused,
            Self::StartupRefused,
            Self::PowerRefused,
            Self::ClockRefused,
            Self::NoteFailed,
            Self::OffsetRefused,
            Self::FanRefused,
            Self::CardBusy,
            Self::TooHot,
            Self::Unstable,
            Self::TestFailed,
            Self::Stopped,
            Self::WatchFailed,
        ]
        .into_iter()
        .find(|answer| *answer as u32 == code)
        .unwrap_or(Self::Crashed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Option<Order> {
        Order::parse(&text.split(' ').map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn orders_survive_the_command_line() {
        let orders = [
            Order::Apply {
                turn_on_protection: false,
                system: Vec::new(),
                power_mw: None,
                clock_mhz: None,
                watch: None,
            },
            Order::Apply {
                turn_on_protection: true,
                system: SYSTEM.map(|(tweak, _)| tweak).into(),
                power_mw: Some(100_000),
                clock_mhz: Some(2790),
                watch: Some(Watch {
                    wish: Wish {
                        offset: Some(45),
                        fan: Some(60),
                    },
                    app: 1234,
                }),
            },
            Order::Apply {
                turn_on_protection: false,
                system: Vec::new(),
                power_mw: None,
                clock_mhz: None,
                watch: Some(Watch {
                    wish: Wish {
                        offset: None,
                        fan: Some(60),
                    },
                    app: 1,
                }),
            },
            Order::Undo {
                system: SYSTEM.map(|(tweak, _)| (tweak, Value::Missing)).into(),
                power_mw: Some(115_000),
                clock: true,
                offset: true,
                fan: true,
            },
            Order::Undo {
                system: vec![
                    (Tweak::PreferIpv4, Value::Number(0x11)),
                    (Tweak::UpdateSharing, Value::Number(3)),
                ],
                power_mw: None,
                clock: false,
                offset: false,
                fan: true,
            },
            Order::Undo {
                system: Vec::new(),
                power_mw: None,
                clock: true,
                offset: false,
                fan: false,
            },
            Order::Startup {
                id: r#"Todos\Run\Ação "x" ligar-protecao"#.into(),
                value: Some(vec![3, 0, 255]),
            },
            Order::Startup {
                id: r"Todos\Run32\a".into(),
                value: None,
            },
        ];
        for order in orders {
            let args = order.to_args();
            // Juntos na linha de comando, continuam separados.
            assert!(args.iter().all(|arg| !arg.contains([' ', '"'])));
            assert_eq!(Order::parse(&args), Some(order));
        }
    }

    #[test]
    fn anything_outside_the_list_is_refused() {
        for text in [
            "",
            "ligar",
            "voltar",
            "aplicar HKLM\\Software",
            "aplicar placa-energia=-1",
            "aplicar placa-energia=1 placa-energia=2",
            "aplicar placa-clock=livre",
            // Sem o vigia, ou o vigia sem nada para vigiar.
            "aplicar placa-ventoinha=100",
            "aplicar placa-nucleo=45",
            "aplicar vigia=1",
            "aplicar placa-nucleo=-45 vigia=1",
            "aplicar placa-nucleo=45 placa-nucleo=60 vigia=1",
            "aplicar placa-nucleo=45 vigia=1 vigia=2",
            "aplicar placa-nucleo=livre vigia=1",
            "aplicar placa-memoria=100 vigia=1",
            "voltar placa-nucleo=0",
            "voltar placa-ventoinha=60",
            "voltar vigia=1",
            "provar 30",
            "voltar ligar-protecao",
            "voltar placa-clock=2000",
            "aplicar ipv4=0",
            "aplicar ipv4 ipv4",
            "aplicar atividades atividades",
            "aplicar modo-jogo",
            "voltar ipv4",
            "voltar ipv4=32",
            "voltar ipv4=0 ipv4=apagar",
            "voltar ipv4=-1",
            "voltar atividades=0",
            "voltar entrega=0",
            "voltar modo-jogo=apagar",
            "inicializacao",
            "inicializacao 61",
            "inicializacao 6 apagar",
            "inicializacao zz apagar",
            "inicializacao ff apagar",
            "inicializacao 61 ",
            "inicializacao 61 03 03",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
        assert_eq!(Answer::from_code(12), Answer::NoPoint);
        for answer in [
            Answer::PowerRefused,
            Answer::ClockRefused,
            Answer::NoteFailed,
            Answer::OffsetRefused,
            Answer::FanRefused,
            Answer::CardBusy,
            Answer::TooHot,
            Answer::Unstable,
            Answer::TestFailed,
            Answer::Stopped,
            Answer::WatchFailed,
        ] {
            assert_eq!(Answer::from_code(answer as u32), answer);
        }
        assert_eq!(Answer::from_code(0xC000_0005), Answer::Crashed);
    }
}
