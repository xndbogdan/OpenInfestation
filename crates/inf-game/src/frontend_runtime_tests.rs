//! Tests for the frontend runtime's display rows.

use super::*;
use crate::{
    display_selection::{original_size, DisplayMode},
    frontend_assets::FrontendAssets,
    frontend_settings::SETTINGS_STATE_ADDRESS,
    menu::{MenuActionRequest, MenuCommand, MenuSource},
    ResidentRuntime,
};

/// Counts the display resets; nothing opens a window.
#[derive(Default)]
struct CountingDisplay {
    resets: Vec<u32>,
}

impl FrontendDisplayHost for CountingDisplay {
    fn reset(
        &mut self,
        request: VideoResetRequest<'_>,
        _display: DisplaySelection,
    ) -> Result<(), FrontendRuntimeError> {
        self.resets.push(request.variant);
        Ok(())
    }
    fn residency(&self) -> &ResidentRuntime {
        unreachable!("a display row adjust never reads the residency")
    }
    fn monitor_modes(&self, _device: i32) -> MonitorModes {
        MonitorModes::new(Some([1920, 1080]), [[1280, 720], [1920, 1080]])
    }
}

/// 00462F40's request for the row at settings cell `cell`, as the in-world
/// menu makes it.
fn row(cell: u32) -> MenuActionRequest {
    MenuActionRequest {
        menu_source: MenuSource::Derived {
            constructor: 0,
            vtable: 0,
        },
        item_index: 0,
        callback_address: 0x0046_2f40,
        command: MenuCommand::AdjustNext,
        arguments: [4, SETTINGS_STATE_ADDRESS + cell],
        context: 0,
    }
}

/// Esc, Options, Display: a Resolution row moved in play resets the display
/// as the frontend's does, and a row that changes nothing does not.
#[test]
fn an_in_world_display_row_reaches_the_display_reset() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail");
    let assets = FrontendAssets::open(&root).unwrap();
    // Silent: SDL's dummy audio driver plays nothing.
    sdl2::hint::set("SDL_AUDIODRIVER", "dummy");
    let sdl = sdl2::init().unwrap();
    let audio = PlatformAudio::open(&sdl.audio().unwrap(), &root, &assets).unwrap();
    let saved = std::env::temp_dir().join(format!("inf-display-rows-{}.json", std::process::id()));
    let mut settings = FrontendSettings::load_or_defaults(&saved, &assets).unwrap();
    settings.set_desktop(Some([1920, 1080]));
    settings.set_display_selection(DisplaySelection {
        mode: DisplayMode::Window,
        size: original_size(2),
    });
    let device = VideoDevice {
        id: 0,
        name: b"test".to_vec(),
    };
    let mut platform = FrontendPlatform::new(audio, settings, vec![device]).unwrap();
    let mut display = CountingDisplay::default();

    // Nothing waits until a row is moved.
    crate::session_platform::linked::take_display_row();
    FrontendPlatformEffects {
        platform: &mut platform,
        display: &mut display,
    }
    .apply_shown_display_row()
    .unwrap();
    assert!(display.resets.is_empty());

    crate::session_platform::linked::request_display_row(row(0x0c));
    assert!(crate::session_platform::linked::display_row_pending());
    FrontendPlatformEffects {
        platform: &mut platform,
        display: &mut display,
    }
    .apply_shown_display_row()
    .unwrap();
    assert!(!crate::session_platform::linked::display_row_pending());
    assert_eq!(display.resets.len(), 1);
    assert_eq!(
        platform.settings.display_selection().size,
        original_size(3),
        "the Resolution row moved to the next size"
    );
    let _ = std::fs::remove_file(&saved);
}
