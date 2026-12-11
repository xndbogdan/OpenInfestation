use super::*;
use crate::menu_text::MenuTextResources;

/// A buggy on world 1 offline with the buggy, the truck and the machine gun
/// owned, as a new game starts.
fn new_game() -> Situation {
    Situation {
        mode: 1,
        modes_owned: [true, true, false, false, false],
        weapons_owned: [true, false, false, false, false, false, true],
        world: 1,
        ..Situation::default()
    }
}

#[test]
fn a_new_games_buggy_lists_its_own_controls() {
    assert_eq!(
        new_game().rows(),
        [
            0, 1, 2, 3, 4, 5, 6, 7, 17, 18, 27, 33, 8, 19, 20, // no Lights yet
            9, 22, 23, // Next Mode, and the buggy's and the truck's keys
            11, 12, 13, 16, // the cargo keys and the buggy's scanner
            10, 14, 15, 43,
        ]
    );
}

#[test]
fn the_list_follows_the_form() {
    let mut situation = new_game();
    situation.modes_owned = [true; 5];
    situation.mode = 4;
    let rows = situation.rows();
    // Every owned form's key; no scanner off the ground.
    for row in [9, 22, 23, 24, 25, 26] {
        assert!(rows.contains(&row), "row {row}");
    }
    assert!(!rows.contains(&16));
    situation.mode = 2;
    assert!(situation.rows().contains(&16));
}

#[test]
fn refused_forms_are_not_listed_until_upgrade_29h() {
    let mut situation = new_game();
    situation.modes_owned = [true; 5];
    situation.world = 0x13;
    let rows = situation.rows();
    assert!(rows.contains(&23));
    for row in [24, 25, 26] {
        assert!(!rows.contains(&row), "row {row}");
    }
    situation.world = 1;
    situation.world_flags = 0x400;
    let rows = situation.rows();
    assert!(rows.contains(&24) && !rows.contains(&25) && !rows.contains(&26));
    situation.warp_owned = true;
    let rows = situation.rows();
    assert!(rows.contains(&25) && rows.contains(&26));
    // With one form owned, neither Next Mode nor the form keys do anything.
    let only = Situation {
        modes_owned: [true, false, false, false, false],
        ..new_game()
    };
    assert!(!only.rows().contains(&9) && !only.rows().contains(&22));
}

#[test]
fn owned_upgrades_add_their_keys() {
    let mut situation = new_game();
    situation.lights_owned = true;
    situation.weapons_owned = [true; 7];
    let rows = situation.rows();
    assert!(rows.contains(&21));
    for row in 27..=33 {
        assert!(rows.contains(&row), "row {row}");
    }
    // Fast Turn never.
    assert!(!rows.contains(&34));
}

#[test]
fn a_shown_message_adds_the_cpu_keys_and_world_16h_has_no_map() {
    let mut situation = new_game();
    situation.message_shown = true;
    situation.world = 0x16;
    let rows = situation.rows();
    for row in 35..=39 {
        assert!(rows.contains(&row), "row {row}");
    }
    assert!(!rows.contains(&14));
}

#[test]
fn a_network_game_lists_its_keys_and_drops_the_offline_ones() {
    let mut situation = new_game();
    situation.network_mode = Some(2);
    let rows = situation.rows();
    for row in [40, 41, 42] {
        assert!(rows.contains(&row), "row {row}");
    }
    // Tab, the map and (outside settings mode 1) the forms do nothing online.
    for row in [10, 14, 9, 22, 23] {
        assert!(!rows.contains(&row), "row {row}");
    }
    situation.network_mode = Some(1);
    assert!(situation.rows().contains(&23));
    assert!(!new_game().rows().contains(&40));
}

#[test]
fn the_weapon_and_form_keys_share_a_line_each() {
    let (tables, screen, sub) = retail_tables();
    let keys = binding_texts(&tables, &screen, &sub, Device::Keyboard, 1);
    let lines = lines_for(&new_game().rows(), &keys);
    assert!(lines.contains(&(Line::Guns, b"F1, F7".to_vec())));
    assert!(lines.contains(&(Line::Modes, b"1-2".to_vec())));
    // Where the first weapon and form rows stood.
    let at = |line| lines.iter().position(|(listed, _)| *listed == line);
    assert_eq!(at(Line::Guns), Some(at(Line::Row(18)).unwrap() + 1));
    assert_eq!(at(Line::Modes), Some(at(Line::Row(9)).unwrap() + 1));
    let everything = Situation {
        modes_owned: [true; 5],
        weapons_owned: [true; 7],
        lights_owned: true,
        ..new_game()
    };
    let lines = lines_for(&everything.rows(), &keys);
    assert!(lines.contains(&(Line::Guns, b"F1-F7".to_vec())));
    assert!(lines.contains(&(Line::Modes, b"1-5".to_vec())));
    assert_eq!(lines.len(), 25);
    // A pad binds neither, so neither line shows.
    let pad = Device::Pad {
        native_type: 8,
        family: PadFamily::Xbox,
    };
    let buttons = binding_texts(&tables, &screen, &sub, pad, 1);
    let lines = lines_for(&everything.rows(), &buttons);
    assert!(!lines
        .iter()
        .any(|(line, _)| matches!(line, Line::Guns | Line::Modes)));
}

#[test]
fn bindings_that_are_no_clean_run_are_listed_as_they_are() {
    assert_eq!(
        compact(&[b"F1", b"F2", b"Q", b"F4", b"F5", b"F6"]),
        b"F1-F2, Q, F4-F6"
    );
    assert_eq!(compact(&[b"1", b"3", b"4"]), b"1, 3-4");
    // A row with two keys, and keys pressed together, stay whole.
    assert_eq!(compact(&[b"F1, Q", b"F2"]), b"F1/Q, F2");
    assert_eq!(compact(&[b"L Ctrl+1", b"2"]), b"L Ctrl+1, 2");
    assert_eq!(compact(&[b"Keypad 1", b"Keypad 2"]), b"Keypad 1-Keypad 2");
}

fn key(scancode: Scancode, pressed: bool) -> InputNotification {
    InputNotification::Key { scancode, pressed }
}

const PLAYING: (bool, bool) = (true, true);
const HINT_ON: (bool, bool) = (true, true);
const HINT_OFF: (bool, bool) = (false, true);

/// One frame whose keys from `from` on are all a script's.
fn scripted(
    overlay: &mut ControlsOverlay,
    input: &mut Vec<InputNotification>,
    from: usize,
    state: (bool, bool),
    hint: (bool, bool),
    now: u64,
) -> bool {
    overlay.take_input(input, (from, from), state, hint, now)
}

#[test]
fn the_start_hint_counts_down_five_seconds_of_play() {
    let mut overlay = ControlsOverlay::default();
    let mut input = Vec::new();
    scripted(&mut overlay, &mut input, 0, (false, false), HINT_ON, 0);
    // The world begins under a menu: the hint waits for play.
    scripted(
        &mut overlay,
        &mut input,
        0,
        (true, false),
        HINT_ON,
        1_000_000,
    );
    assert_eq!(overlay.hint_left(1_000_000), None);
    scripted(&mut overlay, &mut input, 0, PLAYING, HINT_ON, 2_000_000);
    assert_eq!(overlay.hint_left(2_000_000), Some(5));
    assert_eq!(overlay.hint_left(2_999_999), Some(5));
    assert_eq!(overlay.hint_left(3_000_000), Some(4));
    assert_eq!(overlay.hint_left(6_999_999), Some(1));
    assert_eq!(overlay.hint_left(7_000_000), None);
    // Play going on does not start it again.
    scripted(&mut overlay, &mut input, 0, PLAYING, HINT_ON, 8_000_000);
    assert_eq!(overlay.hint_left(8_000_000), None);
}

#[test]
fn the_option_off_shows_no_hint_but_the_key_still_opens_the_overlay() {
    let mut overlay = ControlsOverlay::default();
    let mut input = vec![key(TOGGLE_KEY, true)];
    scripted(&mut overlay, &mut input, 0, PLAYING, HINT_OFF, 0);
    assert_eq!(overlay.hint_left(0), None);
    assert!(overlay.open);
    assert!(input.is_empty());
}

#[test]
fn the_key_toggles_dismisses_the_hint_and_never_reaches_the_game() {
    let mut overlay = ControlsOverlay::default();
    let mut input = Vec::new();
    scripted(&mut overlay, &mut input, 0, PLAYING, HINT_ON, 0);
    assert_eq!(overlay.hint_left(0), Some(5));
    // A key already in the frame before `from` is not this frame's.
    let mut input = vec![
        key(Scancode::Z, true),
        key(Scancode::Space, true),
        key(TOGGLE_KEY, true),
        key(TOGGLE_KEY, true), // a repeat
        key(Scancode::Space, false),
    ];
    scripted(&mut overlay, &mut input, 1, PLAYING, HINT_ON, 100);
    assert!(overlay.open);
    assert_eq!(overlay.hint_left(100), None);
    assert_eq!(
        input,
        [
            key(Scancode::Z, true),
            key(Scancode::Space, true),
            key(Scancode::Space, false)
        ]
    );
    let mut input = vec![key(TOGGLE_KEY, false)];
    scripted(&mut overlay, &mut input, 0, PLAYING, HINT_ON, 200);
    assert!(input.is_empty());
    let mut input = vec![key(TOGGLE_KEY, true), key(TOGGLE_KEY, false)];
    scripted(&mut overlay, &mut input, 0, PLAYING, HINT_ON, 300);
    assert!(!overlay.open);
    assert!(input.is_empty());
}

#[test]
fn only_the_players_own_press_that_opens_the_list_reports_it() {
    let mut overlay = ControlsOverlay::default();
    // A script's or a replay's press (past the player's keys) opens it
    // without reporting, so nothing is saved.
    let mut input = vec![key(Scancode::Z, true), key(TOGGLE_KEY, true)];
    assert!(!overlay.take_input(&mut input, (0, 1), PLAYING, HINT_ON, 0));
    assert!(overlay.open);
    // Closing with the player's press reports nothing either.
    let mut input = vec![key(TOGGLE_KEY, false), key(TOGGLE_KEY, true)];
    assert!(!overlay.take_input(&mut input, (0, 2), PLAYING, HINT_ON, 10));
    assert!(!overlay.open);
    // The player's press opening it does, also after a taken key before it.
    let mut input = vec![
        key(TOGGLE_KEY, false),
        key(Scancode::Space, true),
        key(TOGGLE_KEY, true),
    ];
    assert!(overlay.take_input(&mut input, (0, 3), PLAYING, HINT_ON, 20));
    assert!(overlay.open);
    assert_eq!(input, [key(Scancode::Space, true)]);
}

#[test]
fn a_key_bound_to_an_action_goes_to_the_game_and_shows_no_hint() {
    let mut overlay = ControlsOverlay::default();
    let bound = (true, false);
    let mut input = Vec::new();
    scripted(&mut overlay, &mut input, 0, PLAYING, bound, 0);
    assert_eq!(overlay.hint_left(0), None);
    let mut input = vec![key(TOGGLE_KEY, true), key(TOGGLE_KEY, false)];
    assert!(!overlay.take_input(&mut input, (0, 2), PLAYING, bound, 10));
    assert!(!overlay.open);
    assert_eq!(input.len(), 2);
    // Retail's play leaves the key unbound; a binding to it holds it.
    let (tables, screen, sub) = retail_tables();
    let mut bindings = crate::key_bindings::KeyBindings::initial(&tables);
    assert!(key_free(&bindings));
    let code = crate::platform_input::native_keyboard_code(TOGGLE_KEY).unwrap();
    for table in screen.digital[0].iter().chain(&sub.digital[0]) {
        for record in &table.records {
            assert!(!record.required[0].contains(&code), "{record:?}");
        }
    }
    bindings.set_codes(5, [code, 0, 0, 0]).unwrap();
    assert!(!key_free(&bindings));
}

#[test]
fn outside_play_the_key_passes_on_and_leaving_the_world_closes_the_overlay() {
    let mut overlay = ControlsOverlay::default();
    let mut input = vec![key(TOGGLE_KEY, true)];
    scripted(&mut overlay, &mut input, 0, PLAYING, HINT_ON, 0);
    assert!(overlay.open);
    // Its release in the in-world menu is still the taken press's.
    let mut input = vec![key(TOGGLE_KEY, false)];
    scripted(&mut overlay, &mut input, 0, (true, false), HINT_ON, 10);
    assert!(input.is_empty());
    // A press in the menu belongs to the menu.
    let mut input = vec![key(TOGGLE_KEY, true), key(TOGGLE_KEY, false)];
    scripted(&mut overlay, &mut input, 0, (true, false), HINT_ON, 20);
    assert_eq!(input.len(), 2);
    assert!(overlay.open);
    scripted(
        &mut overlay,
        &mut Vec::new(),
        0,
        (false, false),
        HINT_ON,
        30,
    );
    assert!(!overlay.open);
}

fn retail_tables() -> (KeyBindingTables, ScreenInputTables, ScreenInputTables) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail");
    let assets =
        crate::frontend_assets::FrontendAssets::open(&root).expect("retail Infest.exe is required");
    let executable = FrontendExecutable::parse(assets.executable_bytes()).unwrap();
    let tables = KeyBindingTables::from_executable(executable, assets.key_names()).unwrap();
    let mut screen = assets.gameplay_input_tables().clone();
    let mut sub = assets.gameplay_sub_input_tables().clone();
    crate::key_bindings::KeyBindings::initial(&tables)
        .apply_to_gameplay_tables(&mut screen, &mut sub, executable)
        .unwrap();
    (tables, screen, sub)
}

#[test]
fn bindings_read_the_live_tables_for_each_device() {
    let (tables, screen, sub) = retail_tables();
    let analogue = 1;
    let keys = binding_texts(&tables, &screen, &sub, Device::Keyboard, analogue);
    assert_eq!(keys[0], b"Up");
    assert_eq!(keys[4], b"Space");
    assert_eq!(keys[27], b"F1");
    // Pause is P and the menu key Esc, the gameplay screen's own rows.
    assert_eq!(keys[15], b"P, Esc");
    assert_eq!(keys[34], b"L Ctrl");
    let joystick = Device::Pad {
        native_type: 2,
        family: PadFamily::Xbox,
    };
    let pad = binding_texts(&tables, &screen, &sub, joystick, analogue);
    assert_eq!(pad[5], b"Joystick 1");
    assert_eq!(pad[0], b"Joystick Y axis");
    assert_eq!(pad[4], b"Joystick 3, Joystick Z axis");
    assert_eq!(pad[7], b"Joystick 5, Joystick 15");
    // Rotate Cargo's other way is the pad's CargoRotR.
    assert_eq!(pad[ROTATE_CARGO_ROW], b"Joystick 10, Joystick 14");
    assert!(pad[27].is_empty());
    let remastered = Device::Pad {
        native_type: 8,
        family: PadFamily::Xbox,
    };
    let pad = binding_texts(&tables, &screen, &sub, remastered, analogue);
    assert_eq!(pad[4], b"A, RT/LT");
    assert_eq!(pad[2], b"Left stick");
    assert_eq!(pad[9], b"B");
    assert_eq!(pad[15], b"Start");
    assert_eq!(pad[43], b"View");
    let console = Device::Pad {
        native_type: 9,
        family: PadFamily::PlayStation,
    };
    let pad = binding_texts(&tables, &screen, &sub, console, analogue);
    assert_eq!(pad[21], b"Square+R1");
    assert_eq!(pad[5], b"Square, L3");
    assert_eq!(pad[39], b"Cross, L3, R3");
    assert_eq!(pad[4], b"Cross, Right stick");
    // Digital steers with the stick but leaves the throttle axis; Disabled
    // reads no stick.
    let pad = binding_texts(&tables, &screen, &sub, console, 2);
    assert_eq!(pad[2], b"D-pad left, Left stick");
    assert_eq!(pad[4], b"Cross");
    let pad = binding_texts(&tables, &screen, &sub, console, 0);
    assert_eq!(pad[2], b"D-pad left");
}

#[test]
fn a_rebound_key_changes_its_row() {
    let (tables, mut screen, mut sub) = retail_tables();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail");
    let assets = crate::frontend_assets::FrontendAssets::open(&root).unwrap();
    let executable = FrontendExecutable::parse(assets.executable_bytes()).unwrap();
    let mut bindings = crate::key_bindings::KeyBindings::initial(&tables);
    // Fire (action 5) on Q, code 16.
    bindings.set_codes(5, [16, 0, 0, 0]).unwrap();
    bindings
        .apply_to_gameplay_tables(&mut screen, &mut sub, executable)
        .unwrap();
    let keys = binding_texts(&tables, &screen, &sub, Device::Keyboard, 1);
    assert_eq!(keys[5], b"Q");
}

/// A booted residency's render resources in `language`.
fn booted(language: u8) -> crate::ResidentRuntime {
    use crate::{Installation, ResidencyRequest, ResidentRuntime, ResourceSelection};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail");
    let mut resident = ResidentRuntime::new(Installation::open(&root).unwrap()).unwrap();
    resident
        .apply(ResidencyRequest::Select {
            selection: ResourceSelection {
                difficulty: 4,
                language,
            },
        })
        .unwrap();
    resident.apply(ResidencyRequest::Boot).unwrap();
    resident
}

const DEVICES: [Device; 5] = [
    Device::Keyboard,
    Device::Pad {
        native_type: 2,
        family: PadFamily::Xbox,
    },
    Device::Pad {
        native_type: 8,
        family: PadFamily::Xbox,
    },
    Device::Pad {
        native_type: 8,
        family: PadFamily::PlayStation,
    },
    Device::Pad {
        native_type: 9,
        family: PadFamily::PlayStation,
    },
];

#[test]
fn font_0_draws_every_line_in_every_language() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail");
    let (tables, screen, sub) = retail_tables();
    for language in 0..6u8 {
        let resident = booted(language);
        let resources = RenderResources::new(&resident);
        let font = resources.font(0).unwrap();
        let missing = |text: &[u8]| -> Vec<u8> {
            text.iter()
                .copied()
                .filter(|&byte| {
                    byte != b' '
                        && (i32::from(byte) > font.maximum_byte
                            || font
                                .sprite_words
                                .get(usize::from(byte))
                                .is_none_or(|&word| word == 0))
                })
                .collect()
        };
        for text in [
            PortText::ForControls,
            PortText::ClosingIn,
            PortText::Guns,
            PortText::Modes,
        ] {
            let text = text.text(language);
            assert_eq!(missing(text), b"", "{language} {text:?}");
        }
        for (_, label) in key_labels(&root, language).unwrap() {
            assert_eq!(missing(&label), b"", "{language} {label:?}");
        }
        for device in DEVICES {
            for text in binding_texts(&tables, &screen, &sub, device, 1) {
                assert_eq!(missing(&text), b"", "{language} {text:?}");
            }
        }
    }
}

/// A play residency (play's shared leaf holds the panel's sprite and the
/// HUD's radar) in `language`.
fn playing(language: u8) -> crate::ResidentRuntime {
    let mut resident = booted(language);
    resident
        .apply(crate::ResidencyRequest::Activate { level: 48 })
        .unwrap();
    resident
}

/// `draw` on a `size` software frame filled with `background`, and the
/// frame's pixels after it.
fn drawn(
    resident: &crate::ResidentRuntime,
    size: [u32; 2],
    background: [u8; 4],
    draw: impl for<'f, 'r> FnOnce(&mut SoftwareScene<'f, 'r>, RenderResources<'r>),
) -> crate::software_frame::SoftwareFrame {
    use crate::{
        frontend_display::frontend_startup, model_primitives::PrimitiveTables,
        presentation::NativeFrame, software_frame::SoftwareFrame,
        software_scene::SoftwareSceneRequest,
    };
    let resources = RenderResources::new(resident);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail");
    let assets = crate::frontend_assets::FrontendAssets::open(&root).unwrap();
    let executable = FrontendExecutable::parse(assets.executable_bytes()).unwrap();
    let primitives = PrimitiveTables::from_executable(executable).unwrap();
    let startup = frontend_startup(resident, NativeFrame::original(size)).unwrap();
    let mut pixels = SoftwareFrame::new(size[0], size[1], background);
    let mut scene = SoftwareScene::new(SoftwareSceneRequest {
        model_process: crate::model_process::ModelProcessOwners::supplied_scene_fixture(
            crate::model_scratch::ProcessModelScratch::isolated_unknown_fixture(),
            startup.scene.environment,
        ),
        resources,
        tables: &primitives,
        frame: &mut pixels,
        config: startup.scene,
    })
    .unwrap();
    scene.begin_frame().unwrap();
    draw(&mut scene, resources);
    drop(scene);
    pixels
}

#[test]
fn the_hint_panel_dims_what_is_behind_it_at_the_right_edge() {
    let resident = playing(0);
    let untouched = [31, 43, 61, 255];
    let hint = [
        Row::KeyFirst(b"H".to_vec(), b" for controls".to_vec()),
        Row::Text(b"closing in 5".to_vec()),
    ];
    let frame = drawn(&resident, [1024, 768], untouched, |scene, resources| {
        draw_panel(scene, resources, [1024, 768], 700, &hint).unwrap()
    });
    let pixel = |x: i32, y: i32| frame.pixel_rgba(x as u32, y as u32).unwrap();
    let right = 1024 - MARGIN_PIXELS;
    let bottom = PANEL_TOP_PIXELS + 2 * PANEL_PADDING_PIXELS + 2 * ROW_PIXELS;
    // The panel keeps part of what is behind it: darker, not black.
    let inside = pixel(right - 2, PANEL_TOP_PIXELS + 2);
    for channel in 0..3 {
        let kept = inside[channel] as i32 * 100 / untouched[channel] as i32;
        assert!((30..=50).contains(&kept), "{inside:?}");
    }
    assert_eq!(pixel(right - 2, bottom - 2), inside);
    assert_eq!(pixel(right + 1, PANEL_TOP_PIXELS + 2), untouched);
    assert_eq!(pixel(right - 2, PANEL_TOP_PIXELS - 1), untouched);
    assert_eq!(pixel(right - 2, bottom + 1), untouched);
    // The key in green, the words in yellow, inside the panel.
    let glyphs: Vec<[u8; 4]> = (PANEL_TOP_PIXELS..bottom)
        .flat_map(|y| (right - 300..right).map(move |x| (x, y)))
        .map(|(x, y)| pixel(x, y))
        .collect();
    let green = glyphs.iter().filter(|p| p[1] > 150 && p[0] < 120).count();
    let yellow = glyphs
        .iter()
        .filter(|p| p[0] > 150 && p[1] > 150 && p[2] < 100)
        .count();
    assert!(green > 10 && yellow > 50, "{green} {yellow}");
}

/// The list's rows: the title, `situation`'s lines in `language` and the
/// row that hides it.
fn list_rows(
    language: u8,
    labels: &BTreeMap<u16, Vec<u8>>,
    tables: &KeyBindingTables,
    texts: &[Vec<u8>],
    situation: &Situation,
) -> Vec<Row> {
    std::iter::once(Row::Text(PortText::Controls.text(language).to_vec()))
        .chain(
            lines_for(&situation.rows(), texts)
                .into_iter()
                .map(|(line, binding)| {
                    let label = match line {
                        Line::Row(row) => labels[&(tables.rows[row].label_resource as u16)].clone(),
                        Line::Guns => PortText::Guns.text(language).to_vec(),
                        Line::Modes => PortText::Modes.text(language).to_vec(),
                    };
                    Row::Control(label, binding)
                }),
        )
        .chain([Row::Control(
            PortText::HideList.text(language).to_vec(),
            b"H".to_vec(),
        )])
        .collect()
}

/// What each list gets at 640x480, 800x600 and 1024x768 (and so at
/// 1365x768), by language and [`DEVICES`], for a new game, everything owned,
/// that with a message shown, and online: the text size in tenths of font
/// 0's, then the column count (91 is 90% in one column, 72 is 70% in two),
/// or 0 when even 70% does not fit.
const FITS: [[[[u8; 3]; 4]; 5]; 6] = [
    // English
    [
        [[102, 71, 91], [92, 102, 81], [82, 102, 71], [72, 102, 71]],
        [[71, 101, 101], [71, 91, 101], [71, 91, 101], [71, 101, 101]],
        [[71, 91, 101], [102, 91, 101], [102, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [92, 91, 101], [92, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [72, 91, 101], [72, 71, 91], [72, 81, 101]],
    ],
    // French
    [
        [[82, 71, 91], [82, 102, 81], [82, 102, 71], [72, 102, 71]],
        [[71, 101, 101], [71, 91, 101], [71, 91, 101], [71, 101, 101]],
        [[71, 91, 101], [82, 91, 101], [82, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [82, 91, 101], [82, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [72, 91, 101], [0, 71, 91], [0, 81, 101]],
    ],
    // German
    [
        [[92, 71, 91], [92, 102, 81], [82, 102, 71], [72, 102, 71]],
        [[71, 101, 101], [71, 91, 101], [71, 91, 101], [71, 101, 101]],
        [[71, 91, 101], [92, 91, 101], [92, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [92, 91, 101], [92, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [72, 91, 101], [72, 71, 91], [72, 81, 101]],
    ],
    // Italian
    [
        [[82, 71, 91], [82, 102, 81], [82, 102, 71], [72, 102, 71]],
        [[71, 101, 101], [71, 91, 101], [71, 91, 101], [71, 101, 101]],
        [[71, 91, 101], [82, 91, 101], [82, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [82, 91, 101], [82, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [72, 91, 101], [0, 71, 91], [0, 81, 101]],
    ],
    // Spanish
    [
        [[82, 71, 91], [82, 102, 81], [82, 102, 71], [72, 102, 71]],
        [[71, 101, 101], [71, 91, 101], [71, 91, 101], [71, 101, 101]],
        [[71, 91, 101], [82, 91, 101], [82, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [82, 91, 101], [82, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [72, 91, 101], [0, 71, 91], [0, 81, 101]],
    ],
    // Dutch
    [
        [[92, 71, 91], [92, 102, 81], [82, 102, 71], [72, 102, 71]],
        [[71, 101, 101], [71, 91, 101], [71, 91, 101], [71, 101, 101]],
        [[71, 91, 101], [82, 91, 101], [82, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [82, 91, 101], [82, 81, 101], [71, 91, 101]],
        [[71, 91, 101], [72, 91, 101], [0, 71, 91], [0, 81, 101]],
    ],
];

#[test]
fn the_lists_shrink_to_fit_each_frame_above_the_hud() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail");
    let (tables, screen, sub) = retail_tables();
    let everything = Situation {
        modes_owned: [true; 5],
        lights_owned: true,
        weapons_owned: [true; 7],
        ..new_game()
    };
    let message = Situation {
        message_shown: true,
        ..everything
    };
    let online = Situation {
        network_mode: Some(1),
        ..message
    };
    for language in 0..6u8 {
        let resident = playing(language);
        let resources = RenderResources::new(&resident);
        let radar = resources.handler10_dimensions(0).unwrap()[1] as i32;
        let labels = key_labels(&root, language).unwrap();
        for (device_index, device) in DEVICES.into_iter().enumerate() {
            let texts = binding_texts(&tables, &screen, &sub, device, 1);
            for (situation_index, situation) in
                [new_game(), everything, message, online].iter().enumerate()
            {
                let rows = list_rows(language, &labels, &tables, &texts, situation);
                let widths: Vec<[i32; 2]> = rows
                    .iter()
                    .map(|row| row.parts().map(|part| text_width(resources, part).unwrap()))
                    .collect();
                let fit = |[width, height]: [i32; 2]| {
                    layout(&rows, &widths, width, panel_bottom(height, radar)).map_or(0, |layout| {
                        (layout.scale * 10.0).round() as u8 * 10 + layout.columns.len() as u8
                    })
                };
                let got = [fit([640, 480]), fit([800, 600]), fit([1024, 768])];
                let case = format!("{language} {device:?} {situation_index}");
                assert_eq!(
                    got, FITS[language as usize][device_index][situation_index],
                    "{case}"
                );
                assert_eq!(fit([1365, 768]), got[2], "{case}");
            }
        }
    }
}
#[test]
fn the_labels_come_from_leaf_47_in_each_language() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../retail");
    let english = key_labels(&root, 0).unwrap();
    assert_eq!(english[&903], b"Up");
    assert_eq!(english[&940], b"Machine gun");
    let (tables, _, _) = retail_tables();
    for language in 0..6 {
        let labels = key_labels(&root, language).unwrap();
        for row in ORDER {
            let label = tables.rows[row].label_resource as u16;
            assert!(labels.contains_key(&label), "{language} {label}");
        }
    }
}
