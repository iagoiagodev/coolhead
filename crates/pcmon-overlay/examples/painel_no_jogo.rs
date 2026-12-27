//! Mostra o painel num jogo já aberto, para teste: `painel_no_jogo <pid> <dll> [segundos]`.
//! Diz se há um programa em tela cheia exclusiva. Só use com jogo offline e sem anti-cheat.

use std::path::Path;
use std::time::Duration;

#[link(name = "gdi32")]
unsafe extern "system" {
    /// 1 quando um programa é dono da tela de verdade, sem o Windows compor a imagem no meio.
    fn D3DKMTCheckExclusiveOwnership() -> u8;
}
fn main() {
    let args: Vec<String> = std::env::args().collect();
    let pid = args[1].parse().expect("pid");
    let seconds: u32 = args
        .get(3)
        .map_or(20, |text| text.parse().expect("segundos"));
    let panel = pcmon_overlay::attach(pid, Path::new(&args[2])).expect("o painel não entrou");
    for second in 1..=seconds {
        panel.set_text(&format!("Coolhead\nTeste do painel\n{second} s"));
        // SAFETY: a chamada não recebe ponteiros.
        let exclusive = unsafe { D3DKMTCheckExclusiveOwnership() } == 1;
        println!("{second} s, tela cheia exclusiva: {exclusive}");
        std::thread::sleep(Duration::from_secs(1));
    }
}
