//! Registro do que mudou. O valor de antes vai para o disco antes de cada mudança.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use pcmon_core::{load_settings, save_settings};
use serde::{Deserialize, Serialize};

use crate::order::Watch;
use crate::watch::{End, Wish};
use crate::{Answer, Order, Tweak, Value};

/// O PC, ou um de mentira nos testes.
pub trait Machine {
    /// `None` quando o ajuste não existe neste PC.
    fn read(&self, tweak: Tweak) -> Result<Option<Value>>;
    /// Só os ajustes do usuário.
    fn write(&mut self, tweak: Tweak, value: Value) -> Result<()>;
    /// Abre o `coolhead-ajustes` como administrador e espera. Nos vigiados, só até ele ligar e
    /// testar tudo.
    fn elevate(&mut self, order: &Order) -> Answer;
    /// Pede ao vigia para devolver este ajuste ao de fábrica. `false`: não há vigia, ou ele não
    /// respondeu.
    fn release(&mut self, tweak: Tweak) -> bool;
    /// Por que um ajuste da placa, ligado em `at`, acabou ou pode ter acabado. `None`: ainda vale,
    /// ou não dá para saber.
    fn end(&self, tweak: Tweak, at: u64) -> Option<End>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Anotado, mas ainda sem a confirmação de que mudou.
    Pending,
    On,
    /// A pessoa desfez pelo Coolhead.
    Undone,
    /// Voltou ao valor de antes sem o Coolhead, ou outro programa pôs um valor novo por cima.
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub tweak: Tweak,
    pub before: Value,
    pub after: Value,
    /// Milissegundos desde 1970.
    pub at: u64,
    pub state: State,
    /// Quando deixou de valer.
    pub until: Option<u64>,
    /// Por que um ajuste da placa acabou sozinho.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<End>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    entries: Vec<Entry>,
    /// Quando saiu o último ponto de restauração.
    restore_point: Option<u64>,
}

/// Como um ajuste está agora.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Status {
    pub tweak: Tweak,
    pub now: Value,
    /// Ligado pelo Coolhead, então tem Desfazer.
    pub on: bool,
    /// O valor de agora não é o que o Coolhead pôs.
    pub changed: bool,
    /// O teto de clock pode ter caído. A placa não informa o teto em uso.
    pub unsure: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    /// `failed`: os que o Windows não aceitou e que ficaram como estavam.
    Done {
        failed: Vec<Tweak>,
    },
    /// A pessoa recusou o pedido do Windows. Nada mudou.
    Refused,
    ProtectionOff,
    NoRestore,
    NoPoint,
    CardRefused,
    PowerRefused,
    ClockRefused,
    NoteFailed,
    OffsetRefused,
    FanRefused,
    CardBusy,
    TooHot,
    Unstable,
    TestFailed,
    Stopped,
    WatchFailed,
    /// O programa de administrador não respondeu direito.
    Failed,
    /// Outro programa mudou estes depois. Só volta se a pessoa confirmar.
    Changed {
        tweaks: Vec<Tweak>,
    },
}

/// Entradas antigas que o arquivo guarda.
const KEEP: usize = 200;

pub struct Journal {
    path: PathBuf,
    record: Record,
}

impl Journal {
    /// Abre o registro e resolve o que ficou pela metade. Devolve se algo precisou voltar.
    pub fn open(path: PathBuf, machine: &mut impl Machine) -> Result<(Self, bool)> {
        let record = match load_settings(&path) {
            Some(record) => record,
            None if !path.exists() => Record::default(),
            None => {
                // Sem o registro não há Desfazer: guarda o arquivo estragado em vez de apagar.
                let _ = std::fs::rename(&path, path.with_extension("estragado"));
                Record::default()
            }
        };
        let mut journal = Self { path, record };
        let recovered = journal.recover(machine, true)?;
        Ok((journal, recovered))
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.record.entries.iter().rev()
    }

    pub fn restore_point(&self) -> Option<u64> {
        self.record.restore_point
    }

    /// Lê o PC. Os que não existem nele ficam de fora.
    pub fn status(&mut self, machine: &impl Machine) -> Result<Vec<Status>> {
        let mut list = Vec::new();
        let mut ended = false;
        for tweak in Tweak::ALL {
            let Ok(Some(now)) = machine.read(tweak) else {
                // A placa saiu do PC: o que estava nela acabou.
                if let Some(entry) = self.active(tweak).filter(|_| tweak.is_card())
                    && machine.end(tweak, entry.at) == Some(End::Restarted)
                {
                    entry.finish(State::Ended);
                    entry.why = Some(End::Restarted);
                    ended = true;
                }
                continue;
            };
            let mut status = Status {
                tweak,
                now,
                on: false,
                changed: false,
                unsure: false,
            };
            if let Some(entry) = self.active(tweak) {
                let card = tweak.is_card();
                let why = card.then(|| machine.end(tweak, entry.at)).flatten();
                // Sem vigia, quem diz se ainda vale é a placa.
                let over = match why {
                    Some(_) if tweak.is_watched() => true,
                    Some(End::Restarted) => now != entry.after,
                    _ => false,
                };
                if now == entry.before || over {
                    entry.finish(State::Ended);
                    entry.why = why;
                    ended = true;
                } else {
                    status.on = true;
                    status.changed = now != entry.after;
                    status.unsure = tweak == Tweak::ClockCeiling && why.is_some();
                }
            }
            list.push(status);
        }
        if ended {
            self.save()?;
        }
        Ok(list)
    }

    /// `chosen`: os ajustes e, nos da placa, o valor escolhido.
    pub fn apply(
        &mut self,
        machine: &mut impl Machine,
        chosen: &[(Tweak, Option<u32>)],
        turn_on_protection: bool,
    ) -> Result<Outcome> {
        let status = self.status(machine)?;
        let mut plan = Vec::new();
        for &(tweak, value) in chosen {
            let current = status.iter().find(|status| status.tweak == tweak);
            let before = current.context("este ajuste não existe neste PC")?;
            anyhow::ensure!(!before.on, "este ajuste já está ligado pelo Coolhead");
            let after = tweak
                .target(before.now, value)
                .context("falta o valor da placa")?;
            if before.now != after && !plan.iter().any(|entry: &Entry| entry.tweak == tweak) {
                plan.push(Entry {
                    tweak,
                    before: before.now,
                    after,
                    at: now(),
                    state: State::Pending,
                    until: None,
                    why: None,
                });
            }
        }
        if plan.is_empty() {
            return Ok(Outcome::Done { failed: Vec::new() });
        }
        let number = |wanted| {
            plan.iter().find_map(|entry| match entry.after {
                Value::Number(value) if entry.tweak == wanted => Some(value),
                _ => None,
            })
        };
        let system = plan.iter().map(|entry| entry.tweak);
        let system = system.filter(|tweak| tweak.is_system()).collect();
        let wish = Wish {
            offset: number(Tweak::ClockOffset),
            fan: number(Tweak::FanSpeed),
        };
        let order = Order::Apply {
            turn_on_protection,
            system,
            power_mw: number(Tweak::PowerLimit),
            clock_mhz: number(Tweak::ClockCeiling),
            watch: (wish != Wish::default()).then_some(Watch {
                wish,
                app: std::process::id(),
            }),
        };
        self.record.entries.extend(plan);
        self.save()?;

        let answer = machine.elevate(&order);
        if answer != Answer::Done {
            // O programa já devolveu a placa; o que sobrou de administrador vira ajuste com Desfazer.
            self.recover(machine, false)?;
            return Ok(match answer {
                Answer::Refused => Outcome::Refused,
                Answer::ProtectionOff => Outcome::ProtectionOff,
                Answer::NoRestore => Outcome::NoRestore,
                Answer::CardRefused => Outcome::CardRefused,
                Answer::PowerRefused => Outcome::PowerRefused,
                Answer::ClockRefused => Outcome::ClockRefused,
                Answer::NoteFailed => Outcome::NoteFailed,
                Answer::OffsetRefused => Outcome::OffsetRefused,
                Answer::FanRefused => Outcome::FanRefused,
                Answer::CardBusy => Outcome::CardBusy,
                Answer::TooHot => Outcome::TooHot,
                Answer::Unstable => Outcome::Unstable,
                Answer::TestFailed => Outcome::TestFailed,
                Answer::Stopped => Outcome::Stopped,
                Answer::WatchFailed => Outcome::WatchFailed,
                Answer::NoPoint => Outcome::NoPoint,
                _ => Outcome::Failed,
            });
        }
        self.record.restore_point = Some(now());
        self.save()?;

        let mut failed = Vec::new();
        for index in 0..self.record.entries.len() {
            let entry = self.record.entries[index].clone();
            if entry.state != State::Pending {
                continue;
            }
            if !entry.tweak.needs_admin() {
                let _ = machine.write(entry.tweak, entry.after);
            }
            if matches!(machine.read(entry.tweak), Ok(Some(now)) if now == entry.after) {
                self.record.entries[index].state = State::On;
                self.save()?;
            } else {
                failed.push(entry.tweak);
            }
        }
        // Só sobram pendentes os que falharam.
        if !failed.is_empty() {
            self.recover(machine, false)?;
        }
        Ok(Outcome::Done { failed })
    }

    /// Volta ao valor gravado. Sem `force`, não passa por cima do que outro programa mudou depois.
    pub fn undo(
        &mut self,
        machine: &mut impl Machine,
        tweaks: &[Tweak],
        force: bool,
    ) -> Result<Outcome> {
        let status = self.status(machine)?;
        let on: Vec<Status> = status
            .into_iter()
            .filter(|status| status.on && tweaks.contains(&status.tweak))
            .collect();
        let changed: Vec<Tweak> = on
            .iter()
            .filter(|status| status.changed)
            .map(|status| status.tweak)
            .collect();
        if !changed.is_empty() && !force {
            return Ok(Outcome::Changed { tweaks: changed });
        }
        let before = |journal: &mut Self, tweak| journal.active(tweak).map(|entry| entry.before);
        let mut failed = Vec::new();

        let chosen = |wanted| on.iter().any(|status| status.tweak == wanted);
        let power_mw = match before(self, Tweak::PowerLimit) {
            Some(Value::Number(mw)) if chosen(Tweak::PowerLimit) => Some(mw),
            _ => None,
        };
        let clock = chosen(Tweak::ClockCeiling);
        let system: Vec<_> = on
            .iter()
            .filter(|status| status.tweak.is_system())
            .filter_map(|status| Some((status.tweak, before(self, status.tweak)?)))
            .collect();
        // O vigia já é administrador: com ele aberto, o Windows não pergunta de novo.
        let mut left = |tweak| chosen(tweak) && !machine.release(tweak);
        let (offset, fan) = (left(Tweak::ClockOffset), left(Tweak::FanSpeed));
        let mut refused = false;
        if !system.is_empty() || power_mw.is_some() || clock || offset || fan {
            let order = Order::Undo {
                system,
                power_mw,
                clock,
                offset,
                fan,
            };
            refused = machine.elevate(&order) == Answer::Refused;
        }
        for Status { tweak, .. } in &on {
            let Some(value) = before(self, *tweak) else {
                continue;
            };
            if !tweak.needs_admin() {
                let _ = machine.write(*tweak, value);
            }
            if matches!(machine.read(*tweak), Ok(Some(now)) if now == value) {
                if let Some(entry) = self.active(*tweak) {
                    entry.finish(State::Undone);
                }
                self.save()?;
            } else if !(refused && tweak.needs_admin()) {
                failed.push(*tweak);
            }
        }
        if refused && failed.is_empty() {
            return Ok(Outcome::Refused);
        }
        Ok(Outcome::Done { failed })
    }

    /// Fecha o que ficou pendente: o do usuário volta ao valor de antes; o que precisa de
    /// administrador para voltar vira um ajuste ligado com Desfazer. `opening`: o app acabou de
    /// abrir, e ainda não contou à pessoa o que houve.
    fn recover(&mut self, machine: &mut impl Machine, opening: bool) -> Result<bool> {
        let mut recovered = false;
        let mut kept = Vec::new();
        for mut entry in std::mem::take(&mut self.record.entries) {
            if entry.state != State::Pending {
                kept.push(entry);
                continue;
            }
            let now = machine.read(entry.tweak);
            let why = watched_end(machine, &entry);
            if matches!(now, Ok(Some(now)) if now == entry.before) {
                if opening && why.is_some() {
                    recovered = true;
                    entry.finish(State::Ended);
                    entry.why = why;
                    kept.push(entry);
                }
                continue;
            }
            recovered = true;
            if entry.tweak.needs_admin() {
                entry.state = State::On;
                kept.push(entry);
                continue;
            }
            let _ = machine.write(entry.tweak, entry.before);
            if !matches!(machine.read(entry.tweak), Ok(Some(now)) if now == entry.before) {
                // Não voltou: continua na lista, para a pessoa poder desfazer.
                entry.state = State::On;
                kept.push(entry);
            }
        }
        self.record.entries = kept;
        self.save()?;
        Ok(recovered)
    }

    fn active(&mut self, tweak: Tweak) -> Option<&mut Entry> {
        self.record
            .entries
            .iter_mut()
            .rev()
            .find(|entry| entry.tweak == tweak && entry.state == State::On)
    }

    fn save(&mut self) -> Result<()> {
        while self.record.entries.len() > KEEP {
            let closed = |entry: &Entry| matches!(entry.state, State::Undone | State::Ended);
            match self.record.entries.iter().position(closed) {
                Some(oldest) => drop(self.record.entries.remove(oldest)),
                None => break,
            }
        }
        // Quem nunca ajustou nada não ganha arquivo.
        if self.record == Record::default() && !self.path.exists() {
            return Ok(());
        }
        save_settings(&self.path, &self.record).context("gravar o registro dos ajustes")
    }
}

impl Entry {
    fn finish(&mut self, state: State) {
        self.state = state;
        self.until = Some(now());
    }
}

fn watched_end(machine: &impl Machine, entry: &Entry) -> Option<End> {
    let watched = entry.tweak.is_watched();
    watched.then(|| machine.end(entry.tweak, entry.at))?
}

pub(crate) fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{self, Card, tests::FakeCard};
    use crate::system;
    use Tweak::*;

    struct Fake {
        path: PathBuf,
        game: Value,
        mouse: Value,
        network: Value,
        activities: Value,
        /// O Windows não aceita a mudança no histórico de atividades.
        ignores_activities: bool,
        card: FakeCard,
        offset: Value,
        fan: Value,
        /// O vigia está aberto.
        watching: bool,
        end: Option<End>,
        /// Resposta forçada do programa de administrador, antes de ele fazer qualquer coisa.
        answer: Option<Answer>,
        /// Cai depois de mudar a placa.
        crashes: bool,
        ignores_mouse: bool,
        orders: Vec<Order>,
        /// O que o disco dizia na hora de cada escrita.
        disk: Vec<String>,
    }

    impl Fake {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir()
                .join(format!("coolhead-ajustes-{}-{name}", std::process::id()))
                .join("ajustes.json");
            let _ = std::fs::remove_dir_all(path.parent().unwrap());
            Self {
                path,
                game: Value::Missing,
                mouse: Value::Mouse([6, 10, 1]),
                network: Value::Number(1),
                activities: Value::Missing,
                ignores_activities: false,
                card: FakeCard::default(),
                offset: Value::Missing,
                fan: Value::Missing,
                watching: false,
                end: None,
                answer: None,
                crashes: false,
                ignores_mouse: false,
                orders: Vec::new(),
                disk: Vec::new(),
            }
        }
        fn open(&mut self) -> (Journal, bool) {
            Journal::open(self.path.clone(), self).unwrap()
        }
        fn set_system(&mut self, tweak: Tweak, value: Value) {
            match tweak {
                PreferIpv4 => self.network = value,
                ActivityHistory if self.ignores_activities => {}
                ActivityHistory => self.activities = value,
                _ => unreachable!(),
            }
        }
        fn saved(&self) -> String {
            std::fs::read_to_string(&self.path).unwrap_or_default()
        }
    }

    impl Machine for Fake {
        fn read(&self, tweak: Tweak) -> Result<Option<Value>> {
            Ok(match tweak {
                GameMode => Some(self.game),
                MouseAcceleration => Some(self.mouse),
                PowerLimit => Some(Value::Number(self.card.power.now)),
                ClockCeiling => Some(self.card.ceiling().map_or(Value::Missing, Value::Number)),
                BackgroundRecording => Some(Value::Number(0)),
                PreferIpv4 => Some(self.network),
                ActivityHistory => Some(self.activities),
                ClockOffset => Some(self.offset),
                FanSpeed => Some(self.fan),
                _ => None,
            })
        }
        fn write(&mut self, tweak: Tweak, value: Value) -> Result<()> {
            self.disk.push(self.saved());
            match tweak {
                GameMode => self.game = value,
                MouseAcceleration if self.ignores_mouse => {}
                MouseAcceleration => self.mouse = value,
                _ => unreachable!(),
            }
            Ok(())
        }
        fn elevate(&mut self, order: &Order) -> Answer {
            self.disk.push(self.saved());
            self.orders.push(order.clone());
            if let Some(answer) = self.answer {
                return answer;
            }
            let result = match order {
                Order::Apply {
                    system,
                    power_mw,
                    clock_mhz,
                    watch,
                    ..
                } => {
                    if let Some(watch) = watch {
                        assert_eq!(watch.app, std::process::id());
                        let value =
                            |value: Option<u32>| value.map_or(Value::Missing, Value::Number);
                        (self.offset, self.fan) = (value(watch.wish.offset), value(watch.wish.fan));
                        self.watching = true;
                    }
                    for &tweak in system {
                        let after = system::target(tweak, self.read(tweak).unwrap().unwrap());
                        self.set_system(tweak, after.unwrap());
                    }
                    card::apply(&mut self.card, *power_mw, *clock_mhz)
                }
                Order::Undo {
                    system,
                    power_mw,
                    clock,
                    offset,
                    fan,
                } => {
                    if *offset {
                        self.offset = Value::Missing;
                    }
                    if *fan {
                        self.fan = Value::Missing;
                    }
                    for &(tweak, before) in system {
                        self.set_system(tweak, before);
                    }
                    card::undo(&mut self.card, *power_mw, *clock)
                }
                Order::Startup { .. } => unreachable!(),
            };
            match result {
                _ if self.crashes => Answer::Crashed,
                Ok(()) => Answer::Done,
                Err(answer) => answer,
            }
        }
        fn release(&mut self, tweak: Tweak) -> bool {
            if self.watching && tweak == ClockOffset {
                self.offset = Value::Missing;
            } else if self.watching {
                self.fan = Value::Missing;
            }
            self.watching
        }
        fn end(&self, _: Tweak, _: u64) -> Option<End> {
            self.end
        }
    }

    const DONE: Outcome = Outcome::Done { failed: Vec::new() };

    #[test]
    fn applies_and_undoes_everything() {
        let mut pc = Fake::new("tudo");
        let (mut journal, recovered) = pc.open();
        assert!(!recovered && !pc.path.exists());
        let chosen = [
            (GameMode, None),
            (MouseAcceleration, None),
            (PreferIpv4, None),
            (ActivityHistory, None),
            (PowerLimit, Some(100_000)),
            (ClockCeiling, Some(2790)),
        ];
        assert_eq!(journal.apply(&mut pc, &chosen, false).unwrap(), DONE);
        assert_eq!(pc.game, Value::Number(1));
        assert_eq!(pc.mouse, Value::Mouse([0, 0, 0]));
        assert_eq!((pc.card.power.now, pc.card.ceiling), (100_000, Some(2790)));
        assert_eq!(
            (pc.network, pc.activities),
            (Value::Number(0x21), Value::Number(0))
        );
        assert_eq!(pc.orders.len(), 1);
        assert!(journal.restore_point().is_some());
        // Antes da primeira mudança, os seis valores antigos já estavam no disco.
        let first = &pc.disk[0];
        assert_eq!(first.matches("pending").count(), 6);
        assert!(first.contains("missing") && first.contains("115000"));

        // Continua valendo depois de fechar e abrir.
        drop(journal);
        let (mut journal, recovered) = pc.open();
        assert!(!recovered);
        assert_eq!(
            journal.status(&pc).unwrap().iter().filter(|s| s.on).count(),
            6
        );
        assert_eq!(journal.undo(&mut pc, &Tweak::ALL, false).unwrap(), DONE);
        assert_eq!(pc.game, Value::Missing);
        assert_eq!(pc.mouse, Value::Mouse([6, 10, 1]));
        assert_eq!(
            (pc.network, pc.activities),
            (Value::Number(1), Value::Missing)
        );
        assert_eq!((pc.card.power.now, pc.card.ceiling), (115_000, None));
        assert!(journal.entries().all(|entry| entry.state == State::Undone));
    }

    #[test]
    fn without_a_restore_point_nothing_changes() {
        for (answer, outcome) in [
            (Answer::Refused, Outcome::Refused),
            (Answer::ProtectionOff, Outcome::ProtectionOff),
            (Answer::NoRestore, Outcome::NoRestore),
            (Answer::NoPoint, Outcome::NoPoint),
            (Answer::BadOrder, Outcome::Failed),
        ] {
            let mut pc = Fake::new("sem-ponto");
            pc.answer = Some(answer);
            let (mut journal, _) = pc.open();
            let chosen = [(GameMode, None), (PowerLimit, Some(100_000))];
            assert_eq!(journal.apply(&mut pc, &chosen, false).unwrap(), outcome);
            assert_eq!((pc.game, pc.card.power.now), (Value::Missing, 115_000));
            assert_eq!(journal.entries().count(), 0);
            assert_eq!(journal.restore_point(), None);
        }
    }

    #[test]
    fn what_is_already_right_is_left_alone() {
        let mut pc = Fake::new("igual");
        let (mut journal, _) = pc.open();
        let chosen = [(BackgroundRecording, None)];
        assert_eq!(journal.apply(&mut pc, &chosen, false).unwrap(), DONE);
        assert!(pc.orders.is_empty() && pc.disk.is_empty());
        assert!(
            journal
                .apply(&mut pc, &[(WindowedGames, None)], false)
                .is_err()
        );
        assert!(
            journal
                .apply(&mut pc, &[(PowerLimit, None)], false)
                .is_err()
        );
    }

    #[test]
    fn a_refused_value_keeps_the_card_and_the_user_settings() {
        let mut pc = Fake::new("limite");
        let (mut journal, _) = pc.open();
        let chosen = [(GameMode, None), (PowerLimit, Some(60_000))];
        let outcome = journal.apply(&mut pc, &chosen, false).unwrap();
        assert_eq!(outcome, Outcome::PowerRefused);
        assert_eq!(pc.card, FakeCard::default());
        assert_eq!(pc.game, Value::Missing);
        assert_eq!(journal.entries().count(), 0);
    }

    #[test]
    fn a_setting_windows_ignores_is_reported_and_the_rest_stays() {
        let mut pc = Fake::new("ignora");
        pc.ignores_mouse = true;
        pc.ignores_activities = true;
        let (mut journal, _) = pc.open();
        let chosen =
            [MouseAcceleration, ActivityHistory, PreferIpv4, GameMode].map(|tweak| (tweak, None));
        let failed = vec![MouseAcceleration, ActivityHistory];
        assert_eq!(
            journal.apply(&mut pc, &chosen, false).unwrap(),
            Outcome::Done { failed }
        );
        let left: Vec<_> = journal.entries().map(|e| (e.tweak, e.state)).collect();
        assert_eq!(left, [(GameMode, State::On), (PreferIpv4, State::On)]);
    }

    #[test]
    fn a_crash_midway_is_solved_on_the_next_opening() {
        let mut pc = Fake::new("queda");
        let (mut journal, _) = pc.open();
        journal.record.entries = [
            (GameMode, Value::Missing, Value::Number(1)),
            (MouseAcceleration, pc.mouse, Value::Mouse([0, 0, 0])),
            (PowerLimit, Value::Number(115_000), Value::Number(100_000)),
            (PreferIpv4, Value::Number(1), Value::Number(0x21)),
        ]
        .map(|(tweak, before, after)| Entry {
            tweak,
            before,
            after,
            at: 1,
            state: State::Pending,
            until: None,
            why: None,
        })
        .into();
        journal.save().unwrap();
        drop(journal);
        // Caiu depois de mudar a placa e o Modo de Jogo, antes do mouse.
        pc.game = Value::Number(1);
        pc.card.power.now = 100_000;
        pc.network = Value::Number(0x21);

        let (mut journal, recovered) = pc.open();
        assert!(recovered);
        assert_eq!(pc.game, Value::Missing);
        assert_eq!(pc.mouse, Value::Mouse([6, 10, 1]));
        let left: Vec<_> = journal.entries().map(|e| (e.tweak, e.state)).collect();
        assert_eq!(left, [(PreferIpv4, State::On), (PowerLimit, State::On)]);
        assert_eq!(journal.undo(&mut pc, &Tweak::ALL, false).unwrap(), DONE);
        assert_eq!(pc.card.power.now, 115_000);
        assert_eq!(pc.network, Value::Number(1));
        assert!(!pc.open().1);
    }

    #[test]
    fn if_the_helper_dies_the_card_can_still_be_undone() {
        let mut pc = Fake::new("programa-cai");
        pc.crashes = true;
        let (mut journal, _) = pc.open();
        let chosen = [(GameMode, None), (PowerLimit, Some(100_000))];
        let outcome = journal.apply(&mut pc, &chosen, false).unwrap();
        assert_eq!(outcome, Outcome::Failed);
        assert_eq!(pc.game, Value::Missing);
        assert!(
            journal
                .status(&pc)
                .unwrap()
                .iter()
                .any(|s| s.tweak == PowerLimit && s.on)
        );
    }

    #[test]
    fn it_asks_before_undoing_over_another_program() {
        let mut pc = Fake::new("outro");
        let (mut journal, _) = pc.open();
        let chosen = [(GameMode, None), (MouseAcceleration, None)];
        journal.apply(&mut pc, &chosen, false).unwrap();
        pc.mouse = Value::Mouse([4, 8, 2]);
        let tweaks = vec![MouseAcceleration];
        let outcome = journal.undo(&mut pc, &Tweak::ALL, false).unwrap();
        assert_eq!(outcome, Outcome::Changed { tweaks });
        assert_eq!(pc.mouse, Value::Mouse([4, 8, 2]));
        assert_eq!(pc.game, Value::Number(1));
        assert_eq!(journal.undo(&mut pc, &Tweak::ALL, true).unwrap(), DONE);
        assert_eq!(pc.mouse, Value::Mouse([6, 10, 1]));
    }

    #[test]
    fn a_restart_ends_the_card_settings() {
        let mut pc = Fake::new("reinicio");
        let (mut journal, _) = pc.open();
        let chosen = [(PowerLimit, Some(100_000)), (ClockCeiling, Some(2790))];
        journal.apply(&mut pc, &chosen, false).unwrap();
        pc.card = FakeCard::default();
        assert!(journal.status(&pc).unwrap().iter().all(|status| !status.on));
        assert!(journal.entries().all(|entry| entry.state == State::Ended));
        // E dá para ligar de novo.
        assert_eq!(journal.apply(&mut pc, &chosen, false).unwrap(), DONE);
    }

    #[test]
    fn after_a_restart_the_card_says_what_still_holds() {
        let mut pc = Fake::new("desligou");
        let (mut journal, _) = pc.open();
        // Antes do Coolhead, outro programa já tinha baixado um pouco.
        pc.card.power.now = 110_000;
        let chosen = [(PowerLimit, Some(100_000)), (ClockCeiling, Some(2790))];
        journal.apply(&mut pc, &chosen, false).unwrap();
        let states = |journal: &mut Journal, pc: &Fake| {
            let status = journal.status(pc).unwrap();
            [PowerLimit, ClockCeiling].map(|tweak| {
                let status = status.iter().find(|status| status.tweak == tweak).unwrap();
                (status.on, status.unsure)
            })
        };
        assert_eq!(states(&mut journal, &pc), [(true, false), (true, false)]);

        // Desligar com a inicialização rápida: a anotação do teto fica, e a energia dá para ler.
        pc.end = Some(End::Restarted);
        assert_eq!(states(&mut journal, &pc), [(true, false), (true, true)]);
        // Sem voltar ao valor de antes, e sim ao de fábrica: também acabou.
        pc.card.power.now = 115_000;
        assert_eq!(states(&mut journal, &pc), [(false, false), (true, true)]);
        assert_eq!(journal.undo(&mut pc, &[ClockCeiling], false).unwrap(), DONE);
        assert_eq!(pc.card.ceiling, None);
        let power = journal.entries().find(|entry| entry.tweak == PowerLimit);
        assert_eq!(power.unwrap().why, Some(End::Restarted));
    }

    const WATCHED: [(Tweak, Option<u32>); 2] = [(ClockOffset, Some(45)), (FanSpeed, Some(60))];

    #[test]
    fn the_watch_undoes_without_asking_windows_again() {
        let mut pc = Fake::new("vigia");
        let (mut journal, _) = pc.open();
        assert_eq!(journal.apply(&mut pc, &WATCHED, false).unwrap(), DONE);
        let undone = journal.undo(&mut pc, &[ClockOffset], false).unwrap();
        assert_eq!((undone, pc.orders.len()), (DONE, 1));
        assert_eq!((pc.offset, pc.fan), (Value::Missing, Value::Number(60)));

        // Sem o vigia, quem devolve é o programa de administrador.
        pc.watching = false;
        assert_eq!(journal.undo(&mut pc, &[FanSpeed], false).unwrap(), DONE);
        assert_eq!((pc.fan, pc.orders.len()), (Value::Missing, 2));
        assert!(journal.entries().all(|entry| entry.state == State::Undone));
    }

    #[test]
    fn it_tells_why_the_watch_gave_the_card_back() {
        for end in [End::Hot, End::Restarted, End::Other] {
            let mut pc = Fake::new("motivo");
            let (mut journal, _) = pc.open();
            journal.apply(&mut pc, &WATCHED[..1], false).unwrap();
            pc.end = Some(end);
            if end != End::Other {
                pc.offset = Value::Missing;
            }
            assert!(journal.status(&pc).unwrap().iter().all(|status| !status.on));
            drop(journal);
            let (journal, _) = pc.open();
            let entry = journal.entries().next().unwrap();
            assert_eq!((entry.state, entry.why), (State::Ended, Some(end)));
        }
    }

    #[test]
    fn a_restart_during_the_test_is_told_on_the_next_opening() {
        let mut pc = Fake::new("teste-cai");
        let (mut journal, _) = pc.open();
        journal.apply(&mut pc, &WATCHED[..1], false).unwrap();
        // O PC travou no meio do teste: a anotação ficou pendente e a placa voltou.
        journal.record.entries[0].state = State::Pending;
        journal.save().unwrap();
        drop(journal);
        pc.offset = Value::Missing;
        pc.end = Some(End::Restarted);
        let (journal, recovered) = pc.open();
        assert!(recovered);
        let entry = journal.entries().next().unwrap();
        assert_eq!(entry.state, State::Ended);
        assert_eq!(entry.why, Some(End::Restarted));
        assert!(!pc.open().1);
    }

    #[test]
    fn a_failed_test_leaves_no_entry() {
        for (answer, outcome) in [
            (Answer::Unstable, Outcome::Unstable),
            (Answer::TooHot, Outcome::TooHot),
            (Answer::Stopped, Outcome::Stopped),
            (Answer::CardBusy, Outcome::CardBusy),
        ] {
            let mut pc = Fake::new("reprovou");
            pc.answer = Some(answer);
            pc.end = Some(End::Card);
            let (mut journal, _) = pc.open();
            assert_eq!(journal.apply(&mut pc, &WATCHED, false).unwrap(), outcome);
            assert_eq!(journal.entries().count(), 0);
        }
    }

    #[test]
    fn refusing_the_undo_keeps_it_on() {
        let mut pc = Fake::new("recusa");
        let (mut journal, _) = pc.open();
        journal
            .apply(&mut pc, &[(PowerLimit, Some(100_000))], false)
            .unwrap();
        pc.answer = Some(Answer::Refused);
        let outcome = journal.undo(&mut pc, &[PowerLimit], false).unwrap();
        assert_eq!(outcome, Outcome::Refused);
        assert!(journal.status(&pc).unwrap().iter().any(|status| status.on));
    }

    #[test]
    fn a_damaged_record_is_kept_aside() {
        let mut pc = Fake::new("estragado");
        std::fs::create_dir_all(pc.path.parent().unwrap()).unwrap();
        std::fs::write(&pc.path, "{quebrado").unwrap();
        let (journal, _) = pc.open();
        assert_eq!(journal.entries().count(), 0);
        let kept = std::fs::read_to_string(pc.path.with_extension("estragado")).unwrap();
        assert_eq!(kept, "{quebrado");
    }
}
