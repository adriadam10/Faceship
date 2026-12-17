//! `sb4 watch`: runs the game and says only what changes what to do next, for a person or an
//! agent who cannot sit and look at it. Everything the game prints goes to a log file; on the
//! terminal come only:
//!
//! - the log's lines of a failure (a crash report, a panic, a lost graphics device) and of any
//!   text given with `--match`;
//! - `STALLED` when no new frame has come for 60 s while the game is not paused (a hung game shows
//!   its last picture, or a black window), with every thread's stack written beside the log
//!   where `gdb` is found (Linux);
//! - `BLACK` when the picture has stayed black for 2 minutes while frames come;
//! - one last line with how the game ended.
//!
//! It asks the game through its control channel (`SB4_CTL`, `game/app/src/ctl.rs`): `frame` every
//! 15 s and `shot` every 30 s. The idea comes from mkw-recomp's `tools/runner/watch.py` (MIT).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// What the log says on a failure, whatever is asked for.
const FAILURES: &[&str] = &["[crash]", "panicked at", "device has been lost"];
/// How often the game is asked for its frame, and how many answers in a row with the same frame
/// make a stall (five answers 15 s apart: 60 s).
const FRAME_EVERY: Duration = Duration::from_secs(15);
const STALL_AFTER: u32 = 5;
/// How often a picture is asked for, and how many black ones in a row make a black screen (2 min).
const SHOT_EVERY: Duration = Duration::from_secs(30);
const BLACK_AFTER: u32 = 4;
/// The brightest pixel of a black picture, from 0 to 255.
const BLACK_BELOW: u8 = 16;

const USAGE: &str = "sb4 watch [--log <file>] [--match <text>]... -- <game program> [<its options>...]";

#[derive(Debug, PartialEq)]
struct Options {
    log: PathBuf,
    matches: Vec<String>,
    program: Vec<String>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut options = Options { log: PathBuf::from("watch.log"), matches: Vec::new(), program: Vec::new() };
    let mut i = 0;
    while i < args.len() {
        let value = |i: usize| args.get(i + 1).cloned().ok_or_else(|| format!("{} takes a value\n\n{USAGE}", args[i]));
        match args[i].as_str() {
            "--" => {
                options.program = args[i + 1..].to_vec();
                break;
            }
            "--log" => options.log = PathBuf::from(value(i)?),
            "--match" => options.matches.push(value(i)?),
            other => return Err(format!("`{other}` is not an option of watch\n\n{USAGE}")),
        }
        i += 2;
    }
    if options.program.is_empty() {
        return Err(format!("the game to run comes after `--`\n\n{USAGE}"));
    }
    Ok(options)
}

/// Whether a line of the log is one to say.
fn notable(line: &str, matches: &[String]) -> bool {
    FAILURES.iter().any(|f| line.contains(f)) || matches.iter().any(|m| line.contains(m.as_str()))
}

/// The frame a `ctl: frame` answer gives, and whether the game was paused.
fn frame_answer(line: &str) -> Option<(u64, bool)> {
    let rest = line.trim().strip_prefix("ctl: frame ")?;
    let (number, paused) = match rest.split_once(' ') {
        Some((number, "(paused)")) => (number, true),
        Some(_) => return None,
        None => (rest, false),
    };
    Some((number.parse().ok()?, paused))
}

/// The brightest pixel of a PNG, as luma from 0 to 255.
fn brightest(png_bytes: &[u8]) -> Result<u8, String> {
    let mut decoder = png::Decoder::new(png_bytes);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).map_err(|e| e.to_string())?;
    let step = info.color_type.samples();
    let luma = |px: &[u8]| -> u8 {
        if step >= 3 { ((u32::from(px[0]) * 299 + u32::from(px[1]) * 587 + u32::from(px[2]) * 114) / 1000) as u8 } else { px[0] }
    };
    Ok(buffer[..info.buffer_size()].chunks_exact(step).map(luma).max().unwrap_or(0))
}

/// What the answers so far say.
#[derive(Debug, PartialEq)]
enum Event {
    Stalled(u64),
    Black,
}

/// Counts answers with the same frame, and black pictures in a row.
#[derive(Default)]
struct State {
    frame: Option<u64>,
    same: u32,
    stalled: bool,
    black: u32,
}

impl State {
    fn frame(&mut self, frame: u64, paused: bool) -> Option<Event> {
        if paused || self.frame != Some(frame) {
            self.frame = Some(frame);
            self.same = 0;
            self.stalled = false;
            return None;
        }
        self.same += 1;
        if self.same + 1 >= STALL_AFTER && !self.stalled {
            self.stalled = true;
            return Some(Event::Stalled(frame));
        }
        None
    }

    fn picture(&mut self, brightest: u8) -> Option<Event> {
        if brightest >= BLACK_BELOW || self.stalled {
            self.black = 0;
            return None;
        }
        self.black += 1;
        (self.black == BLACK_AFTER).then_some(Event::Black)
    }
}

/// Writes a command to the game's control channel, if it is there to read it.
fn tell(ctl: &Path, command: &str) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Not waiting for a reader: a game not yet listening (or gone) is asked again later.
        if let Ok(mut pipe) = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(ctl) {
            let _ = writeln!(pipe, "{command}");
        }
    }
    #[cfg(not(unix))]
    {
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(ctl) {
            let _ = writeln!(file, "{command}");
        }
    }
}

/// The game's process, from the line its control channel starts with: the program run may be
/// another one that runs the game (gamescope).
fn game_process(line: &str) -> Option<u32> {
    let rest = line.trim().strip_prefix("ctl: reading commands from ")?;
    rest.rsplit_once(" (process ")?.1.strip_suffix(')')?.parse().ok()
}

/// Every thread's stack of the game, beside the log, where gdb is found.
fn save_stacks(pid: u32, log: &Path, frame: u64) -> String {
    if !cfg!(target_os = "linux") {
        return "(stacks are written on Linux, with gdb)".into();
    }
    // One file a stall: a run may stall again after it went on.
    let out = log.with_extension(format!("stall-{frame}-stacks.txt"));
    let result = Command::new("gdb")
        .args(["-p", &pid.to_string(), "-batch", "-ex", "thread apply all bt"])
        .stdin(Stdio::null())
        .output();
    match result {
        Ok(output) => match std::fs::write(&out, [output.stdout, output.stderr].concat()) {
            Ok(()) => format!("every thread's stack in {}", out.display()),
            Err(e) => format!("the stacks could not be written to {}: {e}", out.display()),
        },
        Err(e) => format!("no stacks: gdb could not be started ({e})"),
    }
}

pub fn command(args: &[String]) -> Result<(), String> {
    let options = parse(args)?;
    // The channel given, or one of its own, taken away at the end (the game makes it).
    let (ctl, own_ctl) = match std::env::var_os("SB4_CTL") {
        Some(path) => (PathBuf::from(path), false),
        None => (std::env::temp_dir().join(format!("sb4-ctl-{}{}", std::process::id(), if cfg!(unix) { "" } else { ".txt" })), true),
    };
    let shot = std::env::temp_dir().join(format!("sb4-watch-{}.png", std::process::id()));
    let log = std::fs::File::create(&options.log).map_err(|e| format!("{}: {e}", options.log.display()))?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let mut child = Command::new(&options.program[0])
        .args(&options.program[1..])
        .env("SB4_CTL", &ctl)
        // The game lets this process (and the gdb it starts) read its stacks: `game/app/src/ctl.rs`.
        .env("SB4_PTRACER", std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(log)
        .stderr(err)
        .spawn()
        .map_err(|e| format!("{} could not be started: {e}", options.program[0]))?;
    println!("watch: the game runs, its log in {}", options.log.display());
    let started = Instant::now();
    let mut reader = std::fs::File::open(&options.log).map_err(|e| e.to_string())?;
    let mut pending = Vec::new();
    let mut state = State::default();
    let (mut asked_frame, mut asked_shot) = (Instant::now(), Instant::now());
    let mut last_frame = 0;
    // The game's own process once its channel says it; until then, the one started.
    let mut game = child.id();
    // Whether the game's channel has said it reads commands: a game that does not (`--headless`,
    // or no pipe could be made) answers nothing, and that is not a stall.
    let mut listening = false;
    // Whether the last `frame` asked was answered: a game stopped whole (its channel's thread
    // too) answers nothing, and that counts as a frame that did not move on.
    let (mut asked, mut answered) = (false, false);
    let stalled = |state: &mut State, frame: u64, paused: bool, game: u32| {
        if let Some(Event::Stalled(at)) = state.frame(frame, paused) {
            println!("watch: STALLED at frame {at}: no new frame for 60 s; {}", save_stacks(game, &options.log, at));
        }
    };
    loop {
        let ended = child.try_wait().map_err(|e| e.to_string())?;
        // What the game wrote since: whole lines only.
        let mut bytes = Vec::new();
        let _ = reader.read_to_end(&mut bytes);
        // Bytes until a whole line, so that a character cut between two reads stays whole.
        pending.extend_from_slice(&bytes);
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&raw);
            let line = line.trim_end();
            if notable(line, &options.matches) {
                println!("watch: {line}");
            }
            if let Some(pid) = game_process(line) {
                game = pid;
                listening = true;
            }
            if let Some((frame, paused)) = frame_answer(line) {
                last_frame = frame;
                answered = true;
                stalled(&mut state, frame, paused, game);
            }
            if line.starts_with(&format!("ctl: shot {} written", shot.display())) {
                match std::fs::read(&shot).map_err(|e| e.to_string()).and_then(|b| brightest(&b)) {
                    Ok(level) => {
                        if state.picture(level) == Some(Event::Black) {
                            println!("watch: BLACK at frame {last_frame}: the picture has been black for 2 minutes while frames came");
                        }
                    }
                    Err(e) => println!("watch: the picture could not be read: {e}"),
                }
                let _ = std::fs::remove_file(&shot);
            }
        }
        if let Some(status) = ended {
            let _ = std::fs::remove_file(&shot);
            if own_ctl {
                let _ = std::fs::remove_file(&ctl);
            }
            let code = status.code().map_or_else(|| "none (stopped by a signal)".to_string(), |c| c.to_string());
            println!("watch: end: exit code {code} after {} s, last frame {last_frame}", started.elapsed().as_secs());
            return if status.success() { Ok(()) } else { Err(format!("the game ended with exit code {code}")) };
        }
        // Both asked at once go in one write: the game's reader reopens the pipe after each
        // writer, and a second open in that moment would find no reader and be lost.
        let mut commands = Vec::new();
        if asked_frame.elapsed() >= FRAME_EVERY {
            if listening && asked && !answered {
                stalled(&mut state, last_frame, false, game);
            }
            commands.push("frame".to_string());
            (asked, answered) = (true, false);
            asked_frame = Instant::now();
        }
        if asked_shot.elapsed() >= SHOT_EVERY {
            commands.push(format!("shot {}", shot.display()));
            asked_shot = Instant::now();
        }
        if !commands.is_empty() {
            tell(&ctl, &commands.join("\n"));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(text: &str) -> Vec<String> {
        text.split_whitespace().map(str::to_string).collect()
    }

    #[test]
    fn options_come_before_the_game() {
        let options = parse(&args("--log run.log --match [warp] -- game --window 854x480")).unwrap();
        assert_eq!(options, Options { log: "run.log".into(), matches: vec!["[warp]".into()], program: args("game --window 854x480") });
        assert!(parse(&args("--log run.log")).is_err());
        assert!(parse(&args("--verbose -- game")).is_err());
    }

    #[test]
    fn failures_and_asked_texts_are_said() {
        let asked = vec!["[warp]".to_string()];
        assert!(notable("[crash] a report of this was written to x", &[]));
        assert!(notable("thread 'guest-main' panicked at src/x.rs:1:2:", &[]));
        assert!(notable("[warp] going to IslandFleetGalaxy", &asked));
        assert!(!notable("[render] 60 fps", &asked));
    }

    #[test]
    fn frame_answers_are_read() {
        assert_eq!(frame_answer("ctl: frame 1965"), Some((1965, false)));
        assert_eq!(frame_answer("ctl: frame 1965 (paused)"), Some((1965, true)));
        assert_eq!(frame_answer("ctl: frame x"), None);
        assert_eq!(frame_answer("ctl: shot a written"), None);
    }

    #[test]
    fn the_games_process_is_read_from_its_channel() {
        assert_eq!(game_process("ctl: reading commands from /tmp/a (b)/sb4-ctl-7 (process 4242)"), Some(4242));
        assert_eq!(game_process("ctl: reading commands from /tmp/sb4-ctl-7"), None);
        assert_eq!(game_process("ctl: frame 3"), None);
    }

    #[test]
    fn a_stall_is_said_once_after_a_minute_and_not_while_paused() {
        let mut state = State::default();
        assert_eq!(state.frame(10, false), None);
        assert_eq!(state.frame(10, false), None);
        assert_eq!(state.frame(10, false), None);
        assert_eq!(state.frame(10, false), None);
        assert_eq!(state.frame(10, false), Some(Event::Stalled(10)), "five answers 15 s apart");
        assert_eq!(state.frame(10, false), None, "said once");
        assert_eq!(state.frame(11, false), None);
        let mut paused = State::default();
        for _ in 0..10 {
            assert_eq!(paused.frame(10, true), None);
        }
    }

    #[test]
    fn a_black_screen_is_said_after_four_black_pictures() {
        let mut state = State::default();
        for _ in 0..3 {
            assert_eq!(state.picture(3), None);
        }
        assert_eq!(state.picture(200), None, "a bright one starts again");
        for _ in 0..3 {
            assert_eq!(state.picture(0), None);
        }
        assert_eq!(state.picture(0), Some(Event::Black));
        assert_eq!(state.picture(0), None, "said once");
    }

    #[test]
    fn the_brightest_pixel_is_found() {
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
        }
        assert_eq!(brightest(&bytes), Ok(255));
    }
}
