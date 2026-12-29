#![windows_subsystem = "windows"]
//! Parte dos ajustes que precisa de administrador. O app abre este programa na hora, com o pedido
//! do Windows; ele faz uma ordem da lista e fecha. A resposta é o código de saída.
//!
//! Com o clock a mais ou a ventoinha, ele avisa que está pronto e continua aberto, tomando conta
//! da placa até o app fechar ou a pessoa desfazer.

use std::process::exit;

use pcmon_tweaks::card::{self, Card, Nvidia};
use pcmon_tweaks::guard::{self, Guard};
use pcmon_tweaks::{Answer, Order, WATCH_READY, restore, startup, system, watch};

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    exit(run(&args) as i32);
}

fn run(args: &[String]) -> Answer {
    if let [verb, seconds] = args
        && verb == guard::TEST
        && WATCH_READY
    {
        return guard::test(seconds);
    }
    match accepted(args) {
        None => Answer::BadOrder,
        Some(Order::Apply {
            turn_on_protection,
            system: tweaks,
            power_mw,
            clock_mhz,
            watch,
        }) => {
            // Sem ter como tomar conta da placa, nem começa.
            let guard = match watch.map(|watch| (watch.wish, Guard::open(watch.app))) {
                None => None,
                Some((wish, Ok(guard))) => Some((wish, guard)),
                Some((_, Err(_))) => return Answer::WatchFailed,
            };
            let answer = restore::create(turn_on_protection);
            if answer != Answer::Done {
                return answer;
            }
            // O app lê cada um depois e diz qual o Windows não aceitou.
            for tweak in tweaks {
                let _ = system::apply(tweak);
            }
            let mut before = None;
            if power_mw.is_some() || clock_mhz.is_some() {
                let answer = on_card(|gpu| {
                    before = gpu.power().ok().map(|power| power.now);
                    card::apply(gpu, power_mw, clock_mhz)
                });
                if answer != Answer::Done {
                    return answer;
                }
            }
            let Some((wish, mut guard)) = guard else {
                return Answer::Done;
            };
            match watch::start(&mut guard, wish) {
                Ok(held) => {
                    held.keep();
                    Answer::Done
                }
                Err(answer) => {
                    // O teste não passou: o resto da placa também volta.
                    if power_mw.is_some() || clock_mhz.is_some() {
                        let before = before.filter(|_| power_mw.is_some());
                        on_card(|gpu| card::undo(gpu, before, clock_mhz.is_some()));
                    }
                    answer
                }
            }
        }
        Some(Order::Undo {
            system: tweaks,
            power_mw,
            clock,
            offset,
            fan,
        }) => {
            // Um que falha não impede o outro de voltar.
            for (tweak, before) in tweaks {
                let _ = system::undo(tweak, before);
            }
            let mut answers = Vec::new();
            if offset || fan {
                answers.push(match Guard::alone() {
                    Ok(mut guard) => watch::undo(&mut guard, offset, fan).err(),
                    Err(_) => Some(Answer::CardRefused),
                });
            }
            if power_mw.is_some() || clock {
                let answer = on_card(|gpu| card::undo(gpu, power_mw, clock));
                answers.push((answer != Answer::Done).then_some(answer));
            }
            answers.into_iter().flatten().next().unwrap_or(Answer::Done)
        }
        Some(Order::Startup { id, value }) => match startup::set_shared(&id, value.as_deref()) {
            Ok(()) => Answer::Done,
            Err(_) => Answer::StartupRefused,
        },
    }
}

/// Uma ordem com o que ainda está desligado é recusada inteira, antes de qualquer mudança.
fn accepted(args: &[String]) -> Option<Order> {
    Order::parse(args).filter(|order| WATCH_READY || !order.is_watched())
}

fn on_card(work: impl FnOnce(&mut Nvidia) -> Result<(), Answer>) -> Answer {
    match Nvidia::open().map(|mut gpu| work(&mut gpu)) {
        Some(Ok(())) => Answer::Done,
        Some(Err(answer)) => answer,
        None => Answer::CardRefused,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_offset_and_the_fan_stay_locked() {
        let accepts = |text: &str| {
            let args: Vec<String> = text.split(' ').map(String::from).collect();
            accepted(&args).is_some()
        };
        for order in [
            "aplicar placa-energia=100000",
            "aplicar placa-clock=2175",
            "aplicar placa-energia=100000 placa-clock=2175",
            "voltar placa-energia=115000 placa-clock=livre",
        ] {
            assert!(accepts(order), "{order}");
        }
        for order in [
            "aplicar placa-nucleo=45 vigia=4",
            "aplicar placa-ventoinha=60 vigia=4",
            "aplicar placa-energia=100000 placa-nucleo=45 vigia=4",
            "voltar placa-nucleo=livre",
            "voltar placa-ventoinha=livre",
            "voltar placa-clock=livre placa-ventoinha=livre",
        ] {
            assert_eq!(accepts(order), WATCH_READY, "{order}");
        }
        if !WATCH_READY {
            let test = [guard::TEST, "1"].map(String::from);
            assert_eq!(run(&test), Answer::BadOrder);
        }
    }
}
