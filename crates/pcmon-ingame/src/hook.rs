//! Desvios de função que podem ser postos e tirados sozinhos, com a MinHook que a hudhook traz.

use std::ffi::c_void;
use std::ptr::{null_mut, with_exposed_provenance_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use hudhook::mh::{
    MH_ApplyQueued, MH_CreateHook, MH_Initialize, MH_QueueDisableHook, MH_QueueEnableHook,
    MH_STATUS, MH_Uninitialize,
};

unsafe extern "system" {
    /// A hudhook não declara esta, mas a biblioteca vem junto.
    fn MH_RemoveHook(target: *mut c_void) -> MH_STATUS;
}

/// Chamadas do jogo que estão dentro de uma função nossa.
static INSIDE: AtomicUsize = AtomicUsize::new(0);

/// Vive enquanto a chamada está aqui dentro: a DLL não pode sair antes.
pub struct Inside;

impl Inside {
    pub fn enter() -> Self {
        INSIDE.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for Inside {
    fn drop(&mut self) {
        INSIDE.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn start() -> bool {
    // SAFETY: sem parâmetros. Repetir não faz mal.
    let status = unsafe { MH_Initialize() };
    matches!(
        status,
        MH_STATUS::MH_OK | MH_STATUS::MH_ERROR_ALREADY_INITIALIZED
    )
}

/// Só depois de tirar todos os desvios.
pub fn stop() {
    // SAFETY: sem parâmetros.
    let _ = unsafe { MH_Uninitialize() };
}

/// Lugar fixo de um desvio: a função original precisa ser achada sem trava, a cada quadro.
pub struct Slot {
    target: AtomicUsize,
    original: AtomicUsize,
}

impl Slot {
    pub const fn new() -> Self {
        Self {
            target: AtomicUsize::new(0),
            original: AtomicUsize::new(0),
        }
    }

    /// Prepara o desvio, ainda desligado.
    ///
    /// # Safety
    /// `target` precisa ser uma função com a mesma assinatura de `detour`.
    pub unsafe fn create(&self, target: usize, detour: *const ()) -> bool {
        let mut original = null_mut();
        // SAFETY: garantido por quem chama.
        let status = unsafe {
            MH_CreateHook(
                with_exposed_provenance_mut(target),
                detour.cast_mut().cast(),
                &mut original,
            )
        };
        if status != MH_STATUS::MH_OK {
            return false;
        }
        self.original
            .store(original.expose_provenance(), Ordering::SeqCst);
        self.target.store(target, Ordering::SeqCst);
        true
    }

    pub fn target(&self) -> usize {
        self.target.load(Ordering::Acquire)
    }

    /// A função original.
    ///
    /// # Safety
    /// `F` precisa ser o tipo da função passada em [`Slot::create`], e o desvio precisa existir.
    pub unsafe fn original<F: Copy>(&self) -> F {
        const { assert!(size_of::<F>() == size_of::<usize>()) };
        let original = self.original.load(Ordering::Acquire);
        // SAFETY: garantido por quem chama.
        unsafe { std::mem::transmute_copy(&original) }
    }
}

/// Liga de uma vez os que foram criados.
pub fn enable(slots: &[&Slot]) -> bool {
    apply(slots, |target| {
        // SAFETY: o desvio deste endereço foi criado antes.
        unsafe { MH_QueueEnableHook(target) }
    })
}

/// Desliga, espera as chamadas que já entraram e apaga.
pub fn remove(slots: &[&Slot]) {
    apply(slots, |target| {
        // SAFETY: idem.
        unsafe { MH_QueueDisableHook(target) }
    });
    // Quem acabou de cair no desvio pode ainda não ter se contado; quem saiu da conta ainda tem
    // umas poucas instruções para rodar.
    loop {
        std::thread::sleep(Duration::from_millis(100));
        if INSIDE.load(Ordering::SeqCst) == 0 {
            break;
        }
    }
    std::thread::sleep(Duration::from_millis(100));
    for slot in slots {
        let target = slot.target.swap(0, Ordering::SeqCst);
        if target != 0 {
            // SAFETY: desligado e sem ninguém dentro.
            let _ = unsafe { MH_RemoveHook(with_exposed_provenance_mut(target)) };
        }
    }
}

fn apply(slots: &[&Slot], queue: impl Fn(*mut c_void) -> MH_STATUS) -> bool {
    let mut fine = true;
    for slot in slots {
        let target = slot.target();
        if target != 0 {
            fine &= queue(with_exposed_provenance_mut(target)) == MH_STATUS::MH_OK;
        }
    }
    // SAFETY: sem parâmetros.
    let applied = unsafe { MH_ApplyQueued() } == MH_STATUS::MH_OK;
    fine && applied
}
