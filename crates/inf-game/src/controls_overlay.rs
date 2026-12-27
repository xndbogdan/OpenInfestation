//! Port-only controls overlay: the controls that apply right now, with the
//! player's own bindings, listed on the right of the screen over the live
//! game, and the start hint that names its key.
//!
//! [`TOGGLE_KEY`] (H, which retail's play leaves unbound) opens and closes it
//! during play. The key is taken out of the frame's input after the session
//! recording has kept it, so the simulation sees the same input whether the
//! overlay is open or closed, in a recording's replay and in a network game
//! alike. A player who binds an action to the key keeps it: the key then
//! reaches the game, and neither the overlay nor its hint shows. The first
//! time the player's own press opens the list, the hint is saved off. Nothing
//! else here writes game state: the list reads the first player's vehicle
//! form, its upgrades and message, the world and the network game's words,
//! and is drawn into the outgoing frame just before presentation as
//! [`crate::pad_notice`] draws, so no draw that feeds the simulation (the
//! object cone, fade or footprints) runs for it, and every renderer shows it.
//!
//! The rows are the key configuration screen's (`00535658`), named by its H0
//! labels (globals 900..949, which only leaf 47's language overlay holds, so
//! they are read from it), with the keys or pad buttons the live gameplay
//! tables bind: the same records `00440990` installs, with the player's
//! bindings applied
//! ([`apply_to_gameplay_tables`](crate::key_bindings::KeyBindings::apply_to_gameplay_tables)).
//! A row is
//! listed only while its control does something:
//!
//! - Next Mode: the request is taken (offline, or network settings `+10` 1)
//!   and another form is owned (`00530584`) that the world does not refuse
//!   (world 13h refuses forms 3..5 and world flag 400h forms 4 and 5 without
//!   upgrade 29h), as `004164C2..004166C7` decide; with it, the five form
//!   keys of the owned forms the world does not refuse, as one Modes line;
//! - F1..F7: the weapon's upgrade (`005305B0`) is owned, as one Guns line;
//! - Lights: infrared (3Dh) or the headlights (14h) are owned;
//! - Toggle Scanner (`+3F`): the buggy or the truck;
//! - Activate CPU: offline (Tab does nothing online); Map: offline and not on
//!   world 16h; the CPU cursor keys: while a message is shown;
//! - Select Team, Select Vehicle and Show Scores: online only;
//! - Fast Turn never: nothing reads the `+38` it sets.
//!
//! The pad's list is its native type's tables (2 the PC joystick, 8 the
//! Remastered pad, 9 the PlayStation pad), with the sticks the analog rows
//! read while the Controls menu's Joystick (settings `+8`) is not Disabled;
//! the throttle axis only under Analogue.
//!
//! Both the hint and the list sit on a panel of the play leaf's darkening
//! sprite, so the world shows through dimmed in every renderer, with names
//! and keys in two of the HUD's text styles. A list that does not fit beside
//! the HUD shrinks its text step by step, and splits into columns only when
//! one column fits at no size; one that does not fit even at the
//! smallest size is logged, and the overlay then stays off until the key is
//! pressed again.

use std::collections::BTreeMap;
use std::path::Path;

use inf_formats::{FrontendExecutable, ScreenInputTables};
use sdl2::keyboard::Scancode;

use crate::control_hints::PadFamily;
use crate::frontend_runtime::SdlPlatform;
use crate::key_bindings::{KeyBindingTables, KeyBindings, KEY_BINDING_ROWS};
use crate::pad_notice::{draw_line, text_width, HEIGHT_PIXELS, MARGIN_PIXELS, TOP_PIXELS};
use crate::platform_input::InputNotification;
use crate::port_text::PortText;
use crate::render_resources::RenderResources;
use crate::scene_sprite::{DirectSpriteMode, DirectSpriteQuad};
use crate::session_platform::{PortScreen, PortSession};
use crate::software_scene::SoftwareScene;

/// The key that opens and closes the overlay during play.
pub const TOGGLE_KEY: Scancode = Scancode::H;
/// The start hint counts down from this many seconds of the frame clock.
const HINT_SECONDS: u64 = 5;
/// The panels start below the pad notice's row.
const PANEL_TOP_PIXELS: i32 = TOP_PIXELS + HEIGHT_PIXELS + 6;
/// At full size: a row's height, the padding inside the panel, the space
/// between the names and the keys and between two columns, and the
/// baseline's drop below a row's top.
const ROW_PIXELS: i32 = 20;
const PANEL_PADDING_PIXELS: i32 = 10;
const GAP_PIXELS: i32 = 16;
const BASELINE_PIXELS: i32 = 16;
/// The text sizes a list tries, largest first, until it fits; below 70% font
/// 0's thin strokes start to drop out (broken crossbars at 60%).
const SCALES: [f32; 4] = [1.0, 0.9, 0.8, 0.7];
/// H6 styles: the names' yellow (the startup screen's labels) and the
/// keys' green (the factory shop's green crystal costs).
const NAME_STYLE: i32 = 0x2a;
const KEY_STYLE: i32 = 0x29;
/// The play leaf's grey darkening sprite (flags 24h, one colour, 156 grey):
/// it keeps 39% of what is behind it, as retail's darken blend does.
const PANEL_SPRITE: u16 = 0x2cc;

/// `00530584`: the upgrade each form needs, for forms 1 (buggy) to 5
/// (skimmer).
const MODE_UPGRADES: [u32; 5] = [0x01, 0x02, 0xa7, 0xa5, 0xa6];
/// Upgrade 29h lifts the worlds' form refusals.
const WARP_UPGRADE: u32 = 0x29;
/// Infrared and the headlights: either makes Lights do something.
const LIGHT_UPGRADES: [u32; 2] = [0x3d, 0x14];
/// The CargoRotR action (`004696A0`, `+30 = -1`): no key row of its own, the
/// pads turn the hold with it as Rotate Cargo's other way.
const CARGO_ROTATE_BACK: u32 = 0x0053_a3e8;
/// Rotate Cargo's key configuration row.
const ROTATE_CARGO_ROW: usize = 13;
/// The analog consumers: turn (`0054ECF8`), pitch (`0054ECE8`) and throttle
/// (`0054ED08`).
const TURN_AXIS: u32 = 0x0054_ecf8;
const PITCH_AXIS: u32 = 0x0054_ece8;
const THROTTLE_AXIS: u32 = 0x0054_ed08;

/// Key configuration rows in the overlay's order: steering and the main
/// controls, the weapons, the grenades, the forms, the cargo and the
/// vehicle's extras, the computer, then the game's own keys. Fast Turn (row
/// 34) is absent.
const ORDER: [usize; KEY_BINDING_ROWS - 1] = [
    0, 1, 2, 3, 4, 5, 6, // Up, Down, Left, Right, Thrust, Fire, Grenade
    7, 17, 18, 27, 28, 29, 30, 31, 32, 33, // Gun Select, cycling, F1..F7
    8, 19, 20, // Grenade Select and cycling
    9, 22, 23, 24, 25, 26, // Next Mode and the five forms
    11, 12, 13, 21, 16, // Beam Up, Beam Down, Rotate Cargo, Lights, Scanner
    10, 35, 36, 37, 38, 39, // Activate CPU and the message keys
    14, 15, 43, 40, 41, 42, // Map, Pause, First Person, network keys
];

/// What decides which controls apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Situation {
    /// The vehicle's form `+1E8`: 1 buggy, 2 truck, 3 hovercraft, 4 VTOL,
    /// 5 skimmer.
    pub mode: u32,
    /// Forms 1..5's upgrades ([`MODE_UPGRADES`]) owned.
    pub modes_owned: [bool; 5],
    /// Upgrade 29h owned.
    pub warp_owned: bool,
    /// Infrared or the headlights owned.
    pub lights_owned: bool,
    /// F1..F7's weapons (`005305B0` slots 0..6) owned.
    pub weapons_owned: [bool; 7],
    /// The world number `+A0`.
    pub world: u32,
    /// The world's flags.
    pub world_flags: u32,
    /// The network game's settings `+10`, None offline.
    pub network_mode: Option<u32>,
    /// A message (the computer, a shop, a hint) is shown.
    pub message_shown: bool,
}

impl Situation {
    /// The first player's, or None without a player vehicle.
    fn read(
        arena: &crate::object_runtime::ObjectArena,
        world: u32,
        world_flags: u32,
        network_mode: Option<u32>,
    ) -> Option<Self> {
        let player = arena.first_player()?;
        let (vehicle, _) = arena.first_player_drive()?;
        let mode = arena.acam_vehicle_actor(vehicle).ok()?.mode_words[0];
        let owned = |id: u32| arena.player_upgrade_owned(player, id).unwrap_or(false);
        Some(Self {
            mode,
            modes_owned: MODE_UPGRADES.map(owned),
            warp_owned: owned(WARP_UPGRADE),
            lights_owned: LIGHT_UPGRADES.into_iter().any(owned),
            weapons_owned: std::array::from_fn(|slot| {
                owned(u32::from(crate::vehicle_hud::WEAPON_UPGRADES[slot]))
            }),
            world,
            world_flags,
            network_mode,
            message_shown: arena
                .world_player(player)
                .is_ok_and(|state| state.message_byte_00() != 0),
        })
    }

    /// Form `mode` (1..5) is owned and a form request may take it here.
    fn mode_listed(&self, mode: u32) -> bool {
        let refused = !self.warp_owned
            && ((self.world == 0x13 && matches!(mode, 3..=5))
                || (self.world_flags & 0x400 != 0 && matches!(mode, 4 | 5)));
        self.network_mode.is_none_or(|network| network == 1)
            && self.modes_owned[mode as usize - 1]
            && !refused
    }

    /// Whether key configuration row `row`'s control does something now; the
    /// current form's key goes with the other forms' keys.
    fn applies(&self, row: usize) -> bool {
        match row {
            9 => (1..=5).any(|mode| mode != self.mode && self.mode_listed(mode)),
            10 => self.network_mode.is_none(),
            14 => self.network_mode.is_none() && self.world != 0x16,
            16 => matches!(self.mode, 1 | 2),
            21 => self.lights_owned,
            22..=26 => self.applies(9) && self.mode_listed(row as u32 - 21),
            27..=33 => self.weapons_owned[row - 27],
            34 => false,
            35..=39 => self.message_shown,
            40..=42 => self.network_mode.is_some(),
            _ => true,
        }
    }

    /// The rows that apply, in the overlay's order.
    pub fn rows(&self) -> Vec<usize> {
        ORDER.into_iter().filter(|&row| self.applies(row)).collect()
    }
}

/// Which device's bindings the overlay lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    /// The keyboard (native type 0).
    Keyboard,
    /// The pad as its native type plays and the family names its buttons.
    Pad { native_type: u8, family: PadFamily },
}

/// Each row's binding text for `device`: every record of the installed
/// gameplay tables bound to the row's action, keys or buttons joined by `+`
/// where they are held together, alternatives by `, `; then the stick or
/// trigger an analog row reads. Rows nothing binds are empty.
pub fn binding_texts(
    tables: &KeyBindingTables,
    screen: &ScreenInputTables,
    sub: &ScreenInputTables,
    device: Device,
    joystick_08: u32,
) -> Vec<Vec<u8>> {
    let slot = match device {
        Device::Keyboard => 0,
        Device::Pad { native_type, .. } => usize::from(native_type),
    };
    let name = |code: u8| -> Option<Vec<u8>> {
        match device {
            Device::Keyboard => tables
                .key_name(code)
                .filter(|name| !name.is_empty())
                .map(<[u8]>::to_vec),
            Device::Pad {
                native_type,
                family,
            } => pad_button(native_type, family, code),
        }
    };
    let records: Vec<_> = [screen, sub]
        .into_iter()
        .filter_map(|tables| tables.digital.get(slot)?.as_ref())
        .flat_map(|table| &table.records)
        .collect();
    let analog = sub
        .analog
        .get(slot)
        .and_then(Option::as_ref)
        .map_or(&[][..], |table| &table.records[..]);
    (0..KEY_BINDING_ROWS)
        .map(|row| {
            let descriptor = tables.action_descriptors[usize::from(tables.rows[row].action_index)];
            let mut choices: Vec<Vec<u8>> = Vec::new();
            for record in &records {
                let identity = record.descriptor.identity;
                if identity != descriptor
                    && !(row == ROTATE_CARGO_ROW && identity == CARGO_ROTATE_BACK)
                {
                    continue;
                }
                let codes = record.required[0].iter().take_while(|&&code| code != 0);
                let Some(names) = codes.map(|&code| name(code)).collect::<Option<Vec<_>>>() else {
                    continue;
                };
                let choice = names.join(&b'+');
                if !choice.is_empty() && !choices.contains(&choice) {
                    choices.push(choice);
                }
            }
            if let Device::Pad {
                native_type,
                family,
            } = device
            {
                let consumer = match row {
                    0 | 1 if joystick_08 != 0 => Some(PITCH_AXIS),
                    2 | 3 if joystick_08 != 0 => Some(TURN_AXIS),
                    4 if !matches!(joystick_08, 0 | 2) => Some(THROTTLE_AXIS),
                    _ => None,
                };
                let stick = consumer
                    .and_then(|consumer| {
                        analog
                            .iter()
                            .find(|record| record.descriptor.identity == consumer)
                    })
                    .map(|record| pad_axis(native_type, family, record.axis));
                if let Some(stick) = stick.filter(|stick| !choices.contains(stick)) {
                    choices.push(stick);
                }
            }
            choices.join(&b", "[..])
        })
        .collect()
}

/// A line of the list: a key configuration row, or the weapon keys' or the
/// form keys' rows as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Row(usize),
    Guns,
    Modes,
}

/// `rows`' lines with their bindings (`texts`, by row), where each row stood:
/// the bound F1..F7 rows as one Guns line and the bound form rows as one
/// Modes line ([`compact`]). Rows nothing binds are left out.
pub fn lines_for(rows: &[usize], texts: &[Vec<u8>]) -> Vec<(Line, Vec<u8>)> {
    let bound: Vec<usize> = rows
        .iter()
        .copied()
        .filter(|&row| !texts[row].is_empty())
        .collect();
    let group = |range: std::ops::RangeInclusive<usize>| {
        let bindings: Vec<&[u8]> = bound
            .iter()
            .filter(|row| range.contains(row))
            .map(|&row| &texts[row][..])
            .collect();
        compact(&bindings)
    };
    let mut lines = Vec::new();
    for &row in &bound {
        let line = match row {
            27..=33 => Line::Guns,
            22..=26 => Line::Modes,
            _ => Line::Row(row),
        };
        if lines.iter().any(|(listed, _)| *listed == line) {
            continue;
        }
        let binding = match line {
            Line::Guns => group(27..=33),
            Line::Modes => group(22..=26),
            Line::Row(row) => texts[row].clone(),
        };
        lines.push((line, binding));
    }
    lines
}

/// Several rows' bindings on one line: each row's alternatives joined by
/// `/`, the rows by `, `, and a run of keys numbered one after another
/// (`F1`, `F2`, `F3`) as its first and last joined by `-`.
fn compact(bindings: &[&[u8]]) -> Vec<u8> {
    // A single key whose name ends in its number, and the name before it.
    let numbered = |binding: &[u8]| -> Option<(Vec<u8>, u32)> {
        let digits = binding
            .iter()
            .rev()
            .take_while(|byte| byte.is_ascii_digit());
        let split = binding.len() - digits.count();
        if split == binding.len() || binding.contains(&b',') || binding.contains(&b'+') {
            return None;
        }
        let number = std::str::from_utf8(&binding[split..]).ok()?.parse().ok()?;
        Some((binding[..split].to_vec(), number))
    };
    let mut parts: Vec<Vec<u8>> = Vec::new();
    let mut start = 0;
    while start < bindings.len() {
        let mut end = start + 1;
        if let Some((name, first)) = numbered(bindings[start]) {
            while end < bindings.len()
                && numbered(bindings[end]) == Some((name.clone(), first + (end - start) as u32))
            {
                end += 1;
            }
        }
        let mut part = Vec::new();
        let mut rest = bindings[start];
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix(b", ") {
                part.push(b'/');
                rest = after;
            } else {
                part.push(rest[0]);
                rest = &rest[1..];
            }
        }
        if end - start > 1 {
            part.push(b'-');
            part.extend_from_slice(bindings[end - 1]);
        }
        parts.push(part);
        start = end;
    }
    parts.join(&b", "[..])
}

/// A pad button's name: retail's "Joystick N" for the PC joystick, as its
/// key configuration screen writes it, and the button itself for the
/// PlayStation codes (1 to 16: Select, L3, R3, Start, the d-pad's up, right,
/// down and left, L2, R2, L1, R1, Triangle, Circle, Cross, Square) the
/// Console and Remastered pads share.
fn pad_button(native_type: u8, family: PadFamily, code: u8) -> Option<Vec<u8>> {
    if native_type == 2 {
        return Some(format!("Joystick {code}").into_bytes());
    }
    let remastered = native_type == 8;
    let name: &[u8] = match (family, code) {
        (PadFamily::Xbox, 1) if remastered => b"View",
        (PadFamily::Xbox, 1) => b"Back",
        (PadFamily::PlayStation, 1) if remastered => b"Create",
        (PadFamily::PlayStation, 1) => b"Select",
        (PadFamily::Xbox, 2) => b"LS",
        (PadFamily::PlayStation, 2) => b"L3",
        (PadFamily::Xbox, 3) => b"RS",
        (PadFamily::PlayStation, 3) => b"R3",
        (PadFamily::PlayStation, 4) if remastered => b"Options",
        (_, 4) => b"Start",
        (_, 5) => b"D-pad up",
        (_, 6) => b"D-pad right",
        (_, 7) => b"D-pad down",
        (_, 8) => b"D-pad left",
        (PadFamily::Xbox, 9) => b"LT",
        (PadFamily::PlayStation, 9) => b"L2",
        (PadFamily::Xbox, 10) => b"RT",
        (PadFamily::PlayStation, 10) => b"R2",
        (PadFamily::Xbox, 11) => b"LB",
        (PadFamily::PlayStation, 11) => b"L1",
        (PadFamily::Xbox, 12) => b"RB",
        (PadFamily::PlayStation, 12) => b"R1",
        (PadFamily::Xbox, 13) => b"Y",
        (PadFamily::PlayStation, 13) => b"Triangle",
        (PadFamily::Xbox, 14) => b"B",
        (PadFamily::PlayStation, 14) => b"Circle",
        (PadFamily::Xbox, 15) => b"A",
        (PadFamily::PlayStation, 15) => b"Cross",
        (PadFamily::Xbox, 16) => b"X",
        (PadFamily::PlayStation, 16) => b"Square",
        _ => return None,
    };
    Some(name.to_vec())
}

/// An analog row's axis: the PC joystick's X, Y and Z as WinMM numbers them,
/// the PlayStation pads' sticks (left 0 and 1, right 2 and 3), and the
/// Remastered pad's triggers (axis 4: the right one forward, the left back).
fn pad_axis(native_type: u8, family: PadFamily, axis: u32) -> Vec<u8> {
    let name: &[u8] = match (native_type, axis) {
        (2, 0) => b"Joystick X axis",
        (2, 1) => b"Joystick Y axis",
        (2, 2) => b"Joystick Z axis",
        (_, 0 | 1) => b"Left stick",
        (_, 2 | 3) => b"Right stick",
        (8, 4) if family == PadFamily::PlayStation => b"R2/L2",
        (8, 4) => b"RT/LT",
        _ => return format!("Axis {axis}").into_bytes(),
    };
    name.to_vec()
}

/// The key configuration screen's labels (H0 globals 900..949) in
/// `language`, read from leaf 47's language overlay: a world's residency
/// does not hold leaf 47.
fn key_labels(data_root: &Path, language: u8) -> Result<BTreeMap<u16, Vec<u8>>, String> {
    let name = format!("47l{}.ovl", if language < 6 { language } else { 0 });
    let preload = std::fs::read(crate::retail_path(data_root, "PreLoad.dat"))
        .map_err(|error| format!("PreLoad.dat: {error}"))?;
    let preload = inf_formats::Preload::parse(&preload).map_err(|error| error.to_string())?;
    let key = inf_formats::OverlayKey::parse_filename(&name).map_err(|error| error.to_string())?;
    let requests = preload
        .leaf(key.level)
        .ok_or(format!("{name} has no PreLoad.dat leaf"))?
        .requests(key.request_kind());
    let path = crate::retail_path(data_root, Path::new("Overlay").join(&name));
    let bytes = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let layout = inf_formats::parse_overlay(&bytes, requests).map_err(|error| error.to_string())?;
    let region = layout
        .regions
        .iter()
        .find(|region| region.handler.get() == 0)
        .ok_or(format!("{name} has no strings"))?;
    let bank = inf_formats::parse_string_bank(&bytes, region).map_err(|error| error.to_string())?;
    let mut labels = BTreeMap::new();
    for entry in &bank.entries {
        let global = requests
            .get(0)
            .and_then(|request| request.global_index(entry.local_index as u16));
        if let (Some(global @ 900..=949), Some(text)) = (global, entry.raw(&bytes)) {
            labels.insert(global, text.to_vec());
        }
    }
    Ok(labels)
}

/// Whether none of the player's key bindings holds [`TOGGLE_KEY`], so the
/// overlay may take it.
pub(crate) fn key_free(bindings: &KeyBindings) -> bool {
    let Some(code) = crate::platform_input::native_keyboard_code(TOGGLE_KEY) else {
        return true;
    };
    !(0..KEY_BINDING_ROWS as u16)
        .filter_map(|action| bindings.record(action).ok())
        .any(|record| record.codes.contains(&code))
}

/// Whether a world is being played (its gameplay screen runs, not an attract
/// demo), and whether play is on screen (not its in-world menu or the map).
pub(crate) fn play_state(session: &PortSession<SdlPlatform>) -> (bool, bool) {
    let Some(screen) = session.gameplay_screen() else {
        return (false, false);
    };
    let in_world = !session.attract && session.world().is_some();
    let in_play = in_world
        && !screen.serves_in_world_menu()
        && session.linked_screen().ok() == Some(PortScreen::Gameplay);
    (in_world, in_play)
}

/// The layout and controls the RetroTouch overlay shows, as last seen by the
/// frame loop. The codes are the `CONTEXT_*` constants in `GameActivity`.
#[cfg(target_os = "android")]
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ControlsContext {
    Gameplay = 0,
    Menu = 1,
    Map = 2,
    ShownMenu = 3,
    Intro = 4,
    Ending = 5,
    Credits = 6,
    Results = 7,
}

/// The overlay's context for this frame. Gameplay wins while play is on
/// screen, with the intro, the Alien Brain's ending and a shown menu taking
/// precedence over it; outside play the final credits, then the results page,
/// then the map, then the menus.
#[cfg(target_os = "android")]
pub(crate) fn controls_context(session: &PortSession<SdlPlatform>) -> ControlsContext {
    if play_state(session).1 {
        if intro_state(session) {
            ControlsContext::Intro
        } else if ending_state(session) {
            ControlsContext::Ending
        } else if shown_menu_state(session) {
            ControlsContext::ShownMenu
        } else {
            ControlsContext::Gameplay
        }
    } else if credits_state(session) {
        ControlsContext::Credits
    } else if results_state(session) {
        ControlsContext::Results
    } else if map_state(session) {
        ControlsContext::Map
    } else {
        ControlsContext::Menu
    }
}

/// Whether the full map screen is the linked screen.
#[cfg(target_os = "android")]
fn map_state(session: &PortSession<SdlPlatform>) -> bool {
    session.linked_screen().ok() == Some(PortScreen::Map)
}

/// Whether the in-engine intro cutscene (selector 88's retained script) is on
/// screen during play.
#[cfg(target_os = "android")]
fn intro_state(session: &PortSession<SdlPlatform>) -> bool {
    play_state(session).1
        && session
            .world()
            .is_some_and(|world| world.intro_runtime.is_some())
}

/// Whether a shown menu (the Shipboard CPU, one of its submenus, or the
/// docked factory shop) is open during play. Plain tutorial and hint boxes are
/// not menus and keep the gameplay layout.
#[cfg(target_os = "android")]
fn shown_menu_state(session: &PortSession<SdlPlatform>) -> bool {
    if !play_state(session).1 {
        return false;
    }
    let Some(world) = session.world() else {
        return false;
    };
    let Some(player) = world.arena.first_player() else {
        return false;
    };
    world
        .arena
        .player_shown_menu(player)
        .is_some_and(|menu| menu.stack.current().is_some())
}

/// Whether the Alien Brain's ending sequence is playing during play: its
/// director has left state 1, which waits for the player's vehicle to lock on
/// to the brain, and is taking the player through states 2 to 6.
#[cfg(target_os = "android")]
fn ending_state(session: &PortSession<SdlPlatform>) -> bool {
    if !play_state(session).1 {
        return false;
    }
    let Some(world) = session.world() else {
        return false;
    };
    world.arena.actor_list().iter().any(|&actor| {
        world
            .arena
            .ending_director(actor)
            .is_ok_and(|director| director.state_160 >= 2)
    })
}

/// Whether the phase-8 screen is rolling the final world's credits.
#[cfg(target_os = "android")]
fn credits_state(session: &PortSession<SdlPlatform>) -> bool {
    session.linked_screen().ok() == Some(PortScreen::IntroResults)
        && session
            .intro_results_screen()
            .is_some_and(|screen| screen.credits().is_some())
}

/// Whether an ordinary results page is on screen: the phase-8 screen before
/// the final world's credits, without a profile menu shown over it. The page
/// offers Save (S) and Continue (Escape/Back); the profile menu shown over it
/// keeps the navigation layout.
#[cfg(target_os = "android")]
fn results_state(session: &PortSession<SdlPlatform>) -> bool {
    session.linked_screen().ok() == Some(PortScreen::IntroResults)
        && session
            .intro_results_screen()
            .is_some_and(|screen| screen.credits().is_none() && !screen.menu_shown())
}

/// The overlay's state: open or closed, the start hint and the labels.
#[derive(Default)]
pub struct ControlsOverlay {
    open: bool,
    /// A world began and the start hint waits for play to show.
    hint_armed: bool,
    /// When the start hint began, on the frame clock.
    hint_from: Option<u64>,
    in_world: bool,
    /// The toggle key's press was taken, so its repeats and release are too.
    key_taken: bool,
    labels: Option<(u8, BTreeMap<u16, Vec<u8>>)>,
    failed: bool,
}

impl ControlsOverlay {
    /// The frame's input, after the session recording kept it: this frame's
    /// notifications begin at `from`, and those before `real_end` are the
    /// player's own presses (not a replay's, a script's or a probe's). A
    /// world beginning arms the start hint when `show_hint` (the launcher's
    /// Show controller hint), and the toggle key, pressed during play, opens
    /// or closes the overlay and dismisses the hint. The key's press, repeats
    /// and release are taken out of the input then; anywhere else it passes
    /// on unchanged. While a binding holds the key (`key_free` false) it
    /// always passes on, and neither the overlay nor the hint shows. True
    /// when the player's own press opened the overlay.
    pub fn take_input(
        &mut self,
        notifications: &mut Vec<InputNotification>,
        (from, mut real_end): (usize, usize),
        (in_world, in_play): (bool, bool),
        (show_hint, key_free): (bool, bool),
        now_micros: u64,
    ) -> bool {
        if in_world && !self.in_world {
            self.hint_armed = show_hint;
        }
        if !in_world || !key_free {
            self.open = false;
            self.hint_armed = false;
            self.hint_from = None;
        }
        self.in_world = in_world;
        if in_play && self.hint_armed {
            self.hint_armed = false;
            self.hint_from = Some(now_micros);
        }
        let mut opened_by_player = false;
        let mut index = from;
        while index < notifications.len() {
            let taken = match notifications[index] {
                InputNotification::Key { scancode, pressed } if scancode == TOGGLE_KEY => {
                    if pressed && !self.key_taken && in_play && key_free {
                        self.open = !self.open;
                        opened_by_player |= self.open && index < real_end;
                        self.hint_from = None;
                        self.failed = false;
                        self.key_taken = true;
                        true
                    } else {
                        let taken = self.key_taken;
                        self.key_taken &= pressed;
                        taken
                    }
                }
                _ => false,
            };
            if taken {
                notifications.remove(index);
                if index < real_end {
                    real_end -= 1;
                }
            } else {
                index += 1;
            }
        }
        opened_by_player
    }

    /// The hint's seconds left (5 to 1), or None once they ran out.
    fn hint_left(&self, now_micros: u64) -> Option<u64> {
        let elapsed = now_micros.saturating_sub(self.hint_from?) / 1_000_000;
        (elapsed < HINT_SECONDS).then(|| HINT_SECONDS - elapsed)
    }

    /// Draw the overlay or the start hint into the outgoing frame during
    /// play. A draw that fails is logged once by the caller and not tried
    /// again until the overlay is toggled.
    pub(crate) fn draw_current<'f, 'r>(
        &mut self,
        scene: &mut SoftwareScene<'f, 'r>,
        resources: RenderResources<'r>,
        dimensions: [u32; 2],
        session: &PortSession<SdlPlatform>,
        now_micros: u64,
    ) -> Result<(), String> {
        if self.failed || !play_state(session).1 {
            return Ok(());
        }
        let settings = &session.platform().frontend.settings;
        let language = settings.residency_language();
        let bottom = resources
            .handler10_dimensions(0)
            .map(|[_, radar]| panel_bottom(dimensions[1] as i32, radar as i32))
            .map_err(|error| error.to_string());
        let key = TOGGLE_KEY.name().as_bytes().to_vec();
        let result = if self.open {
            self.lines(session, language).and_then(|lines| {
                if lines.is_empty() {
                    return Ok(());
                }
                let rows: Vec<Row> =
                    std::iter::once(Row::Text(PortText::Controls.text(language).to_vec()))
                        .chain(
                            lines
                                .into_iter()
                                .map(|(name, keys)| Row::Control(name, keys)),
                        )
                        .chain([Row::Control(
                            PortText::HideList.text(language).to_vec(),
                            key,
                        )])
                        .collect();
                draw_panel(scene, resources, dimensions, bottom?, &rows)
            })
        } else if let Some(left) = self.hint_left(now_micros) {
            let mut closing = PortText::ClosingIn.text(language).to_vec();
            closing.extend_from_slice(left.to_string().as_bytes());
            let rows = [
                Row::KeyFirst(key, PortText::ForControls.text(language).to_vec()),
                Row::Text(closing),
            ];
            bottom.and_then(|bottom| draw_panel(scene, resources, dimensions, bottom, &rows))
        } else {
            Ok(())
        };
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    /// The overlay's lines: each row that applies and is bound, the weapon
    /// and form rows as one line each ([`lines_for`]), its label and binding.
    fn lines(
        &mut self,
        session: &PortSession<SdlPlatform>,
        language: u8,
    ) -> Result<Vec<(Vec<u8>, Vec<u8>)>, String> {
        let platform = session.platform();
        if self.labels.as_ref().map(|(loaded, _)| *loaded) != Some(language) {
            self.labels = Some((language, key_labels(&platform.data_root, language)?));
        }
        let labels = &self.labels.as_ref().expect("labels loaded").1;
        let world = session.world().ok_or("no world")?;
        let network = &session.factory_process;
        let Some(situation) = Situation::read(
            &world.arena,
            world.mission.current_world_a0,
            world.world_flags,
            (network.network_flag != 0).then(|| network.settings[0x10 / 4]),
        ) else {
            return Ok(Vec::new());
        };
        let settings = &platform.frontend.settings;
        let device = match platform.keyboard.as_ref() {
            Some(input) if input.last_input_is_pad() => match input.pad_native_type() {
                Some(native_type) => Device::Pad {
                    native_type,
                    family: platform.pad_family,
                },
                None => Device::Keyboard,
            },
            _ => Device::Keyboard,
        };
        let assets = session.assets();
        let mut screen = assets.gameplay_input_tables().clone();
        let mut sub = assets.gameplay_sub_input_tables().clone();
        let executable = FrontendExecutable::parse(assets.executable_bytes())
            .map_err(|error| error.to_string())?;
        settings
            .key_bindings()
            .apply_to_gameplay_tables(&mut screen, &mut sub, executable)
            .map_err(|error| error.to_string())?;
        let tables = settings.key_binding_tables();
        let texts = binding_texts(tables, &screen, &sub, device, settings.words()[0x8 / 4]);
        Ok(lines_for(&situation.rows(), &texts)
            .into_iter()
            .filter_map(|(line, binding)| {
                let label = match line {
                    Line::Row(row) => labels
                        .get(&(tables.rows[row].label_resource as u16))?
                        .clone(),
                    Line::Guns => PortText::Guns.text(language).to_vec(),
                    Line::Modes => PortText::Modes.text(language).to_vec(),
                };
                Some((label, binding))
            })
            .collect())
    }
}

/// The lowest row the panel may reach in a frame `height` tall: a margin
/// above the HUD's right-hand gauges, the turbo gauge (centred at 188/256 of
/// the height, 3/100 of it across) and the radar's frame (centred at 85/100,
/// reaching up nine eighths of the H10 radar sprite's height), as
/// [`crate::vehicle_hud`] places them.
fn panel_bottom(height: i32, radar_height: i32) -> i32 {
    let turbo = height * 188 / 256 - height * 3 / 100;
    let radar = height * 85 / 100 - radar_height * 9 / 8;
    turbo.min(radar) - MARGIN_PIXELS
}

/// One row of a panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// Words in the names' colour: the title, the hint's countdown.
    Text(Vec<u8>),
    /// A control's name, and its keys in the column after the names.
    Control(Vec<u8>, Vec<u8>),
    /// A key, then words in the names' colour: the hint's first line.
    KeyFirst(Vec<u8>, Vec<u8>),
}

impl Row {
    /// The row's two pieces of text, as measured and drawn.
    fn parts(&self) -> [&[u8]; 2] {
        match self {
            Row::Text(text) => [text, b""],
            Row::Control(first, second) | Row::KeyFirst(first, second) => [first, second],
        }
    }
}

/// Where a panel's rows go.
#[derive(Clone, Debug, PartialEq)]
struct Layout {
    /// The text's size against font 0's own.
    scale: f32,
    /// The rows a column holds; further rows start the next column.
    per_column: usize,
    /// The panel's left, top, right and bottom.
    panel: [i32; 4],
    /// Each column's left edge, and its keys' offset from it.
    columns: Vec<[i32; 2]>,
    /// A row's height and the panel's padding at this scale.
    row: i32,
    padding: i32,
}

/// The panel for `rows` measured `widths` (each row's two parts in font 0)
/// in a frame `width` wide that may reach down to `bottom`: one column at
/// the largest of [`SCALES`] it fits, else the rows split evenly over the
/// fewest columns that fit at some size, at the largest such size. None when
/// nothing fits even at the smallest.
fn layout(rows: &[Row], widths: &[[i32; 2]], width: i32, bottom: i32) -> Option<Layout> {
    let at = |per_column| {
        SCALES
            .iter()
            .find_map(|&scale| layout_at(rows, widths, width, bottom, scale, per_column))
    };
    (1..=rows.len()).find_map(|columns| {
        let even = rows.len().div_ceil(columns);
        // Long button names can make the even split too wide; the most even
        // split that fits then still beats showing nothing.
        at(even).or_else(|| (even + 1..rows.len()).find_map(at))
    })
}

fn layout_at(
    rows: &[Row],
    widths: &[[i32; 2]],
    width: i32,
    bottom: i32,
    scale: f32,
    per_column: usize,
) -> Option<Layout> {
    let size = |pixels: i32| (pixels as f32 * scale).round() as i32;
    let (row, padding, gap) = (
        size(ROW_PIXELS),
        size(PANEL_PADDING_PIXELS),
        size(GAP_PIXELS),
    );
    let measured: Vec<(&Row, &[i32; 2])> = rows.iter().zip(widths).collect();
    let mut columns = Vec::new();
    let mut x = 0;
    for chunk in measured.chunks(per_column) {
        let names = chunk
            .iter()
            .filter(|(row, _)| matches!(row, Row::Control(..)))
            .map(|(_, [name, _])| size(*name))
            .max()
            .unwrap_or(0);
        let column_width = chunk
            .iter()
            .map(|(row, [first, second])| match row {
                Row::Control(..) => names + gap + size(*second),
                _ => size(*first) + size(*second),
            })
            .max()
            .unwrap_or(0);
        columns.push([x, names + gap]);
        x += column_width + gap;
    }
    let right = width - MARGIN_PIXELS;
    let left = right - (x - gap) - 2 * padding;
    let lines = rows.len().min(per_column) as i32;
    let panel = [
        left,
        PANEL_TOP_PIXELS,
        right,
        PANEL_TOP_PIXELS + 2 * padding + lines * row,
    ];
    (left >= MARGIN_PIXELS && panel[3] <= bottom).then(|| Layout {
        scale,
        per_column,
        panel,
        columns: columns
            .into_iter()
            .map(|[x, keys]| [left + padding + x, keys])
            .collect(),
        row,
        padding,
    })
}

/// `rows` on a see-through dark panel at the right of the frame, below the
/// pad notice's row and above `bottom`: names in yellow and keys in green,
/// laid out by [`layout`]. A list the frame cannot hold even then is not
/// drawn.
fn draw_panel<'f, 'r>(
    scene: &mut SoftwareScene<'f, 'r>,
    resources: RenderResources<'r>,
    dimensions: [u32; 2],
    bottom: i32,
    rows: &[Row],
) -> Result<(), String> {
    if rows.is_empty() {
        return Ok(());
    }
    let widths = rows
        .iter()
        .map(|row| {
            let [first, second] = row.parts();
            Ok([
                text_width(resources, first)?,
                text_width(resources, second)?,
            ])
        })
        .collect::<Result<Vec<_>, String>>()?;
    let Some(layout) = layout(rows, &widths, dimensions[0] as i32, bottom) else {
        return Err(format!(
            "its {} rows do not fit a {}x{} frame beside the HUD, even at {}% size",
            rows.len(),
            dimensions[0],
            dimensions[1],
            (SCALES[SCALES.len() - 1] * 100.0).round()
        ));
    };
    draw_layout(scene, resources, rows, &widths, &layout)
}

/// `rows`, measured `widths`, where `layout` puts them.
fn draw_layout<'f, 'r>(
    scene: &mut SoftwareScene<'f, 'r>,
    resources: RenderResources<'r>,
    rows: &[Row],
    widths: &[[i32; 2]],
    layout: &Layout,
) -> Result<(), String> {
    let [left, top, right, bottom] = layout.panel.map(|value| value as i16);
    scene
        .draw_sprite_direct(DirectSpriteQuad {
            sprite_slot: PANEL_SPRITE,
            corners: [[left, top], [right, top], [right, bottom], [left, bottom]],
            vertex_depths: [0x40; 4],
            descriptor_word: 0,
            mode: DirectSpriteMode::Textured,
        })
        .map_err(|error| error.to_string())?;
    let size = |pixels: i32| (pixels as f32 * layout.scale).round() as i32;
    for (index, (row, [first_width, _])) in rows.iter().zip(widths).enumerate() {
        let [x, keys] = layout.columns[index / layout.per_column];
        let baseline = layout.panel[1]
            + layout.padding
            + (index % layout.per_column) as i32 * layout.row
            + size(BASELINE_PIXELS);
        let mut line = |text: &[u8], x: i32, style: i32| {
            draw_line(scene, resources, text, [x, baseline], style, layout.scale)
        };
        match row {
            Row::Text(text) => line(text, x, NAME_STYLE)?,
            Row::Control(name, key) => {
                line(name, x, NAME_STYLE)?;
                line(key, x + keys, KEY_STYLE)?;
            }
            Row::KeyFirst(key, words) => {
                line(key, x, KEY_STYLE)?;
                line(words, x + size(*first_width), NAME_STYLE)?;
            }
        }
    }
    Ok(())
}
#[cfg(test)]
#[path = "controls_overlay_tests.rs"]
mod tests;
