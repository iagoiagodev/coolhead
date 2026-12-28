//! "Jogo" de teste em Vulkan. As opções estão em `comum`. `COOLHEAD_SRGB=1` usa uma tela que
//! converte as cores sozinha.

mod comum;

use ash::vk;
use comum::{Game, Image, Result, SKY, Size};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;

struct Vulkan {
    _entry: ash::Entry,
    instance: ash::Instance,
    surfaces: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    card: vk::PhysicalDevice,
    device: ash::Device,
    chains: ash::khr::swapchain::Device,
    queue: vk::Queue,
    pool: vk::CommandPool,
    commands: vk::CommandBuffer,
    fence: vk::Fence,
    acquired: vk::Semaphore,
    size: Size,
    chain: vk::SwapchainKHR,
    images: Vec<Shown>,
    old: bool,
}

#[derive(Clone, Copy)]
struct Shown {
    image: vk::Image,
    /// Fica preso até a imagem voltar.
    done: vk::Semaphore,
    shown: bool,
}

fn main() -> Result<()> {
    comum::run::<Vulkan>()
}

fn srgb() -> bool {
    std::env::var_os("COOLHEAD_SRGB").is_some()
}

fn whole() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        level_count: 1,
        layer_count: 1,
        ..Default::default()
    }
}

impl Game for Vulkan {
    fn new(window: HWND, size: Size) -> Result<Self> {
        // SAFETY: uso comum; as descrições vivem durante cada chamada.
        unsafe {
            let entry = ash::Entry::load()?;
            let extensions = [
                ash::khr::surface::NAME.as_ptr(),
                ash::khr::win32_surface::NAME.as_ptr(),
            ];
            let info = vk::InstanceCreateInfo::default().enabled_extension_names(&extensions);
            let instance = entry.create_instance(&info, None)?;
            let surfaces = ash::khr::surface::Instance::new(&entry, &instance);
            let surface = ash::khr::win32_surface::Instance::new(&entry, &instance)
                .create_win32_surface(
                    &vk::Win32SurfaceCreateInfoKHR::default()
                        .hinstance(GetModuleHandleW(None)?.0 as isize)
                        .hwnd(window.0 as isize),
                    None,
                )?;
            let card = instance.enumerate_physical_devices()?[0];
            let families = instance.get_physical_device_queue_family_properties(card);
            let family = (0..)
                .zip(&families)
                .find(|(_, family)| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
                .ok_or("sem fila de desenho")?
                .0;
            if !surfaces.get_physical_device_surface_support(card, family, surface)? {
                return Err("a placa não mostra nesta janela".into());
            }
            let queues = [vk::DeviceQueueCreateInfo::default()
                .queue_family_index(family)
                .queue_priorities(&[1.0])];
            let extensions = [ash::khr::swapchain::NAME.as_ptr()];
            let device = instance.create_device(
                card,
                &vk::DeviceCreateInfo::default()
                    .queue_create_infos(&queues)
                    .enabled_extension_names(&extensions),
                None,
            )?;
            let chains = ash::khr::swapchain::Device::new(&instance, &device);
            let queue = device.get_device_queue(family, 0);
            let pool = device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                    .queue_family_index(family),
                None,
            )?;
            let commands = device.allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(pool)
                    .command_buffer_count(1),
            )?[0];
            let fence = device.create_fence(&Default::default(), None)?;
            let acquired = device.create_semaphore(&Default::default(), None)?;
            let mut game = Self {
                _entry: entry,
                instance,
                surfaces,
                surface,
                card,
                device,
                chains,
                queue,
                pool,
                commands,
                fence,
                acquired,
                size,
                chain: Default::default(),
                images: Vec::new(),
                old: false,
            };
            game.build()?;
            Ok(game)
        }
    }

    fn resize(&mut self, size: Size) -> Result<()> {
        self.size = size;
        self.build()
    }

    fn frame(&mut self, read: bool, _vsync: bool) -> Result<Option<Image>> {
        // SAFETY: uso comum, tudo nesta thread, e cada quadro espera a placa acabar.
        unsafe {
            if std::mem::take(&mut self.old) {
                self.build()?;
            }
            let next = (self.chains).acquire_next_image(
                self.chain,
                u64::MAX,
                self.acquired,
                vk::Fence::null(),
            );
            let index = match next {
                Ok((index, _)) => index,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                    self.old = true;
                    return Ok(None);
                }
                Err(error) => return Err(error.into()),
            };
            let Shown { image, done, shown } = self.images[index as usize];
            let reading = read && shown;
            let copy = match reading {
                true => Some(self.new_copy()?),
                false => None,
            };
            let device = &self.device;
            device.begin_command_buffer(self.commands, &Default::default())?;
            let turn = |from, to, before, after| {
                let barrier = vk::ImageMemoryBarrier::default()
                    .image(image)
                    .old_layout(from)
                    .new_layout(to)
                    .src_access_mask(before)
                    .dst_access_mask(after)
                    .subresource_range(whole());
                device.cmd_pipeline_barrier(
                    self.commands,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[],
                    &[],
                    &[barrier],
                );
            };
            let write = vk::AccessFlags::TRANSFER_WRITE;
            let mut layout = vk::ImageLayout::UNDEFINED;
            if let Some((buffer, _)) = copy {
                layout = vk::ImageLayout::TRANSFER_SRC_OPTIMAL;
                turn(
                    vk::ImageLayout::PRESENT_SRC_KHR,
                    layout,
                    vk::AccessFlags::empty(),
                    vk::AccessFlags::TRANSFER_READ,
                );
                device.cmd_copy_image_to_buffer(
                    self.commands,
                    image,
                    layout,
                    buffer,
                    &[vk::BufferImageCopy::default()
                        .image_subresource(vk::ImageSubresourceLayers {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            layer_count: 1,
                            ..Default::default()
                        })
                        .image_extent(vk::Extent3D {
                            width: self.size.0,
                            height: self.size.1,
                            depth: 1,
                        })],
                );
            }
            let target = vk::ImageLayout::TRANSFER_DST_OPTIMAL;
            turn(layout, target, vk::AccessFlags::empty(), write);
            let [red, green, blue] = SKY.map(|part| {
                let part = f32::from(part) / 255.0;
                if srgb() {
                    ((part + 0.055) / 1.055).powf(2.4)
                } else {
                    part
                }
            });
            device.cmd_clear_color_image(
                self.commands,
                image,
                target,
                &vk::ClearColorValue {
                    float32: [red, green, blue, 1.0],
                },
                &[whole()],
            );
            let present = vk::ImageLayout::PRESENT_SRC_KHR;
            turn(target, present, write, vk::AccessFlags::empty());
            device.end_command_buffer(self.commands)?;
            let (waits, stages) = ([self.acquired], [vk::PipelineStageFlags::TRANSFER]);
            let (buffers, signals) = ([self.commands], [done]);
            device.queue_submit(
                self.queue,
                &[vk::SubmitInfo::default()
                    .wait_semaphores(&waits)
                    .wait_dst_stage_mask(&stages)
                    .command_buffers(&buffers)
                    .signal_semaphores(&signals)],
                self.fence,
            )?;
            let (chains, indices) = ([self.chain], [index]);
            let shown = (self.chains).queue_present(
                self.queue,
                &vk::PresentInfoKHR::default()
                    .wait_semaphores(&signals)
                    .swapchains(&chains)
                    .image_indices(&indices),
            );
            match shown {
                Ok(old) => self.old = old,
                Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => self.old = true,
                Err(error) => return Err(error.into()),
            }
            device.wait_for_fences(&[self.fence], true, u64::MAX)?;
            device.reset_fences(&[self.fence])?;
            self.images[index as usize].shown = true;
            let Some((buffer, memory)) = copy else {
                return Ok(None);
            };
            let length = self.size.0 as usize * self.size.1 as usize * 4;
            let data = device.map_memory(memory, 0, vk::WHOLE_SIZE, Default::default())?;
            let mut pixels = std::slice::from_raw_parts(data.cast::<u8>(), length).to_vec();
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            device.destroy_buffer(buffer, None);
            device.free_memory(memory, None);
            Ok(Some(Image {
                size: self.size,
                pixels,
            }))
        }
    }
}

impl Vulkan {
    /// Faz a tela, no lugar da anterior se houver.
    fn build(&mut self) -> Result<()> {
        // SAFETY: a placa já acabou; a tela antiga só sai depois de a nova existir.
        unsafe {
            self.device.device_wait_idle()?;
            let limits = (self.surfaces)
                .get_physical_device_surface_capabilities(self.card, self.surface)?;
            if limits.current_extent.width != u32::MAX {
                self.size = (limits.current_extent.width, limits.current_extent.height);
            }
            let format = if srgb() {
                vk::Format::B8G8R8A8_SRGB
            } else {
                vk::Format::B8G8R8A8_UNORM
            };
            let old = self.chain;
            self.chain = self.chains.create_swapchain(
                &vk::SwapchainCreateInfoKHR::default()
                    .surface(self.surface)
                    .min_image_count(limits.min_image_count.max(3))
                    .image_format(format)
                    .image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
                    .image_extent(vk::Extent2D {
                        width: self.size.0,
                        height: self.size.1,
                    })
                    .image_array_layers(1)
                    .image_usage(
                        vk::ImageUsageFlags::COLOR_ATTACHMENT
                            | vk::ImageUsageFlags::TRANSFER_SRC
                            | vk::ImageUsageFlags::TRANSFER_DST,
                    )
                    .pre_transform(limits.current_transform)
                    .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                    .present_mode(vk::PresentModeKHR::FIFO)
                    .clipped(false)
                    .old_swapchain(old),
                None,
            )?;
            self.clean(old);
            for image in self.chains.get_swapchain_images(self.chain)? {
                self.images.push(Shown {
                    image,
                    done: self.device.create_semaphore(&Default::default(), None)?,
                    shown: false,
                });
            }
        }
        Ok(())
    }

    unsafe fn clean(&mut self, chain: vk::SwapchainKHR) {
        // SAFETY: garantido por quem chama: a placa já acabou.
        unsafe {
            self.chains.destroy_swapchain(chain, None);
            for shown in self.images.drain(..) {
                self.device.destroy_semaphore(shown.done, None);
            }
        }
    }

    unsafe fn new_copy(&self) -> Result<(vk::Buffer, vk::DeviceMemory)> {
        // SAFETY: uso comum.
        unsafe {
            let buffer = self.device.create_buffer(
                &vk::BufferCreateInfo::default()
                    .size(u64::from(self.size.0) * u64::from(self.size.1) * 4)
                    .usage(vk::BufferUsageFlags::TRANSFER_DST),
                None,
            )?;
            let needs = self.device.get_buffer_memory_requirements(buffer);
            let memory = (self.instance).get_physical_device_memory_properties(self.card);
            let wanted =
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            let kind = (0..memory.memory_type_count)
                .find(|kind| {
                    needs.memory_type_bits & (1 << kind) != 0
                        && memory.memory_types[*kind as usize]
                            .property_flags
                            .contains(wanted)
                })
                .ok_or("sem memória que dê para ler")?;
            let memory = self.device.allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(needs.size)
                    .memory_type_index(kind),
                None,
            )?;
            self.device.bind_buffer_memory(buffer, memory, 0)?;
            Ok((buffer, memory))
        }
    }
}

impl Drop for Vulkan {
    fn drop(&mut self) {
        // SAFETY: tudo é nosso e a placa acabou.
        unsafe {
            let _ = self.device.device_wait_idle();
            self.clean(self.chain);
            self.device.destroy_semaphore(self.acquired, None);
            self.device.destroy_fence(self.fence, None);
            self.device.destroy_command_pool(self.pool, None);
            self.device.destroy_device(None);
            self.surfaces.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}
