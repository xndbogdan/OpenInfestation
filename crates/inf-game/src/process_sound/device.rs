//! Initialising the sound device and releasing it.
//!
//! Native 00510250 initialization and 00510330 device release.
//!
//! Enabled, device pointer and configuration are independent retained fields.
//! A failed initialization consumes its native error and leaves enabled/config
//! unchanged; teardown clears the pointer but deliberately retains enabled.

use inf_formats::{FrontendExecutable, FrontendExecutableError};

/// Names the sound device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundDeviceIdentity(pub u64);

/// Whether sound is enabled and which device is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundDeviceRuntime {
    pub enabled: u8,
    pub device: Option<SoundDeviceIdentity>,
    pub configuration: u8,
}

/// What the sound device needs from the game to open and close.
pub trait SoundDeviceHost {
    /// The error this host reports.
    type Error;

    /// Actual output-pointer loan for DirectSoundCreate's portable backend.
    /// Failure can still have changed the output, so it is not transactional.
    fn create(&mut self, output: &mut Option<SoundDeviceIdentity>) -> Result<i32, Self::Error>;
    /// Reports an error code from the sound device.
    fn hresult_error(&mut self, result: i32) -> Result<Option<u32>, Self::Error>;
    /// Reports an error of the sound device.
    fn report_error(&mut self, error: u32) -> Result<u32, Self::Error>;
    /// Gets rid of an error report.
    fn dispose_error(&mut self, error: u32) -> Result<(), Self::Error>;
    /// Releases the sound device.
    fn release(&mut self, device: SoundDeviceIdentity) -> Result<(), Self::Error>;
}

/// Everything that can go wrong while opening or closing the sound device.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SoundDeviceError<E> {
    /// There is no sound device.
    #[error("enabled sound device requires its retained pointer at 00510339")]
    MissingDevice,
    /// The game failed to open or close the device.
    #[error("required sound device service: {0}")]
    Host(E),
}

impl SoundDeviceRuntime {
    /// Starts the device the way the original does at startup.
    pub fn native_startup(
        executable: FrontendExecutable<'_>,
    ) -> Result<Self, FrontendExecutableError> {
        executable.loader_zero_data(0x0065_f248, 9)?;
        Ok(Self {
            enabled: 0,
            device: None,
            configuration: 0,
        })
    }

    /// Opens the sound device.
    pub fn initialize<H: SoundDeviceHost>(
        &mut self,
        host: &mut H,
    ) -> Result<(), SoundDeviceError<H::Error>> {
        let result = host
            .create(&mut self.device)
            .map_err(SoundDeviceError::Host)?;
        let error = host.hresult_error(result).map_err(SoundDeviceError::Host)?;
        if let Some(error) = error {
            let error = host.report_error(error).map_err(SoundDeviceError::Host)?;
            host.dispose_error(error).map_err(SoundDeviceError::Host)?;
        } else {
            // Native AL is zero from the successful error conversion, before
            // the separate enabled-byte store. There is no once-only guard.
            self.configuration = 0;
            self.enabled = 1;
        }
        Ok(())
    }

    /// Releases the sound device.
    pub fn release<H: SoundDeviceHost>(
        &mut self,
        host: &mut H,
    ) -> Result<(), SoundDeviceError<H::Error>> {
        if self.enabled != 0 {
            let device = self.device.ok_or(SoundDeviceError::MissingDevice)?;
            host.release(device).map_err(SoundDeviceError::Host)?;
        }
        self.device = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
