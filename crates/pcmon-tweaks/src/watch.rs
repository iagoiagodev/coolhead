//! Clock e ventoinha da placa NVIDIA, com alguém tomando conta.
//!
//! Os dois só valem enquanto o Coolhead está aberto. Quem escreve é o `coolhead-ajustes`, que
//! continua aberto como vigia: se o app fechar ou cair, se a placa esquentar, falhar ou se o PC
//! dormir, ele devolve a placa ao de fábrica e anota o motivo. O valor de antes é sempre o de
//! fábrica: se outro programa já mexe na placa, o ajuste é recusado.

use std::thread::sleep;
use std::time::{Duration, Instant};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::card::Range;
use crate::{Answer, Tweak};

/// O que a pessoa escolheu. Pelo menos um dos dois.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Wish {
    /// MHz a mais no processador da placa.
    pub offset: Option<u32>,
    /// Velocidade fixa da ventoinha, em %.
    pub fan: Option<u32>,
}

/// Quanto o clock está fora do de fábrica e o que o driver aceita, em MHz.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offset {
    pub now: i32,
    pub min: i32,
    pub max: i32,
}

/// Em %. `manual`: alguém tirou a ventoinha do automático.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fan {
    pub now: u32,
    pub manual: bool,
    pub min: u32,
    pub max: u32,
}

/// Em °C. `limit`: onde a placa começa a se segurar sozinha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Heat {
    pub now: u32,
    pub limit: u32,
}

const OFFSET_STEP: u32 = 15;
const OFFSET_MAX: u32 = 90;
const FAN_STEP: u32 = 5;
/// Abaixo disto a ventoinha fixa poderia não dar conta de um jogo pesado.
const FAN_FLOOR: u32 = 40;

/// De 15 a 90 MHz. O driver aceita mais de 1000, o que não quer dizer que a placa aguente.
pub fn offset_range(offset: &Offset) -> Option<Range> {
    let driver = u32::try_from(offset.max).unwrap_or(0);
    let max = driver.min(OFFSET_MAX) / OFFSET_STEP * OFFSET_STEP;
    (max >= OFFSET_STEP && offset.min <= 0).then_some(Range {
        min: OFFSET_STEP,
        max,
        step: OFFSET_STEP,
        suggested: max.min(45),
    })
}

/// De 40% (ou do mínimo da placa, se for maior) até o máximo.
pub fn fan_range(fan: &Fan) -> Option<Range> {
    let min = fan.min.max(FAN_FLOOR).next_multiple_of(FAN_STEP);
    let max = fan.max.min(100) / FAN_STEP * FAN_STEP;
    (min < max).then(|| Range {
        min,
        max,
        step: FAN_STEP,
        suggested: 60.clamp(min, max),
    })
}

/// Por que um ajuste vigiado acabou sem a pessoa desfazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u32)]
pub enum End {
    /// O Coolhead fechou ou caiu.
    Closed = 1,
    Hot = 2,
    /// O driver registrou uma falha, ou a placa parou de responder.
    Card = 3,
    /// Outro programa mexeu na placa.
    Other = 4,
    /// O PC dormiu.
    Slept = 5,
    /// O PC reiniciou ou desligou de repente. Quem descobre é o app, ao abrir de novo.
    Restarted = 6,
}

impl End {
    pub(crate) fn from_code(code: u32) -> Option<Self> {
        [
            Self::Closed,
            Self::Hot,
            Self::Card,
            Self::Other,
            Self::Slept,
        ]
        .into_iter()
        .find(|end| *end as u32 == code)
    }
}

/// O que aconteceu desde a última olhada.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tick {
    /// O Coolhead não está mais aberto.
    pub closed: bool,
    pub slept: bool,
}

/// A placa e o que está em volta dela, ou de mentira nos testes.
pub trait Post {
    fn offset(&self) -> Result<Offset>;
    fn set_offset(&mut self, mhz: u32) -> Result<()>;
    fn fan(&self) -> Result<Fan>;
    fn set_fan(&mut self, percent: u32) -> Result<()>;
    /// Devolve a ventoinha ao automático da placa.
    fn free_fan(&mut self) -> Result<()>;
    fn heat(&self) -> Result<Heat>;
    /// Abre de novo a ligação com o driver, que pode ter caído junto com a placa.
    fn reopen(&mut self);
    /// O driver registrou uma falha da placa desde que o vigia abriu.
    fn failed(&mut self) -> bool;
    /// Anota no Windows que o ajuste está valendo (`None`) ou por que acabou.
    fn note(&mut self, tweak: Tweak, end: Option<End>) -> Result<()>;
    /// Espera um instante. Volta na hora se o Coolhead fechar.
    fn tick(&mut self) -> Tick;
    /// A pessoa pediu para parar este ajuste.
    fn stopped(&self, tweak: Tweak) -> bool;
    fn begin_test(&mut self, duration: Duration) -> Result<()>;
    /// `None`: ainda testando.
    fn test_result(&mut self) -> Option<bool>;
    fn end_test(&mut self);
    /// Avisa o app que tudo ligou e passou no teste.
    fn ready(&mut self);
}

/// Com a placa de fábrica. Se nem assim passa, o problema não é o ajuste.
const FACTORY_TEST: Duration = Duration::from_secs(15);
const STEP_TEST: Duration = Duration::from_secs(30);
const LAST_TEST: Duration = Duration::from_secs(60);
/// A placa volta ao de fábrica estes graus antes de começar a se segurar.
const HEAT_MARGIN: u32 = 3;
/// Leituras ruins seguidas: uma só pode ser engano do sensor.
const STRIKES: u32 = 3;
/// Quanto a placa pode demorar para mostrar o valor pedido.
const SETTLE: Duration = Duration::from_secs(2);
/// A velocidade lida pode sair um pouco diferente da pedida.
const FAN_SLACK: u32 = 3;
const RETRIES: u32 = 10;

/// O que o vigia segura. Ao sair, de qualquer jeito, devolve a placa ao de fábrica.
pub struct Held<'a> {
    post: &'a mut dyn Post,
    wish: Wish,
    offset: Option<u32>,
    fan: Option<u32>,
    strikes: u32,
}

/// Confere, liga e testa passo a passo. Se algo falhar, a placa volta ao de fábrica.
pub fn start<'a>(post: &'a mut dyn Post, wish: Wish) -> Result<Held<'a>, Answer> {
    // Confere tudo antes de mexer em qualquer coisa.
    if let Some(mhz) = wish.offset {
        let offset = post.offset().map_err(|_| Answer::OffsetRefused)?;
        let range = offset_range(&offset).ok_or(Answer::OffsetRefused)?;
        if !range.contains(mhz) {
            return Err(Answer::OffsetRefused);
        }
        if offset.now != 0 {
            return Err(Answer::CardBusy);
        }
    }
    if let Some(percent) = wish.fan {
        let fan = post.fan().map_err(|_| Answer::FanRefused)?;
        let range = fan_range(&fan).ok_or(Answer::FanRefused)?;
        if !range.contains(percent) {
            return Err(Answer::FanRefused);
        }
        if fan.manual {
            return Err(Answer::CardBusy);
        }
    }
    let mut held = Held {
        post,
        wish,
        offset: None,
        fan: None,
        strikes: 0,
    };
    // Sem temperatura não há como tomar conta.
    held.post.heat().map_err(|_| Answer::WatchFailed)?;
    if let Some(end) = held.glance(true) {
        return Err(answer(end));
    }
    if let Some(percent) = wish.fan {
        held.turn_fan(percent)?;
    }
    if let Some(mhz) = wish.offset {
        if !held.test(FACTORY_TEST)? {
            return Err(Answer::TestFailed);
        }
        for step in (OFFSET_STEP..=mhz).step_by(OFFSET_STEP as usize) {
            held.raise(step)?;
            let duration = if step == mhz { LAST_TEST } else { STEP_TEST };
            if !held.test(duration)? {
                return Err(Answer::Unstable);
            }
        }
    }
    held.post.ready();
    Ok(held)
}

fn answer(end: End) -> Answer {
    match end {
        End::Hot => Answer::TooHot,
        End::Card | End::Restarted => Answer::Unstable,
        End::Other => Answer::CardBusy,
        End::Closed | End::Slept => Answer::Stopped,
    }
}

impl Held<'_> {
    fn turn_fan(&mut self, percent: u32) -> Result<(), Answer> {
        // A anotação vem antes: se o vigia cair aqui, o app ainda sabe o que houve.
        self.post
            .note(Tweak::FanSpeed, None)
            .map_err(|_| Answer::NoteFailed)?;
        self.fan = Some(percent);
        self.post.set_fan(percent).map_err(|_| Answer::FanRefused)?;
        self.settle(|held| held.fan_is_ours() == Some(true))
            .ok_or(Answer::FanRefused)
    }

    fn raise(&mut self, mhz: u32) -> Result<(), Answer> {
        self.post
            .note(Tweak::ClockOffset, None)
            .map_err(|_| Answer::NoteFailed)?;
        self.offset = Some(mhz);
        self.post
            .set_offset(mhz)
            .map_err(|_| Answer::OffsetRefused)?;
        self.settle(|held| held.offset_is_ours() == Some(true))
            .ok_or(Answer::OffsetRefused)
    }

    fn settle(&self, ready: impl Fn(&Self) -> bool) -> Option<()> {
        let start = Instant::now();
        while !ready(self) {
            if start.elapsed() > SETTLE {
                return None;
            }
            sleep(Duration::from_millis(50));
        }
        Some(())
    }

    /// `None`: não deu para ler.
    fn offset_is_ours(&self) -> Option<bool> {
        let now = self.post.offset().ok()?.now;
        Some(self.offset.is_none_or(|mhz| now == mhz as i32))
    }

    fn fan_is_ours(&self) -> Option<bool> {
        let fan = self.post.fan().ok()?;
        let ours = |percent| fan.manual && fan.now.abs_diff(percent) <= FAN_SLACK;
        Some(self.fan.is_none_or(ours))
    }

    /// Uma olhada em tudo que obriga a parar. Durante o teste, parar um dos ajustes também conta.
    fn glance(&mut self, testing: bool) -> Option<End> {
        let tick = self.post.tick();
        let stopped = |wanted: Option<u32>, tweak| wanted.is_some() && self.post.stopped(tweak);
        let stopped = stopped(self.wish.offset, Tweak::ClockOffset)
            || stopped(self.wish.fan, Tweak::FanSpeed);
        if tick.closed || (testing && stopped) {
            return Some(End::Closed);
        }
        if tick.slept {
            return Some(End::Slept);
        }
        if self.post.failed() {
            return Some(End::Card);
        }
        let end = match self.post.heat() {
            Ok(heat) if heat.now + HEAT_MARGIN < heat.limit => {
                self.strikes = 0;
                return None;
            }
            Ok(_) => End::Hot,
            Err(_) => End::Card,
        };
        self.strikes += 1;
        (self.strikes >= STRIKES).then_some(end)
    }

    fn test(&mut self, duration: Duration) -> Result<bool, Answer> {
        self.post
            .begin_test(duration)
            .map_err(|_| Answer::WatchFailed)?;
        let result = loop {
            if let Some(end) = self.glance(true) {
                break Err(answer(end));
            }
            if let Some(steady) = self.post.test_result() {
                break Ok(steady);
            }
        };
        self.post.end_test();
        result
    }

    /// Toma conta até não sobrar nada para segurar.
    pub fn keep(mut self) {
        while self.offset.is_some() || self.fan.is_some() {
            if let Some(end) = self.glance(false) {
                self.release_all(end);
                return;
            }
            if self.offset.is_some() {
                if self.post.stopped(Tweak::ClockOffset) {
                    self.release_offset(End::Closed);
                } else if self.offset_is_ours() == Some(false) {
                    self.release_offset(End::Other);
                }
            }
            if self.fan.is_some() {
                if self.post.stopped(Tweak::FanSpeed) {
                    self.release_fan(End::Closed);
                } else if self.fan_is_ours() == Some(false) {
                    self.release_fan(End::Other);
                }
            }
        }
    }

    fn release_all(&mut self, end: End) {
        self.release_offset(end);
        self.release_fan(end);
    }

    // O que outro programa pôs por cima é dele. Sem conseguir devolver, a anotação continua dizendo
    // que vale, e o app oferece o Desfazer.
    fn release_offset(&mut self, end: End) {
        if self.offset.take().is_some() && (end == End::Other || free_offset(self.post)) {
            let _ = self.post.note(Tweak::ClockOffset, Some(end));
        }
    }

    fn release_fan(&mut self, end: End) {
        if self.fan.take().is_some() && (end == End::Other || free_fan(self.post)) {
            let _ = self.post.note(Tweak::FanSpeed, Some(end));
        }
    }
}

/// Também quando o teste falha no meio, ou se o próprio vigia tiver um erro.
impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.release_all(End::Card);
    }
}

fn free_offset(post: &mut dyn Post) -> bool {
    insist(post, |post| {
        post.set_offset(0).is_ok() && post.offset().is_ok_and(|offset| offset.now == 0)
    })
}

fn free_fan(post: &mut dyn Post) -> bool {
    insist(post, |post| {
        post.free_fan().is_ok() && post.fan().is_ok_and(|fan| !fan.manual)
    })
}

/// A placa pode estar voltando de uma falha: tenta de novo, com a ligação refeita.
fn insist(post: &mut dyn Post, work: impl Fn(&mut dyn Post) -> bool) -> bool {
    for _ in 0..RETRIES {
        if work(post) {
            return true;
        }
        sleep(Duration::from_millis(200));
        post.reopen();
    }
    false
}

/// Para quando o vigia não existe mais e o ajuste ficou.
pub fn undo(post: &mut dyn Post, offset: bool, fan: bool) -> Result<(), Answer> {
    // Uma falha não impede a outra volta.
    let mut free = |wanted, work: fn(&mut dyn Post) -> bool, tweak| {
        let done = !wanted || work(post);
        if wanted && done {
            let _ = post.note(tweak, Some(End::Closed));
        }
        done
    };
    let offset = free(offset, free_offset, Tweak::ClockOffset);
    let fan = free(fan, free_fan, Tweak::FanSpeed);
    match (offset, fan) {
        (false, _) => Err(Answer::OffsetRefused),
        (_, false) => Err(Answer::FanRefused),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use anyhow::{bail, ensure};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    /// Uma RTX 4060 de mentira, com o que acontece em volta marcado por olhada.
    #[derive(Debug, Clone)]
    pub struct FakePost {
        pub offset: i32,
        pub fan: Option<u32>,
        pub heat: u32,
        pub notes: Vec<(Tweak, Option<End>)>,
        pub writes: Vec<String>,
        /// A placa erra o teste a partir deste clock.
        pub breaks_at: i32,
        pub ignores: bool,
        pub refuses_note: bool,
        /// Quantas trocas seguidas o driver ainda recusa.
        pub refusals: u32,
        pub stopped: Vec<Tweak>,
        pub looks: u32,
        /// O que muda em uma certa olhada.
        pub at: Option<(u32, Event)>,
        testing: Option<Duration>,
        pub ready: bool,
        pub tested: Vec<(i32, u64)>,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    pub enum Event {
        Close,
        Sleep,
        Fail,
        Heat(u32),
        BlindHeat,
        Stop(Tweak),
        OtherOffset(i32),
        OtherFan(Option<u32>),
        Panic,
        Hang,
    }

    impl Default for FakePost {
        fn default() -> Self {
            Self {
                offset: 0,
                fan: None,
                heat: 60,
                notes: Vec::new(),
                writes: Vec::new(),
                breaks_at: 1000,
                ignores: false,
                refuses_note: false,
                refusals: 0,
                stopped: Vec::new(),
                looks: 0,
                at: None,
                testing: None,
                ready: false,
                tested: Vec::new(),
            }
        }
    }

    impl FakePost {
        fn now(&self, event: Event) -> bool {
            self.at == Some((self.looks, event))
        }
        fn since(&self, event: Event) -> bool {
            matches!(self.at, Some((look, other)) if other == event && self.looks >= look)
        }
        pub fn is_factory(&self) -> bool {
            self.offset == 0 && self.fan.is_none() && self.testing.is_none()
        }
        fn write(&mut self, text: String) -> Result<()> {
            self.writes.push(text);
            if self.refusals > 0 {
                self.refusals -= 1;
                bail!("o driver recusou");
            }
            Ok(())
        }
    }

    impl Post for FakePost {
        fn offset(&self) -> Result<Offset> {
            Ok(Offset {
                now: self.offset,
                min: -1000,
                max: 1000,
            })
        }
        fn set_offset(&mut self, mhz: u32) -> Result<()> {
            self.write(format!("clock {mhz}"))?;
            if !self.ignores {
                self.offset = mhz as i32;
            }
            Ok(())
        }
        fn fan(&self) -> Result<Fan> {
            Ok(Fan {
                now: self.fan.unwrap_or(30),
                manual: self.fan.is_some(),
                min: 30,
                max: 100,
            })
        }
        fn set_fan(&mut self, percent: u32) -> Result<()> {
            self.write(format!("ventoinha {percent}"))?;
            if !self.ignores {
                self.fan = Some(percent);
            }
            Ok(())
        }
        fn free_fan(&mut self) -> Result<()> {
            self.write("automática".into())?;
            self.fan = None;
            Ok(())
        }
        fn heat(&self) -> Result<Heat> {
            ensure!(!self.since(Event::BlindHeat), "sem leitura");
            Ok(Heat {
                now: self.heat,
                limit: 83,
            })
        }
        fn reopen(&mut self) {}
        fn failed(&mut self) -> bool {
            self.since(Event::Fail)
        }
        fn note(&mut self, tweak: Tweak, end: Option<End>) -> Result<()> {
            ensure!(!self.refuses_note, "o Windows recusou");
            self.notes.push((tweak, end));
            Ok(())
        }
        fn tick(&mut self) -> Tick {
            self.looks += 1;
            assert!(self.looks < 1000, "o vigia não parou");
            match self.at {
                Some((look, event)) if look == self.looks => match event {
                    Event::Heat(heat) => self.heat = heat,
                    Event::OtherOffset(mhz) => self.offset = mhz,
                    Event::OtherFan(fan) => self.fan = fan,
                    Event::Stop(tweak) => self.stopped.push(tweak),
                    Event::Panic => panic!("erro no vigia"),
                    _ => {}
                },
                _ => {}
            }
            Tick {
                closed: self.since(Event::Close),
                slept: self.now(Event::Sleep),
            }
        }
        fn stopped(&self, tweak: Tweak) -> bool {
            self.stopped.contains(&tweak)
        }
        fn begin_test(&mut self, duration: Duration) -> Result<()> {
            self.testing = Some(duration);
            Ok(())
        }
        fn test_result(&mut self) -> Option<bool> {
            if self.since(Event::Hang) {
                return Some(false);
            }
            let duration = self.testing?;
            self.tested.push((self.offset, duration.as_secs()));
            Some(self.offset < self.breaks_at)
        }
        fn end_test(&mut self) {
            self.testing = None;
        }
        fn ready(&mut self) {
            self.ready = true;
        }
    }

    const BOTH: Wish = Wish {
        offset: Some(45),
        fan: Some(60),
    };
    const CLOCK: Wish = Wish {
        offset: Some(45),
        fan: None,
    };
    const FAN: Wish = Wish {
        offset: None,
        fan: Some(60),
    };

    fn refused(post: &mut FakePost, wish: Wish) -> Answer {
        start(post, wish).err().expect("deveria recusar")
    }

    #[test]
    fn our_limits_are_much_tighter_than_the_drivers() {
        let post = FakePost::default();
        let offset = post.offset().unwrap();
        let range = offset_range(&offset).unwrap();
        assert_eq!((range.min, range.max, range.suggested), (15, 90, 45));
        let fan = post.fan().unwrap();
        let range = fan_range(&fan).unwrap();
        assert_eq!((range.min, range.max, range.suggested), (40, 100, 60));

        assert_eq!(offset_range(&Offset { max: 0, ..offset }), None);
        let small = offset_range(&Offset { max: 40, ..offset }).unwrap();
        assert_eq!((small.max, small.suggested), (30, 30));
        assert_eq!(fan_range(&Fan { min: 53, ..fan }).unwrap().min, 55);
        assert_eq!(fan_range(&Fan { max: 0, ..fan }), None);
    }

    #[test]
    fn it_goes_up_in_small_steps_and_tests_each_one() {
        let mut post = FakePost {
            at: Some((40, Event::Close)),
            ..Default::default()
        };
        start(&mut post, BOTH).unwrap().keep();
        assert!(post.ready);
        assert_eq!(post.tested, [(0, 15), (15, 30), (30, 30), (45, 60)]);
        assert_eq!(
            post.writes,
            [
                "ventoinha 60",
                "clock 15",
                "clock 30",
                "clock 45",
                "clock 0",
                "automática"
            ]
        );
        assert!(post.is_factory());
    }

    #[test]
    fn a_value_outside_the_limits_never_reaches_the_card() {
        for wish in [0, 10, 50, 105, 1000, u32::MAX]
            .map(|mhz| Wish {
                offset: Some(mhz),
                fan: Some(60),
            })
            .into_iter()
            .chain([0, 30, 39, 42, 105, u32::MAX].map(|percent| Wish {
                offset: Some(45),
                fan: Some(percent),
            }))
        {
            let mut post = FakePost::default();
            let answer = refused(&mut post, wish);
            assert!(matches!(answer, Answer::OffsetRefused | Answer::FanRefused));
            assert!(post.writes.is_empty() && post.notes.is_empty(), "{wish:?}");
        }
    }

    #[test]
    fn it_leaves_alone_a_card_another_program_already_changes() {
        let mut post = FakePost {
            offset: 120,
            ..Default::default()
        };
        assert_eq!(refused(&mut post, CLOCK), Answer::CardBusy);
        let mut post = FakePost {
            fan: Some(70),
            ..Default::default()
        };
        assert_eq!(refused(&mut post, FAN), Answer::CardBusy);
        assert!(post.writes.is_empty());
    }

    #[test]
    fn an_unstable_step_puts_everything_back() {
        for breaks_at in [15, 30, 45] {
            let mut post = FakePost {
                breaks_at,
                ..Default::default()
            };
            assert_eq!(refused(&mut post, BOTH), Answer::Unstable);
            assert!(post.is_factory(), "{breaks_at}");
            // Nunca passa do passo que falhou.
            let highest = post.tested.iter().map(|(mhz, _)| *mhz).max();
            assert_eq!(highest, Some(breaks_at));
        }
        // Se falha já de fábrica, o clock nem muda.
        let mut post = FakePost {
            breaks_at: 0,
            ..Default::default()
        };
        assert_eq!(refused(&mut post, CLOCK), Answer::TestFailed);
        assert!(post.writes.is_empty());
    }

    #[test]
    fn anything_wrong_during_the_test_puts_everything_back() {
        for (event, expected) in [
            (Event::Close, Answer::Stopped),
            (Event::Sleep, Answer::Stopped),
            (Event::Stop(Tweak::ClockOffset), Answer::Stopped),
            (Event::Stop(Tweak::FanSpeed), Answer::Stopped),
            (Event::Fail, Answer::Unstable),
            (Event::Hang, Answer::Unstable),
        ] {
            let mut post = FakePost {
                at: Some((4, event)),
                ..Default::default()
            };
            assert_eq!(refused(&mut post, BOTH), expected, "{event:?}");
            assert!(post.is_factory() && !post.ready, "{event:?}");
        }
        let mut post = FakePost {
            heat: 80,
            ..Default::default()
        };
        // Três leituras quentes seguidas, contando as do teste.
        let answer = refused(
            &mut post,
            Wish {
                offset: Some(90),
                fan: None,
            },
        );
        assert_eq!(answer, Answer::TooHot);
        assert!(post.is_factory());
    }

    #[test]
    fn a_card_that_ignores_or_refuses_is_reported() {
        let ignores = FakePost {
            ignores: true,
            ..Default::default()
        };
        assert_eq!(refused(&mut ignores.clone(), CLOCK), Answer::OffsetRefused);
        assert_eq!(refused(&mut ignores.clone(), FAN), Answer::FanRefused);
        let refuses = FakePost {
            refusals: 1,
            ..Default::default()
        };
        assert_eq!(refused(&mut refuses.clone(), CLOCK), Answer::OffsetRefused);
        assert_eq!(refused(&mut refuses.clone(), FAN), Answer::FanRefused);
        // Sem a anotação, nada chega à placa.
        let mut post = FakePost {
            refuses_note: true,
            ..Default::default()
        };
        assert_eq!(refused(&mut post, BOTH), Answer::NoteFailed);
        assert!(post.writes.is_empty());
    }

    #[test]
    fn the_watch_gives_the_card_back_and_says_why() {
        const LATER: u32 = 50;
        for (event, end) in [
            (Event::Close, End::Closed),
            (Event::Sleep, End::Slept),
            (Event::Fail, End::Card),
            (Event::BlindHeat, End::Card),
            (Event::Heat(80), End::Hot),
            (Event::Heat(200), End::Hot),
        ] {
            let mut post = FakePost {
                at: Some((LATER, event)),
                ..Default::default()
            };
            start(&mut post, BOTH).unwrap().keep();
            assert!(post.is_factory(), "{event:?}");
            let last: Vec<_> = post.notes.iter().rev().take(2).copied().collect();
            let expected = [Tweak::FanSpeed, Tweak::ClockOffset].map(|tweak| (tweak, Some(end)));
            assert_eq!(last, expected, "{event:?}");
            // Leitura ruim só vale na terceira seguida; o resto, na hora.
            let wait = matches!(event, Event::Heat(_) | Event::BlindHeat);
            assert_eq!(post.looks, LATER + if wait { 2 } else { 0 }, "{event:?}");
        }
    }

    #[test]
    fn stopping_one_keeps_the_other() {
        let mut post = FakePost {
            at: Some((50, Event::Stop(Tweak::ClockOffset))),
            ..Default::default()
        };
        let mut held = start(&mut post, BOTH).unwrap();
        while held.offset.is_some() {
            held.glance(false);
            if held.post.stopped(Tweak::ClockOffset) {
                held.release_offset(End::Closed);
            }
        }
        assert_eq!((held.offset, held.fan), (None, Some(60)));
        drop(held);
        assert!(post.is_factory());

        // Só a ventoinha: não precisa de teste, e acaba quando ela para.
        let mut post = FakePost {
            at: Some((5, Event::Stop(Tweak::FanSpeed))),
            ..Default::default()
        };
        start(&mut post, FAN).unwrap().keep();
        assert!(post.is_factory() && post.tested.is_empty());
        assert_eq!(post.looks, 5);
    }

    #[test]
    fn what_another_program_sets_later_is_left_there() {
        let mut post = FakePost {
            at: Some((50, Event::OtherOffset(120))),
            ..Default::default()
        };
        start(&mut post, CLOCK).unwrap().keep();
        assert_eq!(post.offset, 120);
        let note = (Tweak::ClockOffset, Some(End::Other));
        assert_eq!(post.notes.last(), Some(&note));

        let mut post = FakePost {
            at: Some((50, Event::OtherFan(Some(90)))),
            ..Default::default()
        };
        start(&mut post, FAN).unwrap().keep();
        assert_eq!(post.fan, Some(90));
    }

    #[test]
    fn an_error_in_the_watch_itself_gives_the_card_back() {
        let mut post = FakePost {
            at: Some((50, Event::Panic)),
            ..Default::default()
        };
        let result = catch_unwind(AssertUnwindSafe(|| {
            start(&mut post, BOTH).unwrap().keep();
        }));
        assert!(result.is_err() && post.is_factory());
    }

    #[test]
    fn it_insists_until_the_driver_takes_the_card_back() {
        let mut post = FakePost {
            offset: 45,
            fan: Some(60),
            refusals: 3,
            ..Default::default()
        };
        undo(&mut post, true, true).unwrap();
        assert!(post.is_factory());
        let mut post = FakePost {
            offset: 45,
            fan: Some(60),
            refusals: RETRIES,
            ..Default::default()
        };
        // Mesmo sem conseguir uma, volta a outra.
        assert_eq!(undo(&mut post, true, true), Err(Answer::OffsetRefused));
        assert_eq!((post.offset, post.fan), (45, None));
    }
}
