//! Development aid, `SB4_CTL=<path>`: commands to a running game, one per line, so that a run
//! is looked at and steered where it is, by a person or an agent, instead of a new run with
//! other options. On Linux and macOS the path is a named pipe (made if missing:
//! `echo "shot /tmp/a.png" > <path>`); on Windows a file the game takes the lines from and
//! removes (`echo shot C:\a.png >> <path>`). Each command answers with a `ctl:` line in the log.
//! The commands go by the window's frames: there are none with `--headless`.
//!
//! - `frame`: the number of the last frame handed to the screen (as `--press` counts them).
//! - `shot PATH`: the next game frame drawn, written as a PNG as `--dump-frames` writes one.
//! - `press FRAMES BUTTONS [HELD]`: FRAMES frames from now, BUTTONS (`A`, `A+B`, names as
//!   `--press` takes them, `SPIN` only pressed once) pressed once, or held for HELD frames; a
//!   hold ends without letting go of what a `--hold` still holds.
//! - `exit`: the game ends, as closing its window ends it.
//!
//! The idea comes from mkw-recomp's `runtime/core/base/ctl.c` (MIT).

use std::io::BufRead;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// A command, as read from its line.
#[derive(Debug, PartialEq)]
enum Command {
    Frame,
    Shot(PathBuf),
    Press { after: u64, bits: u32, held: Option<u64> },
    Exit,
}

const USAGE: &str = "frame | shot PATH | press FRAMES BUTTONS [HELD] | exit";

fn number(text: &str) -> Option<u64> {
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

fn parse(line: &str) -> Result<Command, String> {
    let line = line.trim();
    let (word, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(w, r)| (w, r.trim()));
    let args: Vec<&str> = rest.split_whitespace().collect();
    let bad = || format!("`{line}` is not one of: {USAGE}");
    Ok(match (word, args.as_slice()) {
        ("frame", []) => Command::Frame,
        // A path may hold spaces: all of the rest is it.
        ("shot", [_, ..]) => Command::Shot(PathBuf::from(rest)),
        ("press", [after, buttons, held @ ..]) if held.len() <= 1 => {
            let after = number(after).ok_or_else(bad)?;
            let bits = buttons.split('+').try_fold(0u32, |bits, name| crate::parse_button(name).map(|b| bits | b)).ok_or_else(bad)?;
            let held = match held {
                [] => None,
                [frames] => Some(number(frames).filter(|&f| f > 0 && bits & crate::SPIN == 0).ok_or_else(bad)?),
                _ => return Err(bad()),
            };
            Command::Press { after, bits, held }
        }
        ("exit", []) => Command::Exit,
        _ => return Err(bad()),
    })
}

/// Waits until frame `frame` has been handed to the screen.
fn wait_for(shown: &AtomicU64, frame: u64) {
    while shown.load(Ordering::Relaxed) < frame {
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn run(line: &str, shown: &Arc<AtomicU64>) {
    if line.trim().is_empty() {
        return;
    }
    let now = shown.load(Ordering::Relaxed);
    match parse(line) {
        Err(e) => eprintln!("ctl: {e}"),
        // (Paused: the settings menu is open, or the window is in the background with "pause".)
        Ok(Command::Frame) => eprintln!("ctl: frame {now}{}", if sb4_hw::is_held() { " (paused)" } else { "" }),
        Ok(Command::Shot(path)) => {
            sb4_render::shoot(path.clone());
            eprintln!("ctl: shot {} asked for at frame {now}", path.display());
        }
        Ok(Command::Press { after, bits, held }) => {
            let shown = shown.clone();
            std::thread::spawn(move || {
                let at = now.saturating_add(after);
                wait_for(&shown, at);
                match held {
                    None => {
                        crate::tap(bits);
                        eprintln!("ctl: pressed {bits:#x} at frame {at}");
                    }
                    Some(frames) => {
                        let held = crate::hold_first(bits, true);
                        eprintln!("ctl: holding {bits:#x} from frame {at} (held: {held:#x})");
                        wait_for(&shown, at.saturating_add(frames));
                        let held = crate::hold_first(bits, false);
                        eprintln!("ctl: let go of {bits:#x} at frame {} (held: {held:#x})", at.saturating_add(frames));
                    }
                }
            });
        }
        Ok(Command::Exit) => {
            eprintln!("ctl: exit at frame {now}");
            sb4_render::exit(0);
        }
    }
}

/// The lines of a command file: UTF-8, or UTF-16 as Windows PowerShell 5 writes with `>>`.
#[cfg_attr(unix, allow(dead_code))]
fn text_of(bytes: &[u8]) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => {
            let units: Vec<u16> = rest.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
            String::from_utf16_lossy(&units)
        }
        _ => String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).into_owned(),
    }
}

/// Reads commands from `path` on a thread of its own for as long as the game runs.
pub fn start(path: PathBuf, shown: Arc<AtomicU64>) {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::FileTypeExt;
        let is_pipe = std::fs::metadata(&path).is_ok_and(|m| m.file_type().is_fifo());
        if !is_pipe {
            let made = match std::ffi::CString::new(path.as_os_str().as_bytes()) {
                Ok(c) if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } == 0 => Ok(()),
                Ok(_) => Err(std::io::Error::last_os_error().to_string()),
                Err(_) => Err("the path holds a NUL".to_string()),
            };
            if let Err(e) = made {
                eprintln!("ctl: {} is not a named pipe and none could be made there: {e}", path.display());
                return;
            }
        }
    }
    // Linux with Yama's `ptrace_scope` 1 lets only a process's parents look into it: a watcher
    // that runs the game through another program (gamescope) names itself in `SB4_PTRACER` so
    // that the debugger it starts may read the game's stacks.
    #[cfg(target_os = "linux")]
    if let Some(pid) = std::env::var("SB4_PTRACER").ok().and_then(|p| p.parse::<libc::c_ulong>().ok()) {
        if unsafe { libc::prctl(libc::PR_SET_PTRACER, pid, 0, 0, 0) } != 0 {
            eprintln!("ctl: process {pid} could not be let in to read the stacks: {}", std::io::Error::last_os_error());
        }
    }
    // The process is said so that a watcher finds the game behind a program that runs it.
    eprintln!("ctl: reading commands from {} (process {})", path.display(), std::process::id());
    let spawned = std::thread::Builder::new().name("ctl".into()).spawn(move || {
        loop {
            #[cfg(unix)]
            {
                // Opening waits for a writer; its end (EOF) waits for the next one.
                match std::fs::File::open(&path) {
                    Ok(file) => {
                        // A line that is not UTF-8 is read as well as it can be, and the next ones still are.
                        let mut reader = std::io::BufReader::new(file);
                        let mut line = Vec::new();
                        while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                            run(&String::from_utf8_lossy(&line), &shown);
                            line.clear();
                        }
                    }
                    Err(e) => {
                        eprintln!("ctl: {} cannot be read: {e}", path.display());
                        return;
                    }
                }
            }
            #[cfg(not(unix))]
            {
                // The lines written so far are taken by moving the file away, so that a line
                // written meanwhile goes into a new file instead of being lost.
                let mut taken = path.clone().into_os_string();
                taken.push(".taking");
                let taken = PathBuf::from(taken);
                if std::fs::rename(&path, &taken).is_ok() {
                    let text = match std::fs::read(&taken) {
                        Ok(bytes) => text_of(&bytes),
                        Err(e) => {
                            eprintln!("ctl: {} could not be read: {e}", taken.display());
                            String::new()
                        }
                    };
                    let _ = std::fs::remove_file(&taken);
                    for line in text.lines() {
                        run(line, &shown);
                    }
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    });
    if let Err(e) = spawned {
        eprintln!("ctl: no thread for the commands: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_are_read_from_their_lines() {
        assert_eq!(parse("frame"), Ok(Command::Frame));
        assert_eq!(parse(" shot /tmp/a b.png "), Ok(Command::Shot("/tmp/a b.png".into())));
        assert_eq!(parse("press 10 A"), Ok(Command::Press { after: 10, bits: sb4_input::button::A, held: None }));
        assert_eq!(
            parse("press 0 a+b 30"),
            Ok(Command::Press { after: 0, bits: sb4_input::button::A | sb4_input::button::B, held: Some(30) })
        );
        assert_eq!(parse("exit"), Ok(Command::Exit));
    }

    #[test]
    fn a_command_file_is_read_as_powershell_writes_it() {
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("frame\r\n".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        assert_eq!(text_of(&utf16).lines().next(), Some("frame"));
        assert_eq!(text_of(b"\xEF\xBB\xBFframe\n").lines().next(), Some("frame"));
    }

    #[test]
    fn a_wrong_line_says_what_is_taken() {
        for line in ["", "shot", "press 1 Q", "press 1 A 0", "press 1 SPIN 30", "press 1 A 2 3", "frame 2", "pause", "jump"] {
            let e = parse(line).unwrap_err();
            assert!(e.contains(USAGE), "{line}: {e}");
        }
    }
}
