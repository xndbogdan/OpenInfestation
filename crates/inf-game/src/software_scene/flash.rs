//! Deferred world flash quads share the existing command arena and pixels.
use super::*;
use crate::d3d_effect::{read_effect_quad, EffectPixelError};
use crate::draw_queue::NativeDrawBytes;
use crate::software_frame::SoftwarePixelError;
use crate::world_flash::{WorldFlashDrawHost, WorldFlashError, WorldFlashState};

///All admitted PrimitiveCommand producers share this recorder. Known stores
///overwrite the same allocation bytes; untouched bytes survive a rewind.
///Relocated pointers invalidate four bytes instead of fabricating an address.
pub(super) fn record_primitive_memory(
    command: &PrimitiveCommand<'_>,
    memory: &mut NativeDrawBytes<'_>,
) {
    let mut header = [0u8; 16];
    header[..4].copy_from_slice(&command.callback.native_address().to_le_bytes());
    for (index, word) in command.header_words.into_iter().enumerate() {
        let at = 4 + index * 4;
        header[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
    memory.write_known(0, &header);
    // A known byte replaces, an unknown one keeps what was there.
    let values = command.payload.values();
    let masks = command.payload.known_bytes();
    let copy = values.len().min(memory.len().saturating_sub(16));
    if copy != 0 {
        memory.blend_known(16, &values[..copy], masks);
    }
    if let Some((offset, _)) = command.texture {
        memory.clear_known(16 + offset, 4);
    }
}

/// Everything that can go wrong while drawing a world flash.
#[derive(Debug, Error)]
pub enum SoftwareFlashError {
    #[error(
        "world flash leaves payload+20 to unknown native allocation carry, and that word changes its quad"
    )]
    /// The allocation mode is not known.
    UnknownAllocationMode,
    /// A pixel could not be drawn.
    #[error(transparent)]
    Pixel(SoftwarePixelError),
    /// A render resource could not be read.
    #[error(transparent)]
    Resource(#[from] RenderResourceError),
    /// The texture identity could not be worked out.
    #[error(transparent)]
    Identity(#[from] SoftwareSceneServiceError),
    /// The draw queue failed.
    #[error(transparent)]
    Queue(#[from] DrawQueueFault),
}

impl<'r> SoftwareScene<'_, 'r> {
    /// Draws a flash over the world.
    pub fn draw_world_flash(
        &mut self,
        flash: &mut WorldFlashState,
        viewport: [u32; 2],
        executable: inf_formats::FrontendExecutable<'_>,
    ) -> Result<bool, WorldFlashError<SoftwareFlashError>> {
        let allocation_mode = self.queue.next_payload_word(0x20);
        flash.draw(viewport, allocation_mode, executable, self)
    }
}

impl<'r> WorldFlashDrawHost<'r> for SoftwareScene<'_, 'r> {
    type Error = SoftwareFlashError;
    fn sprite(&mut self, slot: i16) -> Result<Option<RenderResource<'r>>, Self::Error> {
        let request = RenderResourceRequest {
            kind: RenderResourceKind::Sprite,
            argument: i32::from(slot),
        };
        if slot < 0 || slot as usize > self.resources.pool_capacity(RenderResourceKind::Sprite) {
            return Ok(None);
        }
        // An in-range missing allocation requires the real lazy supplier.
        // It is not the native negative/out-of-range NULL path.
        Ok(Some(self.resources.resolve(request)?))
    }
    fn material_sorting(&mut self) -> Result<bool, Self::Error> {
        Ok(SoftwareScene::material_sorting(self))
    }
    fn texture_sort_identity(
        &mut self,
        texture: RenderResource<'r>,
    ) -> Result<TextureSortIdentity, Self::Error> {
        Ok(self.texture_identities.resolve(texture)?)
    }
    fn submit(&mut self, command: PrimitiveCommand<'r>) -> Result<(), Self::Error> {
        //Explicit per-feature admission: the actual pixel callback reads this
        //unwritten field. Unknown carry enqueues only when no word changes
        //the quad (settle_effect_mode); do not poison the shared queue with
        //a packet its flush cannot draw.
        if command.read_u32(0x20).is_none() {
            let settled = match read_effect_quad(&command) {
                Ok(Some(quad)) => self.pixels.effect_mode(&quad).map(drop),
                Ok(None) => Ok(()),
                Err(error) => Err(error.into()),
            };
            settled.map_err(|error| match error {
                SoftwarePixelError::Effect(EffectPixelError::Unknown { offset: 0x20, .. }) => {
                    SoftwareFlashError::UnknownAllocationMode
                }
                error => SoftwareFlashError::Pixel(error),
            })?;
        }
        self.queue.submit(DrawSubmission {
            depth: command.depth,
            payload_blocks: command.payload_blocks,
            receiver_offset: 0,
            command,
        })?;
        Ok(())
    }
}
