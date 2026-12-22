//! Port-only Discord Rich Presence: the level being played, the save's play
//! time and the time since the game started, on the player's Discord profile.
//!
//! A worker thread talks to the Discord client running on this machine over
//! its local pipe (<https://docs.discord.com/developers/topics/rpc>), so the
//! game never waits for it. Without Discord the worker keeps looking, and
//! every failure only means no presence. Discord clears it when the pipe
//! closes, which the game's exit does.

use std::io::{self, Read, Write};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::json;

use crate::frontend_runtime::SdlPlatform;
use crate::session::SessionPhase;
use crate::session_platform::PortSession;

/// The project's application in Discord's developer portal (public).
const APPLICATION_ID: &str = "1585066686845952012";
/// The portal's name for the card's picture.
const IMAGE: &str = "icon";
/// The least time between two updates: Discord drops them when they come too
/// fast.
const SPACING: Duration = Duration::from_secs(4);
/// An unchanged presence goes again after this, which finds a Discord that
/// started, or restarted, since.
const REPEAT: Duration = Duration::from_secs(11);
/// Larger than any reply; a longer one is not Discord.
const MOST_REPLY: u32 = 1 << 20;

const HANDSHAKE: u32 = 0;
const FRAME: u32 = 1;
const PING: u32 = 3;
const PONG: u32 = 4;

/// The card's two lines.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Activity {
    details: String,
    state: Option<String>,
}

/// The game's side: it hands the worker each change.
pub struct DiscordPresence {
    sender: Sender<Activity>,
    last: Option<Activity>,
    checked: Option<Instant>,
}

impl DiscordPresence {
    /// Starts the worker; the card's timer counts from now. None when the
    /// thread cannot start.
    pub fn start() -> Option<Self> {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs();
        let (sender, receiver) = channel();
        std::thread::Builder::new()
            .name("discord-presence".into())
            .spawn(move || run(&receiver, since))
            .ok()?;
        Some(Self {
            sender,
            last: None,
            checked: None,
        })
    }

    /// Once a frame: looks at the session at most once a second.
    pub fn update(&mut self, session: &PortSession<SdlPlatform>, phase: SessionPhase) {
        if self
            .checked
            .is_some_and(|checked| checked.elapsed() < Duration::from_secs(1))
        {
            return;
        }
        self.checked = Some(Instant::now());
        let level = session
            .world()
            .and_then(|world| Some((session.world_name()?, world.mission.save.elapsed_seconds)));
        let activity = describe(
            phase,
            session.attract,
            session.factory_process.network_flag != 0,
            level,
        );
        if self.last.as_ref() != Some(&activity) {
            let _ = self.sender.send(activity.clone());
            self.last = Some(activity);
        }
    }
}

/// The card for a phase, with the loaded world's name and the save's play
/// time. An attract demo is the menu's, and a network game has no campaign.
fn describe(
    phase: SessionPhase,
    attract: bool,
    network: bool,
    level: Option<(String, u32)>,
) -> Activity {
    use SessionPhase::*;
    let plain = |details: &str| Activity {
        details: details.into(),
        state: None,
    };
    match (phase, level) {
        _ if attract => plain("Main menu"),
        (Phase3, _) => plain("Mission briefing"),
        (Phase8, _) => plain("Between missions"),
        (Gameplay | Phase5 | Phase6 | Phase7, Some((details, seconds))) => {
            let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
            let time = match hours {
                0 => format!("{minutes}m into the campaign"),
                _ => format!("{hours}h {minutes}m into the campaign"),
            };
            Activity {
                details,
                state: (!network).then_some(time),
            }
        }
        _ => plain("Main menu"),
    }
}

fn run(receiver: &Receiver<Activity>, since: u64) {
    let Ok(mut activity) = receiver.recv() else {
        return;
    };
    let mut pipe = None;
    loop {
        if pipe.is_none() {
            pipe = connect();
        }
        if let Some(open) = &mut pipe {
            if let Err(error) = show(open, &activity, since) {
                eprintln!("Discord presence: {error}");
                pipe = None;
            }
        }
        std::thread::sleep(SPACING);
        match receiver.recv_timeout(REPEAT) {
            Ok(next) => activity = receiver.try_iter().last().unwrap_or(next),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn show(pipe: &mut (impl Read + Write), activity: &Activity, since: u64) -> io::Result<()> {
    let mut card = json!({
        "details": activity.details,
        "timestamps": { "start": since },
        "assets": { "large_image": IMAGE, "large_text": "OpenInfestation" },
    });
    if let Some(state) = &activity.state {
        card["state"] = json!(state);
    }
    let command = json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": std::process::id(), "activity": card },
        "nonce": "activity",
    });
    exchange(pipe, FRAME, &command)
}

/// Sends one frame and reads its reply, answering pings on the way.
fn exchange(
    pipe: &mut (impl Read + Write),
    opcode: u32,
    message: &serde_json::Value,
) -> io::Result<()> {
    send(pipe, opcode, message.to_string().as_bytes())?;
    loop {
        let mut header = [0; 8];
        pipe.read_exact(&mut header)?;
        let [a, b, c, d, e, f, g, h] = header;
        let length = u32::from_le_bytes([e, f, g, h]);
        if length > MOST_REPLY {
            return Err(io::Error::other("a reply too long to be Discord's"));
        }
        let mut body = vec![0; length as usize];
        pipe.read_exact(&mut body)?;
        match u32::from_le_bytes([a, b, c, d]) {
            PING => send(pipe, PONG, &body)?,
            FRAME => {
                let reply: serde_json::Value = serde_json::from_slice(&body)?;
                if reply["evt"] == "ERROR" {
                    return Err(io::Error::other(reply["data"].to_string()));
                }
                return Ok(());
            }
            // Its close, with the reason.
            _ => {
                return Err(io::Error::other(
                    String::from_utf8_lossy(&body).into_owned(),
                ))
            }
        }
    }
}

/// Discord wants each frame in one write.
fn send(pipe: &mut impl Write, opcode: u32, body: &[u8]) -> io::Result<()> {
    let mut frame = opcode.to_le_bytes().to_vec();
    frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
    frame.extend_from_slice(body);
    pipe.write_all(&frame)
}

/// The first of Discord's ten pipes that takes the handshake.
fn connect() -> Option<Pipe> {
    let hello = json!({ "v": 1, "client_id": APPLICATION_ID });
    (0..10)
        .flat_map(open)
        .find_map(|mut pipe| match exchange(&mut pipe, HANDSHAKE, &hello) {
            Ok(()) => {
                eprintln!("Discord presence: connected");
                Some(pipe)
            }
            Err(error) => {
                eprintln!("Discord presence: {error}");
                None
            }
        })
}

#[cfg(windows)]
type Pipe = std::fs::File;

// shortcut: reads have no timeout here, so a hung Discord holds this worker
// (never the game); overlapped I/O would be needed to give one.
#[cfg(windows)]
fn open(index: u32) -> Option<Pipe> {
    use std::os::windows::fs::OpenOptionsExt;
    const SECURITY_IDENTIFICATION: u32 = 1 << 16;
    std::fs::File::options()
        .read(true)
        .write(true)
        // Whoever serves the pipe may not act as this user.
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(format!(r"\\.\pipe\discord-ipc-{index}"))
        .ok()
}

#[cfg(unix)]
type Pipe = std::os::unix::net::UnixStream;

/// Discord's socket, where a Flatpak or a Snap of it keeps its own too.
#[cfg(unix)]
fn open(index: u32) -> Option<Pipe> {
    let base = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .into_iter()
        .find_map(std::env::var_os)
        .unwrap_or_else(|| "/tmp".into());
    ["", "app/com.discordapp.Discord", "snap.discord"]
        .into_iter()
        .find_map(|folder| {
            let path = std::path::Path::new(&base)
                .join(folder)
                .join(format!("discord-ipc-{index}"));
            let pipe = Pipe::connect(path).ok()?;
            pipe.set_read_timeout(Some(SPACING)).ok()?;
            pipe.set_write_timeout(Some(SPACING)).ok()?;
            Some(pipe)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeDiscord {
        replies: io::Cursor<Vec<u8>>,
        sent: Vec<u8>,
    }

    impl FakeDiscord {
        fn new(replies: &[(u32, &str)]) -> Self {
            let mut bytes = Vec::new();
            for (opcode, body) in replies {
                send(&mut bytes, *opcode, body.as_bytes()).unwrap();
            }
            Self {
                replies: io::Cursor::new(bytes),
                sent: Vec::new(),
            }
        }
    }

    impl Read for FakeDiscord {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.replies.read(buffer)
        }
    }

    impl Write for FakeDiscord {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.sent.write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_ping_is_answered_and_errors_and_closes_end_the_pipe() {
        let card = Activity {
            details: "Command Centre".into(),
            state: None,
        };
        let mut discord = FakeDiscord::new(&[(PING, "{}"), (FRAME, r#"{"evt":null}"#)]);
        show(&mut discord, &card, 7).unwrap();
        assert_eq!(discord.sent[..4], FRAME.to_le_bytes());
        let mut pong = Vec::new();
        send(&mut pong, PONG, b"{}").unwrap();
        assert!(discord.sent.ends_with(&pong));
        for reply in [(FRAME, r#"{"evt":"ERROR","data":{}}"#), (2, "{}")] {
            assert!(show(&mut FakeDiscord::new(&[reply]), &card, 7).is_err());
        }
        assert!(show(&mut FakeDiscord::new(&[]), &card, 7).is_err());
    }

    #[test]
    fn the_card_names_the_level_only_while_one_is_played() {
        let level = |seconds| Some(("Command Centre".to_string(), seconds));
        let lines = |phase, attract, network, level| {
            let card = describe(phase, attract, network, level);
            (card.details, card.state)
        };
        let centre = "Command Centre".to_string();
        for phase in [SessionPhase::Gameplay, SessionPhase::Phase7] {
            assert_eq!(
                lines(phase, false, false, level(3 * 3600 + 12 * 60 + 59)),
                (centre.clone(), Some("3h 12m into the campaign".into()))
            );
        }
        assert_eq!(
            lines(SessionPhase::Gameplay, false, false, level(300))
                .1
                .unwrap(),
            "5m into the campaign"
        );
        assert_eq!(
            lines(SessionPhase::Gameplay, false, true, level(300)),
            (centre, None)
        );
        let menu = ("Main menu".to_string(), None);
        assert_eq!(lines(SessionPhase::Gameplay, true, false, level(9)), menu);
        assert_eq!(lines(SessionPhase::Frontend, false, false, level(9)), menu);
        assert_eq!(
            lines(SessionPhase::Phase3, false, false, level(9)).0,
            "Mission briefing"
        );
    }
}
