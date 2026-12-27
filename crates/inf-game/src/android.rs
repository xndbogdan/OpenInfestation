//! Android host entry: `SDL_main` for the SDLActivity thread, app-private
//! settings paths, and the port's touch controls (an optional overlay drawn
//! over the software canvas that turns touches into the game's own key
//! notifications, so every existing binding and screen works unchanged; the
//! floating move stick instead feeds a synthetic native joystick so play
//! receives its analog X and Y axes).
//!
//! The pre-game launcher is the Android activity (`android/`): a fresh
//! install offers the disc-image installer, then the main screen checks the
//! installation and starts this activity with the on-screen-controls
//! preference; the game options live in settings.json, as on desktop.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

mod launcher;

use sdl2::keyboard::Scancode;
use sdl2::pixels::Color;
use sdl2::render::{BlendMode, Canvas};
use sdl2::video::Window;

use crate::controls_overlay::ControlsContext;
use crate::frontend_app::FrontendAppClock;
use crate::platform_input::{touch_stick_sample, InputNotification};
use crate::presentation::RendererChoice;

static TOUCH_CONTROLS: AtomicBool = AtomicBool::new(false);
static EXTERNAL_GAMEPLAY_CONTROLS: AtomicBool = AtomicBool::new(false);
static CONTROL_CONTEXT: AtomicI32 = AtomicI32::new(ControlsContext::Menu as i32);
static TIER_OVERRIDE: OnceLock<Option<u32>> = OnceLock::new();
/// The floating move stick's latest normalized screen offset (`x` right,
/// `y` down) and whether one finger holds it. The shared activity writes it
/// from its UI thread; the frame loop polls it as a synthetic native pad.
static MOVE_STICK_ACTIVE: AtomicBool = AtomicBool::new(false);
static MOVE_STICK_X: AtomicU32 = AtomicU32::new(0);
static MOVE_STICK_Y: AtomicU32 = AtomicU32::new(0);
/// Whether the previous frame emitted a move-stick pad sample, so letting
/// go sends one centered reading to release the axes.
static MOVE_STICK_WAS_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Whether the launcher asked for the on-screen controls overlay.
pub fn touch_controls_enabled() -> bool {
    TOUCH_CONTROLS.load(Ordering::Relaxed)
}

/// Whether the Android activity draws and handles the on-screen controls
/// itself (the RetroTouch overlay), leaving no touch input to this module.
fn external_gameplay_controls() -> bool {
    EXTERNAL_GAMEPLAY_CONTROLS.load(Ordering::Relaxed)
}

/// The overlay's context, as last seen by the frame loop. The activity polls
/// this to pick its gameplay, menu, map, shown-menu, results, intro, ending
/// or credits layout.
pub(crate) fn set_control_context(context: ControlsContext) {
    CONTROL_CONTEXT.store(context as i32, Ordering::Relaxed);
}

/// Java `GameActivity.nativeControlContext`: the current controls context,
/// encoded as [`ControlsContext`]'s `i32` value. Runs on the activity's UI
/// thread.
#[no_mangle]
pub extern "C" fn Java_org_openinfestation_port_GameActivity_nativeControlContext(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) -> i32 {
    CONTROL_CONTEXT.load(Ordering::Relaxed)
}

/// Java `GameActivity.nativeMoveStick`: the floating move stick's normalized
/// drag offset (`x` right, `y` down, each within the unit circle) while a
/// finger holds it. Runs on the activity's UI thread; the frame loop turns
/// it into the configured controller layout's native joystick sample.
#[no_mangle]
pub extern "C" fn Java_org_openinfestation_port_GameActivity_nativeMoveStick(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
    x: f32,
    y: f32,
) {
    MOVE_STICK_X.store(x.to_bits(), Ordering::Relaxed);
    MOVE_STICK_Y.store(y.to_bits(), Ordering::Relaxed);
    MOVE_STICK_ACTIVE.store(true, Ordering::Release);
}

/// Java `GameActivity.nativeReleaseMoveStick`: the finger holding the
/// floating move stick lifted or the activity paused. The frame loop sends
/// one centered sample before returning to the physical pad stream.
#[no_mangle]
pub extern "C" fn Java_org_openinfestation_port_GameActivity_nativeReleaseMoveStick(
    _env: *mut std::ffi::c_void,
    _class: *mut std::ffi::c_void,
) {
    MOVE_STICK_ACTIVE.store(false, Ordering::Release);
}

/// Emit the floating touch move stick as the native pad stream's reading for
/// this frame: a type-2 joystick or the configured PlayStation/Remastered
/// byte-axis type (its native axis domains), held only while the stick is
/// touched during play, then one centered reading on release. The native
/// tables then take its X/Y into the first player's analog turn and pitch
/// axes exactly as for a physical pad; the fixed buttons remain key events.
pub(crate) fn move_stick_notifications(
    notifications: &mut Vec<InputNotification>,
    in_play: bool,
    layout: crate::platform_pad::ControllerLayout,
) {
    let active = in_play && MOVE_STICK_ACTIVE.load(Ordering::Acquire);
    let was_active = MOVE_STICK_WAS_ACTIVE.swap(active, Ordering::Relaxed);
    if active {
        let x = f32::from_bits(MOVE_STICK_X.load(Ordering::Relaxed));
        let y = f32::from_bits(MOVE_STICK_Y.load(Ordering::Relaxed));
        push_move_stick_pad(notifications, layout, x, y);
    } else if was_active {
        push_move_stick_pad(notifications, layout, 0.0, 0.0);
    }
}

fn push_move_stick_pad(
    notifications: &mut Vec<InputNotification>,
    layout: crate::platform_pad::ControllerLayout,
    x: f32,
    y: f32,
) {
    let native_type = layout.native_type();
    let axes = match native_type {
        8 => 6,
        9 => 4,
        _ => 5,
    };
    notifications.push(InputNotification::Pad {
        native_type,
        axes,
        sample: touch_stick_sample(native_type, x, y),
    });
}

/// The display tier the Android launcher asked for, if it overrode the saved
/// resolution (phones rasterize at a smaller tier than the desktop default).
pub(crate) fn tier_override() -> Option<u32> {
    TIER_OVERRIDE.get().copied().flatten()
}

/// `SDL_main` called by SDLActivity's native thread with the arguments
/// `GameActivity.getArguments()` built.
#[no_mangle]
pub extern "C" fn SDL_main(argc: i32, argv: *const *const std::ffi::c_char) -> i32 {
    redirect_stdio_to_logcat();
    let mut args = Vec::new();
    for index in 0..argc {
        unsafe {
            let pointer = *argv.offset(index as isize);
            if !pointer.is_null() {
                args.push(
                    std::ffi::CStr::from_ptr(pointer)
                        .to_string_lossy()
                        .into_owned(),
                );
            }
        }
    }
    eprintln!("[android] SDL_main arguments: {args:?}");
    let mut data_root: Option<std::path::PathBuf> = None;
    let mut files_dir: Option<std::path::PathBuf> = None;
    let mut renderer: Option<RendererChoice> = None;
    let mut tier: Option<u32> = None;
    let mut frames: Option<u64> = None;
    let mut hidden = false;
    let mut settings_override: Option<std::path::PathBuf> = None;
    let mut profiles_override: Option<std::path::PathBuf> = None;
    let mut index = 1;
    while index < args.len() {
        let argument = args[index].as_str();
        let mut next = || {
            index += 1;
            args.get(index).cloned()
        };
        match argument {
            "--data-root" => {
                if let Some(value) = next() {
                    data_root = Some(value.into());
                }
            }
            "--files-dir" => {
                if let Some(value) = next() {
                    files_dir = Some(value.into());
                }
            }
            "--settings" => settings_override = next().map(Into::into),
            "--profiles" => profiles_override = next().map(Into::into),
            "--renderer" => {
                if let Some(value) = next() {
                    renderer = Some(match value.as_str() {
                        "software" => RendererChoice::Software,
                        "opengl" | "gles" => RendererChoice::OpenGl,
                        "vulkan" => RendererChoice::Vulkan,
                        _ => RendererChoice::Auto,
                    });
                }
            }
            "--tier" => {
                if let Some(value) = next() {
                    tier = value.parse().ok().map(|value: u32| value.min(4));
                }
            }
            "--frames" => {
                if let Some(value) = next() {
                    frames = value.parse().ok();
                }
            }
            "--hidden" => hidden = true,
            "--on-screen-controls" => {
                if let Some(value) = next() {
                    TOUCH_CONTROLS.store(value != "0" && value != "false", Ordering::Relaxed);
                }
            }
            "--external-gameplay-controls" => {
                EXTERNAL_GAMEPLAY_CONTROLS.store(true, Ordering::Relaxed);
            }
            _ => {}
        }
        index += 1;
    }
    let _ = TIER_OVERRIDE.set(tier);
    let files_dir = files_dir
        .or_else(|| data_root.as_ref().map(|root| root.join(".port")))
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let data_root = data_root.unwrap_or_else(|| files_dir.join("retail"));
    let settings_path = settings_override.unwrap_or_else(|| files_dir.join("settings.json"));
    let profiles_path = profiles_override
        .unwrap_or_else(|| crate::profile_store::ProfileStore::default_path(&data_root));
    let started = std::time::Instant::now();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::frontend_app::run_frontend(crate::frontend_app::FrontendAppRequest {
            data_root: data_root.clone(),
            settings_path,
            profiles_path,
            input_replay: Vec::new(),
            dimensions: None,
            scaling: None,
            vehicle_position_carry: None,
            vehicle_gun_mounts: None,
            hovercraft_fans: None,
            exact_world_ticks: None,
            ultra_ground: None,
            ambience: None,
            headphones: None,
            database_models: None,
            exact_frontend_ticks: None,
            guided_mounts: None,
            completion_bonus: None,
            paced_actors: None,
            paced_doom: None,
            splash_voice_cap: None,
            mission_completion: None,
            factory_dock_releases_pad: None,
            all_cheats: None,
            prototype_world: None,
            pelagia_rework: None,
            lamps_cycle: None,
            traced_particles: None,
            gate_bend: None,
            hud_laser_top: None,
            renderer,
            controller_layout: None,
            controller_hints: None,
            variant: None,
            language: None,
            hidden,
            max_frames: frames,
            snapshot: None,
            snapshots_at: Vec::new(),
            record_session: None,
            audio_out: None,
            mission: None,
            start: None,
            director: None,
            clock: FrontendAppClock::Realtime,
            session_record: None,
            session_replay: None,
        })
    }));
    match result {
        Ok(Ok(report)) => {
            eprintln!(
                "[android] presented {} frames ({} renderer) in {:?} ({:.1} fps); exit={}",
                report.frames,
                report.renderer.name(),
                started.elapsed(),
                report.frames as f64 / started.elapsed().as_secs_f64().max(0.001),
                report.exit_requested
            );
            0
        }
        Ok(Err(error)) => {
            eprintln!("[android] frontend failed: {error}");
            1
        }
        Err(_) => {
            eprintln!("[android] frontend panicked");
            1
        }
    }
}

extern "C" {
    fn __android_log_write(
        prio: i32,
        tag: *const std::ffi::c_char,
        text: *const std::ffi::c_char,
    ) -> i32;
    fn pipe(fds: *mut i32) -> i32;
    fn dup2(old: i32, new: i32) -> i32;
    fn read(fd: i32, buffer: *mut u8, count: usize) -> isize;
    fn close(fd: i32) -> i32;
}

fn log_line(line: &[u8]) {
    if line.is_empty() {
        return;
    }
    let tag = c"Infestation";
    let mut text = line.to_vec();
    text.push(0);
    unsafe {
        __android_log_write(4, tag.as_ptr(), text.as_ptr() as *const std::ffi::c_char);
    }
}

/// Send the process's stdout/stderr to logcat, so the port's existing
/// diagnostic lines and SDL errors are visible through `adb logcat`.
fn redirect_stdio_to_logcat() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let mut fds = [0_i32; 2];
        if pipe(fds.as_mut_ptr()) != 0 {
            return;
        }
        dup2(fds[1], 1);
        dup2(fds[1], 2);
        close(fds[1]);
        std::thread::spawn(move || {
            let mut line = Vec::new();
            let mut buffer = [0_u8; 2048];
            loop {
                let count = read(fds[0], buffer.as_mut_ptr(), buffer.len());
                if count <= 0 {
                    break;
                }
                for &byte in &buffer[..count as usize] {
                    if byte == b'\n' {
                        log_line(&line);
                        line.clear();
                    } else if line.len() < 8192 {
                        line.push(byte);
                    }
                }
            }
            if !line.is_empty() {
                log_line(&line);
            }
        });
    });
}

// ---------------------------------------------------------------------------
// On-screen controls
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Up,
    Down,
    Left,
    Right,
    Fire,
    Thrust,
    Grenade,
    Mode,
    BeamUp,
    BeamDown,
    Map,
    Menu,
}

impl Control {
    const ALL: [Control; 12] = [
        Control::Up,
        Control::Down,
        Control::Left,
        Control::Right,
        Control::Fire,
        Control::Thrust,
        Control::Grenade,
        Control::Mode,
        Control::BeamUp,
        Control::BeamDown,
        Control::Map,
        Control::Menu,
    ];

    fn index(self) -> usize {
        Control::ALL.iter().position(|&c| c == self).unwrap_or(0)
    }

    fn color(self) -> Color {
        match self {
            Control::Up | Control::Down | Control::Left | Control::Right => {
                Color::RGBA(90, 130, 190, 95)
            }
            Control::Fire => Color::RGBA(210, 70, 60, 110),
            Control::Thrust => Color::RGBA(70, 180, 200, 105),
            Control::Grenade => Color::RGBA(210, 160, 50, 105),
            Control::Mode => Color::RGBA(150, 95, 200, 105),
            Control::BeamUp | Control::BeamDown => Color::RGBA(80, 180, 110, 95),
            Control::Map => Color::RGBA(140, 140, 140, 90),
            Control::Menu => Color::RGBA(160, 160, 160, 100),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Control::Up => "U",
            Control::Down => "D",
            Control::Left => "L",
            Control::Right => "R",
            Control::Fire => "F",
            Control::Thrust => "T",
            Control::Grenade => "G",
            Control::Mode => "M",
            Control::BeamUp => "BU",
            Control::BeamDown => "BD",
            Control::Map => "MAP",
            Control::Menu => "ESC",
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Rect {
    fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

fn layout(size: [u32; 2]) -> Vec<(Control, Rect)> {
    let w = size[0].max(1) as i32;
    let h = size[1].max(1) as i32;
    let s = w.min(h);
    let b = ((s as f32) * 0.155) as i32; // d-pad square
    let gap = (b / 6).max(4);
    let cx = ((s as f32) * 0.33) as i32;
    let cy = h - ((s as f32) * 0.34) as i32;
    let dpad = |dx: i32, dy: i32| Rect {
        x: cx + dx * (b + gap) - b / 2,
        y: cy + dy * (b + gap) - b / 2,
        w: b,
        h: b,
    };
    let rb = ((s as f32) * 0.17) as i32; // main right button
    let d = rb + gap * 2;
    let button = |x: i32, y: i32, size: i32| Rect {
        x: x - size / 2,
        y: y - size / 2,
        w: size,
        h: size,
    };
    let fx = w - ((s as f32) * 0.20) as i32;
    let fy = h - ((s as f32) * 0.27) as i32;
    let sb = ((s as f32) * 0.09) as i32; // small buttons
    let step = sb + gap / 2;
    let left = 24;
    // Keep clear of the top screen edge, where Android's system gesture
    // region swallows taps, and of the game's own top-right hint panel.
    let top = ((s as f32) * 0.105) as i32 + sb / 2;
    vec![
        (Control::Up, dpad(0, -1)),
        (Control::Down, dpad(0, 1)),
        (Control::Left, dpad(-1, 0)),
        (Control::Right, dpad(1, 0)),
        (Control::Fire, button(fx, fy, rb)),
        (Control::Thrust, button(fx - d, fy, rb)),
        (Control::Grenade, button(fx, fy - d, rb)),
        (Control::Mode, button(fx - d, fy - d, rb)),
        (Control::BeamUp, button(left + sb / 2, top, sb)),
        (Control::BeamDown, button(left + sb / 2 + step, top, sb)),
        (Control::Map, button(left + sb / 2 + step * 2, top, sb)),
        (Control::Menu, button(left + sb / 2 + step * 3, top, sb)),
    ]
}

#[derive(Default)]
struct TouchState {
    size: [u32; 2],
    in_play: bool,
    fingers: Vec<u64>,
    /// The control each active finger pressed when it landed.
    finger_control: Vec<Option<Control>>,
    emitted: Vec<Scancode>,
    held: [bool; 12],
    pending: Vec<InputNotification>,
    /// Menu gestures: one swipe emits its arrow; a tap confirms; a
    /// two-finger tap goes back.
    gesture_origin: Option<(f32, f32)>,
    gesture_emitted: bool,
    gesture_multi: bool,
}

static TOUCH: Mutex<Option<TouchState>> = Mutex::new(None);

fn scancode_for(control: Control, in_play: bool) -> Scancode {
    match control {
        Control::Up => Scancode::Up,
        Control::Down => Scancode::Down,
        Control::Left => Scancode::Left,
        Control::Right => Scancode::Right,
        Control::Fire => {
            if in_play {
                Scancode::Z
            } else {
                Scancode::Return
            }
        }
        Control::Thrust => Scancode::Space,
        Control::Grenade => Scancode::X,
        Control::Mode => Scancode::CapsLock,
        Control::BeamUp => Scancode::C,
        Control::BeamDown => Scancode::D,
        Control::Map => Scancode::M,
        // In play the game's menu key is P (Escape only goes Back inside a
        // menu and skips an intro). In menus the overlay is hidden and touch
        // gestures use Escape directly for Back.
        Control::Menu => {
            if in_play {
                Scancode::P
            } else {
                Scancode::Escape
            }
        }
    }
}

/// Recompute the held controls and queue any key changes since the last
/// sync. Called on every touch edge and on every frame, so a tap shorter
/// than a frame still delivers its press and release in order.
fn sync_touch(state: &mut TouchState) {
    state.held = [false; 12];
    for control in state.finger_control.iter().flatten() {
        state.held[control.index()] = true;
    }
    let mut desired: Vec<Scancode> = Vec::new();
    for &control in Control::ALL.iter() {
        if state.held[control.index()] {
            let scancode = scancode_for(control, state.in_play);
            if !desired.contains(&scancode) {
                desired.push(scancode);
            }
        }
    }
    for &scancode in &state.emitted {
        if !desired.contains(&scancode) {
            state.pending.push(InputNotification::Key {
                scancode,
                pressed: false,
            });
        }
    }
    for &scancode in &desired {
        if !state.emitted.contains(&scancode) {
            state.pending.push(InputNotification::Key {
                scancode,
                pressed: true,
            });
        }
    }
    state.emitted = desired;
}

fn with_touch<T>(update: impl FnOnce(&mut TouchState) -> T) -> T {
    let mut guard = match TOUCH.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let state = guard.get_or_insert_with(TouchState::default);
    update(state)
}

/// Record the current output size, used to map SDL's normalized touch
/// coordinates to the overlay's layout.
pub(crate) fn set_touch_surface_size(size: [u32; 2]) {
    if !touch_controls_enabled() {
        return;
    }
    with_touch(|state| {
        state.size = size;
    });
}

#[derive(Clone, Copy)]
pub(crate) enum TouchPhase {
    Down,
    Motion,
    Up,
}

pub(crate) fn touch_event(finger: u64, phase: TouchPhase, x: f32, y: f32) {
    if !touch_controls_enabled() || external_gameplay_controls() {
        return;
    }
    with_touch(|state| {
        let px = (x.clamp(0.0, 1.0) * state.size[0] as f32) as i32;
        let py = (y.clamp(0.0, 1.0) * state.size[1] as f32) as i32;
        let position = state.fingers.iter().position(|&id| id == finger);
        if state.in_play {
            match phase {
                TouchPhase::Down => {
                    let hit = layout(state.size)
                        .into_iter()
                        .find(|(_, rect)| rect.contains(px, py))
                        .map(|(control, _)| control);
                    if let Some(index) = position {
                        state.finger_control[index] = hit;
                    } else {
                        state.fingers.push(finger);
                        state.finger_control.push(hit);
                    }
                }
                TouchPhase::Motion => {
                    if let Some(index) = position {
                        if state.finger_control[index].is_none() {
                            state.finger_control[index] = layout(state.size)
                                .into_iter()
                                .find(|(_, rect)| rect.contains(px, py))
                                .map(|(control, _)| control);
                        }
                    }
                }
                TouchPhase::Up => {
                    if let Some(index) = position {
                        state.fingers.remove(index);
                        state.finger_control.remove(index);
                    }
                }
            }
            sync_touch(state);
        } else {
            match phase {
                TouchPhase::Down => {
                    if state.fingers.is_empty() {
                        state.gesture_origin = Some((px as f32, py as f32));
                        state.gesture_emitted = false;
                        state.gesture_multi = false;
                    } else {
                        state.gesture_multi = true;
                    }
                    if position.is_none() {
                        state.fingers.push(finger);
                        state.finger_control.push(None);
                    }
                }
                TouchPhase::Motion => {
                    if let Some((origin_x, origin_y)) = state.gesture_origin {
                        if !state.gesture_emitted
                            && !state.gesture_multi
                            && state.fingers.len() == 1
                        {
                            let dx = px as f32 - origin_x;
                            let dy = py as f32 - origin_y;
                            let threshold =
                                (state.size[0].min(state.size[1]) as f32 * 0.06).max(24.0);
                            if dx.abs() > threshold || dy.abs() > threshold {
                                let scancode = if dx.abs() > dy.abs() {
                                    if dx > 0.0 {
                                        Scancode::Right
                                    } else {
                                        Scancode::Left
                                    }
                                } else if dy > 0.0 {
                                    Scancode::Down
                                } else {
                                    Scancode::Up
                                };
                                state.pending.push(InputNotification::Key {
                                    scancode,
                                    pressed: true,
                                });
                                state.pending.push(InputNotification::Key {
                                    scancode,
                                    pressed: false,
                                });
                                state.gesture_emitted = true;
                            }
                        }
                    }
                }
                TouchPhase::Up => {
                    if let Some(index) = position {
                        state.fingers.remove(index);
                        state.finger_control.remove(index);
                    }
                    if state.fingers.is_empty() {
                        if !state.gesture_emitted {
                            let scancode = if state.gesture_multi {
                                Some(Scancode::Escape)
                            } else if matches!(phase, TouchPhase::Up)
                                && state.gesture_origin.is_some()
                            {
                                Some(Scancode::Return)
                            } else {
                                None
                            };
                            if let Some(scancode) = scancode {
                                state.pending.push(InputNotification::Key {
                                    scancode,
                                    pressed: true,
                                });
                                state.pending.push(InputNotification::Key {
                                    scancode,
                                    pressed: false,
                                });
                            }
                        }
                        state.gesture_origin = None;
                        state.gesture_emitted = false;
                        state.gesture_multi = false;
                    }
                }
            }
        }
    });
}

/// Release every held touch control (used when the window loses focus or
/// the activity pauses): pushed into the frame's notifications as key-ups.
pub(crate) fn release_touch_notifications(notifications: &mut Vec<InputNotification>) {
    if !touch_controls_enabled() {
        return;
    }
    MOVE_STICK_ACTIVE.store(false, Ordering::Release);
    with_touch(|state| {
        state.fingers.clear();
        state.finger_control.clear();
        state.held = [false; 12];
        for scancode in state.emitted.drain(..) {
            state.pending.retain(|event| {
                !matches!(event, InputNotification::Key { scancode: s, pressed: true } if *s == scancode)
            });
            notifications.push(InputNotification::Key {
                scancode,
                pressed: false,
            });
        }
        state.pending.clear();
    });
}

/// Append this frame's touch-driven key changes to `notifications`. Each
/// scancode changes at most once per frame, so a tap shorter than a frame
/// still reaches the input poll as a press, then a release on the next one.
pub(crate) fn touch_notifications(notifications: &mut Vec<InputNotification>, in_play: bool) {
    if !touch_controls_enabled() {
        return;
    }
    with_touch(|state| {
        if state.in_play != in_play {
            state.in_play = in_play;
            state.fingers.clear();
            state.finger_control.clear();
            state.gesture_origin = None;
            state.gesture_emitted = false;
            state.gesture_multi = false;
            sync_touch(state);
        }
        let mut touched: Vec<Scancode> = Vec::new();
        let mut take = 0;
        for event in &state.pending {
            if let InputNotification::Key { scancode, .. } = event {
                if touched.contains(scancode) {
                    break;
                }
                touched.push(*scancode);
            }
            take += 1;
        }
        notifications.extend(state.pending.drain(..take));
    });
}

/// One filled, alpha-blended rectangle of the on-screen controls in output
/// pixels, shared by the software canvas and the GLES output.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OverlayRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub rgba: [u8; 4],
}

/// The current overlay as rectangles, top-down in output pixels; empty when
/// controls are off or the game is not in play. Sets the touch surface size
/// so hit-testing and drawing use the same output pixels.
pub(crate) fn touch_overlay_rects(size: [u32; 2]) -> Vec<OverlayRect> {
    if !touch_controls_enabled() || external_gameplay_controls() {
        return Vec::new();
    }
    let (held, in_play) = with_touch(|state| {
        state.size = size;
        (state.held, state.in_play)
    });
    if !in_play {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (control, rect) in layout(size) {
        let pressed = held[control.index()];
        let color = control.color();
        out.push(OverlayRect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
            rgba: [
                color.r,
                color.g,
                color.b,
                if pressed { 190 } else { color.a },
            ],
        });
        let border = [240, 240, 240, if pressed { 230 } else { 150 }];
        let t = (rect.h / 45).max(2);
        out.push(OverlayRect {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: t,
            rgba: border,
        });
        out.push(OverlayRect {
            x: rect.x,
            y: rect.y + rect.h - t,
            w: rect.w,
            h: t,
            rgba: border,
        });
        out.push(OverlayRect {
            x: rect.x,
            y: rect.y + t,
            w: t,
            h: rect.h - 2 * t,
            rgba: border,
        });
        out.push(OverlayRect {
            x: rect.x + rect.w - t,
            y: rect.y + t,
            w: t,
            h: rect.h - 2 * t,
            rgba: border,
        });
        let label = control.label();
        let scale = (rect.h / 12).max(2);
        let advance = 4 * scale;
        let text_width = label.len() as i32 * advance - scale;
        let start_x = rect.x + (rect.w - text_width) / 2;
        let start_y = rect.y + (rect.h - 5 * scale) / 2;
        let glyph = [255, 255, 255, if pressed { 255 } else { 215 }];
        for (index, character) in label.chars().enumerate() {
            for (row, bits) in glyph_pattern(character).iter().enumerate() {
                for column in 0..3 {
                    if bits & (0b100 >> column) != 0 {
                        out.push(OverlayRect {
                            x: start_x + index as i32 * advance + column * scale,
                            y: start_y + row as i32 * scale,
                            w: scale,
                            h: scale,
                            rgba: glyph,
                        });
                    }
                }
            }
        }
    }
    out
}

/// Draw the touch controls over a software canvas frame just copied for
/// `present`.
pub(crate) fn draw_touch_controls(canvas: &mut Canvas<Window>, rects: &[OverlayRect]) {
    if rects.is_empty() {
        return;
    }
    let _ = canvas.set_blend_mode(BlendMode::Blend);
    for rect in rects {
        let [r, g, b, a] = rect.rgba;
        let _ = canvas.set_draw_color(Color::RGBA(r, g, b, a));
        let _ = canvas.fill_rect(sdl2::rect::Rect::new(
            rect.x,
            rect.y,
            rect.w as u32,
            rect.h as u32,
        ));
    }
    let _ = canvas.set_blend_mode(BlendMode::None);
}

fn glyph_pattern(character: char) -> [u8; 5] {
    match character {
        'U' => [0b101, 0b101, 0b101, 0b101, 0b111],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'G' => [0b111, 0b100, 0b101, 0b101, 0b111],
        'M' => [0b101, 0b111, 0b101, 0b101, 0b101],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'B' => [0b110, 0b101, 0b111, 0b101, 0b110],
        'S' => [0b111, 0b100, 0b111, 0b001, 0b111],
        'C' => [0b111, 0b100, 0b100, 0b100, 0b111],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        _ => [0b111, 0b101, 0b101, 0b101, 0b111],
    }
}
