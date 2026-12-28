//! Desenho do imgui com as próprias peças do jogo: o dispositivo, a fila e a tela dele.

use std::ffi::c_void;
use std::mem::offset_of;
use std::time::Duration;

use ash::prelude::VkResult;
use ash::vk;
use hudhook::RenderContext;
use hudhook::imgui::{DrawCmd, DrawData, DrawIdx, DrawVert, TextureId};
use hudhook::windows::Win32::Foundation::E_FAIL;

use super::{Card, Library, Screen};

const SHADER: &[u8] = include_bytes!("overlay.spv");
/// Uma imagem por tamanho de letra; bem mais do que o overlay usa.
const MAX_TEXTURES: usize = 64;
/// Se a placa não acabar nisto, algo está errado no jogo.
const GPU_WAIT: Duration = Duration::from_secs(1);

#[repr(C)]
struct Constants {
    scale: [f32; 2],
    linear: f32,
    _padding: f32,
}

#[derive(Default)]
struct Buffer {
    handle: vk::Buffer,
    memory: vk::DeviceMemory,
    data: usize,
    size: u64,
}

struct Texture {
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    set: vk::DescriptorSet,
    size: (u32, u32),
}

/// O que cada imagem da tela precisa.
#[derive(Default)]
struct Target {
    view: vk::ImageView,
    framebuffer: vk::Framebuffer,
    commands: vk::CommandBuffer,
    done: vk::Fence,
    /// Só volta a ser usado quando o jogo recebe esta mesma imagem de novo.
    ready: vk::Semaphore,
    vertices: Buffer,
    indices: Buffer,
}

pub struct Gpu {
    device: ash::Device,
    queue: vk::Queue,
    chain: vk::SwapchainKHR,
    extent: vk::Extent2D,
    linear: bool,
    memory: vk::PhysicalDeviceMemoryProperties,
    pass: vk::RenderPass,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    sampler: vk::Sampler,
    sets: vk::DescriptorPool,
    commands: vk::CommandPool,
    targets: Vec<Target>,
    textures: Vec<Texture>,
    /// A placa não respondeu: nada mais pode ser apagado com segurança.
    stuck: bool,
}

impl Gpu {
    /// # Safety
    /// `chain` precisa estar viva e ser mostrada por `queue`, que está parada nesta chamada.
    pub unsafe fn new(
        library: Library,
        card: &Card,
        queue: vk::Queue,
        chain: vk::SwapchainKHR,
        screen: &Screen,
    ) -> Option<Self> {
        let family = card.family?;
        // SAFETY: as funções vêm da mesma DLL que o jogo usa, pelo nome.
        let device = unsafe { ash::Device::load_with(|name| library.find(name), screen.device) };
        // SAFETY: um jogo que desenha usa a única família que desenha.
        if unsafe { device.get_device_queue(family, 0) } != queue {
            return None;
        }
        let mut gpu = Self {
            device,
            queue,
            chain,
            extent: screen.extent,
            linear: screen.converts(),
            memory: card.memory,
            pass: Default::default(),
            set_layout: Default::default(),
            layout: Default::default(),
            pipeline: Default::default(),
            sampler: Default::default(),
            sets: Default::default(),
            commands: Default::default(),
            targets: Vec::new(),
            textures: Vec::new(),
            stuck: false,
        };
        // SAFETY: garantido por quem chama.
        let made = unsafe {
            gpu.make_pipeline(screen.format)
                .and_then(|()| gpu.make_targets(library, screen.format, family))
        };
        if made.is_err() {
            // SAFETY: nada foi enviado para a placa ainda.
            unsafe { gpu.finish() };
            return None;
        }
        Some(gpu)
    }

    pub fn queue(&self) -> vk::Queue {
        self.queue
    }

    pub fn chain(&self) -> vk::SwapchainKHR {
        self.chain
    }

    pub fn device(&self) -> vk::Device {
        self.device.handle()
    }

    unsafe fn make_pipeline(&mut self, format: vk::Format) -> VkResult<()> {
        let device = &self.device;
        // SAFETY: cada descrição vive durante a chamada, e o que falhar é apagado por `finish`.
        unsafe {
            let attachments = [vk::AttachmentDescription::default()
                .format(format)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::LOAD)
                .store_op(vk::AttachmentStoreOp::STORE)
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::PRESENT_SRC_KHR)
                .final_layout(vk::ImageLayout::PRESENT_SRC_KHR)];
            let colors = [vk::AttachmentReference::default()
                .attachment(0)
                .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
            let subpasses = [vk::SubpassDescription::default()
                .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                .color_attachments(&colors)];
            // Junta com a espera pelos sinais do jogo, que é nesta mesma etapa.
            let dependencies = [vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
                .dst_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_READ
                        | vk::AccessFlags::COLOR_ATTACHMENT_WRITE,
                )];
            self.pass = device.create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&attachments)
                    .subpasses(&subpasses)
                    .dependencies(&dependencies),
                None,
            )?;

            let bindings = [
                vk::DescriptorSetLayoutBinding::default()
                    .binding(0)
                    .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
                vk::DescriptorSetLayoutBinding::default()
                    .binding(1)
                    .descriptor_type(vk::DescriptorType::SAMPLER)
                    .descriptor_count(1)
                    .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            ];
            self.set_layout = device.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )?;
            let layouts = [self.set_layout];
            let constants = [vk::PushConstantRange::default()
                .stage_flags(vk::ShaderStageFlags::VERTEX)
                .size(size_of::<Constants>() as u32)];
            self.layout = device.create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&layouts)
                    .push_constant_ranges(&constants),
                None,
            )?;
            self.sampler = device.create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )?;
            let sizes = [
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::SAMPLED_IMAGE,
                    descriptor_count: MAX_TEXTURES as u32,
                },
                vk::DescriptorPoolSize {
                    ty: vk::DescriptorType::SAMPLER,
                    descriptor_count: MAX_TEXTURES as u32,
                },
            ];
            self.sets = device.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(MAX_TEXTURES as u32)
                    .pool_sizes(&sizes),
                None,
            )?;

            let code: Vec<u32> = SHADER
                .as_chunks::<4>()
                .0
                .iter()
                .map(|word| u32::from_le_bytes(*word))
                .collect();
            let shader = device
                .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)?;
            let stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(shader)
                    .name(c"point"),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(shader)
                    .name(c"paint"),
            ];
            let vertices = [
                vk::VertexInputBindingDescription::default().stride(size_of::<DrawVert>() as u32)
            ];
            let attributes = [
                (vk::Format::R32G32_SFLOAT, offset_of!(DrawVert, pos)),
                (vk::Format::R32G32_SFLOAT, offset_of!(DrawVert, uv)),
                (vk::Format::R8G8B8A8_UNORM, offset_of!(DrawVert, col)),
            ];
            let mut location = 0;
            let attributes = attributes.map(|(format, offset)| {
                location += 1;
                vk::VertexInputAttributeDescription {
                    location: location - 1,
                    binding: 0,
                    format,
                    offset: offset as u32,
                }
            });
            let blend = [vk::PipelineColorBlendAttachmentState::default()
                .blend_enable(true)
                .src_color_blend_factor(vk::BlendFactor::SRC_ALPHA)
                .dst_color_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .src_alpha_blend_factor(vk::BlendFactor::ONE)
                .dst_alpha_blend_factor(vk::BlendFactor::ONE_MINUS_SRC_ALPHA)
                .color_write_mask(vk::ColorComponentFlags::RGBA)];
            let made = device.create_graphics_pipelines(
                vk::PipelineCache::null(),
                &[vk::GraphicsPipelineCreateInfo::default()
                    .stages(&stages)
                    .vertex_input_state(
                        &vk::PipelineVertexInputStateCreateInfo::default()
                            .vertex_binding_descriptions(&vertices)
                            .vertex_attribute_descriptions(&attributes),
                    )
                    .input_assembly_state(
                        &vk::PipelineInputAssemblyStateCreateInfo::default()
                            .topology(vk::PrimitiveTopology::TRIANGLE_LIST),
                    )
                    .viewport_state(
                        &vk::PipelineViewportStateCreateInfo::default()
                            .viewport_count(1)
                            .scissor_count(1),
                    )
                    .rasterization_state(
                        &vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0),
                    )
                    .multisample_state(
                        &vk::PipelineMultisampleStateCreateInfo::default()
                            .rasterization_samples(vk::SampleCountFlags::TYPE_1),
                    )
                    .color_blend_state(
                        &vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend),
                    )
                    .dynamic_state(
                        &vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&[
                            vk::DynamicState::VIEWPORT,
                            vk::DynamicState::SCISSOR,
                        ]),
                    )
                    .layout(self.layout)
                    .render_pass(self.pass)],
                None,
            );
            device.destroy_shader_module(shader, None);
            self.pipeline = made.map_err(|(_, error)| error)?[0];
        }
        Ok(())
    }

    unsafe fn make_targets(
        &mut self,
        library: Library,
        format: vk::Format,
        family: u32,
    ) -> VkResult<()> {
        let device = &self.device;
        // SAFETY: idem. As imagens são da tela do jogo, que continua dono delas.
        unsafe {
            let find = library.find(c"vkGetSwapchainImagesKHR");
            if find.is_null() {
                return Err(vk::Result::ERROR_EXTENSION_NOT_PRESENT);
            }
            let get = std::mem::transmute::<*const c_void, vk::PFN_vkGetSwapchainImagesKHR>(find);
            let mut count = 0;
            get(
                device.handle(),
                self.chain,
                &mut count,
                std::ptr::null_mut(),
            )
            .result()?;
            let mut images = vec![vk::Image::null(); count as usize];
            get(device.handle(), self.chain, &mut count, images.as_mut_ptr()).result()?;

            self.commands = device.create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER)
                    .queue_family_index(family),
                None,
            )?;
            for image in images {
                // Entra na lista antes de ficar pronto, para `finish` apagar o que já existir.
                self.targets.push(Target::default());
                let Some(target) = self.targets.last_mut() else {
                    break;
                };
                target.view = device.create_image_view(&view_of(image, format), None)?;
                let views = [target.view];
                target.framebuffer = device.create_framebuffer(
                    &vk::FramebufferCreateInfo::default()
                        .render_pass(self.pass)
                        .attachments(&views)
                        .width(self.extent.width)
                        .height(self.extent.height)
                        .layers(1),
                    None,
                )?;
                target.commands = new_commands(device, self.commands)?;
                target.done = device.create_fence(
                    &vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED),
                    None,
                )?;
                target.ready = device.create_semaphore(&Default::default(), None)?;
            }
        }
        Ok(())
    }

    /// Desenha por cima da imagem. `None`: nada foi enviado, e os sinais do jogo continuam valendo.
    ///
    /// # Safety
    /// Só de dentro de `vkQueuePresentKHR`, com a imagem e os sinais que o jogo passou.
    pub unsafe fn draw(
        &mut self,
        data: &DrawData,
        image: u32,
        waits: &[vk::Semaphore],
    ) -> Option<vk::Semaphore> {
        if self.stuck || data.total_vtx_count == 0 || data.total_idx_count == 0 {
            return None;
        }
        let device = &self.device;
        let target = self.targets.get_mut(image as usize)?;
        // SAFETY: a cerca garante que a placa não usa mais nada deste alvo.
        unsafe {
            let wait = GPU_WAIT.as_nanos() as u64;
            if device.wait_for_fences(&[target.done], true, wait).is_err() {
                self.stuck = true;
                return None;
            }
            let vertices = data.total_vtx_count as usize * size_of::<DrawVert>();
            let indices = data.total_idx_count as usize * size_of::<DrawIdx>();
            let usage = vk::BufferUsageFlags::VERTEX_BUFFER;
            grow(device, &self.memory, &mut target.vertices, vertices, usage).ok()?;
            let usage = vk::BufferUsageFlags::INDEX_BUFFER;
            grow(device, &self.memory, &mut target.indices, indices, usage).ok()?;
            let (mut vertex, mut index) = (
                std::ptr::with_exposed_provenance_mut::<DrawVert>(target.vertices.data),
                std::ptr::with_exposed_provenance_mut::<DrawIdx>(target.indices.data),
            );
            for list in data.draw_lists() {
                let (vertices, indices) = (list.vtx_buffer(), list.idx_buffer());
                vertex.copy_from_nonoverlapping(vertices.as_ptr(), vertices.len());
                index.copy_from_nonoverlapping(indices.as_ptr(), indices.len());
                vertex = vertex.add(vertices.len());
                index = index.add(indices.len());
            }

            let commands = target.commands;
            device.begin_command_buffer(commands, &once()).ok()?;
            let area = vk::Rect2D {
                offset: vk::Offset2D::default(),
                extent: self.extent,
            };
            device.cmd_begin_render_pass(
                commands,
                &vk::RenderPassBeginInfo::default()
                    .render_pass(self.pass)
                    .framebuffer(target.framebuffer)
                    .render_area(area),
                vk::SubpassContents::INLINE,
            );
            device.cmd_bind_pipeline(commands, vk::PipelineBindPoint::GRAPHICS, self.pipeline);
            device.cmd_bind_vertex_buffers(commands, 0, &[target.vertices.handle], &[0]);
            let kind = match size_of::<DrawIdx>() {
                2 => vk::IndexType::UINT16,
                _ => vk::IndexType::UINT32,
            };
            device.cmd_bind_index_buffer(commands, target.indices.handle, 0, kind);
            let (width, height) = (self.extent.width as f32, self.extent.height as f32);
            device.cmd_set_viewport(
                commands,
                0,
                &[vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width,
                    height,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }],
            );
            let constants = Constants {
                scale: [2.0 / width, 2.0 / height],
                linear: f32::from(self.linear),
                _padding: 0.0,
            };
            device.cmd_push_constants(
                commands,
                self.layout,
                vk::ShaderStageFlags::VERTEX,
                0,
                std::slice::from_raw_parts(
                    (&raw const constants).cast::<u8>(),
                    size_of::<Constants>(),
                ),
            );
            let (mut first_vertex, mut first_index) = (0, 0);
            for list in data.draw_lists() {
                for command in list.commands() {
                    let DrawCmd::Elements { count, cmd_params } = command else {
                        continue;
                    };
                    let [left, top, right, bottom] = cmd_params.clip_rect;
                    let (left, top) = (left.max(0.0), top.max(0.0));
                    let (right, bottom) = (right.min(width), bottom.min(height));
                    let Some(texture) = self.textures.get(cmd_params.texture_id.id()) else {
                        continue;
                    };
                    if right <= left || bottom <= top {
                        continue;
                    }
                    device.cmd_set_scissor(
                        commands,
                        0,
                        &[vk::Rect2D {
                            offset: vk::Offset2D {
                                x: left as i32,
                                y: top as i32,
                            },
                            extent: vk::Extent2D {
                                width: (right - left) as u32,
                                height: (bottom - top) as u32,
                            },
                        }],
                    );
                    device.cmd_bind_descriptor_sets(
                        commands,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.layout,
                        0,
                        &[texture.set],
                        &[],
                    );
                    device.cmd_draw_indexed(
                        commands,
                        count as u32,
                        1,
                        (first_index + cmd_params.idx_offset) as u32,
                        (first_vertex + cmd_params.vtx_offset) as i32,
                        0,
                    );
                }
                first_vertex += list.vtx_buffer().len();
                first_index += list.idx_buffer().len();
            }
            device.cmd_end_render_pass(commands);
            device.end_command_buffer(commands).ok()?;

            let stages = vec![vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT; waits.len()];
            let (buffers, ready) = ([commands], [target.ready]);
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(waits)
                .wait_dst_stage_mask(&stages)
                .command_buffers(&buffers)
                .signal_semaphores(&ready);
            device.reset_fences(&[target.done]).ok()?;
            if device
                .queue_submit(self.queue, &[submit], target.done)
                .is_err()
            {
                // A cerca ficou aberta e nunca vai fechar.
                self.stuck = true;
                return None;
            }
            Some(target.ready)
        }
    }

    unsafe fn new_texture(&mut self, size: (u32, u32)) -> VkResult<Texture> {
        let device = &self.device;
        let mut texture = Texture {
            image: Default::default(),
            memory: Default::default(),
            view: Default::default(),
            set: Default::default(),
            size,
        };
        // SAFETY: idem.
        let made = unsafe {
            (|| {
                let format = vk::Format::R8G8B8A8_UNORM;
                texture.image = device.create_image(
                    &vk::ImageCreateInfo::default()
                        .image_type(vk::ImageType::TYPE_2D)
                        .format(format)
                        .extent(vk::Extent3D {
                            width: size.0,
                            height: size.1,
                            depth: 1,
                        })
                        .mip_levels(1)
                        .array_layers(1)
                        .samples(vk::SampleCountFlags::TYPE_1)
                        .usage(vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST),
                    None,
                )?;
                texture.memory = allocate(
                    device,
                    &self.memory,
                    device.get_image_memory_requirements(texture.image),
                    vk::MemoryPropertyFlags::DEVICE_LOCAL,
                )?;
                device.bind_image_memory(texture.image, texture.memory, 0)?;
                texture.view = device.create_image_view(&view_of(texture.image, format), None)?;
                let layouts = [self.set_layout];
                texture.set = device.allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(self.sets)
                        .set_layouts(&layouts),
                )?[0];
                let image = [vk::DescriptorImageInfo::default()
                    .image_view(texture.view)
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
                let sampler = [vk::DescriptorImageInfo::default().sampler(self.sampler)];
                device.update_descriptor_sets(
                    &[
                        vk::WriteDescriptorSet::default()
                            .dst_set(texture.set)
                            .dst_binding(0)
                            .descriptor_type(vk::DescriptorType::SAMPLED_IMAGE)
                            .image_info(&image),
                        vk::WriteDescriptorSet::default()
                            .dst_set(texture.set)
                            .dst_binding(1)
                            .descriptor_type(vk::DescriptorType::SAMPLER)
                            .image_info(&sampler),
                    ],
                    &[],
                );
                Ok(())
            })()
        };
        if let Err(error) = made {
            // SAFETY: ninguém usou ainda.
            unsafe { destroy_texture(device, &texture) };
            return Err(error);
        }
        Ok(texture)
    }

    /// Manda os pixels para a placa e espera acabar. Só acontece quando as letras mudam.
    unsafe fn upload(&mut self, id: usize, pixels: &[u8]) -> VkResult<()> {
        let device = &self.device;
        let texture = &self.textures[id];
        let mut staging = Buffer::default();
        let mut fence = vk::Fence::null();
        let mut commands = vk::CommandBuffer::null();
        let mut sent = false;
        // SAFETY: os quadros anteriores já acabaram quando a imagem é trocada, e a fila está parada
        // na chamada do jogo.
        unsafe {
            let done = (|| {
                let fences: Vec<_> = self.targets.iter().map(|target| target.done).collect();
                device.wait_for_fences(&fences, true, GPU_WAIT.as_nanos() as u64)?;
                let usage = vk::BufferUsageFlags::TRANSFER_SRC;
                grow(device, &self.memory, &mut staging, pixels.len(), usage)?;
                std::ptr::with_exposed_provenance_mut::<u8>(staging.data)
                    .copy_from_nonoverlapping(pixels.as_ptr(), pixels.len());
                fence = device.create_fence(&Default::default(), None)?;
                commands = new_commands(device, self.commands)?;
                device.begin_command_buffer(commands, &once())?;
                let turn = |from, to, before, after, stage_before, stage_after| {
                    let barrier = vk::ImageMemoryBarrier::default()
                        .image(texture.image)
                        .old_layout(from)
                        .new_layout(to)
                        .src_access_mask(before)
                        .dst_access_mask(after)
                        .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                        .subresource_range(whole());
                    device.cmd_pipeline_barrier(
                        commands,
                        stage_before,
                        stage_after,
                        vk::DependencyFlags::empty(),
                        &[],
                        &[],
                        &[barrier],
                    );
                };
                turn(
                    vk::ImageLayout::UNDEFINED,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::AccessFlags::empty(),
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::PipelineStageFlags::TOP_OF_PIPE,
                    vk::PipelineStageFlags::TRANSFER,
                );
                device.cmd_copy_buffer_to_image(
                    commands,
                    staging.handle,
                    texture.image,
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &[vk::BufferImageCopy::default()
                        .image_subresource(vk::ImageSubresourceLayers {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            mip_level: 0,
                            base_array_layer: 0,
                            layer_count: 1,
                        })
                        .image_extent(vk::Extent3D {
                            width: texture.size.0,
                            height: texture.size.1,
                            depth: 1,
                        })],
                );
                turn(
                    vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
                    vk::AccessFlags::TRANSFER_WRITE,
                    vk::AccessFlags::SHADER_READ,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::FRAGMENT_SHADER,
                );
                device.end_command_buffer(commands)?;
                let buffers = [commands];
                let submit = vk::SubmitInfo::default().command_buffers(&buffers);
                device.queue_submit(self.queue, &[submit], fence)?;
                sent = true;
                device.wait_for_fences(&[fence], true, GPU_WAIT.as_nanos() as u64)
            })();
            if done.is_err() && sent {
                self.stuck = true;
                return done;
            }
            if commands != vk::CommandBuffer::null() {
                device.free_command_buffers(self.commands, &[commands]);
            }
            device.destroy_fence(fence, None);
            destroy_buffer(device, &staging);
            done
        }
    }

    /// Apaga tudo o que é nosso, com a fila do jogo parada nesta chamada.
    ///
    /// # Safety
    /// Só de dentro de `vkQueuePresentKHR` da mesma fila.
    pub unsafe fn finish_queue(self) {
        // SAFETY: garantido por quem chama.
        unsafe {
            if !self.stuck {
                let _ = self.device.queue_wait_idle(self.queue);
            }
            self.finish();
        }
    }

    /// Apaga tudo o que é nosso.
    ///
    /// # Safety
    /// A tela não pode mais estar esperando nenhum sinal nosso.
    pub unsafe fn finish(self) {
        let device = &self.device;
        // SAFETY: garantido por quem chama; as cercas cobrem o que enviamos. Apagar um valor nulo
        // não faz nada.
        unsafe {
            let fences: Vec<_> = (self.targets.iter().map(|target| target.done))
                .filter(|fence| *fence != vk::Fence::null())
                .collect();
            if self.stuck
                || (!fences.is_empty()
                    && device.wait_for_fences(&fences, true, GPU_WAIT.as_nanos() as u64)
                        == Err(vk::Result::TIMEOUT))
            {
                // Melhor deixar memória para trás do que apagar o que a placa ainda usa.
                return;
            }
            for target in &self.targets {
                device.destroy_framebuffer(target.framebuffer, None);
                device.destroy_image_view(target.view, None);
                device.destroy_fence(target.done, None);
                device.destroy_semaphore(target.ready, None);
                destroy_buffer(device, &target.vertices);
                destroy_buffer(device, &target.indices);
            }
            for texture in &self.textures {
                destroy_texture(device, texture);
            }
            device.destroy_command_pool(self.commands, None);
            device.destroy_descriptor_pool(self.sets, None);
            device.destroy_sampler(self.sampler, None);
            device.destroy_pipeline(self.pipeline, None);
            device.destroy_pipeline_layout(self.layout, None);
            device.destroy_descriptor_set_layout(self.set_layout, None);
            device.destroy_render_pass(self.pass, None);
        }
    }
}

impl RenderContext for Gpu {
    fn load_texture(
        &mut self,
        data: &[u8],
        width: u32,
        height: u32,
    ) -> hudhook::windows::core::Result<TextureId> {
        let id = self.textures.len();
        // SAFETY: só é chamado enquanto o jogo mostra um quadro.
        let texture = unsafe { self.new_texture((width, height)) }.map_err(|_| E_FAIL)?;
        self.textures.push(texture);
        self.replace_texture(id.into(), data, width, height)?;
        Ok(id.into())
    }

    fn replace_texture(
        &mut self,
        id: TextureId,
        data: &[u8],
        width: u32,
        height: u32,
    ) -> hudhook::windows::core::Result<()> {
        let known = self.textures.get(id.id()).map(|texture| texture.size);
        let bytes = width as usize * height as usize * 4;
        if self.stuck || known != Some((width, height)) || data.len() != bytes {
            return Err(E_FAIL.into());
        }
        // SAFETY: idem, e o tamanho foi conferido.
        unsafe { self.upload(id.id(), data) }.map_err(|_| E_FAIL.into())
    }
}

fn once() -> vk::CommandBufferBeginInfo<'static> {
    vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT)
}

fn whole() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: 1,
        base_array_layer: 0,
        layer_count: 1,
    }
}

fn view_of(image: vk::Image, format: vk::Format) -> vk::ImageViewCreateInfo<'static> {
    vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(vk::ImageViewType::TYPE_2D)
        .format(format)
        .subresource_range(whole())
}

/// # Safety
/// `pool` precisa ser deste dispositivo.
unsafe fn new_commands(device: &ash::Device, pool: vk::CommandPool) -> VkResult<vk::CommandBuffer> {
    let info = vk::CommandBufferAllocateInfo::default()
        .command_pool(pool)
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_buffer_count(1);
    // SAFETY: garantido por quem chama.
    Ok(unsafe { device.allocate_command_buffers(&info) }?[0])
}

/// # Safety
/// `needs` precisa vir deste dispositivo.
unsafe fn allocate(
    device: &ash::Device,
    memory: &vk::PhysicalDeviceMemoryProperties,
    needs: vk::MemoryRequirements,
    wanted: vk::MemoryPropertyFlags,
) -> VkResult<vk::DeviceMemory> {
    let kind = (0..memory.memory_type_count)
        .find(|kind| {
            needs.memory_type_bits & (1 << kind) != 0
                && memory.memory_types[*kind as usize]
                    .property_flags
                    .contains(wanted)
        })
        .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
    let info = vk::MemoryAllocateInfo::default()
        .allocation_size(needs.size)
        .memory_type_index(kind);
    // SAFETY: garantido por quem chama.
    unsafe { device.allocate_memory(&info, None) }
}

/// Troca por um maior quando não cabe, já aberto para escrever.
///
/// # Safety
/// A placa não pode estar usando `buffer`.
unsafe fn grow(
    device: &ash::Device,
    memory: &vk::PhysicalDeviceMemoryProperties,
    buffer: &mut Buffer,
    bytes: usize,
    usage: vk::BufferUsageFlags,
) -> VkResult<()> {
    if buffer.size >= bytes as u64 {
        return Ok(());
    }
    // SAFETY: garantido por quem chama.
    unsafe {
        destroy_buffer(device, buffer);
        *buffer = Buffer::default();
        let size = (bytes as u64).next_power_of_two().max(1 << 16);
        buffer.handle = device.create_buffer(
            &vk::BufferCreateInfo::default().size(size).usage(usage),
            None,
        )?;
        buffer.memory = allocate(
            device,
            memory,
            device.get_buffer_memory_requirements(buffer.handle),
            vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
        )?;
        device.bind_buffer_memory(buffer.handle, buffer.memory, 0)?;
        let flags = vk::MemoryMapFlags::empty();
        let data = device.map_memory(buffer.memory, 0, vk::WHOLE_SIZE, flags)?;
        buffer.data = data.expose_provenance();
        buffer.size = size;
    }
    Ok(())
}

/// # Safety
/// A placa não pode estar usando `buffer`.
unsafe fn destroy_buffer(device: &ash::Device, buffer: &Buffer) {
    // SAFETY: garantido por quem chama.
    unsafe {
        device.destroy_buffer(buffer.handle, None);
        device.free_memory(buffer.memory, None);
    }
}

/// # Safety
/// Idem.
unsafe fn destroy_texture(device: &ash::Device, texture: &Texture) {
    // SAFETY: garantido por quem chama.
    unsafe {
        device.destroy_image_view(texture.view, None);
        device.destroy_image(texture.image, None);
        device.free_memory(texture.memory, None);
    }
}
