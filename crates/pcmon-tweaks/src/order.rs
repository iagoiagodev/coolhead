//! O que o app pode pedir ao programa com permissão de administrador, e o que ele responde.

/// Nada além disto é aceito: nem chave, nem arquivo, nem comando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Order {
    /// Cria e confere o ponto de restauração. Só depois mexe na placa, se pedido.
    Apply {
        turn_on_protection: bool,
        power_mw: Option<u32>,
        clock_mhz: Option<u32>,
    },
    /// Devolve a placa ao que era. `clock` solta o teto.
    Undo { power_mw: Option<u32>, clock: bool },
}

const APPLY: &str = "aplicar";
const UNDO: &str = "voltar";
const PROTECTION: &str = "ligar-protecao";
const POWER: &str = "placa-energia=";
const CLOCK: &str = "placa-clock=";
const FREE: &str = "placa-clock=livre";

impl Order {
    /// Mexe na placa de vídeo.
    pub fn is_card(&self) -> bool {
        match self {
            Self::Apply {
                power_mw,
                clock_mhz,
                ..
            } => power_mw.is_some() || clock_mhz.is_some(),
            Self::Undo { .. } => true,
        }
    }

    pub fn to_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        match self {
            Self::Apply {
                turn_on_protection,
                power_mw,
                clock_mhz,
            } => {
                args.push(APPLY.into());
                if *turn_on_protection {
                    args.push(PROTECTION.into());
                }
                args.extend(power_mw.map(|mw| format!("{POWER}{mw}")));
                args.extend(clock_mhz.map(|mhz| format!("{CLOCK}{mhz}")));
            }
            Self::Undo { power_mw, clock } => {
                args.push(UNDO.into());
                args.extend(power_mw.map(|mw| format!("{POWER}{mw}")));
                if *clock {
                    args.push(FREE.into());
                }
            }
        }
        args
    }

    /// `None` se houver qualquer coisa fora da lista, repetida ou faltando.
    pub fn parse(args: &[String]) -> Option<Self> {
        let (verb, rest) = args.split_first()?;
        let mut order = match verb.as_str() {
            APPLY => Self::Apply {
                turn_on_protection: false,
                power_mw: None,
                clock_mhz: None,
            },
            UNDO => Self::Undo {
                power_mw: None,
                clock: false,
            },
            _ => return None,
        };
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
                Self::Undo { clock, .. } if arg == FREE && !*clock => *clock = true,
                _ => return None,
            }
        }
        let nothing = Self::Undo {
            power_mw: None,
            clock: false,
        };
        (order != nothing).then_some(order)
    }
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
    /// A placa recusou ou o valor passa dos nossos limites. A placa voltou ao que era.
    CardRefused = 13,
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
                power_mw: None,
                clock_mhz: None,
            },
            Order::Apply {
                turn_on_protection: true,
                power_mw: Some(100_000),
                clock_mhz: Some(2790),
            },
            Order::Undo {
                power_mw: Some(115_000),
                clock: true,
            },
            Order::Undo {
                power_mw: None,
                clock: true,
            },
        ];
        for order in orders {
            assert_eq!(Order::parse(&order.to_args()), Some(order));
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
            "aplicar placa-ventoinha=100",
            "voltar ligar-protecao",
            "voltar placa-clock=2000",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
        assert_eq!(Answer::from_code(12), Answer::NoPoint);
        assert_eq!(Answer::from_code(0xC000_0005), Answer::Crashed);
    }
}
