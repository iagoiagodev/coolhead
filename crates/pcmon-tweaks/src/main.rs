#![windows_subsystem = "windows"]
//! Parte dos ajustes que precisa de administrador. O app abre este programa na hora, com o pedido
//! do Windows; ele faz uma ordem da lista e fecha. A resposta é o código de saída.

use std::process::exit;

use pcmon_tweaks::card::{self, Nvidia};
use pcmon_tweaks::{Answer, CARD_READY, Order, restore};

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
            power_mw,
            clock_mhz,
        }) => {
            let answer = restore::create(turn_on_protection);
            if answer != Answer::Done || (power_mw.is_none() && clock_mhz.is_none()) {
                return answer;
            }
            on_card(|gpu| card::apply(gpu, power_mw, clock_mhz))
        }
        Some(Order::Undo { power_mw, clock }) => on_card(|gpu| card::undo(gpu, power_mw, clock)),
    }
}

fn on_card(work: impl FnOnce(&mut Nvidia) -> anyhow::Result<()>) -> Answer {
    match Nvidia::open().map(|mut gpu| work(&mut gpu)) {
        Some(Ok(())) => Answer::Done,
        _ => Answer::CardRefused,
    }
}
