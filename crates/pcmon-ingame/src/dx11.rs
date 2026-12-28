//! Overlay em jogos DirectX 11. A hudhook monta as peças uma vez só: quando o jogo troca de placa ou
//! refaz o dispositivo, ela segue desenhando no antigo e nada aparece. Por isso o desvio é daqui.

mod gpu;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use hudhook::windows::Win32::Graphics::Direct3D11::ID3D11Device;
use hudhook::windows::Win32::Graphics::Dxgi::{DXGI_PRESENT_TEST, IDXGISwapChain};
use hudhook::windows::core::{HRESULT, Interface};

use crate::Panel;
use crate::drawing::{Drawing, OTHER_WINDOW};
use crate::hook::{self, Inside, Slot};
use crate::probe::{self, Present, Present1};
use gpu::Gpu;

static PRESENT: Slot = Slot::new();
static PRESENT1: Slot = Slot::new();
static STATE: Mutex<Option<State>> = Mutex::new(None);
/// Trocado por `true` para limpar tudo no próximo quadro.
static LEAVING: AtomicBool = AtomicBool::new(false);

/// Depois de um erro, espera antes de montar tudo de novo. Com erros demais, desiste, e o Coolhead
/// cai para a janela por cima.
const RETRY: Duration = Duration::from_secs(1);
const MAX_FAILURES: u8 = 5;

struct State {
    drawing: Drawing,
    gpu: Option<Gpu>,
    /// Endereço da tela em que o painel está. Só para comparar.
    chain: usize,
    failures: u8,
    failed_at: Option<Instant>,
}

// SAFETY: só é usado com a trava de `STATE`, uma thread por vez, e nada aqui depende da thread.
unsafe impl Send for State {}

fn state() -> MutexGuard<'static, Option<State>> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct Dx11;

impl Dx11 {
    pub fn start(panel: Panel) -> Option<Self> {
        let (present, present1) = probe::addresses()?;
        *state() = Some(State {
            drawing: Drawing::new(panel),
            gpu: None,
            chain: 0,
            failures: 0,
            failed_at: None,
        });
        // SAFETY: os endereços vêm da tabela da própria DXGI, nas posições destas funções.
        let created = unsafe {
            PRESENT.create(present, on_present as *const ())
                | PRESENT1.create(present1, on_present1 as *const ())
        };
        let dx11 = Self;
        (created && hook::enable(&[&PRESENT, &PRESENT1])).then_some(dx11)
    }

    /// As peças são soltas na thread que desenha: espera o próximo quadro do jogo.
    pub fn leave(self) {
        LEAVING.store(true, Ordering::Release);
        while state().as_ref().is_some_and(|state| state.gpu.is_some()) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Dx11 {
    fn drop(&mut self) {
        hook::remove(&[&PRESENT, &PRESENT1]);
        *state() = None;
    }
}

unsafe extern "system" fn on_present(chain: *mut c_void, interval: u32, flags: u32) -> HRESULT {
    let _inside = Inside::enter();
    // SAFETY: repassa o que o jogo mandou; o desvio existe, porque esta função foi chamada.
    unsafe {
        draw(chain, flags);
        PRESENT.original::<Present>()(chain, interval, flags)
    }
}

unsafe extern "system" fn on_present1(
    chain: *mut c_void,
    interval: u32,
    flags: u32,
    parameters: *const c_void,
) -> HRESULT {
    let _inside = Inside::enter();
    // SAFETY: idem.
    unsafe {
        draw(chain, flags);
        PRESENT1.original::<Present1>()(chain, interval, flags, parameters)
    }
}

/// # Safety
/// `chain` precisa ser a `IDXGISwapChain` que o jogo está mostrando.
unsafe fn draw(chain: *mut c_void, flags: u32) {
    if flags & DXGI_PRESENT_TEST.0 != 0 {
        return;
    }
    // SAFETY: garantido por quem chama.
    let done = catch_unwind(AssertUnwindSafe(|| unsafe { frame(chain) }));
    if done.is_err() {
        // Algo nosso quebrou: nunca mais desenha neste jogo.
        if let Some(state) = state().as_mut() {
            state.gpu = None;
            state.failures = MAX_FAILURES;
        }
    }
}

/// # Safety
/// Idem.
unsafe fn frame(chain: *mut c_void) {
    // Ocupado: outra janela ou outra thread. Este quadro vai sem painel.
    let mut guard = match STATE.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    let Some(state) = guard.as_mut() else {
        return;
    };
    // SAFETY: a tela está viva durante a chamada; só empresta, sem mexer na contagem de donos.
    let Some(screen) = (unsafe { IDXGISwapChain::from_raw_borrowed(&chain) }) else {
        return;
    };
    // SAFETY: idem.
    let Ok(device) = (unsafe { screen.GetDevice::<ID3D11Device>() }) else {
        return;
    };
    if LEAVING.load(Ordering::Acquire) {
        state.gpu = None;
        return;
    }
    let now = Instant::now();
    let waiting = |since: Option<Instant>| since.is_some_and(|since| now - since < RETRY);
    if state.failures >= MAX_FAILURES || waiting(state.failed_at) {
        return;
    }
    let same = state.chain == chain as usize;
    if state.gpu.is_some() && !same && now - state.drawing.last < OTHER_WINDOW {
        return;
    }
    state.chain = chain as usize;
    // SAFETY: a tela é a deste quadro.
    if unsafe { paint(state, screen, device, now) }.is_none() {
        state.gpu = None;
        state.failures += 1;
        state.failed_at = Some(now);
    }
}

/// `None`: a placa recusou alguma coisa.
///
/// # Safety
/// Só de dentro de `Present`, com a tela que o jogo passou e o dispositivo dela.
unsafe fn paint(
    state: &mut State,
    screen: &IDXGISwapChain,
    device: ID3D11Device,
    now: Instant,
) -> Option<()> {
    if state.gpu.as_ref().is_some_and(|gpu| !gpu.is_from(&device)) {
        state.gpu = None;
    }
    if state.gpu.is_none() {
        let mut gpu = Gpu::new(device).ok()?;
        state.drawing.start(&mut gpu);
        state.gpu = Some(gpu);
    }
    let gpu = state.gpu.as_mut()?;
    // SAFETY: garantido por quem chama.
    unsafe {
        let desc = screen.GetDesc().ok()?.BufferDesc;
        let size = [desc.Width as f32, desc.Height as f32];
        let data = state.drawing.frame(size, now, gpu);
        gpu.draw(data, screen).ok()
    }
}
