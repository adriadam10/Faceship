//! Discord Rich Presence: while the game runs, the player's Discord profile shows it, the time
//! played and where Mario is ("Starship Mario", "Sky Station Galaxy"). Off by default (the
//! player's Discord friends see it): the Game page's "Show on Discord" turns it on and off live.
//!
//! It talks only to the Discord desktop client on the same computer, through the local pipe the
//! client listens on (Windows `\\.\pipe\discord-ipc-N`, Linux and macOS the Unix socket
//! `discord-ipc-N` in the runtime or temporary folder, N from 0 to 9: one per running client),
//! nothing over the network. Each message is a frame: op (u32 LE), length (u32 LE) and that many
//! bytes of JSON. The game sends HANDSHAKE (op 0, `{"v":1,"client_id":…}`), Discord answers a
//! FRAME (op 1) with `"evt":"READY"`, then each `SET_ACTIVITY` command (op 1) replaces the
//! activity; CLOSE (op 2) ends the connection, PING (op 3) wants a PONG (op 4) with the same
//! bytes. Closing the pipe clears the activity. The protocol is Discord's own
//! (discord.com/developers/docs/topics/rpc), the frames the same as discord-rpc's (MIT,
//! github.com/discord/discord-rpc, archived); no SDK and no library. The idea and its handling of
//! a missing Discord come from mkw-recomp's `runtime/core/presence/presence.c` (MIT).
//!
//! Discord shows an application's name and pictures, so it needs the id of a Discord application
//! ([`sb4_settings::discord_application`]). While there is none, the setting says so and nothing
//! connects.
//!
//! Nothing here runs on a game thread: the disc drive only notes the galaxy whose files it reads
//! ([`sb4_hw::stage`]); one thread of its own connects, writes and reads. Without Discord the
//! connection fails at once and is tried again every [`RETRY`]; the game never waits for it.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How often the thread looks at the galaxy.
const TICK: Duration = Duration::from_millis(500);
/// Between attempts to reach Discord while it is not running.
const RETRY: Duration = Duration::from_secs(15);
/// Discord answers the handshake within this, or the connection is dropped.
const READY_WITHIN: Duration = Duration::from_secs(5);
/// After Discord closed the connection itself (an application id it does not know).
const REFUSED_FOR: Duration = Duration::from_secs(300);
/// Discord takes 5 updates in 20 s; a galaxy's load reads several stages' files first.
const MIN_UPDATE: Duration = Duration::from_secs(4);

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const OP_PING: u32 = 3;
const OP_PONG: u32 = 4;
/// Longer than any answer to what is sent: not Discord.
const MAX_FRAME: usize = 64 * 1024;

static ON: AtomicBool = AtomicBool::new(false);
/// The game's files, whose texts name the galaxies.
static DISC: OnceLock<PathBuf> = OnceLock::new();

/// When the game started, in seconds since 1970: the profile counts the time played from it.
static GAME_START: OnceLock<u64> = OnceLock::new();

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Where the game's files are, before the first [`set`]; called as the game starts.
pub fn files_at(disc: &Path) {
    let _ = DISC.set(disc.to_path_buf());
    let _ = GAME_START.set(now_secs());
}

/// Turns the presence on or off, from the settings; the thread starts the first time it is on.
pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
    static STARTED: AtomicBool = AtomicBool::new(false);
    if !on || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(app) = sb4_settings::discord_application() else {
        eprintln!("[discord] no Discord application id: nothing is shown");
        return;
    };
    let spawned = std::thread::Builder::new().name("discord".into()).spawn(move || {
        let game = DISC.get().and_then(|disc| sb4_look::gamefiles::GameDir::locate(disc));
        let names = game.map(|game| sb4_look::jukebox::galaxy_names(&game)).unwrap_or_default();
        run(&app, &names)
    });
    if spawned.is_err() {
        eprintln!("[discord] no thread");
    }
}

/// A frame as Discord reads it.
fn frame(op: u32, json: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + json.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(json.as_bytes());
    out
}

/// `text` inside a JSON string: quotes, backslashes and control characters escaped.
fn json_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out
}

/// What the profile says: where Mario is, or nothing before the first galaxy.
fn activity(place: Option<&str>, started: u64) -> String {
    let details = place.map(|p| format!("\"details\":\"{}\",", json_text(p))).unwrap_or_default();
    format!("{{{details}\"timestamps\":{{\"start\":{started}}},\"assets\":{{\"large_image\":\"icon\",\"large_text\":\"Faceship\"}}}}")
}

fn set_activity(activity: &str, nonce: u32) -> String {
    format!("{{\"cmd\":\"SET_ACTIVITY\",\"args\":{{\"pid\":{},\"activity\":{activity}}},\"nonce\":\"{nonce}\"}}", std::process::id())
}

/// The galaxy's name for the profile: the game's own, from its texts; the ship and the world
/// maps, which those texts do not name; else the stage's words ("SkyStationGalaxy" -> "Sky
/// Station Galaxy").
fn place_name(stage: &str, names: &HashMap<String, String>) -> String {
    if let Some(name) = names.get(stage) {
        return name.clone();
    }
    match stage {
        "MarioFaceShipGalaxy" => return "Starship Mario".into(),
        // The opening, at the Star Festival.
        "PeachCastleGalaxy" => return "Peach's Castle".into(),
        _ => {}
    }
    if let Some(world) = sb4_look::jukebox::world_of(stage) {
        return if world == 7 { "World S".into() } else { format!("World {world}") };
    }
    let mut out = String::new();
    let chars: Vec<char> = stage.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let prev_lower = i > 0 && chars[i - 1].is_ascii_lowercase();
        let next_lower = chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
        if i > 0 && c.is_ascii_uppercase() && (prev_lower || next_lower) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// The pipe to Discord, read without waiting: the presence's own thread writes and reads it,
/// and dropping it closes it.
#[cfg(unix)]
struct Pipe(std::os::unix::net::UnixStream);
#[cfg(windows)]
struct Pipe(std::fs::File);

impl Pipe {
    #[cfg(unix)]
    fn open(n: u32) -> Option<Pipe> {
        use std::os::unix::net::UnixStream;
        let dirs = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].into_iter().filter_map(std::env::var_os).map(PathBuf::from);
        for dir in dirs.chain([PathBuf::from("/tmp")]) {
            // Discord installed as a Flatpak or a Snap puts its socket in a folder of its own.
            for sub in ["", "app/com.discordapp.Discord", "snap.discord"] {
                if let Ok(stream) = UnixStream::connect(dir.join(sub).join(format!("discord-ipc-{n}")))
                    && stream.set_nonblocking(true).is_ok()
                {
                    return Some(Pipe(stream));
                }
            }
        }
        None
    }

    #[cfg(windows)]
    fn open(n: u32) -> Option<Pipe> {
        std::fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{n}")).ok().map(Pipe)
    }

    fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            // Non-blocking: a frame this small goes into the socket's buffer whole, or the
            // connection is taken as gone.
            let mut rest = bytes;
            let until = Instant::now() + READY_WITHIN;
            while !rest.is_empty() {
                match self.0.write(rest) {
                    Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
                    Ok(n) => rest = &rest[n..],
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        }
        #[cfg(windows)]
        {
            self.0.write_all(bytes)
        }
    }

    /// What has arrived, added to `into`, up to a frame's worth past what `into` held (the rest
    /// waits in the pipe for the next read); an error once the pipe is closed.
    fn read_available(&mut self, into: &mut Vec<u8>) -> std::io::Result<()> {
        let mut buffer = [0u8; 4096];
        loop {
            #[cfg(windows)]
            {
                use std::os::windows::io::AsRawHandle;
                let mut available = 0u32;
                // SAFETY: the handle is the open pipe's; nothing is copied, only counted.
                let ok = unsafe {
                    windows_sys::Win32::System::Pipes::PeekNamedPipe(self.0.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut available, std::ptr::null_mut())
                };
                if ok == 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if available == 0 {
                    return Ok(());
                }
            }
            match self.0.read(&mut buffer) {
                Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => {
                    into.extend_from_slice(&buffer[..n]);
                    if into.len() > MAX_FRAME + 8 {
                        return Ok(());
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(()),
                Err(e) => return Err(e),
            }
        }
    }
}

/// The whole frames at the start of `bytes`, taken out of it.
fn take_frames(bytes: &mut Vec<u8>) -> Result<Vec<(u32, Vec<u8>)>, ()> {
    let mut frames = Vec::new();
    while bytes.len() >= 8 {
        let op = u32::from_le_bytes(bytes[..4].try_into().unwrap());
        let len = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
        if len > MAX_FRAME {
            return Err(());
        }
        if bytes.len() < 8 + len {
            break;
        }
        frames.push((op, bytes[8..8 + len].to_vec()));
        bytes.drain(..8 + len);
    }
    Ok(frames)
}

struct Connection {
    pipe: Pipe,
    received: Vec<u8>,
    /// Discord closed the connection itself.
    closed: bool,
}

enum Connected {
    Yes(Connection),
    /// Discord refused the application: no other client will take it.
    Refused,
    No,
}

fn connect(app: &str) -> Connected {
    for n in 0..10 {
        let Some(pipe) = Pipe::open(n) else { continue };
        let mut connection = Connection { pipe, received: Vec::new(), closed: false };
        if connection.send(OP_HANDSHAKE, &format!("{{\"v\":1,\"client_id\":\"{}\"}}", json_text(app))) {
            let until = Instant::now() + READY_WITHIN;
            while Instant::now() < until {
                match connection.pump() {
                    Pumped::Ready => {
                        eprintln!("[discord] connected (discord-ipc-{n})");
                        return Connected::Yes(connection);
                    }
                    Pumped::Alive => std::thread::sleep(Duration::from_millis(50)),
                    Pumped::Gone if connection.closed => return Connected::Refused,
                    Pumped::Gone => break,
                }
            }
        }
        eprintln!("[discord] discord-ipc-{n} did not answer");
    }
    Connected::No
}

fn contains(bytes: &[u8], word: &[u8]) -> bool {
    bytes.windows(word.len()).any(|w| w == word)
}

enum Pumped {
    Alive,
    /// READY came.
    Ready,
    Gone,
}

impl Connection {
    fn send(&mut self, op: u32, json: &str) -> bool {
        self.pipe.write_all(&frame(op, json)).is_ok()
    }

    /// Reads and answers what Discord sent.
    fn pump(&mut self) -> Pumped {
        if self.pipe.read_available(&mut self.received).is_err() {
            return Pumped::Gone;
        }
        let Ok(frames) = take_frames(&mut self.received) else { return Pumped::Gone };
        let mut ready = false;
        for (op, body) in frames {
            let said = || String::from_utf8_lossy(&body[..body.len().min(300)]).into_owned();
            match op {
                OP_PING => {
                    if self.pipe.write_all(&[&OP_PONG.to_le_bytes()[..], &(body.len() as u32).to_le_bytes(), &body].concat()).is_err() {
                        return Pumped::Gone;
                    }
                }
                OP_CLOSE => {
                    eprintln!("[discord] closed by Discord: {}", said());
                    self.closed = true;
                    return Pumped::Gone;
                }
                OP_FRAME if contains(&body, b"\"READY\"") => ready = true,
                OP_FRAME if contains(&body, b"\"ERROR\"") => eprintln!("[discord] error: {}", said()),
                _ => {}
            }
        }
        if ready { Pumped::Ready } else { Pumped::Alive }
    }
}

fn run(app: &str, names: &HashMap<String, String>) {
    let started = *GAME_START.get_or_init(now_secs);
    let mut connection: Option<Connection> = None;
    let mut next_try = Instant::now();
    let mut nonce = 0u32;
    let mut sent: Option<Option<String>> = None;
    let mut last_sent: Option<Instant> = None;
    loop {
        std::thread::sleep(TICK);
        let on = ON.load(Ordering::Relaxed);
        let Some(conn) = connection.as_mut() else {
            if !on || Instant::now() < next_try {
                continue;
            }
            match connect(app) {
                Connected::Yes(c) => {
                    connection = Some(c);
                    sent = None;
                }
                Connected::Refused => next_try = Instant::now() + REFUSED_FOR,
                Connected::No => next_try = Instant::now() + RETRY,
            }
            continue;
        };
        let mut alive = !matches!(conn.pump(), Pumped::Gone);
        let stage = sb4_hw::stage::current();
        if alive && !on {
            nonce += 1;
            let _ = conn.send(OP_FRAME, &set_activity("null", nonce));
            eprintln!("[discord] off");
            alive = false;
        } else if alive && sent.as_ref() != Some(&stage) && last_sent.is_none_or(|t| t.elapsed() >= MIN_UPDATE) {
            let place = stage.as_deref().map(|s| place_name(s, names));
            nonce += 1;
            alive = conn.send(OP_FRAME, &set_activity(&activity(place.as_deref(), started), nonce));
            sent = Some(stage);
            last_sent = Some(Instant::now());
        }
        if !alive {
            // Closed by Discord itself: an application id it does not take.
            let wait = if conn.closed { REFUSED_FOR } else { RETRY };
            // Switched off, not lost: switched on again, it connects at once.
            let wait = if on || conn.closed { wait } else { Duration::ZERO };
            if on {
                eprintln!("[discord] the connection was lost; trying again in {} s", wait.as_secs());
            }
            connection = None;
            next_try = Instant::now() + wait;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_carry_their_op_and_length() {
        assert_eq!(frame(OP_HANDSHAKE, "{}"), [0, 0, 0, 0, 2, 0, 0, 0, b'{', b'}']);
    }

    #[test]
    fn whole_frames_are_taken_and_a_cut_one_waits() {
        let mut bytes = [frame(OP_PING, "{}"), frame(OP_FRAME, "{\"evt\":\"READY\"}")].concat();
        bytes.truncate(bytes.len() - 3);
        assert_eq!(take_frames(&mut bytes), Ok(vec![(OP_PING, b"{}".to_vec())]));
        assert_eq!(bytes.len(), 8 + 15 - 3, "the cut one stays");
        let mut huge = [OP_FRAME.to_le_bytes(), (MAX_FRAME as u32 + 1).to_le_bytes()].concat();
        assert_eq!(take_frames(&mut huge), Err(()));
    }

    #[test]
    fn text_is_escaped_for_json() {
        assert_eq!(json_text("a\"b\\c\nd"), "a\\\"b\\\\c\\u000ad");
    }

    #[test]
    fn the_activity_says_the_place_and_the_start() {
        assert_eq!(
            activity(Some("Sky Station Galaxy"), 7),
            "{\"details\":\"Sky Station Galaxy\",\"timestamps\":{\"start\":7},\"assets\":{\"large_image\":\"icon\",\"large_text\":\"Faceship\"}}"
        );
        assert!(!activity(None, 7).contains("details"));
    }

    #[test]
    fn a_stage_without_a_name_is_said_in_words() {
        let none = HashMap::new();
        assert_eq!(place_name("SkyStationGalaxy", &none), "Sky Station Galaxy");
        assert_eq!(place_name("WorldMap03Galaxy", &none), "World 3");
        assert_eq!(place_name("MarioFaceShipGalaxy", &none), "Starship Mario");
        let named = HashMap::from([("X".to_string(), "Named".to_string())]);
        assert_eq!(place_name("X", &named), "Named");
    }
}
