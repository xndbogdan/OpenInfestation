//! The warpgate's sound under Vulkan, a sound for each stage of its effect
//! ([`crate::scene_warpgate`]): a charge that rises as it wakes, a deep
//! discharge at the breach, a low body while it stands open, a zap for
//! each bolt that strikes the ground, a surge at a crossing and an
//! implosion as it shuts. Its sparks are silent (the user's verdict on
//! every fizz tried, 2026-12-10); candidates for them are kept as takes.
//! The arcs that run along its ring while it is open hum and crackle as the
//! power transformer does (the user's wish, 2026-12-23), one of the
//! ambience's placed sounds (`ambience/placed.rs`).
//! The breach is smooth: the gate's hum at 0.35 to 0.7 of its speed beats
//! 20 to 41 times a second, which fluttered, so it is [`evened`]; the
//! crossing measured no flutter, and the open body holds its level and pitch
//! through the light's flicker and a crossing. Retail's own gate hum, which
//! only follows how near the nearest thing is, is hushed while these play,
//! including in the in-world menu and the map where these keep going (the
//! arcs' placed sound keeps on with them).
//!
//! Every sound is made when a world with a gate is first heard, by
//! processing sounds the game ships ([`SOURCES`]). Nothing is recorded or
//! synthesized, and no audio of the game's is kept in the port. The impact
//! sparks' crack (H9 0x46) rings like struck metal (a partial near 1.6 kHz
//! outlasts the rest of it by 230 ms), so it is heard only backwards, as
//! the swell in the waking charge and before a crossing; every hit is made
//! from sounds that are noise all through: blasts, thumps and hisses.
//!
//! Only a sound: it reads the gates' effects, never writes the session, and
//! draws no random number of the game's. With the Ambience volume at 0 the
//! game sounds as retail's does.

use std::sync::Arc;

use crate::platform_audio::remastered_pak::DecodedSound;
use crate::platform_audio::{AmbienceStop, PlatformAudio};
use crate::scene_warpgate::{hash, unit, CueKind, GateEars};

/// Retail's sounds (H9 slots) the gate's are made from: the gate's hum
/// (which 0048BB99 plays) and the impact sparks' crack; then, chosen by
/// their spectra, a boom that is nearly all under 150 Hz with some air, a
/// long blast with hiss, a low thump, a short low puff, two short bright
/// bursts and a hiss.
const HUM: u16 = 0x1a;
const SPARK: u16 = 0x46;
const BOOM: u16 = 0x29;
const BLAST: u16 = 0x2f;
const THUD: u16 = 0x38;
const PUFF: u16 = 0x41;
const ZAP: u16 = 0x26;
const BURST: u16 = 0x08;
const HISS: u16 = 0x42;
/// Every one of them.
pub const SOURCES: [u16; 9] = [HUM, SPARK, BOOM, BLAST, THUD, PUFF, ZAP, BURST, HISS];
/// Their rate, and the mixer's.
const SOURCE_RATE: f32 = 22_050.0;
const RATE: f32 = 44_100.0;
/// The voices' ids: the charge, the body, then the one-shots in turn.
const CHARGE_VOICE: u32 = 0xe000_0000;
const BODY_VOICE: u32 = 0xe000_0001;
const SHOT_VOICES: u32 = 12;
/// A gate is heard out to here.
const REACH: f32 = 3000.0;
/// The share of each gate sound sent to the place's reverb.
const SEND: f32 = 0.25;

/// A sound being made: one channel at the mixer's rate.
type Wave = Vec<f32>;

fn wave(pcm: &[i16]) -> Wave {
    pcm.iter()
        .map(|&sample| f32::from(sample) / 32768.0)
        .collect()
}

/// `source` played `pitch` times as fast (1: as shipped), at the mixer's
/// rate.
fn pitched(source: &[f32], pitch: f32) -> Wave {
    let step = pitch * SOURCE_RATE / RATE;
    let frames = (source.len() as f32 / step) as usize;
    (0..frames)
        .map(|frame| {
            let at = frame as f32 * step;
            let index = at as usize;
            let a = source[index];
            let b = source.get(index + 1).copied().unwrap_or(a);
            a + (b - a) * at.fract()
        })
        .collect()
}

fn reversed(mut wave: Wave) -> Wave {
    wave.reverse();
    wave
}

/// The first `seconds` of `wave`.
fn cut(mut wave: Wave, seconds: f32) -> Wave {
    wave.truncate((seconds * RATE) as usize);
    wave
}

/// `wave` fading in over `rise` seconds and out over its last `fall`.
fn faded(mut wave: Wave, rise: f32, fall: f32) -> Wave {
    let frames = wave.len();
    let (rise, fall) = ((rise * RATE).max(1.0), (fall * RATE).max(1.0));
    for (frame, sample) in wave.iter_mut().enumerate() {
        let up = (frame as f32 / rise).min(1.0);
        let down = ((frames - frame) as f32 / fall).min(1.0);
        *sample *= up * down;
    }
    wave
}

/// `wave` dying away, to a thousandth by `seconds`.
fn decayed(mut wave: Wave, seconds: f32) -> Wave {
    let rate = -(0.001_f32.ln()) / (seconds * RATE);
    for (frame, sample) in wave.iter_mut().enumerate() {
        *sample *= (-(frame as f32) * rate).exp();
    }
    wave
}

/// `wave` through a one-pole low-pass at `hertz`.
fn low_passed(mut wave: Wave, hertz: f32) -> Wave {
    let share = 1.0 - (-std::f32::consts::TAU * hertz / RATE).exp();
    let mut last = 0.0;
    for sample in &mut wave {
        last += (*sample - last) * share;
        *sample = last;
    }
    wave
}

/// `wave` less its lows under `hertz`.
fn high_passed(wave: Wave, hertz: f32) -> Wave {
    let low = low_passed(wave.clone(), hertz);
    wave.iter()
        .zip(low)
        .map(|(sample, low)| sample - low)
        .collect()
}

/// `wave` swelling and dipping `hertz` times a second, by `depth`.
fn trembling(mut wave: Wave, hertz: f32, depth: f32) -> Wave {
    for (frame, sample) in wave.iter_mut().enumerate() {
        let turn = frame as f32 / RATE * hertz * std::f32::consts::TAU;
        *sample *= 1.0 - depth * 0.5 * (1.0 - turn.cos());
    }
    wave
}

/// `over` added to `under` from `seconds` in, at `gain`.
fn mixed(mut under: Wave, over: &[f32], seconds: f32, gain: f32) -> Wave {
    let start = (seconds * RATE) as usize;
    if under.len() < start + over.len() {
        under.resize(start + over.len(), 0.0);
    }
    for (frame, sample) in over.iter().enumerate() {
        under[start + frame] += sample * gain;
    }
    under
}

/// `wave` with its fast swells evened out: its loudness over 4 ms brought
/// to its loudness over `seconds` (six times at most, so the quiet between
/// two beats is not raised to noise). A slowed hum's beats, or a
/// tremolo's, become one smooth body.
fn evened(wave: Wave, seconds: f32) -> Wave {
    let mut sums = vec![0.0_f64; wave.len() + 1];
    for (frame, sample) in wave.iter().enumerate() {
        sums[frame + 1] = sums[frame] + f64::from(sample * sample);
    }
    let loudness = |frame: usize, half: usize| {
        let (from, to) = (
            frame.saturating_sub(half),
            (frame + half + 1).min(wave.len()),
        );
        ((sums[to] - sums[from]) / (to - from) as f64).sqrt() as f32
    };
    let (fast, slow) = ((0.002 * RATE) as usize, (0.5 * seconds * RATE) as usize);
    wave.iter()
        .enumerate()
        .map(|(frame, sample)| {
            let quick = loudness(frame, fast);
            if quick < 1.0e-5 {
                return *sample;
            }
            sample * (loudness(frame, slow) / quick).min(6.0)
        })
        .collect()
}

/// `wave` at `peak` at its loudest.
fn levelled(mut wave: Wave, peak: f32) -> Wave {
    let most = wave
        .iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()));
    if most > 0.0 {
        for sample in &mut wave {
            *sample *= peak / most;
        }
    }
    wave
}

/// `wave` as a loop: its last `seconds` fade into its first, so its end
/// meets its start.
fn looped(mut wave: Wave, seconds: f32) -> Wave {
    let lap = ((seconds * RATE) as usize).min(wave.len() / 2);
    let body = wave.len() - lap;
    for frame in 0..lap {
        let share = frame as f32 / lap as f32;
        wave[frame] = wave[frame] * share + wave[body + frame] * (1.0 - share);
    }
    wave.truncate(body);
    wave
}

fn decoded(wave: Wave) -> Arc<DecodedSound> {
    Arc::new(DecodedSound {
        channels: 1,
        samples: wave
            .into_iter()
            .map(|sample| (sample.clamp(-1.0, 1.0) * 32767.0) as i16)
            .collect(),
    })
}

/// A stage's sound: its name and its alternatives, the first the one that
/// plays.
pub struct Stage {
    pub name: &'static str,
    pub takes: Vec<(&'static str, Wave)>,
}

fn peak(wave: &[f32]) -> f32 {
    wave.iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()))
}

/// Every stage's sound and its alternatives, made from the game's sounds
/// as shipped; `source` gives one of [`SOURCES`].
pub fn stages(source: impl Fn(u16) -> Vec<i16>) -> Vec<Stage> {
    let from = |slot: u16| wave(&source(slot));
    let (hum, spark) = (from(HUM), from(SPARK));
    let (boom, blast, thud, puff) = (from(BOOM), from(BLAST), from(THUD), from(PUFF));
    let (zap, short, hiss) = (from(ZAP), from(BURST), from(HISS));
    let crackle = |pitch: f32, every: f32| {
        // The hum with the spark's crack, backwards, swelling into it now
        // and then.
        let mut bed = pitched(&hum, pitch);
        let grain = faded(reversed(cut(pitched(&spark, 2.0), 0.12)), 0.002, 0.004);
        let seconds = bed.len() as f32 / RATE;
        let mut at = 0.05;
        let mut turn = 0_u64;
        while at + 0.15 < seconds {
            bed = mixed(bed, &grain, at, 0.5);
            turn += 1;
            at += every * (0.6 + 0.8 * unit(turn));
        }
        bed
    };
    let burst = |pitch: f32, seconds: f32, hertz: f32| {
        decayed(
            low_passed(cut(pitched(&hum, pitch), seconds), hertz),
            seconds,
        )
    };
    let swell = |pitch: f32, seconds: f32| {
        faded(reversed(cut(pitched(&spark, pitch), seconds)), 0.01, 0.003)
    };
    // A low thump with no edge: the lows of `sound`, easing in.
    let soft = |sound: &[f32], pitch: f32, seconds: f32, hertz: f32| {
        faded(
            low_passed(cut(pitched(sound, pitch), seconds), hertz),
            0.008,
            seconds * 0.6,
        )
    };
    // A run of `sound` backwards, swelling to its end: air drawn in.
    let suck =
        |sound: Wave, seconds: f32| faded(reversed(cut(sound, seconds)), seconds * 0.9, 0.004);
    // A short buzz of `sound`: noise beating as a discharge does.
    let buzz = |sound: Wave, seconds: f32, hertz: f32| {
        faded(
            trembling(cut(sound, seconds), hertz, 0.85),
            0.002,
            seconds * 0.7,
        )
    };
    // The ground strike: the bright burst's zap `semitones` up, over a low
    // thump. `longer` plays more of each sound before it has died away;
    // nothing is stretched.
    let struck = |semitones: f32, longer: f32| {
        let zap = buzz(
            pitched(&short, 1.4 * 2.0_f32.powf(semitones / 12.0)),
            0.16 * longer,
            90.0,
        );
        levelled(
            mixed(zap, &soft(&thud, 1.2, 0.25 * longer, 250.0), 0.0, 0.3),
            0.9,
        )
    };
    // A crackle: `count` tiny snaps cut from the bright burst at different
    // places, at uneven moments within `seconds`, each quieter.
    let crackle_of = |count: u64, seconds: f32, pitch: f32, salt: u64| {
        let bright = high_passed(pitched(&short, pitch), 2000.0);
        (0..count).fold(Wave::new(), |wave, snap| {
            let from = ((0.05 + 0.5 * unit(salt ^ snap << 8)) * bright.len() as f32) as usize;
            let long = ((0.003 + 0.004 * unit(salt ^ snap << 16)) * RATE) as usize;
            let grain = faded(
                bright[from.min(bright.len())..(from + long).min(bright.len())].to_vec(),
                0.0003,
                0.002,
            );
            let at = seconds * (snap as f32 + 0.6 * unit(salt ^ snap << 24)) / count as f32;
            mixed(wave, &grain, at, 0.6_f32.powi(snap as i32))
        })
    };
    // The implosion's low pop, drawn out: three of it at once, each slower
    // and so longer than the last, dying away as one. (Echoes of it, evenly
    // spaced, fluttered.)
    let long_pop = |sound: &[f32]| {
        [(0.65, 0.0, 1.0), (0.5, 0.04, 0.8), (0.38, 0.1, 0.7)]
            .into_iter()
            .fold(Wave::new(), |wave, (pitch, at, gain)| {
                mixed(wave, &soft(sound, pitch, 0.8, 300.0), at, gain)
            })
    };
    // The crossing as first built, for its level alone: the swell and the
    // hum's burst are kept as they sounded then, without the crack's hit.
    let crossing = mixed(swell(0.8, 0.3), &burst(0.6, 0.8, 1500.0), 0.3, 1.0);
    let hit = faded(cut(pitched(&spark, 0.8), 0.5), 0.0005, 0.25);
    let as_built = 0.95 / peak(&mixed(crossing.clone(), &hit, 0.3, 1.0)).max(1e-6);
    let kept = |wave: Wave| {
        let gain = as_built.min(0.95 / peak(&wave).max(1e-6));
        wave.into_iter()
            .map(|sample| sample * gain)
            .collect::<Wave>()
    };
    vec![
        Stage {
            name: "waking-charge",
            // A loop; the gate plays it higher and louder as it wakes.
            takes: vec![
                (
                    "hum-with-crackle",
                    levelled(looped(crackle(1.0, 0.2), 0.15), 0.7),
                ),
                (
                    "hum-thinned",
                    levelled(looped(high_passed(pitched(&hum, 1.0), 400.0), 0.15), 0.7),
                ),
                (
                    "hum-fluttering",
                    levelled(looped(trembling(pitched(&hum, 1.3), 30.0, 0.7), 0.15), 0.7),
                ),
            ],
        },
        Stage {
            name: "spark-crackle",
            // Not played: candidates to hear.
            takes: vec![
                (
                    "two-snaps-40ms-from-0x08",
                    levelled(crackle_of(2, 0.04, 1.8, 1), 0.5),
                ),
                (
                    "three-snaps-60ms-from-0x08",
                    levelled(crackle_of(3, 0.06, 1.8, 2), 0.5),
                ),
                (
                    "four-snaps-80ms-from-0x08",
                    levelled(crackle_of(4, 0.08, 1.8, 3), 0.5),
                ),
                (
                    "three-snaps-60ms-brighter-from-0x08",
                    levelled(crackle_of(3, 0.06, 2.6, 4), 0.5),
                ),
            ],
        },
        Stage {
            name: "breach-whoomp",
            takes: vec![
                (
                    // The user's pick (the third of round 2) without its
                    // flutter: no tremolo on its buzz, and evened.
                    "from-0x1a-hum-only-smooth",
                    levelled(
                        faded(
                            evened(
                                mixed(
                                    mixed(
                                        burst(0.35, 1.3, 800.0),
                                        &faded(
                                            cut(high_passed(pitched(&hum, 1.5), 800.0), 0.5),
                                            0.002,
                                            0.35,
                                        ),
                                        0.0,
                                        0.7,
                                    ),
                                    &burst(0.7, 0.7, 2500.0),
                                    0.0,
                                    0.8,
                                ),
                                0.12,
                            ),
                            0.004,
                            0.3,
                        ),
                        0.98,
                    ),
                ),
                (
                    "from-0x29-boom-0x2f-air-0x1a-hum",
                    levelled(
                        mixed(
                            mixed(
                                mixed(
                                    suck(pitched(&hum, 1.0), 0.18),
                                    &faded(
                                        low_passed(cut(pitched(&boom, 0.8), 1.3), 3000.0),
                                        0.012,
                                        0.6,
                                    ),
                                    0.17,
                                    1.0,
                                ),
                                &burst(0.5, 1.1, 1200.0),
                                0.17,
                                0.8,
                            ),
                            &faded(
                                high_passed(cut(pitched(&blast, 1.0), 1.0), 1500.0),
                                0.03,
                                0.7,
                            ),
                            0.17,
                            0.15,
                        ),
                        0.98,
                    ),
                ),
                (
                    "from-0x2f-blast-0x1a-hum",
                    levelled(
                        mixed(
                            faded(cut(pitched(&blast, 0.7), 1.6), 0.015, 0.8),
                            &burst(0.35, 1.3, 800.0),
                            0.0,
                            1.0,
                        ),
                        0.98,
                    ),
                ),
                (
                    "from-0x1a-hum-only",
                    levelled(
                        mixed(
                            mixed(
                                burst(0.35, 1.3, 800.0),
                                &buzz(high_passed(pitched(&hum, 1.5), 800.0), 0.5, 55.0),
                                0.0,
                                0.7,
                            ),
                            &burst(0.7, 0.7, 2500.0),
                            0.0,
                            0.8,
                        ),
                        0.98,
                    ),
                ),
            ],
        },
        Stage {
            name: "open-body",
            // A loop, low under everything while the gate stands open.
            takes: vec![
                (
                    "low-hum",
                    levelled(looped(low_passed(pitched(&hum, 0.4), 900.0), 0.4), 0.7),
                ),
                (
                    "two-lows",
                    levelled(
                        looped(
                            mixed(
                                low_passed(pitched(&hum, 0.25), 700.0),
                                &low_passed(pitched(&hum, 0.5), 1400.0),
                                0.0,
                                0.6,
                            ),
                            0.4,
                        ),
                        0.7,
                    ),
                ),
                (
                    "low-throb",
                    levelled(
                        looped(
                            trembling(low_passed(pitched(&hum, 0.33), 800.0), 7.3, 0.5),
                            0.4,
                        ),
                        0.7,
                    ),
                ),
            ],
        },
        Stage {
            name: "ground-strike",
            takes: vec![
                // The user's pick, then its neighbours, then the zap as it
                // was before it was raised and lengthened.
                ("zap-up-4-semitones-1.3x-length", struck(4.0, 1.3)),
                ("zap-up-2-semitones-1.3x-length", struck(2.0, 1.3)),
                ("zap-up-6-semitones-1.3x-length", struck(6.0, 1.3)),
                ("zap-up-2-semitones-1.6x-length", struck(2.0, 1.6)),
                ("zap-up-4-semitones-1.6x-length", struck(4.0, 1.6)),
                ("zap-up-6-semitones-1.6x-length", struck(6.0, 1.6)),
                (
                    "zap-from-0x08-burst-0x38-thump-as-round-3",
                    struck(0.0, 1.0),
                ),
                (
                    "zap-from-0x26-burst-0x41-puff",
                    levelled(
                        mixed(
                            buzz(pitched(&zap, 1.2), 0.13, 110.0),
                            &soft(&puff, 1.0, 0.22, 400.0),
                            0.0,
                            0.2,
                        ),
                        0.9,
                    ),
                ),
                (
                    "zap-from-0x1a-hum",
                    levelled(
                        mixed(
                            buzz(high_passed(pitched(&hum, 2.2), 700.0), 0.14, 120.0),
                            &burst(0.6, 0.3, 500.0),
                            0.0,
                            0.6,
                        ),
                        0.9,
                    ),
                ),
            ],
        },
        Stage {
            name: "crossing-surge",
            takes: vec![
                // The user's pick: no thump. Its own flutter measured none;
                // what fluttered at a crossing was the open body under it.
                ("swell-kept-no-thump", kept(crossing.clone())),
                (
                    "swell-kept-thump-from-0x38",
                    kept(mixed(crossing, &soft(&thud, 0.8, 0.5, 180.0), 0.3, 0.6)),
                ),
            ],
        },
        Stage {
            name: "closing-implosion",
            // Round 2's third (the hiss drawn in, the puff's low pop), its
            // end made to last, three ways.
            takes: vec![
                (
                    "a-hiss-suck-long-pop",
                    levelled(
                        mixed(suck(pitched(&hiss, 0.6), 0.4), &long_pop(&puff), 0.4, 0.5),
                        0.95,
                    ),
                ),
                (
                    "b-hum-suck-long-pop",
                    levelled(
                        mixed(suck(pitched(&hum, 1.2), 0.4), &long_pop(&puff), 0.4, 0.5),
                        0.95,
                    ),
                ),
                (
                    "c-hiss-suck-pop-hum-tail",
                    levelled(
                        mixed(
                            mixed(
                                suck(pitched(&hiss, 0.6), 0.4),
                                &soft(&puff, 0.8, 0.25, 300.0),
                                0.4,
                                0.5,
                            ),
                            &faded(cut(pitched(&hum, 1.2), 0.9), 0.03, 0.8),
                            0.4,
                            0.3,
                        ),
                        0.95,
                    ),
                ),
            ],
        },
    ]
}

/// The sounds that play: each stage's first take, but the sparks', which
/// are silent.
struct Sounds {
    charge: Arc<DecodedSound>,
    breach: Arc<DecodedSound>,
    body: Arc<DecodedSound>,
    strike: Arc<DecodedSound>,
    crossing: Arc<DecodedSound>,
    snap: Arc<DecodedSound>,
    /// Retail's hum, as its voices hold it.
    hum: Arc<[i16]>,
}

/// The gates' sound, from the effects' state each frame.
#[derive(Default)]
pub struct GateSound {
    /// None until a world with a gate is heard; then whether the game's
    /// sounds could be read.
    sounds: Option<Option<Sounds>>,
    heard: u64,
    charge: bool,
    body: bool,
    shots: u32,
    shot_active: bool,
    turn: u64,
}

impl GateSound {
    /// Make the gates' sounds from the game's own in `resident`, the first
    /// time a world with a gate is heard.
    pub fn prepare(&mut self, resident: &crate::ResidentRuntime) {
        self.sounds.get_or_insert_with(|| {
            let sources = SOURCES
                .iter()
                .map(|&slot| PlatformAudio::retail_pcm(resident, slot))
                .collect::<Option<Vec<_>>>()?;
            let source = |slot: u16| {
                sources[SOURCES
                    .iter()
                    .position(|&one| one == slot)
                    .expect("a source")]
                .clone()
            };
            let hum = source(HUM);
            let mut takes = stages(source)
                .into_iter()
                .filter(|stage| stage.name != "spark-crackle")
                .map(|mut stage| decoded(stage.takes.swap_remove(0).1));
            let mut next = || takes.next().expect("six stages");
            Some(Sounds {
                charge: next(),
                breach: next(),
                body: next(),
                strike: next(),
                crossing: next(),
                snap: next(),
                hum: hum.into(),
            })
        });
    }

    /// Bring the gates' sound to `effects` (none: outside play except the
    /// map, or the port's sound off). Its voices keep going in the
    /// in-world menu and the map.
    pub fn update(&mut self, effects: Option<&GateEars>, audio: &mut PlatformAudio) {
        let Some(effects) = effects.filter(|effects| !effects.heard.is_empty()) else {
            self.quiet(audio);
            self.heard = effects.map_or(0, |effects| effects.cue_count);
            return;
        };
        let Some(Some(sounds)) = &self.sounds else {
            return;
        };
        audio.hush_effect(Some(sounds.hum.clone()));
        let [right, ahead] = effects
            .listener
            .unwrap_or([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        // Where a sound `at` from the eye is heard: its gain by distance,
        // its pan, and its aim for headphones.
        let placed = |at: [f32; 3]| {
            let far = (at[0] * at[0] + at[1] * at[1] + at[2] * at[2])
                .sqrt()
                .max(1.0);
            let side = (at[0] * right[0] + at[1] * right[1] + at[2] * right[2]) / far;
            let front = (at[0] * ahead[0] + at[1] * ahead[1] + at[2] * ahead[2]) / far;
            // Near the gate it is all around.
            let wide = (far / 300.0).min(1.0);
            let gain = (1.0 - far / REACH).max(0.0);
            (gain * gain, side * wide, [side * wide, front])
        };
        // The loops follow the nearest gate that sounds.
        let nearest = effects
            .heard
            .iter()
            .filter(|gate| gate.wake > 0.0 || gate.open > 0.0)
            .min_by(|a, b| placed(b.at).0.total_cmp(&placed(a.at).0));
        let (wake, open) = nearest.map_or((0.0, 0.0), |gate| (gate.wake, gate.open));
        let mut hold =
            |id: u32, on: &mut bool, sound: &Arc<DecodedSound>, level: f32, pitch: f32| {
                let Some(gate) = nearest.filter(|_| level > 0.0) else {
                    if std::mem::take(on) {
                        audio.stop_ambience(AmbienceStop::Voice(id));
                    }
                    return;
                };
                let (gain, pan, aim) = placed(gate.at);
                if !std::mem::replace(on, true) {
                    audio.play_ambience(id, sound.clone(), true, level * gain, pan);
                    audio.effect_ambience(id);
                    audio.keep_ambience(id);
                    audio.send_ambience(id, SEND);
                }
                audio.steer_ambience(id, level * gain, pan);
                audio.aim_ambience(id, aim);
                audio.pitch_ambience(id, pitch);
            };
        hold(
            CHARGE_VOICE,
            &mut self.charge,
            &sounds.charge,
            wake * wake,
            0.6 + 1.2 * wake,
        );
        // Steady: following the light's flicker and jumping at a crossing
        // it fluttered, and beat against the crossing's own sound.
        let close = nearest.map_or(0.0, |gate| gate.close);
        hold(
            BODY_VOICE,
            &mut self.body,
            &sounds.body,
            0.9 * open,
            1.0 + 0.8 * close,
        );
        // The moments not yet heard.
        let fresh = effects
            .cue_count
            .saturating_sub(self.heard)
            .min(effects.cues.len() as u64);
        self.heard = effects.cue_count;
        for cue in &effects.cues[effects.cues.len() - fresh as usize..] {
            self.turn += 1;
            let vary = |salt: u64| unit(hash(self.turn) ^ salt);
            let (sound, level, pitch) = match cue.kind {
                // The sparks are silent.
                CueKind::Tick => continue,
                CueKind::Breach => (&sounds.breach, 1.0, 1.0),
                CueKind::Strike => (&sounds.strike, 0.8, 0.9 + 0.25 * vary(2)),
                CueKind::Crossing => (&sounds.crossing, 0.9, 1.0),
                CueKind::Snap => (&sounds.snap, 0.9, 1.0),
            };
            let (gain, pan, aim) = placed(cue.at);
            if gain * level < 0.002 {
                continue;
            }
            let id = BODY_VOICE + 1 + self.shots % SHOT_VOICES;
            self.shots += 1;
            self.shot_active = true;
            audio.play_ambience(id, sound.clone(), false, level * gain, pan);
            audio.effect_ambience(id);
            audio.keep_ambience(id);
            audio.send_ambience(id, SEND);
            audio.aim_ambience(id, aim);
            audio.pitch_ambience(id, pitch);
        }
    }

    /// Stop the gates' sound and let retail's hum sound again.
    fn quiet(&mut self, audio: &mut PlatformAudio) {
        if std::mem::take(&mut self.charge) {
            audio.stop_ambience(AmbienceStop::Voice(CHARGE_VOICE));
        }
        if std::mem::take(&mut self.body) {
            audio.stop_ambience(AmbienceStop::Voice(BODY_VOICE));
        }
        if std::mem::take(&mut self.shot_active) {
            for slot in 0..SHOT_VOICES {
                audio.stop_ambience(AmbienceStop::Voice(BODY_VOICE + 1 + slot));
            }
        }
        audio.hush_effect(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for the game's sounds: a buzz for the hum, a dying burst
    /// of noise for each of the others.
    fn source(slot: u16) -> Vec<i16> {
        if slot == HUM {
            return (0..30_000)
                .map(|frame| (((frame * 37) % 441) as f32 / 441.0 * 16000.0 - 8000.0) as i16)
                .collect();
        }
        (0..10_000)
            .map(|frame| {
                let noise = unit(frame as u64 ^ (u64::from(slot) << 32)) * 2.0 - 1.0;
                (noise * 20000.0 * (-(frame as f32) / 2000.0).exp()) as i16
            })
            .collect()
    }

    /// Every stage has a sound and at least one alternative; none is
    /// silent, clipped or absurdly long, and the loops meet their starts.
    #[test]
    fn every_stage_has_its_sound() {
        let stages = stages(source);
        assert_eq!(
            stages.iter().map(|stage| stage.name).collect::<Vec<_>>(),
            [
                "waking-charge",
                "spark-crackle",
                "breach-whoomp",
                "open-body",
                "ground-strike",
                "crossing-surge",
                "closing-implosion"
            ]
        );
        for stage in &stages {
            assert!(stage.takes.len() >= 2, "{}", stage.name);
            for (take, wave) in &stage.takes {
                let peak = peak(wave);
                assert!(peak > 0.3 && peak <= 1.0, "{} {take}: {peak}", stage.name);
                assert!(
                    wave.len() > 400 && wave.len() < 8 * RATE as usize,
                    "{} {take}",
                    stage.name
                );
            }
        }
        // A one-shot starts and ends in silence.
        let tick = &stages[1].takes[0].1;
        assert!(tick[0].abs() < 0.05 && tick[tick.len() - 1].abs() < 0.05);
    }

    /// The pitch moves the length; a loop loses the lap it folds in.
    #[test]
    fn the_processing_keeps_its_lengths() {
        let source: Wave = (0..22_050)
            .map(|frame| (frame as f32 * 0.1).sin())
            .collect();
        assert_eq!(pitched(&source, 1.0).len(), 44_100);
        assert_eq!(pitched(&source, 2.0).len(), 22_050);
        assert_eq!(looped(pitched(&source, 1.0), 0.1).len(), 44_100 - 4_410);
        assert_eq!(cut(pitched(&source, 1.0), 0.5).len(), 22_050);
    }

    /// Writes every take as a WAV under `INF_GATE_SOUNDS` from the game's
    /// own sounds, for choosing between them by ear:
    /// `INF_GATE_SOUNDS=dir cargo test -p inf-game --lib write_the_takes -- --ignored`
    /// (the game's data in `retail`).
    #[test]
    #[ignore = "writes files; needs the game's data"]
    fn write_the_takes() {
        let out =
            std::path::PathBuf::from(std::env::var("INF_GATE_SOUNDS").expect("INF_GATE_SOUNDS"));
        let (resident, _, _) =
            crate::test_worlds::offline_world(5, crate::terrain_runtime::TerrainSpacing::Units128);
        std::fs::create_dir_all(&out).unwrap();
        for stage in stages(|slot| PlatformAudio::retail_pcm(&resident, slot).expect("a source")) {
            for (index, (take, mut wave)) in stage.takes.into_iter().enumerate() {
                // The waking loop as the gate plays it: rising for three
                // and a half seconds.
                if stage.name == "waking-charge" {
                    let frames = (3.5 * RATE) as usize;
                    let mut at = 0.0_f32;
                    wave = (0..frames)
                        .map(|frame| {
                            let wake = frame as f32 / frames as f32;
                            let sample = wave[at as usize % wave.len()];
                            at += 0.6 + 1.2 * wake;
                            sample * wake * wake
                        })
                        .collect();
                } else if stage.name == "open-body" {
                    wave = wave
                        .iter()
                        .cycle()
                        .take(4 * RATE as usize)
                        .copied()
                        .collect();
                }
                let pick = match (stage.name, index) {
                    ("spark-crackle", _) => "-NOT-PLAYED",
                    (_, 0) => "-PICKED",
                    _ => "",
                };
                let path = out.join(format!("{}-{}-{take}{pick}.wav", stage.name, index + 1));
                let data: Vec<u8> = decoded(wave)
                    .samples
                    .iter()
                    .flat_map(|sample| sample.to_le_bytes())
                    .collect();
                let mut file = Vec::new();
                file.extend_from_slice(b"RIFF");
                file.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
                file.extend_from_slice(b"WAVEfmt ");
                file.extend_from_slice(&16_u32.to_le_bytes());
                file.extend_from_slice(&1_u16.to_le_bytes());
                file.extend_from_slice(&1_u16.to_le_bytes());
                file.extend_from_slice(&44_100_u32.to_le_bytes());
                file.extend_from_slice(&88_200_u32.to_le_bytes());
                file.extend_from_slice(&2_u16.to_le_bytes());
                file.extend_from_slice(&16_u16.to_le_bytes());
                file.extend_from_slice(b"data");
                file.extend_from_slice(&(data.len() as u32).to_le_bytes());
                file.extend_from_slice(&data);
                std::fs::write(path, file).unwrap();
            }
        }
    }
}
