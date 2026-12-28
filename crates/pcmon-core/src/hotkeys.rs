//! Atalhos que funcionam com outro programa na frente.
//!
//! Usa o registro de atalhos do Windows, não um gancho de teclado: o app só fica sabendo das
//! combinações que registrou, nunca do resto que a pessoa digita.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyboardLayout, HKL, HOT_KEY_MODIFIERS, MAPVK_VK_TO_CHAR, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MapVirtualKeyExW, RegisterHotKey, UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
};

const F1: u16 = 0x70;
const F5: u16 = 0x74;
const F12: u16 = 0x7B;
const F24: u16 = 0x87;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    TogglePanel,
    ToggleRecording,
    PanelStyle,
    Mark,
    SaveNumbers,
    /// A média, o 1% e o 0,1% recomeçam.
    ResetStats,
    /// O overlay vai para a janela em foco, ou sai dela.
    PickWindow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// Código da tecla no Windows (o `keyCode` do navegador).
    pub key: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyState {
    Active,
    /// Outra ação do Coolhead já usa estas teclas.
    Repeated(HotkeyAction),
    /// Outro programa já usa. O Windows não diz qual.
    Taken,
    /// Reservada pelo Windows, ou uma tecla comum sem Ctrl, Alt ou Shift.
    NotAllowed,
}

pub type Bindings = Vec<(HotkeyAction, Hotkey)>;
pub type BindingStates = Vec<(HotkeyAction, HotkeyState)>;

/// Ctrl + Alt com F5 a F11.
pub fn default_hotkeys() -> Bindings {
    use HotkeyAction::*;
    [
        PickWindow,
        ResetStats,
        TogglePanel,
        ToggleRecording,
        PanelStyle,
        Mark,
        SaveNumbers,
    ]
    .into_iter()
    .zip(F5..)
    .map(|(action, key)| {
        (
            action,
            Hotkey {
                ctrl: true,
                alt: true,
                shift: false,
                key,
            },
        )
    })
    .collect()
}

impl Hotkey {
    fn is_allowed(self) -> bool {
        let is_function = (F1..=F24).contains(&self.key);
        // Shift, Ctrl, Alt e as teclas Windows não servem como tecla principal.
        let is_modifier = matches!(self.key, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
        (1..=0xFE).contains(&self.key)
            && self.key != F12
            && !is_modifier
            // Só com Shift, uma letra ainda é digitação.
            && (is_function || self.ctrl || self.alt)
    }

    fn modifiers(self) -> HOT_KEY_MODIFIERS {
        let mut modifiers = MOD_NOREPEAT;
        for (pressed, flag) in [
            (self.ctrl, MOD_CONTROL),
            (self.alt, MOD_ALT),
            (self.shift, MOD_SHIFT),
        ] {
            if pressed {
                modifiers |= flag;
            }
        }
        modifiers
    }
}

/// O que está escrito em cada tecla de letra, número ou símbolo, pelo código dela. Muda com o
/// teclado: a mesma tecla é Ç no brasileiro e ponto e vírgula no americano.
pub fn layout_key_names() -> HashMap<u16, String> {
    // SAFETY: sem ponteiros; zero é o teclado desta thread.
    names_in(unsafe { GetKeyboardLayout(0) })
}

fn names_in(layout: HKL) -> HashMap<u16, String> {
    let name = |key: u16| {
        // SAFETY: sem ponteiros.
        let symbol = unsafe { MapVirtualKeyExW(key.into(), MAPVK_VK_TO_CHAR, Some(layout)) };
        // O bit mais alto marca os acentos, que esperam a próxima letra.
        char::from_u32(symbol & 0x7FFF_FFFF)
            .filter(|symbol| !symbol.is_control() && !symbol.is_whitespace())
            .map(|symbol| symbol.to_uppercase().to_string())
    };
    (1..=0xFE)
        .filter_map(|key| Some((key, name(key)?)))
        .collect()
}

pub struct Hotkeys {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
    requests: Option<Sender<Bindings>>,
    answers: Receiver<BindingStates>,
}

impl Hotkeys {
    /// `on_press` roda na thread dos atalhos: deve voltar rápido.
    pub fn start(on_press: impl Fn(HotkeyAction) + Send + 'static) -> Result<Self> {
        let (requests, received) = channel();
        let (answer, answers) = channel();
        let (ready, started) = channel();
        let thread = std::thread::spawn(move || {
            let mut message = MSG::default();
            // SAFETY: cria a fila de mensagens desta thread; `message` vive durante a chamada.
            let id = unsafe {
                let _ = PeekMessageW(&mut message, None, WM_APP, WM_APP, PM_NOREMOVE);
                GetCurrentThreadId()
            };
            let _ = ready.send(id);
            listen(&received, &answer, on_press);
        });
        Ok(Self {
            thread_id: started.recv().context("abrir a thread de atalhos")?,
            thread: Some(thread),
            requests: Some(requests),
            answers,
        })
    }

    /// Troca todos os atalhos. Lista vazia libera as teclas para os outros programas.
    pub fn set(&self, bindings: Bindings) -> Result<BindingStates> {
        self.requests
            .as_ref()
            .context("atalhos encerrados")?
            .send(bindings)?;
        self.wake();
        Ok(self.answers.recv()?)
    }

    fn wake(&self) {
        // SAFETY: a mensagem não leva ponteiros.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_APP, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Hotkeys {
    fn drop(&mut self) {
        self.requests = None;
        self.wake();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(
    requests: &Receiver<Bindings>,
    answers: &Sender<BindingStates>,
    on_press: impl Fn(HotkeyAction),
) {
    use std::sync::mpsc::TryRecvError;
    let mut active: Bindings = Vec::new();
    let mut message = MSG::default();
    // SAFETY: `message` vive durante a chamada. Zero é fim e -1 é erro.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        match message.message {
            WM_HOTKEY => {
                if let Some((action, _)) = active.get(message.wParam.0) {
                    on_press(*action);
                }
            }
            WM_APP => {
                let bindings = match requests.try_recv() {
                    Ok(bindings) => bindings,
                    Err(TryRecvError::Empty) => continue,
                    Err(TryRecvError::Disconnected) => break,
                };
                unregister(active.len());
                active.clear();
                let states = register(bindings, &mut active);
                if answers.send(states).is_err() {
                    break;
                }
            }
            _ => {}
        }
    }
    unregister(active.len());
}

/// O número do atalho no Windows é a posição dele em `active`.
fn register(bindings: Bindings, active: &mut Bindings) -> BindingStates {
    let mut states = Vec::new();
    for (index, (action, hotkey)) in bindings.iter().enumerate() {
        let repeated = bindings[..index].iter().find(|(_, other)| other == hotkey);
        let state = if !hotkey.is_allowed() {
            HotkeyState::NotAllowed
        } else if let Some((other, _)) = repeated {
            HotkeyState::Repeated(*other)
        } else {
            let id = active.len() as i32;
            // SAFETY: sem janela, o aviso vem para a fila desta thread.
            match unsafe { RegisterHotKey(None, id, hotkey.modifiers(), hotkey.key.into()) } {
                Ok(()) => {
                    active.push((*action, *hotkey));
                    HotkeyState::Active
                }
                Err(_) => HotkeyState::Taken,
            }
        };
        states.push((*action, state));
    }
    states
}

fn unregister(count: usize) {
    for id in 0..count {
        // SAFETY: só remove atalhos registrados por esta mesma thread.
        let _ = unsafe { UnregisterHotKey(None, id as i32) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HotkeyAction::*;

    fn hotkey(key: u16) -> Hotkey {
        Hotkey {
            ctrl: true,
            alt: true,
            shift: true,
            key,
        }
    }

    #[test]
    fn conflicts_are_explained_and_keys_are_freed() {
        // F20 a F22 com três modificadores: nenhum teclado comum usa.
        let first = Hotkeys::start(|_| {}).unwrap();
        let states = first
            .set(vec![
                (TogglePanel, hotkey(0x83)),
                (Mark, hotkey(0x83)),
                (PanelStyle, hotkey(F12)),
            ])
            .unwrap();
        assert_eq!(
            states,
            [
                (TogglePanel, HotkeyState::Active),
                (Mark, HotkeyState::Repeated(TogglePanel)),
                (PanelStyle, HotkeyState::NotAllowed),
            ]
        );

        let second = Hotkeys::start(|_| {}).unwrap();
        let other = vec![(Mark, hotkey(0x83))];
        assert_eq!(
            second.set(other.clone()).unwrap(),
            [(Mark, HotkeyState::Taken)]
        );
        first.set(vec![]).unwrap();
        assert_eq!(second.set(other).unwrap(), [(Mark, HotkeyState::Active)]);
    }

    #[test]
    fn keys_have_the_name_written_on_them() {
        let names = layout_key_names();
        assert_eq!(names[&u16::from(b'A')], "A");
        assert!(!names.contains_key(&F5));
        // Vírgula e ponto, iguais em quase todo teclado.
        assert_eq!((&*names[&0xBC], &*names[&0xBE]), (",", "."));
    }

    /// Põe o teclado ABNT2 no Windows por um instante. Fica fora dos testes comuns.
    #[test]
    #[ignore = "mexe na lista de teclados do PC"]
    fn brazilian_keyboard() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            KLF_NOTELLSHELL, LoadKeyboardLayoutW, UnloadKeyboardLayout,
        };
        // SAFETY: o texto é fixo, e o teclado só é usado antes de sair da lista.
        let names = unsafe {
            let layout =
                LoadKeyboardLayoutW(windows::core::w!("00010416"), KLF_NOTELLSHELL).unwrap();
            let names = names_in(layout);
            UnloadKeyboardLayout(layout).unwrap();
            names
        };
        let key = |code: u16| &*names[&code];
        let found = [0xBA, 0xBF, 0xC0, 0xC1, 0xDB, 0xDC, 0xDD, 0xDE, 0xE2].map(key);
        assert_eq!(found, ["Ç", ";", "'", "/", "´", "]", "[", "~", "\\"]);
    }

    #[test]
    fn plain_typing_is_never_captured() {
        let plain = |key| Hotkey {
            ctrl: false,
            alt: false,
            shift: true,
            key,
        };
        assert!(!plain(u16::from(b'A')).is_allowed());
        assert!(plain(F5).is_allowed());
        assert!(!hotkey(0x11).is_allowed());
        assert!(default_hotkeys().iter().all(|(_, key)| key.is_allowed()));
    }

    /// Aperta F24 de verdade. Fica fora dos testes comuns porque precisa da área de trabalho.
    #[test]
    #[ignore = "simula uma tecla no PC"]
    fn a_real_key_press_arrives() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_F24,
        };
        let (pressed, received) = channel();
        let hotkeys = Hotkeys::start(move |action| pressed.send(action).unwrap()).unwrap();
        let f24 = Hotkey {
            ctrl: false,
            alt: false,
            shift: false,
            key: F24,
        };
        assert_eq!(
            hotkeys.set(vec![(Mark, f24)]).unwrap(),
            [(Mark, HotkeyState::Active)]
        );
        let input = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VK_F24,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let keys = [input(Default::default()), input(KEYEVENTF_KEYUP)];
        // SAFETY: a lista vive durante a chamada e o tamanho informado é o do tipo.
        assert_eq!(unsafe { SendInput(&keys, size_of::<INPUT>() as i32) }, 2);
        let wait = std::time::Duration::from_secs(2);
        assert_eq!(received.recv_timeout(wait), Ok(Mark));
    }
}
