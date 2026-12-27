//! Tests for the platform input module.

use super::*;
use crate::frontend_bindings::{FrontendBindings, ScreenAnalogDescriptors};
use crate::input::InputCallback;
use crate::scheduler::SchedulerTick;
use crate::screen_input::{ScreenButton, ScreenDispatchPolicy, ScreenInput, ScreenInputAction};
use inf_formats::{parse_frontend_input_tables, FrontendExecutable, ScreenInputTables};

const CONTEXT: u32 = 71;

fn executable() -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail/Infest.exe"))
        .expect("retail Infest.exe is required; copy the game into retail/")
}

struct Host {
    screen: ScreenInput,
    callbacks: Vec<InputCallback>,
    actions: Vec<ScreenInputAction>,
    fail_clock: bool,
}

impl Default for Host {
    fn default() -> Self {
        Self {
            screen: ScreenInput::new(ScreenDispatchPolicy::Frontend, CONTEXT),
            callbacks: Vec::new(),
            actions: Vec::new(),
            fail_clock: false,
        }
    }
}

impl InputHost for Host {
    type Error = &'static str;

    fn clock_micros(&mut self) -> Result<u64, Self::Error> {
        if self.fail_clock {
            Err("clock unavailable")
        } else {
            Ok(1234)
        }
    }

    fn callback(&mut self, event: InputCallback, _: &mut InputRuntime) -> Result<(), Self::Error> {
        self.callbacks.push(event);
        if ScreenButton::from_callback(event.address).is_some() {
            self.screen
                .digital_callback(event, &mut |_, action| {
                    self.actions.push(action);
                    Ok::<_, ()>(())
                })
                .map_err(|_| "screen dispatch failed")?;
        }
        // Non-screen callbacks are only recorded by this observation fixture;
        // no native platform side effect is claimed or used by the adapter.
        Ok(())
    }
}

fn fixture() -> (
    InputRuntime,
    SdlInput,
    FrontendBindings,
    Host,
    ScreenInputTables,
) {
    let bytes = executable();
    let source = FrontendExecutable::parse(&bytes).unwrap();
    let tables = parse_frontend_input_tables(source).unwrap();
    let mut input = InputRuntime::default();
    let keyboard = SdlInput::attach(&mut input).unwrap();
    assert_eq!(keyboard.frontend_device().native_type, 0);
    let mut bindings = FrontendBindings::new(
        CONTEXT,
        ScreenAnalogDescriptors::from_executable(source).unwrap(),
    );
    bindings.initialize(&mut input).unwrap();
    bindings
        .install(&mut input, &tables, &[keyboard.frontend_device()])
        .unwrap();
    input.select_context(bindings.context()).unwrap();
    (input, keyboard, bindings, Host::default(), tables)
}

fn key(
    keyboard: &mut SdlInput,
    input: &mut InputRuntime,
    host: &mut Host,
    scancode: Scancode,
    pressed: bool,
) -> KeyboardUpdate {
    keyboard
        .update(InputNotification::Key { scancode, pressed }, input, host)
        .unwrap()
}

fn axes(sample: PadSample) -> [u32; 6] {
    match sample {
        PadSample::Read { buttons: 0, axes } => axes,
        other => panic!("expected a zero-button axis sample, got {other:?}"),
    }
}

/// The on-screen move stick's normalized offset (x right, y down) maps to
/// the same native axis domains as the configured physical pad: 16-bit
/// words around 0x8000 for the PC joystick, bytes around 0x80 for the
/// PlayStation/Remastered pads, with up on screen lowering Y so the play
/// table's negative multiplier reads pitch in the expected direction.
#[test]
fn touch_stick_samples_follow_the_native_axis_domains_and_signs() {
    assert_eq!(
        axes(touch_stick_sample(2, 0.0, 0.0)),
        [0x8000, 0x8000, 0x8000, 0x8000, 0x8000, 0]
    );
    assert_eq!(
        axes(touch_stick_sample(2, 1.0, -1.0)),
        [0xffff, 0x0000, 0x8000, 0x8000, 0x8000, 0]
    );
    assert_eq!(
        axes(touch_stick_sample(2, -1.0, 1.0)),
        [0x0000, 0xffff, 0x8000, 0x8000, 0x8000, 0]
    );
    assert_eq!(
        axes(touch_stick_sample(8, 1.0, -1.0)),
        [0xff, 0x00, 0x80, 0x80, 0x80, 0x80]
    );
    assert_eq!(
        axes(touch_stick_sample(9, -1.0, 1.0)),
        [0x00, 0xff, 0x80, 0x80, 0x80, 0x80]
    );
    // Components clamp separately to their unit range, and non-finite
    // values return to rest rather than casting to an edge value.
    assert_eq!(
        axes(touch_stick_sample(2, 2.0, -2.0)),
        axes(touch_stick_sample(2, 1.0, -1.0))
    );
    assert_eq!(
        axes(touch_stick_sample(9, f32::NAN, f32::INFINITY)),
        [0x80, 0x80, 0x80, 0x80, 0x80, 0x80]
    );
    let upper_right = axes(touch_stick_sample(2, 0.5, -0.5));
    assert!(upper_right[0] > 0x8000 && upper_right[0] < 0xffff);
    assert!(upper_right[1] < 0x8000 && upper_right[1] > 0x0000);
}

#[test]
fn every_authored_keyboard_code_is_supported_without_keypad_or_modifier_aliases() {
    let bytes = executable();
    let tables = parse_frontend_input_tables(FrontendExecutable::parse(&bytes).unwrap()).unwrap();
    let keyboard = tables.digital[0].as_ref().unwrap();
    assert_eq!(keyboard.records.len(), 17);
    assert!(tables.analog[0].is_none());
    let supported: Vec<_> = (0..512)
        .filter_map(Scancode::from_i32)
        .filter_map(native_keyboard_code)
        .collect();
    let mut distinct = supported.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        supported.len(),
        "physical keys must not alias"
    );
    for record in &keyboard.records {
        for group in record.required.into_iter().chain(record.forbidden) {
            for code in group.into_iter().take_while(|code| *code != 0) {
                assert!(supported.contains(&code), "missing native code {code:#x}");
            }
        }
    }
    for (scancode, native) in [
        (Scancode::Return, 0x1c),
        (Scancode::KpEnter, 0x9c),
        (Scancode::LAlt, 0x38),
        (Scancode::RAlt, 0xb8),
        (Scancode::Up, 0xc8),
        (Scancode::Kp8, 0x48),
    ] {
        assert_eq!(native_keyboard_code(scancode), Some(native));
    }
    assert_eq!(native_keyboard_code(Scancode::International1), None);
}

#[test]
fn authored_navigation_callbacks_receive_both_edges_in_order_before_one_poll() {
    let (mut input, mut keyboard, bindings, mut host, _) = fixture();
    for (scancode, address, action) in [
        (Scancode::Up, 0x0044_5220, ScreenInputAction::Previous),
        (Scancode::Down, 0x0044_5240, ScreenInputAction::Next),
        (
            Scancode::Left,
            0x0044_5260,
            ScreenInputAction::AdjustPrevious,
        ),
        (Scancode::Right, 0x0044_5280, ScreenInputAction::AdjustNext),
        (Scancode::Return, 0x0044_5200, ScreenInputAction::Confirm),
        (Scancode::Escape, 0x0044_51e0, ScreenInputAction::Back),
    ] {
        host.callbacks.clear();
        host.actions.clear();
        assert_eq!(
            key(&mut keyboard, &mut input, &mut host, scancode, true),
            KeyboardUpdate::Changed
        );
        assert_eq!(
            key(&mut keyboard, &mut input, &mut host, scancode, false),
            KeyboardUpdate::Changed
        );
        assert!(host.callbacks.is_empty());
        assert_eq!(input.queued_len(), 2);
        input.poll(&mut host).unwrap();
        assert_eq!(host.actions, [action]);
        assert_eq!(host.screen.held_mask(), 0);
        assert_eq!(
            host.callbacks,
            [1, 0].map(|value| InputCallback {
                address,
                context: CONTEXT,
                value,
                timestamp_micros: 1234,
            })
        );
    }
    assert_eq!(bindings.analog_values(&input).unwrap(), Default::default());
}

#[test]
fn os_repeat_preserves_native_screen_timer_and_focus_loss_emits_releases() {
    let (mut input, mut keyboard, bindings, mut host, _) = fixture();
    key(&mut keyboard, &mut input, &mut host, Scancode::Down, true);
    input.poll(&mut host).unwrap();
    assert_eq!(host.actions, [ScreenInputAction::Next]);
    assert_eq!(host.screen.repeat_millis(), 250);
    for _ in 0..4 {
        assert_eq!(
            key(&mut keyboard, &mut input, &mut host, Scancode::Down, true),
            KeyboardUpdate::Unchanged
        );
    }
    assert_eq!(input.queued_len(), 0);
    for delta in [125_000, 124_000, 1_000] {
        host.screen
            .tick(
                SchedulerTick {
                    delta_micros: delta,
                    elapsed_micros: delta,
                },
                bindings.analog_values(&input).unwrap(),
                &mut |_, action| {
                    host.actions.push(action);
                    Ok::<_, ()>(())
                },
            )
            .unwrap();
        assert_eq!(host.actions.len(), if delta == 1_000 { 2 } else { 1 });
    }
    assert_eq!(host.actions, [ScreenInputAction::Next; 2]);
    assert_eq!(host.screen.repeat_millis(), 100);
    assert_eq!(
        keyboard
            .update(InputNotification::FocusLost, &mut input, &mut host)
            .unwrap(),
        KeyboardUpdate::Changed
    );
    input.poll(&mut host).unwrap();
    assert_eq!(host.callbacks.last().unwrap().value, 0);
    assert_eq!(host.screen.held_mask(), 0);
    assert_eq!(host.screen.repeat_millis(), 100);
    assert_eq!(
        keyboard
            .update(InputNotification::FocusLost, &mut input, &mut host)
            .unwrap(),
        KeyboardUpdate::Unchanged
    );
    assert_eq!(input.queued_len(), 0);
}

#[test]
fn shared_confirm_bindings_hold_until_both_source_keys_release() {
    let (mut input, mut keyboard, _, mut host, _) = fixture();
    for (scancode, pressed) in [
        (Scancode::Return, true),
        (Scancode::Space, true),
        (Scancode::Return, false),
    ] {
        key(&mut keyboard, &mut input, &mut host, scancode, pressed);
    }
    input.poll(&mut host).unwrap();
    assert_eq!(host.callbacks.len(), 1);
    assert_eq!(host.screen.held_mask(), ScreenButton::Confirm.mask());
    key(&mut keyboard, &mut input, &mut host, Scancode::Space, false);
    input.poll(&mut host).unwrap();
    assert_eq!(
        host.callbacks
            .iter()
            .map(|event| event.value)
            .collect::<Vec<_>>(),
        [1, 0]
    );
    assert_eq!(host.actions, [ScreenInputAction::Confirm]);
}

#[test]
fn left_alt_chords_use_authored_callbacks_and_do_not_alias_right_alt_or_keypad_enter() {
    let (mut input, mut keyboard, _, mut host, tables) = fixture();
    let alt_enter = tables.digital[0]
        .as_ref()
        .unwrap()
        .records
        .iter()
        .find(|record| record.required[0] == [0x38, 0x1c, 0, 0])
        .unwrap();
    assert_eq!(alt_enter.descriptor.flags, 0);
    key(&mut keyboard, &mut input, &mut host, Scancode::LAlt, true);
    key(&mut keyboard, &mut input, &mut host, Scancode::Return, true);
    assert!(host.callbacks.is_empty());
    input.poll(&mut host).unwrap();
    assert_eq!(
        host.callbacks,
        [InputCallback {
            address: alt_enter.descriptor.callback_address,
            context: CONTEXT,
            value: 1,
            timestamp_micros: 0,
        }]
    );
    assert!(host.actions.is_empty());
    keyboard
        .update(InputNotification::FocusLost, &mut input, &mut host)
        .unwrap();
    input.poll(&mut host).unwrap();
    host.callbacks.clear();
    key(&mut keyboard, &mut input, &mut host, Scancode::RAlt, true);
    key(&mut keyboard, &mut input, &mut host, Scancode::Return, true);
    input.poll(&mut host).unwrap();
    assert_eq!(host.actions, [ScreenInputAction::Confirm]);
    keyboard
        .update(InputNotification::FocusLost, &mut input, &mut host)
        .unwrap();
    input.poll(&mut host).unwrap();
    host.callbacks.clear();
    key(
        &mut keyboard,
        &mut input,
        &mut host,
        Scancode::KpEnter,
        true,
    );
    input.poll(&mut host).unwrap();
    assert!(host.callbacks.is_empty());
    assert!(input
        .device_buttons(keyboard.frontend_device().source)
        .unwrap()
        .pressed(0x9c));
}

#[test]
fn unsupported_scancodes_leave_state_unchanged_and_real_host_failures_propagate() {
    let (mut input, mut keyboard, _, mut host, _) = fixture();
    let before = input
        .device_buttons(keyboard.frontend_device().source)
        .unwrap();
    assert_eq!(
        key(
            &mut keyboard,
            &mut input,
            &mut host,
            Scancode::International1,
            true
        ),
        KeyboardUpdate::UnsupportedScancode
    );
    assert_eq!(
        input
            .device_buttons(keyboard.frontend_device().source)
            .unwrap(),
        before
    );
    host.fail_clock = true;
    assert!(matches!(
        keyboard.update(
            InputNotification::Key {
                scancode: Scancode::Down,
                pressed: true
            },
            &mut input,
            &mut host
        ),
        Err(InputError::Host("clock unavailable"))
    ));
    assert!(input.stopped());
    assert!(matches!(
        keyboard.update(InputNotification::FocusLost, &mut input, &mut host),
        Err(InputError::State(InputStateError::Stopped))
    ));
}

#[test]
fn teardown_releases_binding_owners_but_keeps_the_physical_source_for_later_contexts() {
    let (mut input, mut keyboard, mut bindings, mut host, _) = fixture();
    bindings.release_sets(&mut input).unwrap();
    bindings.release_base(&mut input).unwrap();
    key(&mut keyboard, &mut input, &mut host, Scancode::Down, true);
    assert!(input
        .device_buttons(keyboard.frontend_device().source)
        .unwrap()
        .pressed(0xd0));
    assert_eq!(input.queued_len(), 0);
}

/// The pad in the frontend: a button confirms (slot 2's sixteen records),
/// its X reaches the screen's +CC at an eighth (00533350), and a failed
/// read holds only bit 31 and keeps the axes (004F548C).
#[test]
fn the_pad_confirms_and_moves_the_frontend_menus() {
    let bytes = executable();
    let source = FrontendExecutable::parse(&bytes).unwrap();
    let tables = parse_frontend_input_tables(source).unwrap();
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |buttons, x| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample: PadSample::Read {
            buttons,
            axes: [x, 0x8000, 0x8000, 0x8000, 0x8000, 0],
        },
    };
    devices
        .update(reading(0, 0x8000), &mut input, &mut host)
        .unwrap();
    let list = devices.frontend_devices(&mut input, 10).unwrap();
    assert_eq!(list[1].native_type, 2);
    let pad = list[1].source;
    let mut bindings = FrontendBindings::new(
        CONTEXT,
        ScreenAnalogDescriptors::from_executable(source).unwrap(),
    );
    bindings.initialize(&mut input).unwrap();
    bindings.install(&mut input, &tables, &list).unwrap();
    input.select_context(bindings.context()).unwrap();

    for buttons in [1, 0] {
        assert_eq!(
            devices
                .update(reading(buttons, 0x8000), &mut input, &mut host)
                .unwrap(),
            KeyboardUpdate::Changed
        );
    }
    input.poll(&mut host).unwrap();
    assert_eq!(host.actions, [ScreenInputAction::Confirm]);

    devices
        .update(reading(0, 0xffff), &mut input, &mut host)
        .unwrap();
    input.poll(&mut host).unwrap();
    let calibrated = ((0xffff_i64 - 0x8000) * 2 * 0x57ff_ffff) >> 31;
    assert_eq!(
        bindings.analog_values(&input).unwrap().consumer_cc,
        ((calibrated * 0x1000_0000) >> 31) as i32
    );

    devices
        .update(
            InputNotification::Pad {
                native_type: 2,
                axes: 5,
                sample: PadSample::Failed,
            },
            &mut input,
            &mut host,
        )
        .unwrap();
    let mut failed = DeviceButtons::default();
    failed.0[0] = 0x8000_0000;
    assert_eq!(input.device_buttons(pad).unwrap(), failed);
    input.poll(&mut host).unwrap();
    assert_eq!(
        bindings.analog_values(&input).unwrap().consumer_cc,
        ((calibrated * 0x1000_0000) >> 31) as i32
    );
}

/// The last input starts as the keyboard. A newly pressed button or a newly
/// deflected axis makes the pad last; a key press takes it back. Repeated
/// readings, releases, failed reads and key repeats leave it where the player
/// left it.
#[test]
fn the_last_input_follows_new_presses_and_deflections_only() {
    let (mut input, mut devices, _, mut host, _) = fixture();
    let reading = |buttons, x| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample: PadSample::Read {
            buttons,
            axes: [x, 0x8000, 0x8000, 0x8000, 0x8000, 0],
        },
    };
    assert!(!devices.last_input_is_pad());

    // The first read is a baseline, not a press.
    devices
        .update(reading(0, 0x8000), &mut input, &mut host)
        .unwrap();
    assert!(!devices.last_input_is_pad());

    key(&mut devices, &mut input, &mut host, Scancode::Space, true);
    assert!(!devices.last_input_is_pad());

    // A button's new press makes the pad last, and its repeats do not move it.
    for buttons in [1, 1, 1] {
        devices
            .update(reading(buttons, 0x8000), &mut input, &mut host)
            .unwrap();
    }
    assert!(devices.last_input_is_pad());
    // The released reading does not count either.
    devices
        .update(reading(0, 0x8000), &mut input, &mut host)
        .unwrap();
    assert!(devices.last_input_is_pad());

    // A key press takes it back, and the still-held pad button's repeated
    // readings do not take it again.
    key(&mut devices, &mut input, &mut host, Scancode::Space, false);
    key(&mut devices, &mut input, &mut host, Scancode::Space, true);
    assert!(!devices.last_input_is_pad());
    for _ in 0..3 {
        devices
            .update(reading(0, 0x8000), &mut input, &mut host)
            .unwrap();
    }
    assert!(!devices.last_input_is_pad());

    // An axis that newly leaves the quarter-range dead zone makes the pad
    // last; holding it off centre does not retake it after a key press.
    devices
        .update(reading(0, 0xffff), &mut input, &mut host)
        .unwrap();
    assert!(devices.last_input_is_pad());
    key(&mut devices, &mut input, &mut host, Scancode::A, true);
    assert!(!devices.last_input_is_pad());
    devices
        .update(reading(0, 0xffff), &mut input, &mut host)
        .unwrap();
    assert!(!devices.last_input_is_pad());
    // Inside the dead zone (a quarter of the range from centre) is neutral,
    // and a release alone never counts.
    devices
        .update(reading(0, 0x4000), &mut input, &mut host)
        .unwrap();
    assert!(!devices.last_input_is_pad());
    devices
        .update(reading(0, 0x3fff), &mut input, &mut host)
        .unwrap();
    assert!(devices.last_input_is_pad());

    // A failed read never counts, and the next good read is a new baseline.
    key(&mut devices, &mut input, &mut host, Scancode::A, false);
    key(&mut devices, &mut input, &mut host, Scancode::B, true);
    assert!(!devices.last_input_is_pad());
    devices
        .update(
            InputNotification::Pad {
                native_type: 2,
                axes: 5,
                sample: PadSample::Failed,
            },
            &mut input,
            &mut host,
        )
        .unwrap();
    assert!(!devices.last_input_is_pad());
    devices
        .update(reading(1, 0x8000), &mut input, &mut host)
        .unwrap();
    assert!(!devices.last_input_is_pad());
    devices
        .update(reading(1, 0x8000), &mut input, &mut host)
        .unwrap();
    assert!(!devices.last_input_is_pad());
}

/// The PlayStation layout's dead zone is a quarter of its byte range around
/// 0x80, and its buttons' bits count like the joystick's.
#[test]
fn the_playstation_layout_uses_its_own_axis_centre() {
    let (mut input, mut devices, _, mut host, _) = fixture();
    let reading = |buttons, x| InputNotification::Pad {
        native_type: 9,
        axes: 4,
        sample: PadSample::Read {
            buttons,
            axes: [x, 0x80, 0x80, 0x80, 0, 0],
        },
    };
    devices
        .update(reading(0, 0x80), &mut input, &mut host)
        .unwrap();
    assert!(!devices.last_input_is_pad());
    // Exactly a quarter of the range from centre is still neutral.
    devices
        .update(reading(0, 0xc0), &mut input, &mut host)
        .unwrap();
    assert!(!devices.last_input_is_pad());
    devices
        .update(reading(0, 0xc1), &mut input, &mut host)
        .unwrap();
    assert!(devices.last_input_is_pad());

    key(&mut devices, &mut input, &mut host, Scancode::Space, true);
    assert!(!devices.last_input_is_pad());
    // Cross is bit 14 in this layout's report.
    devices
        .update(reading(1 << 14, 0xc1), &mut input, &mut host)
        .unwrap();
    assert!(devices.last_input_is_pad());
}

/// The PlayStation pad (type 9) in the frontend: Cross (code 15, its bit
/// 14) confirms through slot 9's table, as on the console.
#[test]
fn the_playstation_pad_confirms_with_cross() {
    let bytes = executable();
    let source = FrontendExecutable::parse(&bytes).unwrap();
    let tables = parse_frontend_input_tables(source).unwrap();
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |buttons| InputNotification::Pad {
        native_type: 9,
        axes: 4,
        sample: PadSample::Read {
            buttons,
            axes: [0x80, 0x80, 0x80, 0x80, 0, 0],
        },
    };
    devices.update(reading(0), &mut input, &mut host).unwrap();
    let list = devices.frontend_devices(&mut input, 10).unwrap();
    assert_eq!(list[1].native_type, 9);
    let mut bindings = FrontendBindings::new(
        CONTEXT,
        ScreenAnalogDescriptors::from_executable(source).unwrap(),
    );
    bindings.initialize(&mut input).unwrap();
    bindings.install(&mut input, &tables, &list).unwrap();
    input.select_context(bindings.context()).unwrap();
    for buttons in [1 << 14, 0] {
        devices
            .update(reading(buttons), &mut input, &mut host)
            .unwrap();
    }
    input.poll(&mut host).unwrap();
    assert_eq!(host.actions, [ScreenInputAction::Confirm]);
}

/// Port fix [`PortFixes::factory_dock_releases_pad`](crate::frontend_settings::PortFixes):
/// the first frame a player message shows (a factory's shop after it docks)
/// releases the pad's held button and deflected stick. Both stay released
/// through later readings and the message's own hide until the pad reports
/// them up and centred.
#[test]
fn a_shown_message_releases_the_pads_held_controls_until_they_are_let_go() {
    let bytes = executable();
    let source = FrontendExecutable::parse(&bytes).unwrap();
    let tables = parse_frontend_input_tables(source).unwrap();
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |buttons, x| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample: PadSample::Read {
            buttons,
            axes: [x, 0x8000, 0x8000, 0x8000, 0x8000, 0],
        },
    };
    devices
        .update(reading(0, 0x8000), &mut input, &mut host)
        .unwrap();
    let list = devices.frontend_devices(&mut input, 10).unwrap();
    let pad = list[1].source;
    let mut bindings = FrontendBindings::new(
        CONTEXT,
        ScreenAnalogDescriptors::from_executable(source).unwrap(),
    );
    bindings.initialize(&mut input).unwrap();
    bindings.install(&mut input, &tables, &list).unwrap();
    input.select_context(bindings.context()).unwrap();
    let held = |input: &mut InputRuntime| {
        let mut buttons = DeviceButtons::default();
        buttons.set(1, true);
        input.update_device(
            pad,
            DeviceSnapshot {
                buttons,
                axes: [0xffff, 0x8000, 0x8000, 0x8000, 0x8000, 0, 0, 0],
            },
            &mut Host::default(),
        )
    };

    // Held before the capture: the stick and button reach their bindings.
    held(&mut input).unwrap();
    input.poll(&mut host).unwrap();
    assert_ne!(bindings.analog_values(&input).unwrap().consumer_cc, 0);
    assert_ne!(input.device_buttons(pad).unwrap(), DeviceButtons::default());

    // The capture: the shown message releases them. Still holding the same
    // stick and button, the pad publishes none of it.
    devices.note_message_shown(true, &mut input).unwrap();
    held(&mut input).unwrap();
    input.poll(&mut host).unwrap();
    assert_eq!(bindings.analog_values(&input).unwrap().consumer_cc, 0);
    assert_eq!(input.device_buttons(pad).unwrap(), DeviceButtons::default());

    // The message hides; the pad was never let go, so it stays released.
    devices.note_message_shown(false, &mut input).unwrap();
    held(&mut input).unwrap();
    input.poll(&mut host).unwrap();
    assert_eq!(bindings.analog_values(&input).unwrap().consumer_cc, 0);
    assert_eq!(input.device_buttons(pad).unwrap(), DeviceButtons::default());

    // Let go: the latch clears, and a fresh press reaches the bindings.
    devices
        .update(reading(0, 0x8000), &mut input, &mut host)
        .unwrap();
    held(&mut input).unwrap();
    input.poll(&mut host).unwrap();
    assert_ne!(bindings.analog_values(&input).unwrap().consumer_cc, 0);
    assert_ne!(input.device_buttons(pad).unwrap(), DeviceButtons::default());
}

/// A pad unplugged while it is held releases everything first: the pads send
/// one reading with nothing pressed and every axis centred, so neither the
/// button nor the stick survives the failed reads that follow (`004F548C`
/// keeps only the released axes).
#[test]
fn an_unplugged_pad_releases_its_held_button_and_axes() {
    let bytes = executable();
    let source = FrontendExecutable::parse(&bytes).unwrap();
    let tables = parse_frontend_input_tables(source).unwrap();
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |buttons, x| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample: PadSample::Read {
            buttons,
            axes: [x, 0x8000, 0x8000, 0x8000, 0x8000, 0],
        },
    };
    devices
        .update(reading(0, 0x8000), &mut input, &mut host)
        .unwrap();
    let list = devices.frontend_devices(&mut input, 10).unwrap();
    let pad = list[1].source;
    let mut bindings = FrontendBindings::new(
        CONTEXT,
        ScreenAnalogDescriptors::from_executable(source).unwrap(),
    );
    bindings.initialize(&mut input).unwrap();
    bindings.install(&mut input, &tables, &list).unwrap();
    input.select_context(bindings.context()).unwrap();

    // Held: button 1 and X at its right end.
    devices
        .update(reading(1, 0xffff), &mut input, &mut host)
        .unwrap();
    input.poll(&mut host).unwrap();
    assert_ne!(bindings.analog_values(&input).unwrap().consumer_cc, 0);

    // What an unplug sends before its failed reads.
    devices
        .update(
            InputNotification::Pad {
                native_type: 2,
                axes: 5,
                sample: PadSample::Read {
                    buttons: 0,
                    axes: [0x8000, 0x8000, 0x8000, 0x8000, 0x8000, 0],
                },
            },
            &mut input,
            &mut host,
        )
        .unwrap();
    input.poll(&mut host).unwrap();
    assert_eq!(input.device_buttons(pad).unwrap(), DeviceButtons::default());
    assert_eq!(bindings.analog_values(&input).unwrap().consumer_cc, 0);

    devices
        .update(
            InputNotification::Pad {
                native_type: 2,
                axes: 5,
                sample: PadSample::Failed,
            },
            &mut input,
            &mut host,
        )
        .unwrap();
    let mut failed = DeviceButtons::default();
    failed.0[0] = 0x8000_0000;
    assert_eq!(input.device_buttons(pad).unwrap(), failed);
    input.poll(&mut host).unwrap();
    assert_eq!(bindings.analog_values(&input).unwrap().consumer_cc, 0);
}

/// A pad the notification stream first creates after a screen was built is
/// handed to that screen once: calibrated as `frontend_devices` calibrates,
/// its adapter made, and only the first Pad notification reports it.
#[test]
fn a_pad_first_read_mid_screen_is_handed_out_calibrated_once() {
    let bytes = executable();
    let source = FrontendExecutable::parse(&bytes).unwrap();
    let tables = parse_frontend_input_tables(source).unwrap();
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    assert_eq!(devices.take_arrived_pad(&mut input, 10).unwrap(), None);
    let reading = |x| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample: PadSample::Read {
            buttons: 0,
            axes: [x, 0x8000, 0x8000, 0x8000, 0x8000, 0],
        },
    };
    devices
        .update(reading(0x8000), &mut input, &mut host)
        .unwrap();
    let pad = devices
        .take_arrived_pad(&mut input, 10)
        .unwrap()
        .expect("the notification made a pad");
    assert_eq!(pad.native_type, 2);
    assert!(devices.joystick_live());
    assert_eq!(devices.take_arrived_pad(&mut input, 10).unwrap(), None);

    // The live screen knows only the keyboard: the pad's device joins its
    // installed sets, exactly as a screen built with it would hold them.
    let mut bindings = FrontendBindings::new(
        CONTEXT,
        ScreenAnalogDescriptors::from_executable(source).unwrap(),
    );
    bindings.initialize(&mut input).unwrap();
    bindings
        .install(&mut input, &tables, &[devices.frontend_device()])
        .unwrap();
    bindings.install_device(&mut input, pad).unwrap();
    input.select_context(bindings.context()).unwrap();
    devices
        .update(reading(0xffff), &mut input, &mut host)
        .unwrap();
    input.poll(&mut host).unwrap();
    let calibrated = ((0xffff_i64 - 0x8000) * 2 * 0x57ff_ffff) >> 31;
    assert_eq!(
        bindings.analog_values(&input).unwrap().consumer_cc,
        ((calibrated * 0x1000_0000) >> 31) as i32
    );
}

/// A pad unplugged and plugged back in is read again from its first new
/// reading, and the keyboard keeps working across both.
#[test]
fn a_re_added_pad_is_read_again_and_the_keyboard_is_untouched() {
    let bytes = executable();
    let source = FrontendExecutable::parse(&bytes).unwrap();
    let tables = parse_frontend_input_tables(source).unwrap();
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let pad_reading = |sample| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample,
    };
    let read = |buttons, x| PadSample::Read {
        buttons,
        axes: [x, 0x8000, 0x8000, 0x8000, 0x8000, 0],
    };
    devices
        .update(pad_reading(read(0, 0x8000)), &mut input, &mut host)
        .unwrap();
    let list = devices.frontend_devices(&mut input, 10).unwrap();
    let (keyboard, pad) = (list[0].source, list[1].source);
    let mut bindings = FrontendBindings::new(
        CONTEXT,
        ScreenAnalogDescriptors::from_executable(source).unwrap(),
    );
    bindings.initialize(&mut input).unwrap();
    bindings.install(&mut input, &tables, &list).unwrap();
    input.select_context(bindings.context()).unwrap();

    // Unplugged: the released reading, then failed reads.
    for sample in [read(0, 0x8000), PadSample::Failed, PadSample::Failed] {
        devices
            .update(pad_reading(sample), &mut input, &mut host)
            .unwrap();
    }
    input.poll(&mut host).unwrap();
    assert_eq!(bindings.analog_values(&input).unwrap().consumer_cc, 0);

    // The keyboard still lands while the pad is gone.
    devices
        .update(
            InputNotification::Key {
                scancode: Scancode::Return,
                pressed: true,
            },
            &mut input,
            &mut host,
        )
        .unwrap();
    assert_ne!(
        input.device_buttons(keyboard).unwrap(),
        DeviceButtons::default()
    );

    // Back: the same device reads its button and stick again.
    devices
        .update(pad_reading(read(1, 0xffff)), &mut input, &mut host)
        .unwrap();
    input.poll(&mut host).unwrap();
    let mut held = DeviceButtons::default();
    held.0[0] = 2;
    assert_eq!(input.device_buttons(pad).unwrap(), held);
    assert_ne!(bindings.analog_values(&input).unwrap().consumer_cc, 0);
    assert!(devices.joystick_live());
}

/// The pad's removal is the notification stream's first failed read after a
/// reading, reported once. A pad that was already failing, and the
/// focus-loss release (another reading), are not removals.
#[test]
fn a_read_that_fails_reports_the_pads_removal_once() {
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |sample| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample,
    };
    let read = PadSample::Read {
        buttons: 0,
        axes: [0x8000, 0x8000, 0x8000, 0x8000, 0x8000, 0],
    };
    devices
        .update(reading(read), &mut input, &mut host)
        .unwrap();
    assert!(!devices.take_pad_removed());
    devices
        .update(reading(PadSample::Failed), &mut input, &mut host)
        .unwrap();
    assert!(devices.take_pad_removed());
    assert!(!devices.take_pad_removed());
    // Failed to failed is the same absence, not another removal.
    devices
        .update(reading(PadSample::Failed), &mut input, &mut host)
        .unwrap();
    assert!(!devices.take_pad_removed());
}

/// A pad first read as failing was never read successfully here, and a focus
/// loss sends a released reading, not a failed one.
#[test]
fn a_first_failed_read_and_a_focus_loss_release_are_not_removals() {
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |sample| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample,
    };
    let read = |buttons| PadSample::Read {
        buttons,
        axes: [0x8000, 0x8000, 0x8000, 0x8000, 0x8000, 0],
    };
    devices
        .update(reading(PadSample::Failed), &mut input, &mut host)
        .unwrap();
    assert!(!devices.take_pad_removed());
    devices
        .update(reading(read(1)), &mut input, &mut host)
        .unwrap();
    assert!(!devices.take_pad_removed());
    // The focus-loss release: another reading with nothing held.
    devices
        .update(reading(read(0)), &mut input, &mut host)
        .unwrap();
    assert!(!devices.take_pad_removed());
}

/// A pad re-added and removed again is a second removal.
#[test]
fn a_re_added_pad_reports_its_removal_again() {
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |sample| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample,
    };
    let read = PadSample::Read {
        buttons: 0,
        axes: [0x8000, 0x8000, 0x8000, 0x8000, 0x8000, 0],
    };
    for sample in [read, PadSample::Failed, read, PadSample::Failed] {
        devices
            .update(reading(sample), &mut input, &mut host)
            .unwrap();
        if sample == read {
            assert!(!devices.take_pad_removed());
        } else {
            assert!(devices.take_pad_removed());
        }
    }
}

/// The pause on removal asks whether the pad was the last input. The removal
/// itself (the released reading, then failed reads) never changes that, so a
/// pad in use still reads as last, and a pad idle since a key press does not.
#[test]
fn a_removal_leaves_the_last_input_as_the_player_left_it() {
    let (mut input, mut devices, _, mut host, _) = fixture();
    let reading = |sample| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample,
    };
    let read = |buttons, x| PadSample::Read {
        buttons,
        axes: [x, 0x8000, 0x8000, 0x8000, 0x8000, 0],
    };
    let unplug = |devices: &mut SdlInput, input: &mut InputRuntime, host: &mut Host| {
        for sample in [read(0, 0x8000), PadSample::Failed] {
            devices.update(reading(sample), input, host).unwrap();
        }
        devices.take_pad_removed()
    };

    // Driving with the stick held right, then the battery dies.
    for sample in [read(0, 0x8000), read(0, 0xffff)] {
        devices
            .update(reading(sample), &mut input, &mut host)
            .unwrap();
    }
    assert!(devices.last_input_is_pad());
    assert!(unplug(&mut devices, &mut input, &mut host));
    assert!(devices.last_input_is_pad());

    // Back, then the player switches to the keyboard before it dies again.
    for sample in [read(0, 0x8000), read(1, 0x8000)] {
        devices
            .update(reading(sample), &mut input, &mut host)
            .unwrap();
    }
    assert!(devices.last_input_is_pad());
    key(&mut devices, &mut input, &mut host, Scancode::Up, true);
    assert!(unplug(&mut devices, &mut input, &mut host));
    assert!(!devices.last_input_is_pad());
}

/// What the platform sends when the pad in use is unplugged with another pad
/// still attached: its fully released reading, then failed reads. The failed
/// read is the removal, and the pad was the last input, so the gameplay pause
/// gate opens.
#[test]
fn the_pad_in_use_unplugged_reports_the_removal_that_pauses() {
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |sample| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample,
    };
    let read = |buttons| PadSample::Read {
        buttons,
        axes: [0x8000; 6],
    };
    for sample in [read(0), read(1), read(0), PadSample::Failed] {
        devices
            .update(reading(sample), &mut input, &mut host)
            .unwrap();
    }
    assert!(devices.take_pad_removed() && devices.last_input_is_pad());
}

/// A second pad takes the stream, then the idle first pad is unplugged. The
/// platform drops that idle pad without a notification: SdlInput sees only
/// the pad in use's readings, so there is no removal and the pause gate stays
/// closed while the second pad remains the last input.
#[test]
fn an_idle_pads_departure_never_reaches_the_stream() {
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |sample| InputNotification::Pad {
        native_type: 2,
        axes: 5,
        sample,
    };
    let read = |buttons| PadSample::Read {
        buttons,
        axes: [0x8000; 6],
    };
    // A is the startup pad; B's press takes the stream; the idle A goes away.
    for sample in [read(0), read(1), read(1)] {
        devices
            .update(reading(sample), &mut input, &mut host)
            .unwrap();
    }
    let removed = devices.take_pad_removed();
    assert!(!removed, "an idle pad's departure must not be a removal");
    assert!(
        devices.last_input_is_pad(),
        "B in use remains the last input"
    );
    assert!(
        !(removed && devices.last_input_is_pad()),
        "the pause gate stays closed"
    );
}

/// The Remastered pad (native type 8) is the PlayStation pad's domain: the
/// same `-0x80` calibration bias, the same byte dead zone around 0x80, and
/// the same status input while its read fails.
#[test]
fn a_type_eight_pad_uses_the_playstation_byte_axes() {
    assert_eq!(pad_axis_transform(8, 10), pad_axis_transform(9, 10));
    assert!(!axis_off_centre(0x80, 8));
    // Exactly a quarter of the byte range from centre is still neutral.
    assert!(!axis_off_centre(0x80 + 0x40, 8));
    assert!(!axis_off_centre(0x80 - 0x40, 8));
    assert!(axis_off_centre(0x80 + 0x41, 8));
    assert!(axis_off_centre(0x80 - 0x41, 8));

    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    let reading = |sample| InputNotification::Pad {
        native_type: 8,
        axes: 6,
        sample,
    };
    devices
        .update(
            reading(PadSample::Read {
                buttons: 0,
                axes: [0x80; 6],
            }),
            &mut input,
            &mut host,
        )
        .unwrap();
    devices
        .take_arrived_pad(&mut input, 10)
        .unwrap()
        .expect("the type-8 pad is calibrated");
    assert!(devices.joystick_live());
    devices
        .update(reading(PadSample::Failed), &mut input, &mut host)
        .unwrap();
    assert!(!devices.joystick_live());
}

/// The camera orbit reads the Remastered right stick (axes 2 and 3) from the
/// stored Pad readings: the PC and Console layouts expose none, and a failed
/// read (the pad removed) exposes none either, so the orbit resets.
#[test]
fn the_remastered_right_stick_comes_from_the_pad_reading_and_only_there() {
    let mut input = InputRuntime::default();
    let devices = SdlInput::attach(&mut input).unwrap();
    assert_eq!(devices.right_stick(), None, "before the first reading");
    let reading = |native_type, sample| InputNotification::Pad {
        native_type,
        axes: 6,
        sample,
    };
    let read = |x, y| PadSample::Read {
        buttons: 0,
        axes: [0x80, 0x80, x, y, 0x80, 0x80],
    };
    for native_type in [2, 9] {
        let mut input = InputRuntime::default();
        let mut host = Host::default();
        let mut devices = SdlInput::attach(&mut input).unwrap();
        devices
            .update(
                reading(native_type, read(0x11, 0xee)),
                &mut input,
                &mut host,
            )
            .unwrap();
        assert_eq!(devices.right_stick(), None, "native type {native_type}");
    }
    // A fresh input: the first Pad creates the device, as in a recording.
    let mut input = InputRuntime::default();
    let mut host = Host::default();
    let mut devices = SdlInput::attach(&mut input).unwrap();
    devices
        .update(reading(8, read(0x11, 0xee)), &mut input, &mut host)
        .unwrap();
    assert_eq!(devices.right_stick(), Some([0x11, 0xee]));
    // A later reading replaces it, and a failed read is the removal.
    devices
        .update(reading(8, read(0xc0, 0x3f)), &mut input, &mut host)
        .unwrap();
    assert_eq!(devices.right_stick(), Some([0xc0, 0x3f]));
    devices
        .update(reading(8, PadSample::Failed), &mut input, &mut host)
        .unwrap();
    assert_eq!(devices.right_stick(), None);
}
