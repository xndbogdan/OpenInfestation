use super::*;

/// A stage of flat ground at 100, which notes what it is asked to do or
/// refuses it, and where its one object stands.
#[derive(Default)]
struct Bare {
    loading: bool,
    refuses: bool,
    asked: Vec<String>,
    place: Option<[u16; 3]>,
}

impl Stage for Bare {
    fn loading(&self) -> bool {
        self.loading
    }
    fn ground(&self, _: [f64; 2]) -> Result<f64, String> {
        Ok(100.0)
    }
    fn camera(&self) -> Option<([f64; 3], [f64; 3])> {
        None
    }
    fn place_of(&self, _: ObjectId) -> Option<[u16; 3]> {
        self.place
    }
    fn direct(&mut self, order: Order, _: &mut Vec<ObjectId>) -> Result<Value, String> {
        if self.refuses {
            return Err("no".into());
        }
        self.asked.push(format!("{order:?}"));
        Ok(json!({}))
    }
}

/// A director over `orders` in a folder of its own.
fn directed(name: &str, orders: &str) -> (Director, PathBuf) {
    let folder = std::env::temp_dir().join(format!("inf-director-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("orders"), orders).unwrap();
    (
        Director::new(&folder.join("orders"), 16_000).unwrap(),
        folder,
    )
}

fn answers(folder: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(folder.join("orders.out")).unwrap();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// Every order the module's documentation shows is one the director takes,
/// and a field it does not know is refused.
#[test]
fn the_documented_orders_read() {
    let orders: Vec<_> = include_str!("director.rs")
        .lines()
        .filter_map(|line| line.strip_prefix("//! "))
        .filter(|line| line.starts_with("{\"do\""))
        .collect();
    assert!(orders.len() > 15);
    for order in orders {
        serde_json::from_str::<Order>(order).unwrap_or_else(|error| panic!("{order}: {error}"));
    }
    for wrong in [
        r#"{"do": "run", "frame": 3}"#,
        r#"{"do": "quit", "now": true}"#,
        r#"{"do": "place", "at": [1, 2], "size": 3}"#,
    ] {
        assert!(serde_json::from_str::<Order>(wrong).is_err(), "{wrong}");
    }
}

/// The game holds still until it is told to play, plays the frames told,
/// saves the last, answers after it, and ends when told.
#[test]
fn a_run_plays_its_frames_and_answers_when_they_are_drawn() {
    let (mut director, folder) = directed(
        "run",
        "\u{feff}{\"do\": \"run\", \"frames\": 2, \"save\": \"last.png\"}\r\n\n{\"do\": \"run\", \"frames\": 4, \"frozen\": true, \"every\": 2, \"save\": \"f.png\"}\n",
    );
    let mut stage = Bare {
        loading: true,
        ..Default::default()
    };
    // A loading level plays its frames unasked, and they are not the run's.
    assert_eq!(
        (director.next(&mut stage), director.drawn()),
        (Next::Frame, None)
    );
    stage.loading = false;
    assert_eq!(
        (director.next(&mut stage), director.drawn()),
        (Next::Frame, None)
    );
    assert!(answers(&folder).is_empty());
    assert_eq!(director.next(&mut stage), Next::Frame);
    assert_eq!(director.drawn(), Some(PathBuf::from("last.png")));
    assert!(!view().frozen);
    let frozen: Vec<_> = (0..4)
        .map(|_| (director.next(&mut stage), director.drawn()))
        .collect();
    assert!(frozen.iter().all(|(next, _)| *next == Next::Frozen) && view().frozen);
    let saved: Vec<_> = frozen.into_iter().filter_map(|(_, path)| path).collect();
    assert_eq!(saved, ["f-0001.png", "f-0002.png"].map(PathBuf::from));
    assert_eq!(director.next(&mut stage), Next::Wait);
    // A line only half written is not an order yet.
    let mut orders = std::fs::OpenOptions::new()
        .append(true)
        .open(folder.join("orders"))
        .unwrap();
    write!(orders, "{{\"do\": \"run\"").unwrap();
    assert_eq!(director.next(&mut stage), Next::Wait);
    write!(orders, "}}\n").unwrap();
    // Without a number of frames it plays until the next order.
    for _ in 0..3 {
        assert_eq!(
            (director.next(&mut stage), director.drawn()),
            (Next::Frame, None)
        );
    }
    write!(orders, "nonsense\n{{\"do\": \"quit\"}}\n").unwrap();
    assert_eq!(director.next(&mut stage), Next::End);
    let answers = answers(&folder);
    assert_eq!(answers[0], json!({"order": 1, "frames": 2}));
    assert_eq!(answers[2], json!({"order": 3, "frames": 3}));
    assert!(answers[3]["error"].is_string());
    assert_eq!(answers[4], json!({"order": 5}));
    drop(director);
    std::fs::remove_dir_all(folder).unwrap();
}

/// A placed camera stands over the ground, jumps there in one frame and
/// hides the HUD; a level ordered next has the game's own camera again.
#[test]
fn a_camera_stands_over_the_ground_and_jumps_once() {
    let (mut director, folder) = directed(
        "camera",
        "{\"do\": \"camera\", \"eye\": [70000, 400, -10], \"look\": [70000, 400, 90], \"ground\": true}\n{\"do\": \"run\", \"frames\": 2}\n{\"do\": \"world\"}\n{\"do\": \"run\", \"frames\": 1}\n",
    );
    let mut stage = Bare::default();
    let arena = ObjectArena::new();
    director.next(&mut stage);
    let first = view();
    // X and Z wrap round the world.
    assert_eq!(
        first.camera(&arena),
        Some(([4464, 500, 65526], [0.0, 0.0, 1.0]))
    );
    assert_eq!((first.cut, first.hud, first.zoom), (true, false, 1.0));
    director.drawn();
    director.next(&mut stage);
    assert!(!view().cut && view().camera(&arena).is_some());
    director.drawn();
    director.next(&mut stage);
    assert_eq!(stage.asked.len(), 1);
    assert_eq!(view().camera(&arena), None);
    assert!(view().hud);
    drop(director);
    assert_eq!(view(), View::default());
    std::fs::remove_dir_all(folder).unwrap();
}

/// A camera counted from an object goes with it within the frame, stays
/// where the object was last seen once it is gone, and is refused then.
#[test]
fn a_camera_keeps_up_with_its_object_and_outlives_it() {
    let camera = r#"{"do": "camera", "eye": [0, 50, -100], "look": [0, 50, 0], "from": 0}"#;
    let orders = format!("{camera}\n{{\"do\": \"run\", \"frames\": 2}}\n{camera}\n");
    let (mut director, folder) = directed("from", &orders);
    let mut arena = ObjectArena::new();
    let object = arena.allocate(crate::object_runtime::ObjectClassKind::Base);
    director.known.push(object);
    let mut stage = Bare {
        place: Some([1000, 20, 3000]),
        ..Default::default()
    };
    director.next(&mut stage);
    let math = inf_formats::native_basis::NativeBasisMath::new([0; 4096]);
    arena
        .put_object(object, Some([1100, 20, 3000]), None, &math)
        .unwrap();
    assert_eq!(view().camera(&arena).unwrap().0, [1100, 70, 2900]);
    director.drawn();
    stage.place = None;
    director.next(&mut stage);
    assert_eq!(
        view().camera(&ObjectArena::new()).unwrap().0,
        [1000, 70, 2900]
    );
    director.drawn();
    assert_eq!(director.next(&mut stage), Next::Wait);
    assert!(answers(&folder)[2]["error"].is_string());
    drop(director);
    std::fs::remove_dir_all(folder).unwrap();
}

/// A level refused leaves the camera and the numbers it gave; a picture that
/// cannot be written is its run's answer. The next order follows either.
#[test]
fn a_failed_order_ends_nothing_but_itself() {
    let (mut director, folder) = directed(
        "failed",
        "{\"do\": \"camera\", \"eye\": [0, 0, 0], \"look\": [0, 0, 9]}\n{\"do\": \"world\"}\n{\"do\": \"run\", \"every\": 1, \"save\": \"f.png\"}\n",
    );
    director
        .known
        .push(ObjectArena::new().allocate(crate::object_runtime::ObjectClassKind::Base));
    let mut stage = Bare {
        refuses: true,
        ..Default::default()
    };
    assert_eq!(director.next(&mut stage), Next::Frame);
    assert!(view().camera(&ObjectArena::new()).is_some());
    assert_eq!(director.known.len(), 1);
    assert_eq!(director.drawn(), Some(PathBuf::from("f-0001.png")));
    director.unsaved("the disk is full".into());
    assert_eq!(director.next(&mut stage), Next::Wait);
    let answers = answers(&folder);
    assert_eq!(answers[1], json!({"order": 2, "error": "no"}));
    assert_eq!(answers[2], json!({"order": 3, "error": "the disk is full"}));
    drop(director);
    std::fs::remove_dir_all(folder).unwrap();
}

/// A path passes through its keys, at rest at both ends and moving on
/// through the one between.
#[test]
fn a_path_passes_through_its_keys() {
    let key = |at, x| Key {
        at,
        eye: [x, 0.0, 0.0],
        look: [x, 0.0, 100.0],
    };
    let path = [key(1.0, 0.0), key(2.0, 100.0), key(4.0, 200.0)];
    let x = |at| on_path(&path, at).unwrap().0[0];
    assert_eq!(
        [0.0, 1.0, 2.0, 4.0, 9.0].map(x),
        [0.0, 0.0, 100.0, 200.0, 200.0]
    );
    let speed = |at: f64| (x(at + 1e-4) - x(at - 1e-4)) / 2e-4;
    assert!(speed(1.001).abs() < 1.0 && speed(3.999).abs() < 1.0);
    assert!((speed(2.0) - 200.0 / 3.0).abs() < 0.1);
    assert!(
        (0..40).all(|step| x(1.0 + 0.075 * f64::from(step + 1)) > x(1.0 + 0.075 * f64::from(step)))
    );
    assert_eq!(on_path(&[], 1.0), None);
}
