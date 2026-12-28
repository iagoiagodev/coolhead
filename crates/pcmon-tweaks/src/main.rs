#![windows_subsystem = "windows"]
//! Parte dos ajustes que precisa de administrador. O app abre este programa na hora, com o pedido
//! do Windows; ele faz uma ordem da lista e fecha. A resposta é o código de saída.

use std::process::exit;

use pcmon_tweaks::card::{self, Nvidia};
use pcmon_tweaks::{Answer, CARD_READY, Order, restore, startup, system};

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    exit(run(&args) as i32);
}

fn run(args: &[String]) -> Answer {
    match Order::parse(args) {
        None => Answer::BadOrder,
        Some(order) if order.is_card() && !CARD_READY => Answer::BadOrder,
        Some(Order::Apply {
            turn_on_protection,
            system: tweaks,
            power_mw,
            clock_mhz,
        }) => {
            let answer = restore::create(turn_on_protection);
            if answer != Answer::Done {
                return answer;
            }
            // O app lê cada um depois e diz qual o Windows não aceitou.
            for tweak in tweaks {
                let _ = system::apply(tweak);
            }
            if power_mw.is_some() || clock_mhz.is_some() {
                return on_card(|gpu| card::apply(gpu, power_mw, clock_mhz));
            }
            Answer::Done
        }
        Some(Order::Undo {
            system: tweaks,
            power_mw,
            clock,
        }) => {
            // Um que falha não impede o outro de voltar.
            for (tweak, before) in tweaks {
                let _ = system::undo(tweak, before);
            }
            if power_mw.is_some() || clock {
                return on_card(|gpu| card::undo(gpu, power_mw, clock));
            }
            Answer::Done
        }
        Some(Order::Startup { id, value }) => match startup::set_shared(&id, value.as_deref()) {
            Ok(()) => Answer::Done,
            Err(_) => Answer::StartupRefused,
        },
    }
}

fn on_card(work: impl FnOnce(&mut Nvidia) -> Result<(), Answer>) -> Answer {
    match Nvidia::open().map(|mut gpu| work(&mut gpu)) {
        Some(Ok(())) => Answer::Done,
        Some(Err(answer)) => answer,
        None => Answer::CardRefused,
    }
}
