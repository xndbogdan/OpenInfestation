//! The director (`--director FILE`), a port test tool no player meets: a run
//! that takes orders while it plays, to look at any place of any level from
//! anywhere. Whoever directs it, a script or a person, appends orders to
//! FILE, one JSON object a line, and the game answers each in turn with a
//! line in `FILE.out`: `{"order": 1, ...}`, with an `error` where one could
//! not be carried out. Between orders the game holds still.
//!
//! ```json
//! {"do": "camera", "eye": [24000, 900, 30000], "look": [24000, 200, 31000], "ground": true}
//! {"do": "camera", "path": [{"at": 0, "eye": [0, 900, 0], "look": [0, 0, 900]}, {"at": 4, "eye": [900, 900, 0], "look": [0, 0, 900]}], "zoom": 1.5}
//! {"do": "camera", "eye": [0, 500, -1500], "look": [0, 0, 0], "from": 12}
//! {"do": "camera", "hud": false}
//! {"do": "run", "frames": 90, "save": "shots/gate.png"}
//! {"do": "run", "frames": 90, "save": "shots/gate.png", "every": 3}
//! {"do": "run", "frames": 30, "frozen": true, "save": "shots/still.png"}
//! {"do": "run"}
//! {"do": "keys", "down": ["Up"], "up": ["Z"]}
//! {"do": "objects", "name": "post", "near": [24000, 31000], "within": 4000}
//! {"do": "objects", "name": "tree", "scenery": true}
//! {"do": "place", "like": 12, "at": [24500, 31000], "heading": 90}
//! {"do": "place", "resource": 77, "at": [24500, 700, 31000]}
//! {"do": "move", "object": 12, "at": [24500, 31500], "heading": 180}
//! {"do": "remove", "object": 12}
//! {"do": "tune", "set": {"materials": {"exposure": 1.2}}}
//! {"do": "tune"}
//! {"do": "world", "start": {"world": 7, "acam": false, "weather": true}}
//! {"do": "world", "start": {"world": 14, "secondary": 8, "ammo": {"8": 5}}}
//! {"do": "quit"}
//! ```
//!
//! - `camera` puts the camera at `eye`, looking at `look`, or has it pass
//!   smoothly through the keys of a `path` (`at`: seconds from the order);
//!   it stays at the last. `ground` counts the heights from the ground or
//!   the water under each point; `from` counts everything from an object,
//!   which the camera then keeps up with, and stays where it was once the
//!   object is gone. The game believes the camera to be there (what wakes
//!   near it, wakes), but plays on as it would. `zoom` narrows the view. The
//!   HUD hides under a placed camera unless `hud` says otherwise; hidden, its
//!   radar takes none of the game's random numbers, so a fight goes otherwise
//!   than under a shown one. Without a place the camera is the game's own
//!   again.
//! - `run` draws `frames` frames, or until the next order; `frozen` draws
//!   the same instant again (the traced picture settles, the camera may
//!   move), and the game goes on as if nobody had looked, but that the event
//!   log's `pass` counts these frames too. Its picture may take a moment to
//!   find back from a look elsewhere: waves and foam over 4096 units from
//!   the look are gone, the skimmer's thruster light starts from dark with a
//!   gap in its exhaust, and infrared's brightness swings back. The hollows
//!   under puddles show at a new place only once a few frames are played
//!   there. `save` writes the last of the frames as a PNG, or with `every`
//!   each N-th, numbered.
//! - `keys` presses and lets go keys by their SDL names, for the next frame.
//! - `objects` lists what stands in the level, the nearest first: by the
//!   name of its model or its kind, near a point. The numbers it gives serve
//!   `from`, `like` and `object`; the ground's `scenery` (trees, posts,
//!   fences) has none and stays where it is. `place` makes another `like`
//!   one, commands and all, or one of a `resource` (the number `objects`
//!   shows); a level holds only its own. A place of two numbers keeps the
//!   height over the ground, one of three is exact; headings are the start
//!   file's.
//! - `tune` lays values over the modern look's tuning
//!   ([`crate::modern_tuning`]), over what earlier ones laid; without `set`
//!   the look is as built. A fog's new `far` comes in slowly as the game
//!   plays; when a sky's rain or snow falls and how wet it leaves the ground
//!   is settled as its level loads.
//! - `world` loads a level by a start file's fields ([`crate::harness_start`]),
//!   whose `acam: false` leaves the player's vehicle out.
//!
//! It takes `--fixed-step-micros`, so waiting is no time. The orders before
//! the level plays wait for it; a briefing left to the keys (the start's
//! `briefing_keys`) or reached by play takes them. A run left without orders
//! for ten minutes ends by itself: nothing ever needs to kill one, which
//! under Vulkan can take the graphics driver with it.

use std::cell::Cell;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::harness_start::HarnessStart;
use crate::object_runtime::{ObjectArena, ObjectId};

/// How long a run waits for its next order.
const PATIENCE: Duration = Duration::from_secs(600);

/// One line of the orders' file.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Order {
    Camera(CameraOrder),
    Run(RunOrder),
    Keys {
        #[serde(default)]
        down: Vec<String>,
        #[serde(default)]
        up: Vec<String>,
    },
    Objects(ObjectsOrder),
    Place {
        like: Option<usize>,
        resource: Option<u16>,
        at: Spot,
        heading: Option<i16>,
    },
    Move {
        object: usize,
        at: Spot,
        heading: Option<i16>,
    },
    Remove {
        object: usize,
    },
    Tune {
        set: Option<Value>,
    },
    World {
        #[serde(default, deserialize_with = "start_of")]
        start: Box<HarnessStart>,
    },
    Quit {},
}

/// A start's fields within an order, by way of a [`Value`]: serde keeps a
/// tagged order in a buffer that reads no number written as a key (`ammo`,
/// `world_status`).
fn start_of<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Box<HarnessStart>, D::Error> {
    serde_json::from_value(Value::deserialize(from)?).map_err(serde::de::Error::custom)
}

/// Where a thing goes: X and Z, its height over the ground kept, or X, Y
/// and Z.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Spot {
    Exact([f64; 3]),
    Ground([f64; 2]),
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraOrder {
    eye: Option<[f64; 3]>,
    look: Option<[f64; 3]>,
    path: Option<Vec<Key>>,
    #[serde(default)]
    ground: bool,
    from: Option<usize>,
    zoom: Option<f32>,
    hud: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunOrder {
    frames: Option<u32>,
    #[serde(default)]
    frozen: bool,
    save: Option<PathBuf>,
    every: Option<u32>,
}

impl RunOrder {
    /// The run's file has a frame to hold and a folder to go to.
    fn ready(&self) -> Result<(), String> {
        let Some(path) = &self.save else {
            return Ok(());
        };
        if self.frames.or(self.every).unwrap_or(0) == 0 {
            return Err("save takes `frames` or `every`".into());
        }
        let folder = path.parent().unwrap_or(Path::new(""));
        std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObjectsOrder {
    pub name: Option<String>,
    pub near: Option<[f64; 2]>,
    pub within: Option<f64>,
    #[serde(default)]
    pub scenery: bool,
}

/// A camera path's point: where it is and looks at, `at` seconds in.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Key {
    at: f64,
    eye: [f64; 3],
    look: [f64; 3],
}

/// What the director has the next frame show; the default is the game's own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The eye and the point it looks at, from an object if any.
    aim: Option<([f64; 3], [f64; 3], Option<Followed>)>,
    pub zoom: f32,
    pub hud: bool,
    /// The camera jumped here: the last frame's picture tells this one
    /// nothing.
    pub cut: bool,
    /// The last frame's instant is drawn again, and the game does not move.
    pub frozen: bool,
}

/// The object a camera is counted from, and where it was last seen.
type Followed = (ObjectId, [u16; 3]);

impl Default for View {
    fn default() -> Self {
        Self {
            aim: None,
            zoom: 1.0,
            hud: true,
            cut: false,
            frozen: false,
        }
    }
}

impl View {
    /// The placed camera: its position's WORDs and the unit vector it looks
    /// along. None leaves the game its own.
    pub(crate) fn camera(&self, arena: &ObjectArena) -> Option<([u16; 3], [f32; 3])> {
        let (mut eye, look, from) = self.aim?;
        let along: [f64; 3] = std::array::from_fn(|axis| look[axis] - eye[axis]);
        let length = along.iter().map(|side| side * side).sum::<f64>().sqrt();
        if let Some((from, last)) = from {
            let stands = arena
                .object(from)
                .ok()
                .and_then(|object| object.base.position_words);
            let at = stands.unwrap_or(last);
            eye[0] += f64::from(at[0]);
            eye[1] += f64::from(at[1] as i16);
            eye[2] += f64::from(at[2]);
        }
        Some((words(eye), along.map(|side| (side / length) as f32)))
    }
}

thread_local! {
    static VIEW: Cell<View> = Cell::new(View::default());
}

/// The view in force: the game's own in every run without a director.
pub fn view() -> View {
    VIEW.get()
}

/// A place's position WORDs: X and Z wrap as the world does.
pub(crate) fn words(at: [f64; 3]) -> [u16; 3] {
    at.map(|side| side.round() as i64 as u16)
}

/// The game as the director's orders reach it.
pub(crate) trait Stage {
    /// A level ordered is not to be seen yet; it plays its frames by itself.
    fn loading(&self) -> bool;
    /// The height of the ground, or the water over it, at X and Z.
    fn ground(&self, at: [f64; 2]) -> Result<f64, String>;
    /// Where the camera is and a point ahead of it.
    fn camera(&self) -> Option<([f64; 3], [f64; 3])>;
    /// Where an object is, if it still stands.
    fn place_of(&self, object: ObjectId) -> Option<[u16; 3]>;
    /// Carry out an order about the level or its things, whose numbers are
    /// their places in `known`.
    fn direct(&mut self, order: Order, known: &mut Vec<ObjectId>) -> Result<Value, String>;
}

/// What the main loop does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Next {
    /// Play a frame.
    Frame,
    /// Draw the last frame's instant again.
    Frozen,
    /// No order yet.
    Wait,
    End,
}

/// The run's orders and how far they are carried out.
pub(crate) struct Director {
    orders: PathBuf,
    /// The bytes of `orders` read, and their lines still to be carried out.
    read: u64,
    waiting: VecDeque<String>,
    answers: File,
    answered: u32,
    run: Option<(RunOrder, u32)>,
    path: Vec<Key>,
    from: Option<Followed>,
    /// Frames drawn since the camera's order, and a frame's seconds.
    frames: u32,
    step: f64,
    keys: Vec<(String, bool)>,
    tuning: Value,
    known: Vec<ObjectId>,
    last_order: Instant,
}

impl Director {
    pub(crate) fn new(orders: &Path, step_micros: u32) -> std::io::Result<Self> {
        let mut answers = orders.as_os_str().to_owned();
        answers.push(".out");
        Ok(Self {
            orders: orders.to_owned(),
            read: 0,
            waiting: VecDeque::new(),
            answers: File::create(answers)?,
            answered: 0,
            run: None,
            path: Vec::new(),
            from: None,
            frames: 0,
            step: f64::from(step_micros) / 1e6,
            keys: Vec::new(),
            tuning: json!({}),
            known: Vec::new(),
            last_order: Instant::now(),
        })
    }

    /// Carry out the orders up to the next frame to draw, if any.
    pub(crate) fn next(&mut self, stage: &mut impl Stage) -> Next {
        if stage.loading() {
            return if self.last_order.elapsed() > PATIENCE {
                Next::End
            } else {
                Next::Frame
            };
        }
        loop {
            self.listen();
            if let Some((run, drawn)) = &self.run {
                if run
                    .frames
                    .map_or(self.waiting.is_empty(), |frames| *drawn < frames)
                {
                    let next = if run.frozen {
                        Next::Frozen
                    } else {
                        Next::Frame
                    };
                    // An endless run without orders ends as a wait does.
                    if run.frames.is_none() && self.last_order.elapsed() > PATIENCE {
                        return Next::End;
                    }
                    self.aim(stage);
                    return next;
                }
                let drawn = *drawn;
                self.run = None;
                self.answer(Ok(json!({ "frames": drawn })));
            }
            let Some(line) = self.waiting.pop_front() else {
                return if self.last_order.elapsed() > PATIENCE {
                    Next::End
                } else {
                    Next::Wait
                };
            };
            self.last_order = Instant::now();
            match serde_json::from_str(&line).map_err(|error| error.to_string()) {
                Ok(Order::Run(run)) => match run.ready() {
                    Ok(()) => self.run = Some((run, 0)),
                    Err(error) => self.answer(Err(error)),
                },
                Ok(Order::Quit {}) => {
                    self.answer(Ok(json!({})));
                    return Next::End;
                }
                order => {
                    let done = order.and_then(|order| self.carry_out(order, stage));
                    self.answer(done);
                    if stage.loading() {
                        return Next::Frame;
                    }
                }
            }
        }
    }

    /// A frame is drawn. Its file, if it is to be saved.
    pub(crate) fn drawn(&mut self) -> Option<PathBuf> {
        let (run, drawn) = self.run.as_mut()?;
        *drawn += 1;
        self.frames += 1;
        let path = run.save.as_ref()?;
        match run.every {
            Some(every) => (*drawn % every.max(1) == 0).then(|| {
                let stem = path.file_stem().unwrap_or_default().to_string_lossy();
                path.with_file_name(format!("{stem}-{:04}.png", *drawn / every.max(1)))
            }),
            None => (Some(*drawn) == run.frames).then(|| path.clone()),
        }
    }

    /// The run's picture could not be written, which ends it.
    pub(crate) fn unsaved(&mut self, error: String) {
        self.run = None;
        self.answer(Err(error));
    }

    /// The keys ordered since the last frame: SDL's names, pressed or let go.
    pub(crate) fn take_keys(&mut self) -> Vec<(String, bool)> {
        std::mem::take(&mut self.keys)
    }

    /// The whole lines added to the orders since the last look.
    fn listen(&mut self) {
        let mut added = Vec::new();
        let read = File::open(&self.orders).and_then(|mut file| {
            file.seek(SeekFrom::Start(self.read))?;
            file.read_to_end(&mut added)
        });
        let whole = added
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1);
        if read.is_ok() && whole > 0 {
            self.read += whole as u64;
            let text = String::from_utf8_lossy(&added[..whole]);
            // Some editors begin a file with a mark of its encoding.
            let text = text.trim_start_matches('\u{feff}');
            let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
            self.waiting.extend(lines.map(str::to_owned));
        }
    }

    fn answer(&mut self, done: Result<Value, String>) {
        self.last_order = Instant::now();
        self.answered += 1;
        let mut answer = done.unwrap_or_else(|error| json!({ "error": error }));
        answer["order"] = json!(self.answered);
        if let Err(error) = writeln!(self.answers, "{answer}").and_then(|()| self.answers.flush()) {
            eprintln!("The director's answer is lost: {error}");
        }
    }

    fn carry_out(&mut self, order: Order, stage: &mut impl Stage) -> Result<Value, String> {
        match order {
            Order::Camera(order) => self.place_camera(order, stage),
            Order::Keys { down, up } => {
                let pressed = down.into_iter().map(|key| (key, true));
                let keys: Vec<_> = pressed
                    .chain(up.into_iter().map(|key| (key, false)))
                    .collect();
                if let Some((key, _)) = keys
                    .iter()
                    .find(|(key, _)| sdl2::keyboard::Scancode::from_name(key).is_none())
                {
                    return Err(format!("no key is called {key:?}"));
                }
                self.keys.extend(keys);
                Ok(json!({}))
            }
            Order::Tune { set } => {
                let mut tuning = self.tuning.clone();
                match set {
                    Some(set) => crate::modern_tuning::merge(&mut tuning, set),
                    None => tuning = json!({}),
                }
                crate::modern_tuning::lay_over(&tuning)?;
                self.tuning = tuning;
                Ok(json!({}))
            }
            Order::World { .. } => {
                let done = stage.direct(order, &mut self.known)?;
                // The camera and the things known were the last level's.
                self.known.clear();
                self.place_camera(CameraOrder::default(), stage)?;
                Ok(done)
            }
            order => stage.direct(order, &mut self.known),
        }
    }

    fn place_camera(&mut self, order: CameraOrder, stage: &impl Stage) -> Result<Value, String> {
        let mut path = match (order.eye, order.look, order.path) {
            (Some(eye), Some(look), None) => vec![Key { at: 0.0, eye, look }],
            (None, None, Some(path)) if !path.is_empty() => path,
            (None, None, None) => Vec::new(),
            _ => return Err("a camera takes an eye and a look, or a path of them".into()),
        };
        if order.ground {
            if order.from.is_some() {
                return Err("heights are over the ground or from an object, not both".into());
            }
            for key in &mut path {
                key.eye[1] += stage.ground([key.eye[0], key.eye[2]])?;
                key.look[1] += stage.ground([key.look[0], key.look[2]])?;
            }
        }
        if path.iter().any(|key| key.eye == key.look) {
            return Err("the camera looks at its own place".into());
        }
        if path.windows(2).any(|pair| pair[0].at >= pair[1].at) {
            return Err("a path's times go up".into());
        }
        let from = order.from.map(|number| {
            let object = known_object(&self.known, number)?;
            let at = stage.place_of(object).ok_or("that object is gone")?;
            Ok::<_, String>((object, at))
        });
        let from = from.transpose()?;
        let zoom = order.zoom.unwrap_or(1.0);
        if !(0.1..=50.0).contains(&zoom) {
            return Err("a zoom is between 0.1 and 50".into());
        }
        let shown = path
            .first()
            .map(|key| (key.eye, key.look))
            .or_else(|| stage.camera());
        VIEW.set(View {
            zoom,
            hud: order.hud.unwrap_or(path.is_empty()),
            cut: true,
            ..View::default()
        });
        (self.path, self.from, self.frames) = (path, from, 0);
        Ok(match shown {
            Some((eye, look)) => json!({ "eye": eye, "look": look }),
            None => json!({}),
        })
    }

    /// Set the view for the next frame.
    fn aim(&mut self, stage: &impl Stage) {
        if let Some((from, last)) = &mut self.from {
            *last = stage.place_of(*from).unwrap_or(*last);
        }
        let aim = on_path(&self.path, f64::from(self.frames) * self.step)
            .map(|(eye, look)| (eye, look, self.from));
        let last = view();
        let frozen = self.run.as_ref().is_some_and(|(run, _)| run.frozen);
        VIEW.set(View {
            aim,
            cut: last.cut && self.frames == 0,
            frozen,
            ..last
        });
    }
}

impl Drop for Director {
    fn drop(&mut self) {
        VIEW.set(View::default());
    }
}

/// The object an earlier answer numbered.
pub(crate) fn known_object(known: &[ObjectId], number: usize) -> Result<ObjectId, String> {
    known
        .get(number)
        .copied()
        .ok_or_else(|| format!("no object was listed as {number}"))
}

/// The eye and the point it looks at `at` seconds along `path`: a cubic
/// through every key, still at both ends.
fn on_path(path: &[Key], at: f64) -> Option<([f64; 3], [f64; 3])> {
    let next = path.partition_point(|key| key.at <= at);
    let Some(last) = next.checked_sub(1) else {
        return path.first().map(|key| (key.eye, key.look));
    };
    if next == path.len() {
        return Some((path[last].eye, path[last].look));
    }
    let span = path[next].at - path[last].at;
    let t = (at - path[last].at) / span;
    let blend = |side: &dyn Fn(&Key) -> f64| {
        // A key's speed is its neighbours' mean; the ends stand still.
        let speed = |key: usize| {
            if key == 0 || key + 1 == path.len() {
                return 0.0;
            }
            let (before, after) = (&path[key - 1], &path[key + 1]);
            (side(after) - side(before)) / (after.at - before.at)
        };
        let (from, to) = (side(&path[last]), side(&path[next]));
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * from
            + (t3 - 2.0 * t2 + t) * span * speed(last)
            + (3.0 * t2 - 2.0 * t3) * to
            + (t3 - t2) * span * speed(next)
    };
    Some((
        std::array::from_fn(|axis| blend(&|key| key.eye[axis])),
        std::array::from_fn(|axis| blend(&|key| key.look[axis])),
    ))
}

#[cfg(test)]
#[path = "director_tests.rs"]
mod tests;
