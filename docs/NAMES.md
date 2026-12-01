# Names: what the numbered and offset-named items are

Much of `inf-game` still carries the names it had while it was being
reverse-engineered: classes called `selector62`, fields called `words_8e_92`.
This file says what each of them is, and what it is renamed to. It is also a
reading aid. If you meet `Selector35State` or `word_b4` in the code or in
`docs/re/`, look it up here.

Retail addresses stay as references (`00463F60`, `+B4`). Only the names change.

How to read the tables:

- **Class** is the number the retail constructor switch (`004603B0`) uses.
  Throughout the code and notes it is called a "selector".
- **Offset** is the byte offset into the retail object, written `+B4`.
- Confidence: **sure** means the retail notes or a code comment says so
  directly. **inferred** means the name follows from several observed uses.
  **unknown** means no note says what it is. Unknown items keep their number
  or offset until someone proves a meaning. Do not guess.

Counts of uses come from a grep over `crates/` (tests included), taken on
`staging` at `054c547`.

## 1. Conventions for renamers

1. **Keep the retail reference.** A renamed item gets a doc comment with its
   retail offset or address, in this shape:
   `/// +8E..+92 (retail): velocity, three signed WORDs.` For a class:
   `/// Class 62 (constructor 00463F60, table 00526DC8): the Alien Brain's attack.`
2. **Names.** `snake_case` for modules, functions and fields, `CamelCase` for
   types, `SCREAMING_SNAKE_CASE` for constants, as in AGENTS.md. A type
   `Selector62State` becomes `AlienAttackState`, a function
   `tick_selector77` becomes `tick_eye`, a test
   `selector12_and13_retain_command23...` becomes
   `scientist_and_class13_retain_command23...`. Replace only the number part;
   the suffix (`State`, `Host`, `Error`, `Request`, `_tests`) stays.
3. **Unknown classes keep the number**, spelled `class_NN` / `ClassNN` in new
   names (`class_23`, `Class23State`), so a reader sees at once that nothing is
   known. Do not invent a role.
4. **Modules.** Rename the file or directory with `git mv` and update the
   parent's `mod` line. Keep the layout free of `#[path]` attributes: do not add
   any. There are 471 existing `#[path = "..._tests.rs"]` lines; when you rename
   a module, update the ones that point at it, and leave unrelated ones alone.
   A `foo_tests.rs` file follows `foo.rs`.
5. **Tests** follow their subject: `selector62_tests.rs` is
   `alien_attack_tests.rs`, and test function names get the same replacement
   as rule 2.
6. **Comments use plain words.** Say "the Alien Brain's attack", not "selector
   62". Say "velocity", not "`+8E` WORDs". Retail shorthand is allowed only
   inside the retail reference (`/// +8E..+92 (retail)`). Where a note says a
   class is "owned" by a function at `0047xxxx`, say what the function does
   and keep the address in parentheses. Keep `docs/re/` links working: when a
   linked source path changes, edit the link in the same commit.
7. **Do not rename these**:
   - Fixture file names and JSON keys under `crates/inf-game/tests/fixtures/`.
     They are the retail receipts and carry their own hashes. When a test reads
     a key such as `case["word_144"]`, keep the key and rename only the Rust
     side. Test-local `#[derive(Deserialize)]` structs whose fields mirror a
     fixture key (for example in `behavior_resource/*_tests.rs`) need
     `#[serde(rename = "word_28")]` to keep reading the file.
   - Names that mirror the retail save or network formats (`save.rs`
     `owner_a4`, `network/` wire fields). They are record layouts, not
     actor fields.
   - The doc files `docs/re/SELECTOR*_RUNTIME.md` and `FAMILY*_RUNTIME.md`
     keep their file names (they are linked from many places and are the
     retail notes). Edit their text only for links.
   - The *model-callback selectors* (see Risks). A "selector 3" in
     `model_callback`, `model_custom_vertex` or in a comment about "model
     selectors 3..8" is a query code, not a class.
8. **`inf-formats`**: its public items are used by `inf-game`, `inf-extract`
   and `inf-viewer`. Rename `Selector34ConstructorPayload`-style types
   (about 14 `Selector…`/`Family…Payload` types) only in a separate commit
   that updates all users and touches nothing else, and only after the
   `inf-game` renames have landed. Field names of retail-record views stay.
9. **Behaviour must not change.** Each commit is rename-only (comments and
   identifiers). Run `cargo check --workspace --release` per commit and the
   `inf-game` lib tests for the touched unit before handing over.
10. **Retail class numbers stay visible.** The class table below is the
    single source; renamed doc comments carry the number so a grep for
    "class 62" still finds the item.

## 2. Actor classes

The proposed name is the module/function prefix (`snake_case`) and the type
prefix (`CamelCase`). Addresses are the retail constructor. "Files" lists the
current module path under `crates/inf-game/src/object_runtime/` (a leading
`d/` stands for `actor/derived/`, `a/` for `actor/`).

### 2.1 Named classes

| Class | Proposed name | What it is in the game | Retail | Files | Confidence |
| ---: | --- | --- | --- | --- | --- |
| 2 | `acam_vehicle` / `AcamVehicle` | The player's ACAM vehicle (buggy, truck, hover, VTOL, skimmer modes) | `004156E0`, 0x5C4 bytes, `00520860` | `d/selector2*` (21k lines), `model_custom_vertex/selector2.rs` | sure |
| 9 | `vehicle_unit` / `VehicleUnit` | The family's own class; places the allied assault craft and the cargo trucks | `004236D0` family | `d/family4236d0*`, `d/family_dying/selector9_tests.rs` | sure (role), name inferred |
| 10 | `walker` / `Walker` | Legged creature (the Mydons, Nemian base); legs, walker tick | `00425190`, `00520CC8` | `d/selector10*` | sure |
| 11 | `turret` / `Turret` | Gun turret that retires when its gate opens | `004014F0`, `0051F080` | `d/selector11*` | sure |
| 12 | `scientist` / `Scientist` | Scientist (also named for pilots in one note: confirm); owns a grant set | `00467070`, `00527058` | `d/selector12*` | inferred |
| 14 | `world_pickup` / `WorldPickup` | Pickup placed by a world | `0046D840`, `00527208` | `pickup/` | sure |
| 15 | `factory` / `Factory` | The factory and its shop screens ("Enemy Factory" variant) | `0042E250`, `00521940` | `a/selector15*` | sure |
| 16 | `world_camera` / `WorldCamera` | The world camera actor | `0040F590`, `005204D0` | `a/selector16*` | sure |
| 17 | `prison_unit` / `PrisonUnit` | The Prison Unit | `0046E120`, `005272A0` | `a/selector17*` | sure |
| 18 | `force_field` / `ForceField` | Force Field dome over a site | `00476750`, `005279E0` | `a/selector18*` | sure |
| 21 | `nemian` / `Nemian` | Nemian: a walker with two swings | `00405590`, `0051F7A8` | `d/selector21_tests.rs`, `d/selector10*` | sure |
| 22 | `fading_visual` / `FadingVisual` | A visual that fades out (`exwave4` shock wave) | `0042DBE0`, `00521830` | `selector22/` | sure (role) |
| 25 | `missile` / `Missile` | Missile fired by the launchers (weapon row 5) | `00455560` family, `00525B88` | `a/behavior_resource/missile.rs` | sure |
| 26 | `grenade` / `Grenade` | The ACAM's grenade | family `00455560`, `005268AC` | `a/behavior_resource/grenade26*` | sure |
| 27 | `sticky_charge` / `StickyCharge` | Row-12 charge that sticks to an enemy and detonates | `00525848` | `a/behavior_resource/charge27*` | inferred |
| 28 | `missile` (ACAM variant) | The ACAM's missile (weapon row 4); shares the missile code with 25 | `005259E8` | same | sure |
| 29 | `bomb` / `Bomb` | The Bomb | `00458CA0` | `a/behavior_resource/bomb29*` | sure |
| 30 | `warpgate` / `Warpgate` | Warpgate; ends the world or links to another gate | `0048B170`, base `0040D800` | `a/selector30*` | sure |
| 31 | `laser` / `Laser` | The ACAM's Lasers (weapon row 2) | `00485480` | `a/behavior_resource/laser31*` | sure |
| 32 | `cannon_shot` / `CannonShot` | The ACAM's default cannon shot | `00485F50` | `a/behavior_resource/shot32*` | sure |
| 34 | `pership` / `Pership` | Allied ship; the retail model is called `pership` (expansion of the name unknown); drags a trail ribbon | `00433B20`, `00521EAC` | `d/selector34*` | sure (role); name is the retail model name |
| 35 | `alien_ship` / `AlienShip` | Flying alien ship (model 448); roams, follows trails | `0043D070`, `0052273C` | `d/selector35*` | sure |
| 36 | `tracked_tank` / `TrackedTank` | Tracked tanks (torq, deamont2, tankbot...) with tread children | `00481110`, `00527EE0` | `d/selector36*` | sure |
| 37 | `terrain_bridge` / `TerrainBridge` | Reshapes a terrain strip over time (Level 1 bridge) | `004099A0`, `0051FF54` | `a/selector37*` | sure |
| 38 | `mine` / `Mine` | The ACAM's mines | `00525914` | `a/behavior_resource/mine38*` | sure |
| 39 | `course_target` / `CourseTarget` | Destructible course target; also holds a Force Field up | `0043B6D0`, `00522398` | `a/selector39*` | sure |
| 40 | `banner` / `Banner` | Capture the Banner's banner | `0045B4A0`, `005260A0` | `a/selector40.rs` | sure |
| 41 | `banner_base` / `BannerBase` | Capture the Banner's base | table `005267E0` | `a/selector40.rs` | sure |
| 42 | `wake_trigger` / `WakeTrigger` | Placed trigger that wakes other actors | `00401020`, `0051F018` | `selector42*` | sure |
| 43 | `timed_spawner` / `TimedSpawner` | Timed spawner | `004541C0`, `00525730` | `selector43*` | sure |
| 44 | `falling_rock` / `FallingRock` | Falling rock | `00453E70`, `00525648` | `a/selector44*` | sure |
| 45 | `spawn_marker` / `SpawnMarker` | An arena's spawn marker | `0045BF00`, `0052616C` | `selector45*` | sure |
| 46 | `arena_territory` / `ArenaTerritory` | An arena's territory (Buggy Madness, Buggy Platforms) | `00475610`, `005278A0` | `selector46*` | sure |
| 47 | `siren` / `Siren` | The Siren | `0047FA40`, `00527CD4` | `a/selector47*` | sure |
| 48 | `altitude_ceiling` / `AltitudeCeiling` | Altitude ceiling zone | `0043C7F0`, `005225D0` | `selector48*` | sure |
| 49 | `seismic_stabiliser` / `SeismicStabiliser` | Seismic Stabiliser | `00476380`, `00527908` | `a/selector49*` | sure |
| 50 | `hint_trigger` / `HintTrigger` | Placed hint trigger | `0043FE60`, `00522888` | `selector50*` | sure |
| 52 | `mining_rig` / `MiningRig` | Portable mining rig | `004110E0`, `00526714` | `a/selector52*` | sure |
| 53 | `pickup_spawner` / `PickupSpawner` | Drops a pickup every few seconds | table `00526648` | `a/selector53*` | sure |
| 55 | `remote_beamer` / `RemoteBeamer` | The Remote Beamer | `00473D10`, `005274C4` | `a/selector55.rs` | sure |
| 56 | `receiver` / `Receiver` | The receiver (sibling of the Remote Beamer) | `00526530` | `a/selector55.rs` | sure |
| 57 | `powerball` / `Powerball` | The Powerball | `00526464` | `a/selector57*` | sure |
| 58 | `save_pad` / `SavePad` | Pad the player stops on to save the respawn point | `004753E0`, `00527838` | `selector58*` | sure |
| 59 | `boulders` / `Boulders` | The Boulders | `00405780`, `0051F900` | `a/selector59*` | sure |
| 60 | `objectives` / `Objectives` | The world's objective owner: its list of goals, their per-frame progress, and the command slots that drive them; spawns actors as goals advance | `00480800`, `00527DE8` | `d/selector60*` | sure |
| 61 | `pursuit_ship` / `PursuitShip` | The Pursuit Ship | `004128C0`, `00520700` | `a/selector61*` | sure |
| 62 | `alien_attack` / `AlienAttack` | The Alien Brain's attack | `00463F60`, `00526DC8` | `a/selector62*` | sure |
| 64 | `course_gate` / `CourseGate` | Course gate | `004407C0`, `00522A28` | `selector64*` | sure |
| 65 | `water_splash` / `WaterSplash` | Water splash | `0042DC60`, `0052187C` | `selector65/` | sure |
| 66 | `dying_effect` / `DyingEffect` | Temporary model and effect owner of a dying actor | `00405170` | `a/selector66/` | sure |
| 67 | `engine_trail` / `EngineTrail` | Ribbon trail behind each class-34 ship | `00486570`, `005286D8` | `selector67/` | sure |
| 68 | `cranial_implanter` / `CranialImplanter` | The Cranial Implanter (weapon row 7) | `00526398` | `a/behavior_resource/implant*` | sure |
| 69 | `barrier` / `Barrier` | Barrier (Defence Satellite gates link to it) | `005205D8` | `a/selector69*` | sure |
| 70 | `race` / `Race` | The race: racers, laps, grid | `0046E770`, `00527390` | `race.rs` | sure |
| 71 | `wrong_way_zone` / `WrongWayZone` | Tells a vehicle crossing against the course it goes the wrong way | `0046F7F0`, `005273DC` | `race.rs` | sure |
| 72 | `race_gate` / `RaceGate` | A race gate | `0046F9E0`, `00527428` | `race.rs` | sure |
| 73 | `ecm_unit` / `EcmUnit` | The ECM Unit | `005262CC` | `a/selector73*` | sure |
| 74 | `helniazine_zone` / `HelniazineZone` | Helniazine's zone | `00521764` | `a/selector74*` | sure |
| 75 | `furniture_marker` / `FurnitureMarker` | Marker for placed furniture | `004352F0`, `00522008` | `selector75*` | sure |
| 76 | `flamethrower` / `Flamethrower` | The ACAM's flamethrower (not an actor) | `00431ED0`, `00521A40` | `selector76*` | sure |
| 77 | `eye` / `Eye` | An eye on a stalk (world 19); the base of class 79 | `00407410`, `0051FBB0` | `d/selector77*`, `model_custom_vertex/selector77.rs` | inferred |
| 78 | `ending_director` / `EndingDirector` | The Alien Brain's ending director | `00406640`, `0051FA9C` | `a/selector78*` | sure |
| 79 | `linked_eye` / `LinkedEye` | The eyes in five linked pairs | `00408740`, `0051FC8C` | `d/selector77/` | sure |
| 80 | `spawner_member` / `SpawnerMember` | A member raised by world 19's spawner | `00408FC0` | `d/selector77.rs` | sure |
| 81 | `slow_player_spawner` / `SlowPlayerSpawner` | World 19's spawner round a slow player | `00409250`, `0051FE44` | `selector81*` | sure |
| 82 | `bursting_boulder` / `BurstingBoulder` | A boulder that bursts after a delay | `00409890`, `0051FE88` | (inside `selector77` notes / tests) | sure |
| 83 | `sinking_ground` / `SinkingGround` | Ground patch that sinks and rises | `0043C300`, `00522570` | `selector83*` | sure |
| 84 | `capture_node` / `CaptureNode` | The Alien Brain's capture node | `0043C070`, `00522488` | `a/selector84*` | sure |
| 85 | `alien_brain` / `AlienBrain` | The Alien Brain | `00405F10`, `0051F9CC` | `a/selector85*` | sure |
| 86 | `particle_emitter` / `ParticleEmitter` | Nonvisual particle emitter | `0042DE50` | `selector86/` | sure |
| 87 | `map_annotation` / `MapAnnotation` | Map annotation node | `00528AB0` | `map_annotation/` | sure |
| 88 | `intro_stage` / `IntroStage` | Intro-sequence stage actor (attached to the camera factory) | `00443890`, `00524AC0` | `a/selector88/` | inferred |
| 89 | `dropped_pickup` / `DroppedPickup` | A pickup a dying actor drops; it lasts 10 s (timer at `+58`) | `0046E060`, `00527254` | `d/selector89*` | sure (role) |
| 90 | `cinematic_helper` / `CinematicHelper` | Cinematic movement helper | `00462660`, `00526B50` | `a/selector90/` | sure |
| 91 | `powerball_ball` / `PowerballBall` | Powerball's ball | `004027E0`, `0051F1E0` | `a/selector91*` | sure |
| 92 | `powerball_goal` / `PowerballGoal` | Powerball's goal | `00403EC0`, `0051F2B0` | `race.rs` (listed there) | sure |
| 93 | `attract_demo_actor` / `AttractDemoActor` | The demo actor of the attract cycle (constructor 93) | `00440010`, `005228F0` | `a/selector93/`, `selector93_factory*` | sure |
| 94 | `banner_launcher` / `BannerLauncher` | Capture the Banner's missile launcher | `004458E0`, `00524E20` | `selector94*` | sure |

Count: 77 class numbers named in the table above (25 and 28 share one module).

### 2.2 Unknown classes (keep the number)

| Class | What is known | Names to use |
| ---: | --- | --- |
| 6 | The plain actor the furniture caller builds; its shared table `00527C00` is the "shared actor". Role beyond "plain actor" not named | `plain_actor` / `PlainActor` (inferred from `SHARED_ACTOR_FACTORY.md`) |
| 7, 33 | Share the `00425E60` final constructor; 7 resolves a source-row index | unknown: `class_7`, `class_33` |
| 13 | Same query words as class 12, no admitted constructor, placed in no world | unknown: `class_13` |
| 23 | Member of the `0040D800` structure family, nothing more | unknown: `class_23` |
| 51 | Has a route node and a group list (`0051F658`); role not recorded | unknown: `class_51` |

6 class numbers are still unknown (6, 7, 33, 13, 23, 51). Class 6 has a
descriptive name, but its role is only "the plain shared actor". Classes 0,
1, 3 and 8 occur only as model-query selectors or frontend objects, not as
actor classes. See Risks.

### 2.3 Class families and shared prefixes

The `familyXXXXXX` names are retail base-class constructors, not classes.

| Current | Proposed | What it is | Used by |
| --- | --- | --- | --- |
| `Family428650` / `family428650` (1,345 uses) | `AiUnit` / `ai_unit` | The unit base that owns home position, behavior descriptors, target handles; the "shared AI mover" | classes 9, 10, 12, 21, 34, 35, 36 |
| `Family4236d0` / `family4236d0` (552) | `GroundUnit` / `ground_unit` | Vehicle, walker and tank base with the terrain probe cache | 9, 10, 21, 36 |
| `Family429e20` / `family429e20` (338) | `ProbeUnit` / `probe_unit` | The probe-owning sibling (owns the terrain probe) | 12, 4236d0 family |
| `004293D0` prefix (no type) | `FlyerPrefix` | The scalar prefix used by 34 and 35 | 34, 35 |
| `Family455560` / `family455560` (120) | `Ordnance` / `ordnance` | Missile, grenade, mine, bomb, charge and implanter base | 25-29, 38, 68 |
| `Family40d800` / `family40d800` (92) | `Structure` / `structure` | The "structure" base: factory, warpgate, bridge, course target, siren, stabiliser | 15, 23, 30, 37, 39, 47, 49 |
| `Family485f50` | `Shot` / `shot` | The ACAM shot base (cannon, lasers) | 31, 32 |
| `FamilyHelper482ff0` | `UnitHelper482ff0` | Allocation the family keeps at `+218`; role unknown | AiUnit |
| `Family`-prefixed machinery (`FamilyDying*`, `FamilyAttack*`, `FamilyTarget*`...) | keep | "Family" is plain English here (the AI family) | keep the word, drop nothing |

The family-addressed names in `inf-formats` (`Family4236d0Payload`,
`Family425190Payload`, `Family467070Payload`, `Family40d950Payload`) map to
`GroundUnitPayload`, `WalkerPayload`, `ScientistPayload` (467070 is class 12)
and `StructurePayload`.

### 2.4 Module renames (files and directories)

Apply the table in 2.1 to every path segment `selectorNN`; examples:

| Current | Proposed |
| --- | --- |
| `actor/derived/selector2/` (+ `selector2.rs`) | `actor/derived/acam_vehicle/` |
| `actor/derived/selector10_helper/` | `actor/derived/walker_helper/` |
| `actor/derived/selector12_descriptor_changes/` | `actor/derived/scientist_descriptor_changes/` |
| `actor/derived/family_selection/selector12.rs` | `actor/derived/family_selection/scientist.rs` |
| `actor/derived/family4236d0/` | `actor/derived/ground_unit/` |
| `actor/derived/family428650.rs` | `actor/derived/ai_unit.rs` |
| `actor/derived/family429e20.rs` | `actor/derived/probe_unit.rs` |
| `actor/family40d800.rs` | `actor/structure.rs` |
| `actor/selector62.rs` | `actor/alien_attack.rs` |
| `selector67/` | `engine_trail/` |
| `session_platform/world_actor_update/selector35.rs` | `.../alien_ship.rs` |
| `selector93_factory.rs` | `attract_demo_factory.rs` |
| `actor/behavior_resource/grenade26.rs` | `grenade.rs` (the digit goes) |
| `actor/behavior_resource/mine38.rs` | `mine.rs` (same for `bomb29`, `charge27`, `laser31`, `shot32`) |

Enum variants and constants follow: `DerivedActorClass::Selector77(state)`
becomes `DerivedActorClass::Eye(state)`; `SELECTOR60_…` constants become
`PLACEMENT_SPAWNER_…`.

## 3. Offset-named fields

Counts are uses across `crates/`. "Scope" names the record the field lives
in. The same offset means different things in different classes, so a rename
applies to a (record, offset) pair, never to the bare name. Where a field
name is shared by several records (`word_10`, `byte_03`), take it from the
scope column.

Names in `code font` are proposed Rust names; keep a doc comment with the
offset. "keep" means no note says what it is: leave the current name.

### 3.1 The shared actor record (`ActorState`, constructor `0047A7A0`)

Defined in `object_runtime/actor.rs`; used by all classes.

| Current | Offset | Proposed | Meaning | Uses | Confidence |
| --- | --- | --- | --- | ---: | --- |
| `words_8e_92` | `+8E..+92` | `velocity` | Linear velocity, three signed WORDs (`0047B510` adds impulses into it) | 509 | sure |
| `words_94_9c` | `+94..+9C` | `spin` | Angular velocity, three DWORDs (`0047B470`) | 122 | sure |
| `word_b4` | `+B4` | `team` | Team / classification (0..18), indexes the per-team task table and statistics | 421 | sure |
| `word_c4` | `+C4` | `life_state` | Lifecycle state (3 = alive, constructor default) | 345 | sure |
| `word_28` | `+28` | `size` | Object size (radius-like), used in creation positions | 300 | sure |
| `word_74` | `+74` | `size_eighth` | `size >> 3`, stored by post-initialisation | 122 | sure |
| `word_8c` | `+8C` | `mass` | Mass (`+8C >> 6` in the force maths) | 61 | inferred |
| `word_7a` | `+7A` | `grant_id` | Grant this actor gives (values above 174 are zeroed) | 61 | sure |
| `byte_78` | `+78` | `death_index` | Retirement serial; `0xFF` initially | 53 | sure |
| `word_c8`, `word_ca` | `+C8`, `+CA` | keep | Timed-damage / trail fields (`+CA = 55` is the hit colour) | 75, 37 | inferred |
| `word_cc`, `word_ce` | `+CC`, `+CE` | keep | Damage accumulators read by the retaliation code | 53, 58 | unknown |
| `byte_d0` | `+D0` | `mode_byte` | Stored by the mode command `00427670`; flag 0 policy | 38 | inferred |
| `word_6c` | `+6C` | keep | Flag word (a bit is copied to `+160`; `unknown_6c` is its stack residue) | 57 | unknown |
| `byte_7c`, `byte_7d` | `+7C`, `+7D` | `retaliation_7c`, `retaliation_7d` | Retaliation byte pair of the nearby scan | 18, 6 | inferred |
| `word_80` | `+80` | `cooldown_until` | Signed clock for the retaliation cooldown | 10 | inferred |
| `owner_handle` | `+88` | `owner_handle` | Already named | – | – |
| `capture_handle_70` | `+70` | `capture_source` | Handle published by a capture | 24 | sure |
| `capture_flags_d4` | `+D4` | `flags_before_capture` | Flags saved at capture | 20 | sure |
| `flash_far_color_b8`, `flash_near_bc`, `flash_far_c0` | `+B8..+C0` | `flash_color`, `flash_near`, `flash_far` | Flash parameters stored by `0047DEA0` | 15 | sure |
| `word_d8`, `word_dc`, `word_e0`, `word_e4` | `+D8..+E4` | keep | `+D8` starts at 100000, `+E4` at 4; roles not named | 5 each | unknown |
| `health`, `maximum_health` | `+A0`, `+A2` | – | Already named | – | – |

### 3.2 The derived actor record (`DerivedActorState`, constructor `00425E60`)

Defined in `object_runtime/actor/derived.rs`.

| Current | Offset | Proposed | Meaning | Uses | Confidence |
| --- | --- | --- | --- | ---: | --- |
| `word_138` | `+138` | `health_percent` | Ratio * 100 published by `00426270`; role in selector 2 differs | 51 | inferred |
| `byte_13c`, `byte_13d` | `+13C/+13D` | keep | Unwritten flag bytes | 29 | unknown |
| `behavior_140` | `+140` | `behavior` | The actor's behavior state | – | sure |
| `word_144` | `+144` | `delay` | Signed delay between steps (physics mask `1F`); synced over the network | 153 | inferred |
| `target_148` | `+148` | `target` | Primary target | 360 | sure |
| `word_14c` | `+14C` | `target_distance` | Distance to the target, compared with `+164` | 122 | inferred |
| `word_150` | `+150` | `target_status` | Target status count (`>= 3` is "retarget") | 104 | inferred |
| `target_154` | `+154` | `secondary_target` | Secondary target | 90 | sure |
| `word_158` | `+158` | `secondary_distance` | Distance to the secondary target | 88 | sure |
| `word_15c` | `+15C` | `secondary_far` | Set when the secondary is beyond half the radius | 87 | inferred |
| `byte_160` | `+160` | keep | Low bit of `+6C`; role unnamed | 67 | unknown |
| `word_164` | `+164` | `radius` | Engagement radius (2500 for the trucks) | 141 | sure |
| `sound_168` | `+168` | `engine_sound` | Looping engine sound | – | sure |
| `word_16c`, `word_170` | `+16C/+170` | `engine_scale_a`, `engine_scale_b` | Engine scales (zeroed without contact) | 47, 55 | inferred |
| `word_174`, `word_178`, `word_17a` | `+174..+17A` | keep | Roles not named | 34, 37, 49 | unknown |
| `sound_words_17c_182` | `+17C..+182` | `sound_ids` | Sound ids (`+182` is the death sound) | – | sure |

### 3.3 The unit family (`Family428650State`, planned `AiUnitState`)

| Current | Offset | Proposed | Meaning | Uses | Confidence |
| --- | --- | --- | --- | ---: | --- |
| `word_184` | `+184` | `behavior_index` | Active behavior descriptor; `-1` = none | 135 | sure |
| `words_188_19c` | `+188..+19C` | `descriptor_words` | Per-descriptor scratch: elapsed `+188`, period `+18C`, reselection timer `+19C` | 262 | inferred |
| `count_1a0` | `+1A0` | `entry_count` | Number of handle entries | 87 | sure |
| `entries_1a4` | `+1A4` | `handle_entries` | Four 12-byte handle records | – | sure |
| `targets_1d4_1fc` | `+1D4..+1FC` | `target_slots` | Six target pointer/scalar pairs | – | sure |
| `words_1d8_200` | `+1D8..+200` | `target_scores` | Six target scores | 50 | sure |
| `words_204_208` | `+204/+208` | keep | Unknown pair | 92 | unknown |
| `word_20c` | `+20C` | `placement_reference` | Raw placement reference (a handle after load) | 64 | sure |
| `word_210` | `+210` | `placement_target` | The resolved referent | 34 | inferred |
| `word_214` | `+214` | keep | Starts 256; `(numerator << 10) / denominator` | 28 | unknown |
| `helper_218` | `+218` | `helper` | Allocation of `FamilyHelper482ff0` | – | sure |
| `word_21c` | `+21C` | `reselect_delay_micros` | `(draw & 0xFFFF) * 4 + 250000` microseconds | 26 | sure |
| `word_220`, `position_222` | `+220`, `+222` | `home_word`, `home_position` | Home position (XYZ at `+222`) | 41 | sure for `+222` |
| `word_228` | `+228` | `status` | Status table address (Dying `00530D3C`) | 92 | sure |
| `byte_22c` | `+22C` | `target_is_actor` | Set when the target resolved to an actor | 54 | sure |
| `word_22e` | `+22E` | `change_flags` | Flag word (bit 0, `8000`) | 203 | inferred |
| `word_230`, `word_234`, `byte_238` | `+230..+238` | keep | Flyer scalars (500, 512, 1) | 110, 61, 40 | unknown |
| `word_23c` / `rest_140` | `+23C` | keep | Retained H13 payload address | 42 | sure (what), unknown (use) |
| `word_240`, `word_244`, `bytes_240` | `+240..+244` | keep | `+240` is the payload speed table | 42, 26, 41 | unknown |
| `word_264`, `word_268`, `word_270` | `+264..+270` | keep | Class-specific: 4236d0 flags, walker helper, tank phase | 57, 40, 34 | unknown |

### 3.4 The vehicle (`Selector2State`, planned `AcamVehicleState`)

| Current | Offset | Proposed | Meaning | Uses | Confidence |
| --- | --- | --- | --- | ---: | --- |
| `dwords_1e8_1f4` | `+1E8..+1F4` | `mode_words` | `+1E8` current mode, `+1EC` ?, `+1F0` requested mode | 118 | sure for the two modes |
| `handles_1a4` | `+1A4` | `hold_slots` | Slots of the hold (carried actors) | 58 | sure |
| `words_188_194` | `+188..+194` | `drive_limits` | Sideways speed limit and skid | 42 | inferred |
| `dword_228` | `+228` | `draw_flag` | Written by the normal draw | 37 | inferred |
| `dword_238` | `+238` | `gear` | Gear (1 forced by a message) | 45 | sure |
| `dwords_220_224` | `+220/+224` | `turn_rate`, `turn_rate_smoothed_pair` | Turn rate | 54 | inferred |
| `dword_244` | `+244` | `turn_rate_smoothed` | Smoothed turn rate | 28 | sure |
| `dwords_250_25c` | `+250..+25C` | `pitch_state` | Pitch accumulator `+250`, rate `+258` | 48 | inferred |
| `byte_208` | `+208` | `headlights_on` | Headlights | 28 | sure |
| `byte_209` | `+209` | `near_water_surface` | `|Y - wave height| < 64` | – | sure |
| `bytes_20a_20c`, `word_20e`, `dwords_210_218` | `+20A..+218` | `weapon_switch` | Weapon switch animation and deployment | 26, 24, 39 | inferred |
| `byte_1c0` | `+1C0` | `special_view` | Special-view toggle | 33 | sure |
| `byte_11` | `+11` | keep | A behavior byte of the vehicle table | 48 | unknown |
| `dword_1fc` | `+1FC` | `track_phase` | Track phase | 30 | sure |
| `dwords_52c_530`, `dwords_538_554` | `+52C..+554` | `panel_timers`, `key_timers` | Open-panel timer and slide; key timers | 20, 35 | inferred |
| `dword_558`, `dword_564`, `dword_568`, `words_56c_570` | `+558..+570` | keep / `engine_load_*` | Engine load `+55C/+560`, smoothed pitch and volume `+564/+568` | 22, 21 | inferred |
| `dword_57c`, `dwords_580_584` | `+57C..+584` | `traction`, `burn_state` | Traction; burn timer `+580` | 25, 19 | sure |
| `dwords_59c_5a0`, `attacker_5a4`, `attacked_5a8` | `+59C..+5A8` | keep / `last_attacker`, `last_attacked_at` | Speed timer `+5A0`, attacker handle and clock | 19 | sure |
| `dwords_5ac_5b0` | `+5AC/+5B0` | `boost_timer_pair` | Boost countdown `+5AC` | 23 | sure |
| `handle_598` | `+598` | `banner_handle` | Banner the vehicle carries | 21 | sure |
| `dword_5c0` | `+5C0` | keep | Rises by 50000 up to 500000 | 25 | unknown |
| `handle_5dc` | game `+5DC` | `attract_demo_handle` | Game record, not the vehicle: the demo actor handle | 24 | sure |

### 3.5 Other records and classes

| Current | Scope | Offset | Proposed | Meaning | Uses | Confidence |
| --- | --- | --- | --- | --- | ---: | --- |
| `handle_04` | `targets/`, tests | `+04` | `actor_handle` | The actor handle stored in a target-table record | 244 | inferred |
| `word_10`, `word_08`, `word_04`, `word_0c`, `byte_10`, `byte_0c`, `byte_0d`, `byte_0e`, `byte_0f`, `byte_12`, `byte_13`, `word_14`, `word_06` | many small records (targets, behaviors, payload views) | – | keep | Record-local offsets whose meaning differs per record | 191, 171, 157, 99, 105, 59, 57, 35, 30, 19, 40, 41, 28 | unknown (per record) |
| `handle_d4`, `handle_d8` | player | `+D4`, `+D8` | `primary_actor_handle`, `remote_unit_handle` | The player's primary actor and its remote unit | 94, 98 | inferred |
| `dword_28`, `dword_34`, `dword_48`, `dword_50`, `dword_54` | player | – | keep | Player record scalars | 29, 34, 37, 47, 43 | unknown |
| `word_13c` / `word_140` | `family40d800` | `+13C/+140` | `capacity`, `stored_count` | Maximum and current stored count | 105, 105 | sure |
| `word_160` | factory (class 15) | `+160` | `shop_state` | 0 Options, 1 Facilities, 2 Energy, 3 build, 4 fitting, 5 grant, 6 recovery | 63 | sure |
| `word_184` | factory | `+184` | `product_kind` | Kind of the product | – | sure |
| `word_15c` | factory | `+15C` | `variant` | Alternate model / "Enemy Factory" | – | sure |
| `handle_188` | factory | `+188` | keep | Handle held by the shop | 42 | unknown |
| `words_168_174` | factory | `+168..+174` | keep | Shop words | 28 | unknown |
| `byte_160` | class 39 | `+160` | `countdown_seconds` | Seconds of the destruction countdown | – | sure |
| `target_148` | class 61 | `+148` | `follow_target` | The first player's unit being followed | – | sure |
| `byte_29d` | class 12 | `+29D` | `lacks_grant` | Set when the first player does not own the grant | 49 | sure |
| `word_198`, `word_19c`, `word_1a0`, `word_1a4`, `word_1ac`, `word_1ae` | classes 11, 60, 77 | – | keep | Per-class timers; `selector11` `+1A0 = 2000` | 61, 49, 52, 50, 41, 26 | unknown |
| `target_18c` | class 16 | `+18C` | `camera_target` | World camera target | 75 | inferred |
| `byte_187`, `word_180` | classes 16, 30 | – | keep | Class-local | 25, 25 | unknown |
| `word_170`, `word_16c` | class 37 | `+16C/+170` | keep | Bridge course words | 55, 47 | unknown |
| `byte_138`, `word_13a`, `word_13c`, `word_144`, `byte_14c..14e`, `byte_150`, `dword_148..150` | `behavior_resource` (ordnance) | – | `kind`, `seconds`, `timer`, … keep until the shot docs are read | `+138` kind, `+13A` seconds (`0x7D0`), `+13C` timer | 63, 75, 105, 153, 64, 53, 48, 25, 54, 49, 24 | inferred for `+138/+13A/+13C` |
| `word_22e`, `word_230`, `word_234`, `word_228` | class 35 descriptors | – | see 3.3 | – | – | – |
| `byte_14c` | ordnance | `+14C` | keep | Ordnance byte | 64 | unknown |
| `word_3c`, `word_36`, `word_20`, `word_40`, `word_44`, `dword_1c`, `flags_20`, `word_2c` | object/node records | – | keep | Node and common-object words (`flags_20`: object flags) | 48, 32, 31, 30, 29, 48, 35, 31 | unknown |
| `dword_12c`, `dword_144`, `dword_118`, `dword_70`, `owner_*` | object records, world | – | keep | World/level records; many belong to `world_mission` and `save` (not renamed) | 47, 47, 26, 26 | unknown |
| `handle_154`, `word_146`, `word_144`, `word_20e` | `network/sync` | – | keep | Wire sync fields, tied to the network format | 27, 25, 153, 24 | unknown |
| `dwords_120_128`, `bytes_13c_143`, `word_11c`, `byte_ed`, `byte_54` | object/world records | – | keep | Retail record layouts | 35, 38, 25, 24, 24 | unknown |
| `bytes_14_16` | tests | – | keep | Test data | 35 | unknown |

Total rows in 3.1 to 3.5: about 150 distinct (record, offset) pairs. About 70
get a proposed name; the rest keep the current name until the retail notes
say what they are.

### 3.6 Named constants that use the swapped words

`actor_record.rs` flags `VELOCITY` (`0x20`, `+94..+9C`) and `SPIN` (`0x40`,
`+8E..+92`) are the wrong way round compared with the retail meaning. When
the fields are renamed, rename the flags too (`VELOCITY` is `0x40`,
`+8E..+92`; `SPIN` is `0x20`, `+94..+9C`), along with `STILL` / `STILL_SPIN`.
The values on the wire do not change, only the names. The doc comments there
already record the mismatch.

### 3.7 Last base-constructor identifiers renamed in the documentation pass

| Old name | New name | Retail | What it is | Confidence |
|---|---|---|---|---|
| `WalkerHelperClass::Family445ae0` | `WalkerHelperClass::Plain` | constructor `00445AE0`, child `00445A70` | The walker helper of modes 0 to 3: 0x34 bytes, children without extra leg bytes | sure |
| `WalkerHelperClass::Family446bc0` | `WalkerHelperClass::Extended` | constructor `00446BC0` | The mode-4 helper (the Nemian's and the rhino's two extended legs): 0x38 bytes with the stride phase at +34 | sure |
| `WalkerHelperChildClass::Base445a70` / `Extended446bc0` | `Plain` / `Extended` | `00445A70` / `00446BC0` | The leg children of those two helpers; the extended one carries 36 more bytes at +50..+73 | sure |
| `Receiver::Family4270b0` | `Receiver::FamilyBase` | `004270B0` | The +98 shared by the derived and family bases and classes 10, 34, 35, 36 and 77: message 0xD raises the +17A decay timer | sure |
| `family40de70` (closure) | `base_default_reply` | `0040DE70` | The default +98 answer many classes fall back to: 0 for every code except 7 and 8, which the port does not own | sure |
| `ActorAllocationDwordCarry::Family19c` | `ReselectionTimer19c` | `00428650`, `004294A0` | The family's reselection timer at +19C, which the constructor never writes | sure |
| `ActorAllocationDwordCarry::Family18c` | `DescriptorPeriod18c` | `00428650`, `00427A70` | The family's descriptor period at +18C, which the constructor never writes | inferred |

## 4. Proposed split into work units

Sizes are lines of Rust (tests included). Hits are selector and offset names
in the unit. Every file is in exactly one unit.

| Unit | Scope | Lines | Hits |
| --- | --- | ---: | ---: |
| U1 foundation | `object_runtime/*.rs` top level and directories except `actor/`, `player*`, `race.rs`; `actor.rs`, `actor/derived.rs`, `actor_record.rs`; `model_custom_vertex/` (except `selector2.rs`) | ~75k | ~3.5k |
| U2 vehicle and player | `actor/derived/selector2*`, `model_custom_vertex/selector2.rs`, `object_runtime/player*`, `race.rs`, `vehicle_hud*`, `player_hud*`, `network/` | ~55k | ~3.2k |
| U3 ground units | `actor/derived/`: classes 9, 10, 12, 21, 36 (`selector10*`, `selector12*`, `selector36*`, `selector21_tests.rs`), `family4236d0*`, `family429e20.rs`, `family_*`, `terrain_probe*`, `probe_miss*` | ~35k | ~5k |
| U4 flyers, spawners, shared AI | `actor/derived/`: classes 11, 34, 35, 60, 77, 79, 80 and `family428650*`, `descriptor_*`, `behavior_*`, `target_producers`, `avoidance`, `contact`, `collision_guard`, `attack`, `update_prefix`, `kinematics`, `physics`, `player_drive`, `tests.rs` | ~40k | ~4.5k |
| U5 other actor classes | `object_runtime/actor/` outside `derived/` except `actor.rs`: all `selectorNN*`, `family40d800.rs`, `behavior*`, `behavior_resource*`, `damage*`, `capture`, `interactions`, `intro`, `grant_notification`, `allocation`, ... | ~80k | ~3k |
| U6 world and presentation | `session_platform/`, `process_*`, `world_*`, `software_scene/`, `briefing_*`, `scene_*`, `terrain_*`, `network_*`, all other `inf-game/src` files, `inf-game/tests/`; plus `inf-extract`, `inf-viewer`, `inf-inspect` follow-ups | ~380k, mostly untouched | ~2.5k |

If U6 is too large for one agent, split it along its top directories:
**U6a** `session_platform/` (55k lines, 1.7k hits) and **U6b** everything else.

Moves (`git mv`) never cross a unit boundary: a class module moves with its
unit. The module declarations (`mod x;`) live in the parent, so the parent
file belongs to the same unit as the module, or the child rename waits for
the parent's owner. Parent files that sit in a different unit than a child
need only a one-line `mod` edit; do those last, in the owner's rename commit
for the child.

### Ownership of cross-unit names

The rule: **the unit that defines a type renames it; everyone else follows
after it lands.** Because identifier swaps in other units' files are
mechanical, the owner sends them in a separate `names: follow <type>` commit
that changes identifiers only, rebased on the latest `main`.

| Name | Owner | Followers |
| --- | --- | --- |
| Shared actor fields (3.1, 3.2) | U1 | everyone |
| `ActorExtension`, `DerivedActorClass` variants, `ObjectClass` kinds | U1 | U2, U3, U4, U5, U6 |
| `AcamVehicle*` | U2 | U1, U6 (`session_platform`, `vehicle_hud`) |
| `Walker*`, `Scientist*`, `TrackedTank*`, `VehicleUnit*`, `GroundUnit*`, `ProbeUnit*` | U3 | U4 (shared descriptors), U5, U6 |
| `AiUnit*` (`Family428650*`), `AlienShip*`, `Pership*`, `Turret*`, `Objectives*`, `Eye*` | U4 | U3, U5, U6 |
| `Structure*` (`Family40d800`), class types in `actor/selectorNN*` | U5 | U1, U6 |
| `Selector…` names used in `inf-formats` | U5 (after everything else) | – |

### Order

1. **Wave 1: U1 alone.** It renames the shared record fields everywhere in
   one mechanical sweep (they are used in every unit), and the
   `ActorExtension` / `DerivedActorClass` variants. All other work builds on it.
2. **Wave 2: U2, U3, U4 in parallel.** Their module trees do not overlap.
   U3 and U4 share the shared AI machinery: U4 owns `family428650` and the
   `descriptor_*` files, so U3 waits for U4's `AiUnit` rename for the files
   that use it (a one-hour step), or U3 starts with the classes only.
3. **Wave 3: U5, U6 (and U6a/U6b).** They follow all the types from wave 2.
4. **Last: `inf-formats` and the other crates** (rule 8 of the conventions),
   then a final search for any `selector[0-9]` that is not a retail
   reference.

## 5. Risks

- **Overloaded "selector".** The word names three things: the constructor
  class number (this table), the *model-callback selector* (the query code
  an object's callback answers: selector 3 asks for the animated value; see
  `model_callback`, `model_custom_vertex`, `OBJECT_MODEL_CALLBACKS.md`), and
  the *command code*. The small numbers 0, 1, 3, 6, 7 and 8 collide with real
  class numbers (`selector 1` in `ACTOR_RUNTIME.md`: "selector 1 reads WORD
  `+270`" is the model selector). Rename a bare `selectorN` only when its
  comment or type talks about a class (a constructor, a final table, an actor
  list). When in doubt, leave it and ask.
- **Swapped velocity and spin.** In `actor_record.rs` the wire flags
  `VELOCITY` and `SPIN` are named after the opposite fields (3.6). The fields
  themselves are right in the retail notes: `+8E..+92` is linear velocity.
- **Fixture keys and serde.** About 60 test files derive `Deserialize`; those that read fixture JSON deserialize fixture
  JSON into structs that use offset names. Renaming them without
  `#[serde(rename)]` silently breaks the test's input.
- **`include_str!` paths and `#[path]`.** Tests load fixtures by path
  (`include_str!(concat!(env!("CARGO_MANIFEST_DIR"), ...))`). Fixture names do
  not change, so these stay valid. The 471 `#[path]` attributes must follow
  any renamed file or the crate stops compiling.
- **Names that look like classes but are not.** `Family…` types with no
  address (`FamilyDying`, `FamilyAttack`) are about the AI family and are not
  renamed.
- **Class 12 role.** The retail note names class 12 "scientists" once and
  "pilots, scientists" once. Confirm against `ACTOR_RUNTIME.md#selector-12`
  before the first commit; the type name `Scientist` assumes the former.
- **`pership`.** Kept as the retail model name because the expansion is not
  recorded. Do not rename it to "patrol ship" or "personnel ship".
- **Size of the diff.** The shared-record sweep touches roughly 355 files.
  Run it first, alone, with `cargo check` after, and merge it before others
  branch.
