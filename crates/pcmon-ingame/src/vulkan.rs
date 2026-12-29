//! Overlay em jogos Vulkan. A hudhook não tem Vulkan: os desvios e o desenho são daqui.
//!
//! O painel é desenhado na imagem que o jogo acabou de mandar mostrar, na mesma fila dele e sem
//! mudar nada do que ele criou. Na dúvida (fila, formato ou placa fora do comum) não desenha, e o
//! Coolhead cai para a janela por cima.

mod gpu;

use std::collections::HashMap;
use std::ffi::{CStr, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use ash::vk;
use hudhook::windows::Win32::Foundation::{FreeLibrary, HMODULE};
use hudhook::windows::Win32::System::LibraryLoader::{
    GetModuleHandleExW, GetModuleHandleW, GetProcAddress,
};
use hudhook::windows::core::{PCSTR, w};

use crate::Panel;
use crate::drawing::{Drawing, OTHER_WINDOW};
use crate::hook::{self, Inside, Slot};
use gpu::Gpu;

/// Cada placa pode ter a própria função de mostrar quadros.
const SLOTS: usize = 4;
type Slots = [Slot; SLOTS];

static PRESENT: Slots = [const { Slot::new() }; SLOTS];
static CREATE: Slots = [const { Slot::new() }; SLOTS];
static DESTROY: Slots = [const { Slot::new() }; SLOTS];
static DESTROY_DEVICE: Slots = [const { Slot::new() }; SLOTS];

/// O jogo mostrou algum quadro com o Vulkan.
static SEEN: AtomicBool = AtomicBool::new(false);
/// Trocado por `true` para limpar tudo no próximo quadro.
static LEAVING: AtomicBool = AtomicBool::new(false);
static STATE: Mutex<Option<State>> = Mutex::new(None);

/// Depois que o overlay entra num jogo já aberto, falta saber o formato da tela. Pedir que o jogo a
/// refaça é a resposta comum de quando a janela muda, e ele pode ignorar.
const REBUILD_REQUESTS: u8 = 3;
const REBUILD_EVERY: Duration = Duration::from_secs(1);

/// O que o jogo pediu ao criar a tela.
#[derive(Clone, Copy)]
struct Screen {
    device: vk::Device,
    format: vk::Format,
    extent: vk::Extent2D,
    /// `false`: alguma coisa fora do que sabemos desenhar.
    supported: bool,
}

/// Placa por trás de uma função de mostrar quadros.
struct Card {
    memory: vk::PhysicalDeviceMemoryProperties,
    /// A única família de filas que desenha. `None`: há mais de uma, não dá para saber qual é.
    family: Option<u32>,
}

struct State {
    library: Library,
    /// Um por [`PRESENT`]. `None`: duas placas usam a mesma função.
    cards: [Option<Card>; SLOTS],
    screens: HashMap<vk::SwapchainKHR, Screen>,
    drawing: Option<Drawing>,
    gpu: Option<Gpu>,
    asked: u8,
    asked_at: Option<Instant>,
}

// SAFETY: só é usado com a trava de `STATE`, uma thread por vez, e nada aqui depende da thread.
unsafe impl Send for State {}

fn state() -> MutexGuard<'static, Option<State>> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A `vulkan-1.dll` que o jogo carregou.
#[derive(Clone, Copy)]
struct Library(HMODULE);

impl Library {
    fn find(self, name: &CStr) -> *const c_void {
        // SAFETY: o módulo está carregado e o nome termina em zero.
        unsafe { GetProcAddress(self.0, PCSTR(name.as_ptr().cast())) }
            .map_or(std::ptr::null(), |function| function as *const c_void)
    }

    /// `false`: há uma camada entre o jogo e o nosso desvio. Ela pode trocar os nomes das peças, e
    /// os que chegam aqui não serviriam para as chamadas que passam por ela.
    ///
    /// # Safety
    /// `device` precisa estar vivo.
    unsafe fn calls_directly(self, device: vk::Device, present: usize) -> bool {
        let find = self.find(c"vkGetDeviceProcAddr");
        if find.is_null() {
            return false;
        }
        // SAFETY: a função tem esta assinatura; o resto é garantido por quem chama.
        unsafe {
            let find = std::mem::transmute::<*const c_void, vk::PFN_vkGetDeviceProcAddr>(find);
            find(device, c"vkQueuePresentKHR".as_ptr())
                .is_some_and(|function| function as usize == present)
        }
    }
}

/// Desvios do Vulkan, e a instância que segura o driver carregado enquanto eles existem.
pub struct Vulkan {
    instance: ash::Instance,
    /// Sai por último, depois da instância.
    _held: Held,
}

/// Referência à `vulkan-1.dll` que o jogo carregou.
struct Held(Library);

impl Held {
    fn vulkan() -> Option<Self> {
        let mut module = HMODULE::default();
        // SAFETY: o nome é fixo; só aumenta a contagem de um módulo já carregado.
        unsafe { GetModuleHandleExW(0, w!("vulkan-1.dll"), &mut module) }.ok()?;
        Some(Self(Library(module)))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: devolve a referência pega em `vulkan`.
        let _ = unsafe { FreeLibrary(self.0.0) };
    }
}

impl Vulkan {
    pub fn is_loaded() -> bool {
        // SAFETY: só procura um módulo já carregado.
        unsafe { GetModuleHandleW(w!("vulkan-1.dll")) }.is_ok()
    }

    /// A camada do FPS Monitor derruba o jogo quando alguém cria uma segunda instância, e sem ela não
    /// há como achar as funções da placa.
    pub fn clashes() -> bool {
        // SAFETY: só procura um módulo já carregado.
        unsafe { GetModuleHandleW(w!("fpsmonvk64.dll")) }.is_ok()
    }

    /// Começa só olhando. `None` se o jogo não carregou o Vulkan ou se não deu.
    pub fn start() -> Option<Self> {
        // Com uma referência nossa: o jogo pode soltar a DLL e carregar de novo ao refazer tudo, e os
        // desvios se perderiam junto.
        let held = Held::vulkan()?;
        let library = held.0;
        let find = library.find(c"vkGetInstanceProcAddr");
        if find.is_null() {
            return None;
        }
        // SAFETY: a função tem esta assinatura, e `held` mantém a DLL carregada.
        let entry = unsafe {
            ash::Entry::from_static_fn(ash::StaticFn {
                get_instance_proc_addr: std::mem::transmute::<
                    *const c_void,
                    vk::PFN_vkGetInstanceProcAddr,
                >(find),
            })
        };
        let extensions = [
            ash::khr::surface::NAME.as_ptr(),
            ash::khr::win32_surface::NAME.as_ptr(),
        ];
        let info = vk::InstanceCreateInfo::default().enabled_extension_names(&extensions);
        // SAFETY: `info` vive durante a chamada.
        let instance = unsafe { entry.create_instance(&info, None) }.ok()?;
        let vulkan = Self {
            instance,
            _held: held,
        };
        // O jogo ainda não tinha criado a dele: a camada entrou agora, com a nossa.
        if Self::clashes() {
            return None;
        }
        let mut cards = [const { None }; SLOTS];
        // SAFETY: a instância está viva.
        for card in unsafe { vulkan.instance.enumerate_physical_devices() }.unwrap_or_default() {
            vulkan.hook(card, &mut cards);
        }
        if PRESENT[0].target() == 0 {
            return None;
        }
        *state() = Some(State {
            library,
            cards,
            screens: HashMap::new(),
            drawing: None,
            gpu: None,
            asked: 0,
            asked_at: None,
        });
        hook::enable(&all()).then_some(vulkan)
    }

    pub fn saw_frames(&self) -> bool {
        SEEN.load(Ordering::Acquire)
    }

    pub fn draw(&self, panel: Panel) {
        if let Some(state) = state().as_mut() {
            state.drawing = Some(Drawing::new(panel));
        }
    }

    /// Só o jogo pode dizer quando a imagem não está em uso: espera o próximo quadro dele limpar.
    pub fn leave(self) {
        LEAVING.store(true, Ordering::Release);
        while state().as_ref().is_some_and(|state| state.gpu.is_some()) {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Descobre as funções desta placa por um dispositivo provisório e prepara os desvios.
    fn hook(&self, card: vk::PhysicalDevice, cards: &mut [Option<Card>; SLOTS]) {
        let extensions = [ash::khr::swapchain::NAME.as_ptr()];
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(0)
            .queue_priorities(&[1.0])];
        let info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&extensions);
        // SAFETY: `info` vive durante a chamada; o dispositivo é só nosso e sai no fim.
        let addresses = unsafe {
            let Ok(device) = self.instance.create_device(card, &info, None) else {
                return;
            };
            let find = |name: &CStr| {
                self.instance
                    .get_device_proc_addr(device.handle(), name.as_ptr())
                    .map_or(0, |function| function as usize)
            };
            let addresses = [
                find(c"vkQueuePresentKHR"),
                find(c"vkCreateSwapchainKHR"),
                find(c"vkDestroySwapchainKHR"),
                find(c"vkDestroyDevice"),
            ];
            device.destroy_device(None);
            addresses
        };
        if addresses.contains(&0) {
            return;
        }
        let [present, create, destroy, destroy_device] = addresses;
        // SAFETY: cada endereço foi pedido pelo nome da função com a assinatura do desvio.
        let (slot, new) = unsafe {
            add(
                &CREATE,
                create,
                &[
                    on_create::<0> as *const (),
                    on_create::<1> as *const (),
                    on_create::<2> as *const (),
                    on_create::<3> as *const (),
                ],
            );
            add(
                &DESTROY,
                destroy,
                &[
                    on_destroy::<0> as *const (),
                    on_destroy::<1> as *const (),
                    on_destroy::<2> as *const (),
                    on_destroy::<3> as *const (),
                ],
            );
            add(
                &DESTROY_DEVICE,
                destroy_device,
                &[
                    on_destroy_device::<0> as *const (),
                    on_destroy_device::<1> as *const (),
                    on_destroy_device::<2> as *const (),
                    on_destroy_device::<3> as *const (),
                ],
            );
            match add(
                &PRESENT,
                present,
                &[
                    on_present::<0> as *const (),
                    on_present::<1> as *const (),
                    on_present::<2> as *const (),
                    on_present::<3> as *const (),
                ],
            ) {
                Some(found) => found,
                None => return,
            }
        };
        cards[slot] = new.then(|| {
            // SAFETY: a placa veio desta instância.
            let (memory, families) = unsafe {
                (
                    self.instance.get_physical_device_memory_properties(card),
                    self.instance
                        .get_physical_device_queue_family_properties(card),
                )
            };
            let mut drawing = (0..)
                .zip(&families)
                .filter(|(_, family)| family.queue_flags.contains(vk::QueueFlags::GRAPHICS));
            let family = drawing.next().map(|(index, _)| index);
            Card {
                memory,
                family: family.filter(|_| drawing.next().is_none()),
            }
        });
    }
}

impl Drop for Vulkan {
    fn drop(&mut self) {
        hook::remove(&all());
        *state() = None;
        // SAFETY: nada mais usa a instância.
        unsafe { self.instance.destroy_instance(None) };
    }
}

fn all() -> Vec<&'static Slot> {
    [&PRESENT, &CREATE, &DESTROY, &DESTROY_DEVICE]
        .into_iter()
        .flatten()
        .collect()
}

/// Prepara o desvio, ou acha o que já existe. Devolve o lugar e se é novo.
///
/// # Safety
/// `detours` precisam ter a assinatura da função em `target`.
unsafe fn add(slots: &Slots, target: usize, detours: &[*const (); SLOTS]) -> Option<(usize, bool)> {
    if let Some(known) = slots.iter().position(|slot| slot.target() == target) {
        return Some((known, false));
    }
    let free = slots.iter().position(|slot| slot.target() == 0)?;
    // SAFETY: garantido por quem chama.
    unsafe { slots[free].create(target, detours[free]) }.then_some((free, true))
}

unsafe extern "system" fn on_present<const SLOT: usize>(
    queue: vk::Queue,
    info: *const vk::PresentInfoKHR<'_>,
) -> vk::Result {
    let _inside = Inside::enter();
    SEEN.store(true, Ordering::Release);
    // SAFETY: esta função só é chamada pelo desvio deste lugar.
    let original = unsafe { PRESENT[SLOT].original::<vk::PFN_vkQueuePresentKHR>() };
    // SAFETY: o jogo mandou `info`, que vive durante a chamada.
    let drawn = catch_unwind(AssertUnwindSafe(|| unsafe {
        frame(SLOT, queue, info.as_ref()?)
    }));
    let drawn = drawn.unwrap_or_else(|_| {
        // Algo nosso quebrou: nunca mais desenha neste jogo.
        if let Some(state) = state().as_mut() {
            state.drawing = None;
        }
        None
    });
    // SAFETY: repassa o que o jogo mandou. Quando desenhamos, o nosso desenho já esperou os sinais
    // do jogo, e a tela espera o nosso.
    unsafe {
        match drawn {
            Some(Frame::Drawn(ready)) => {
                let mut changed = *info;
                changed.wait_semaphore_count = 1;
                changed.p_wait_semaphores = &ready;
                original(queue, &changed)
            }
            Some(Frame::AskRebuild) => {
                let result = original(queue, info);
                if result != vk::Result::SUCCESS {
                    return result;
                }
                if let Some(first) = (*info).p_results.as_mut() {
                    *first = vk::Result::SUBOPTIMAL_KHR;
                }
                vk::Result::SUBOPTIMAL_KHR
            }
            None => original(queue, info),
        }
    }
}

enum Frame {
    /// Sinal de que o desenho acabou.
    Drawn(vk::Semaphore),
    AskRebuild,
}

/// # Safety
/// Só de dentro de `vkQueuePresentKHR`, com o que o jogo passou.
unsafe fn frame(slot: usize, queue: vk::Queue, info: &vk::PresentInfoKHR<'_>) -> Option<Frame> {
    // Ocupado: outra janela ou outra thread. Este quadro vai sem painel.
    let mut guard = match STATE.try_lock() {
        Ok(guard) => guard,
        Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
        Err(TryLockError::WouldBlock) => return None,
    };
    let state = guard.as_mut()?;
    if LEAVING.load(Ordering::Acquire) {
        if state.gpu.as_ref().is_some_and(|gpu| gpu.queue() == queue)
            && let Some(gpu) = state.gpu.take()
        {
            // SAFETY: a fila é do jogo e está parada nesta chamada.
            unsafe { gpu.finish_queue() };
        }
        return None;
    }
    let drawing = state.drawing.as_mut()?;
    if info.swapchain_count != 1 {
        return None;
    }
    // SAFETY: a lista tem um item, conferido acima.
    let (chain, image) = unsafe { (*info.p_swapchains, *info.p_image_indices) };
    let now = Instant::now();
    let Some(screen) = state.screens.get(&chain).copied() else {
        let wait = state
            .asked_at
            .is_some_and(|asked| now - asked < REBUILD_EVERY);
        if state.gpu.is_some() || wait || state.asked >= REBUILD_REQUESTS {
            return None;
        }
        state.asked += 1;
        state.asked_at = Some(now);
        return Some(Frame::AskRebuild);
    };
    if !screen.supported {
        return None;
    }
    if let Some(gpu) = &state.gpu
        && gpu.chain() != chain
    {
        if now - drawing.last < OTHER_WINDOW || gpu.queue() != queue {
            return None;
        }
        // SAFETY: idem.
        unsafe { state.gpu.take()?.finish_queue() };
    }
    if state.gpu.is_none() {
        let card = state.cards[slot].as_ref()?;
        // SAFETY: a tela está viva, porque o jogo a está mostrando agora.
        let made = unsafe {
            state
                .library
                .calls_directly(screen.device, PRESENT[slot].target())
                .then(|| Gpu::new(state.library, card, queue, chain, &screen))
                .flatten()
        };
        let Some(mut gpu) = made else {
            // Tentar de novo a cada quadro travaria o jogo.
            state.screens.get_mut(&chain)?.supported = false;
            return None;
        };
        drawing.start(&mut gpu);
        state.gpu = Some(gpu);
    }
    let gpu = state.gpu.as_mut()?;
    let size = [screen.extent.width as f32, screen.extent.height as f32];
    let data = drawing.frame(size, now, gpu);
    // SAFETY: os sinais e a imagem são deste quadro.
    unsafe {
        let waits = match info.wait_semaphore_count {
            0 => &[],
            count => std::slice::from_raw_parts(info.p_wait_semaphores, count as usize),
        };
        gpu.draw(data, image, waits).map(Frame::Drawn)
    }
}

unsafe extern "system" fn on_create<const SLOT: usize>(
    device: vk::Device,
    info: *const vk::SwapchainCreateInfoKHR<'_>,
    allocator: *const vk::AllocationCallbacks<'_>,
    chain: *mut vk::SwapchainKHR,
) -> vk::Result {
    let _inside = Inside::enter();
    // SAFETY: repassa o que o jogo mandou e lê os mesmos dados que o driver acabou de ler.
    unsafe {
        let original = CREATE[SLOT].original::<vk::PFN_vkCreateSwapchainKHR>();
        let result = original(device, info, allocator, chain);
        if result == vk::Result::SUCCESS
            && let (Some(info), Some(chain)) = (info.as_ref(), chain.as_ref())
            && let Some(state) = state().as_mut()
        {
            state.screens.insert(*chain, Screen::new(device, info));
            if let (Some(gpu), Some(drawing)) = (&state.gpu, &mut state.drawing)
                && gpu.chain() == info.old_swapchain
            {
                // A antiga não aparece mais: a nova pode entrar já no próximo quadro.
                drawing.last -= OTHER_WINDOW;
            }
        }
        result
    }
}

impl Screen {
    fn new(device: vk::Device, info: &vk::SwapchainCreateInfoKHR<'_>) -> Self {
        let formats = [
            vk::Format::B8G8R8A8_UNORM,
            vk::Format::R8G8B8A8_UNORM,
            vk::Format::B8G8R8A8_SRGB,
            vk::Format::R8G8B8A8_SRGB,
            vk::Format::A8B8G8R8_UNORM_PACK32,
            vk::Format::A8B8G8R8_SRGB_PACK32,
            vk::Format::A2B10G10R10_UNORM_PACK32,
            vk::Format::A2R10G10B10_UNORM_PACK32,
        ];
        let modes = [
            vk::PresentModeKHR::IMMEDIATE,
            vk::PresentModeKHR::MAILBOX,
            vk::PresentModeKHR::FIFO,
            vk::PresentModeKHR::FIFO_RELAXED,
        ];
        Self {
            device,
            format: info.image_format,
            extent: info.image_extent,
            supported: formats.contains(&info.image_format)
                && modes.contains(&info.present_mode)
                && info.image_color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                && info
                    .image_usage
                    .contains(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                && info.image_array_layers == 1
                && !info.flags.contains(vk::SwapchainCreateFlagsKHR::PROTECTED),
        }
    }

    /// O driver converte para sRGB ao escrever.
    fn converts(&self) -> bool {
        [
            vk::Format::B8G8R8A8_SRGB,
            vk::Format::R8G8B8A8_SRGB,
            vk::Format::A8B8G8R8_SRGB_PACK32,
        ]
        .contains(&self.format)
    }
}

unsafe extern "system" fn on_destroy<const SLOT: usize>(
    device: vk::Device,
    chain: vk::SwapchainKHR,
    allocator: *const vk::AllocationCallbacks<'_>,
) {
    let _inside = Inside::enter();
    // SAFETY: repassa o que o jogo mandou. Ele só pode apagar uma tela que não está em uso.
    unsafe {
        if let Some(state) = state().as_mut() {
            state.screens.remove(&chain);
            if state.gpu.as_ref().is_some_and(|gpu| gpu.chain() == chain)
                && let Some(gpu) = state.gpu.take()
            {
                gpu.finish();
            }
        }
        DESTROY[SLOT].original::<vk::PFN_vkDestroySwapchainKHR>()(device, chain, allocator);
    }
}

unsafe extern "system" fn on_destroy_device<const SLOT: usize>(
    device: vk::Device,
    allocator: *const vk::AllocationCallbacks<'_>,
) {
    let _inside = Inside::enter();
    // SAFETY: idem, para o dispositivo inteiro.
    unsafe {
        if let Some(state) = state().as_mut() {
            state.screens.retain(|_, screen| screen.device != device);
            if state.gpu.as_ref().is_some_and(|gpu| gpu.device() == device)
                && let Some(gpu) = state.gpu.take()
            {
                gpu.finish();
            }
        }
        DESTROY_DEVICE[SLOT].original::<vk::PFN_vkDestroyDevice>()(device, allocator);
    }
}
