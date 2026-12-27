//! A warpgate's passes on the Vulkan device ([`crate::scene_warpgate`],
//! `vk_warp.frag`), after the world's last draw, traced or the raster's,
//! but what stands before the gate, and before the grade and the HUD. The
//! surface pass, for each gate over
//! the pixels it reaches: those pixels are copied aside and drawn back with
//! the scenery behind pulled in round its rim, its light and its surface.
//! Before it, over the raster, the feet pass: the light of its lightning on
//! the ground, where any strikes it.
//! The jolt pass, over the whole frame as the waking ends and while a
//! breach, a crossing or a snap is fresh: the frame copied aside and drawn back yanked toward the
//! gate, bent by the shocks and flashed.

use super::*;
use std::sync::Arc;

use crate::scene_warpgate::{
    far_facts, feet_push, jolt_push, surface_push, surface_rect, FarWorld, GateWarp, SceneGate,
    FAR_FACTS, MOST_GATES, SHOWS_GROUND, SHOWS_SKY, WARP_WORDS,
};

/// The passes a frame draws at most: the feet, the surface and the jolt of
/// each gate.
const MOST_PASSES: u32 = 3 * MOST_GATES as u32;
/// The images a pass reads: the frame's copy, the depth, and the far
/// world's sky, ground, blend textures and facts.
const IMAGES: usize = 6;
/// The linearly filtered sampler that wraps, as the far world does.
const WRAPPED_SAMPLER: usize = 1;

static WARP: &[u8] = include_bytes!("../../shaders/vk_warp.frag.spv");

pub(super) struct Warp {
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    module: vk::ShaderModule,
    pipeline: vk::Pipeline,
    /// Each pass's set of [`IMAGES`], reset each frame; one pool for each
    /// frame in flight: the device records the next frame while the GPU
    /// still draws the last.
    pool: [vk::DescriptorPool; FRAMES_IN_FLIGHT],
    /// The frame's copy, at its size.
    image: Option<Image>,
    /// The far world's ground, its blend textures and its facts
    /// ([`far_facts`]), and the far world they are of.
    far: Option<[Image; 3]>,
    far_of: Option<Arc<FarWorld>>,
    /// What a pass binds for the far world's sky where none is made.
    no_sky: Option<Image>,
    /// The frame whose passes last used this slot's pool.
    used: Option<u64>,
}

impl Warp {
    pub(super) unsafe fn new(core: &Core) -> Result<Self, VkDeviceError> {
        let mut warp = Self {
            set_layout: vk::DescriptorSetLayout::null(),
            layout: vk::PipelineLayout::null(),
            module: vk::ShaderModule::null(),
            pipeline: vk::Pipeline::null(),
            pool: [vk::DescriptorPool::null(); FRAMES_IN_FLIGHT],
            image: None,
            far: None,
            far_of: None,
            no_sky: None,
            used: None,
        };
        match warp.build(core) {
            Ok(()) => Ok(warp),
            Err(error) => {
                warp.destroy(core, &mut None);
                Err(error)
            }
        }
    }

    unsafe fn build(&mut self, core: &Core) -> Result<(), VkDeviceError> {
        let device = &core.device;
        let bindings: [_; IMAGES] = std::array::from_fn(|binding| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding as u32)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        });
        self.set_layout = device
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings),
                None,
            )
            .map_err(call("warp descriptor layout"))?;
        let sets = [self.set_layout];
        let push = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::FRAGMENT)
            .size((WARP_WORDS * 4) as u32)];
        self.layout = device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .set_layouts(&sets)
                    .push_constant_ranges(&push),
                None,
            )
            .map_err(call("warp pipeline layout"))?;
        let words = ash::util::read_spv(&mut std::io::Cursor::new(WARP))
            .expect("embedded SPIR-V is whole words");
        self.module = device
            .create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&words), None)
            .map_err(call("warp shader"))?;
        self.pipeline = graphics_pipeline(
            core,
            self.layout,
            core.modules.blit_vertex,
            self.module,
            COLOR_FORMAT,
            false,
            None,
        )?;
        let sizes = [vk::DescriptorPoolSize::default()
            .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
            .descriptor_count(IMAGES as u32 * MOST_PASSES)];
        for pool in &mut self.pool {
            *pool = device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default()
                        .max_sets(MOST_PASSES)
                        .pool_sizes(&sizes),
                    None,
                )
                .map_err(call("warp descriptor pool"))?;
        }
        Ok(())
    }

    /// Release everything, freeing memory through `allocator` when given.
    pub(super) unsafe fn destroy(mut self, core: &Core, allocator: &mut Option<Allocator>) {
        let device = &core.device;
        for image in [self.image.take(), self.no_sky.take()]
            .into_iter()
            .flatten()
            .chain(self.far.take().into_iter().flatten())
        {
            device.destroy_image_view(image.view, None);
            device.destroy_image(image.image, None);
            if let (Some(allocation), Some(allocator)) = (image.allocation, allocator.as_mut()) {
                let _ = allocator.free(allocation);
            }
        }
        for pool in self.pool {
            device.destroy_descriptor_pool(pool, None);
        }
        device.destroy_pipeline(self.pipeline, None);
        device.destroy_pipeline_layout(self.layout, None);
        device.destroy_descriptor_set_layout(self.set_layout, None);
        device.destroy_shader_module(self.module, None);
    }
}

impl State {
    /// The surface of `gate`, one of `warp`'s, over the frame so far, the
    /// world drawn over `share` of the images (the raster's render size, or
    /// all of them) and moved `jitter` native pixels; `first` until the
    /// frame's first is drawn.
    #[allow(clippy::too_many_arguments)]
    pub(super) unsafe fn gate_surface(
        &mut self,
        core: &Core,
        target: &Target,
        warp: &GateWarp,
        gate: &SceneGate,
        share: [f32; 2],
        jitter: [f32; 2],
        first: &mut bool,
    ) -> Result<(), VkDeviceError> {
        if !gate.shows() {
            return Ok(());
        }
        let size = target.color.extent;
        // Whole pixels: the share is rounded.
        let drawn = [0, 1].map(|axis| (share[axis] * size[axis] as f32).round());
        let scale = [0, 1].map(|axis| drawn[axis] / warp.camera.native[axis].max(1) as f32);
        // The images' pixels over a native rectangle, if any are drawn.
        let area = |native: [f32; 4]| {
            let from = [0, 1].map(|axis| (native[axis] * scale[axis]).floor().max(0.0) as u32);
            let to = [0, 1].map(|axis| {
                ((native[axis + 2] * scale[axis])
                    .ceil()
                    .min(drawn[axis])
                    .max(0.0) as u32)
                    .min(size[axis])
            });
            (to[0] > from[0] && to[1] > from[1]).then_some([from, to])
        };
        if let Some((push, native)) = feet_push(warp, gate, share, jitter) {
            if let Some(area) = area(native) {
                self.warp_pass(core, target, &push, area, std::mem::take(first), None)?;
            }
        }
        // All it reaches: the scenery it bends, and its light, farther in a
        // flash (as `surface_push` has it).
        let lit = warp
            .light
            .map_or(0.0, |(_, reach)| reach * gate.radius() * gate.flare());
        let reach = (3.6 * gate.radius()).max(lit);
        let Some(area) = surface_rect(&warp.camera, gate.centre, reach).and_then(area) else {
            return Ok(());
        };
        let push = surface_push(warp, gate, share, jitter);
        // The place it leads to, where the frame holds that one.
        let far = warp.far.as_ref().filter(|far| Some(far.exit) == gate.far);
        self.warp_pass(core, target, &push, area, std::mem::take(first), far)
    }

    /// `warp`'s gates' jolts, shocks and flashes over the whole frame.
    pub(super) unsafe fn gate_jolts(
        &mut self,
        core: &Core,
        target: &Target,
        warp: &GateWarp,
    ) -> Result<(), VkDeviceError> {
        for gate in warp.gates.iter().take(MOST_GATES) {
            if let Some(push) = jolt_push(warp, gate) {
                self.warp_pass(
                    core,
                    target,
                    &push,
                    [[0; 2], target.color.extent],
                    false,
                    None,
                )?;
            }
        }
        Ok(())
    }

    /// One pass of `vk_warp.frag` with `push` over the target's pixels from
    /// `area[0]` to `area[1]`; `reset` for the frame's first. A surface
    /// pass shows `far`, the world its gate leads to: its sky where this
    /// frame made it, and its ground.
    unsafe fn warp_pass(
        &mut self,
        core: &Core,
        target: &Target,
        push: &[u32; WARP_WORDS],
        area: [[u32; 2]; 2],
        reset: bool,
        far: Option<&Arc<FarWorld>>,
    ) -> Result<(), VkDeviceError> {
        let mut pass = match self.warp.take() {
            Some(pass) => pass,
            None => Box::new(Warp::new(core)?),
        };
        let fresh = reset || pass.used != Some(self.presents);
        pass.used = Some(self.presents);
        let result = self.warp_pass_with(core, &mut pass, target, push, area, fresh, far);
        self.warp = Some(pass);
        result
    }

    unsafe fn warp_pass_with(
        &mut self,
        core: &Core,
        pass: &mut Warp,
        target: &Target,
        push: &[u32; WARP_WORDS],
        [from, to]: [[u32; 2]; 2],
        fresh: bool,
        far: Option<&Arc<FarWorld>>,
    ) -> Result<(), VkDeviceError> {
        let command = self.begin(core)?;
        self.end_rendering(core);
        let mut push = *push;
        if let Some(far) = far {
            if !pass
                .far_of
                .as_ref()
                .is_some_and(|held| Arc::ptr_eq(held, far))
            {
                let facts: Vec<u8> = far_facts(far)
                    .as_flattened()
                    .iter()
                    .flat_map(|value| value.to_le_bytes())
                    .collect();
                let blends = [far.blends.width() as u32, far.blends.height() as u32];
                let rgba = vk::Format::R8G8B8A8_UNORM;
                let (side, ground) = &far.ground;
                let mut made = Vec::with_capacity(3);
                for (extent, format, texels) in [
                    ([*side as u32; 2], rgba, ground),
                    (blends, rgba, &far.blends.texels),
                    (
                        [FAR_FACTS as u32, 1],
                        vk::Format::R32G32B32A32_SFLOAT,
                        &facts,
                    ),
                ] {
                    let usage = vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED;
                    let uploaded =
                        self.image(core, extent, format, usage, false)
                            .and_then(|image| {
                                made.push(image);
                                self.upload(core, &made[made.len() - 1], texels)
                            });
                    if let Err(error) = uploaded {
                        self.retired.extend(made);
                        return Err(error);
                    }
                }
                let made = made.try_into().ok().expect("three were made");
                self.retired
                    .extend(pass.far.replace(made).into_iter().flatten());
                pass.far_of = Some(far.clone());
            }
            push[WARP_WORDS - 1] |= SHOWS_GROUND;
        }
        let far_sky = far.and_then(|far| self.sky.as_ref()?.far_sky(self.presents, far.exit));
        if far_sky.is_some() {
            push[WARP_WORDS - 1] |= SHOWS_SKY;
        } else if pass.no_sky.is_none() {
            pass.no_sky = Some(super::sky::stand_in_cube(self, core, command)?);
        }
        let sky_view = far_sky.unwrap_or_else(|| pass.no_sky.as_ref().expect("made above").view);
        let size = target.color.extent;
        if pass
            .image
            .as_ref()
            .is_some_and(|image| image.extent != size)
        {
            if let Some(old) = pass.image.take() {
                self.retired.push(old);
            }
        }
        if pass.image.is_none() {
            pass.image = Some(self.image(
                core,
                size,
                COLOR_FORMAT,
                vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED,
                false,
            )?);
        }
        let copy = pass.image.as_ref().expect("made above");
        let pool = pass.pool[self.slot];
        if fresh {
            // This slot's last frame has finished with its pool.
            core.device
                .reset_descriptor_pool(pool, vk::DescriptorPoolResetFlags::empty())
                .map_err(call("warp descriptor reset"))?;
        }
        transition(
            core,
            command,
            &target.depth,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        );
        let layers = vk::ImageSubresourceLayers::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .layer_count(1);
        let extent = [to[0] - from[0], to[1] - from[1]];
        let offset = vk::Offset3D {
            x: from[0] as i32,
            y: from[1] as i32,
            z: 0,
        };
        // The pixels aside, as they stand.
        transition(
            core,
            command,
            &target.color,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
        );
        transition(core, command, copy, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
        core.device.cmd_copy_image(
            command,
            target.color.image,
            vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
            copy.image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[vk::ImageCopy::default()
                .src_subresource(layers)
                .src_offset(offset)
                .dst_subresource(layers)
                .dst_offset(offset)
                .extent(vk::Extent3D {
                    width: extent[0],
                    height: extent[1],
                    depth: 1,
                })],
        );
        transition(
            core,
            command,
            copy,
            vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
        );
        transition(
            core,
            command,
            &target.color,
            vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL,
        );
        let layouts = [pass.set_layout];
        let set = core
            .device
            .allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(pool)
                    .set_layouts(&layouts),
            )
            .map_err(call("warp descriptor set"))?[0];
        let read = vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL;
        // Where no far world is shown the frame's copy stands in, unread.
        let [ground, blends, facts] = match (&pass.far, far) {
            (Some(images), Some(_)) => images.each_ref().map(|image| image.view),
            _ => [copy.view; 3],
        };
        // The frame's copy filtered, so a bend of a fraction of a pixel
        // moves the picture smoothly (unbent, each pixel reads its own
        // texel's middle, exactly); the depth is read texel by texel.
        // The sky's cube stays in the general layout.
        let infos = [
            (copy.view, SMOOTH_SAMPLER, read),
            (target.depth.view, BLIT_SAMPLER, read),
            (sky_view, SMOOTH_SAMPLER, vk::ImageLayout::GENERAL),
            (ground, WRAPPED_SAMPLER, read),
            (blends, SMOOTH_SAMPLER, read),
            (facts, BLIT_SAMPLER, read),
        ]
        .map(|(view, sampler, layout)| {
            [vk::DescriptorImageInfo::default()
                .sampler(core.samplers[sampler])
                .image_view(view)
                .image_layout(layout)]
        });
        let writes: [_; IMAGES] = std::array::from_fn(|index| {
            vk::WriteDescriptorSet::default()
                .dst_set(set)
                .dst_binding(index as u32)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .image_info(&infos[index])
        });
        core.device.update_descriptor_sets(&writes, &[]);
        // The copy back over those pixels; every one of them is drawn.
        let area = rect([from[0] as i32, from[1] as i32], extent);
        let color = [vk::RenderingAttachmentInfo::default()
            .image_view(target.color.view)
            .image_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
            .load_op(vk::AttachmentLoadOp::LOAD)
            .store_op(vk::AttachmentStoreOp::STORE)];
        core.device.cmd_begin_rendering(
            command,
            &vk::RenderingInfo::default()
                .render_area(area)
                .layer_count(1)
                .color_attachments(&color),
        );
        set_viewport(core, command, [0, 0], size, size);
        core.device.cmd_set_scissor(command, 0, &[area]);
        core.device
            .cmd_bind_pipeline(command, vk::PipelineBindPoint::GRAPHICS, pass.pipeline);
        core.device.cmd_bind_descriptor_sets(
            command,
            vk::PipelineBindPoint::GRAPHICS,
            pass.layout,
            0,
            &[set],
            &[],
        );
        core.device.cmd_push_constants(
            command,
            pass.layout,
            vk::ShaderStageFlags::FRAGMENT,
            0,
            words_of(&push),
        );
        core.device.cmd_draw(command, 4, 1, 0, 0);
        core.device.cmd_end_rendering(command);
        // What is drawn next, over it, waits for it.
        let layout = vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL;
        raw_transition(
            core,
            command,
            target.color.image,
            vk::ImageAspectFlags::COLOR,
            layout,
            layout,
        );
        Ok(())
    }
}

/// The bytes of `values`, plain words.
fn words_of(values: &[u32]) -> &[u8] {
    // SAFETY: u32 is plain data, read only as bytes.
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), std::mem::size_of_val(values)) }
}
