#![windows_subsystem = "windows"]
//! Parte dos ajustes que precisa de administrador. O app abre este programa na hora, com o pedido
//! do Windows; ele faz uma ordem da lista e fecha. A resposta é o código de saída.

use std::process::exit;

use pcmon_tweaks::card::{self, Nvidia};
use pcmon_tweaks::{Answer, CARD_READY, Order, network, restore};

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
            ipv4,
            power_mw,
            clock_mhz,
        }) => {
            let mut answer = restore::create(turn_on_protection);
            if answer == Answer::Done && ipv4 {
                answer = on_network(network::prefer_ipv4());
            }
            if answer == Answer::Done && (power_mw.is_some() || clock_mhz.is_some()) {
                answer = on_card(|gpu| card::apply(gpu, power_mw, clock_mhz));
            }
            answer
        }
        Some(Order::Undo {
            ipv4,
            power_mw,
            clock,
        }) => {
            // Um que falha não impede o outro de voltar.
            let network = ipv4.map_or(Answer::Done, |before| on_network(network::undo(before)));
            let card = if power_mw.is_some() || clock {
                on_card(|gpu| card::undo(gpu, power_mw, clock))
            } else {
                Answer::Done
            };
            if network == Answer::Done {
                card
            } else {
                network
            }
        }
    }
}

fn on_network(result: anyhow::Result<()>) -> Answer {
    match result {
        Ok(()) => Answer::Done,
        Err(_) => Answer::NetworkRefused,
    }
}

fn on_card(work: impl FnOnce(&mut Nvidia) -> anyhow::Result<()>) -> Answer {
    match Nvidia::open().map(|mut gpu| work(&mut gpu)) {
        Some(Ok(())) => Answer::Done,
        _ => Answer::CardRefused,
    }
}
