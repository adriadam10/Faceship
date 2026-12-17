//! The console behind the recompiled code: guest threads, interrupts, timers, hardware
//! registers, and the system-software services the game's SDK calls.

#[macro_use(eprintln)]
extern crate sb4_runtime;

pub mod boot;
mod bus;
pub mod crash;
pub mod diag;
mod dsp;
mod exi;
pub use sb4_gx as gx;
pub mod ios;
mod ipc;
mod irq;
mod nand;
pub mod report;
pub mod saves;
pub mod sched;
pub mod stage;
mod timers;

pub use bus::AudioSink;
pub use sb4_audio::dac::Surround;
use bus::Bus;
use irq::Irq;
use sb4_runtime::clock;
use sb4_runtime::cpu::{TIMEBASE_HZ, install_idle_hook, install_poll_hook, install_spr_hook};
use sb4_runtime::{Cpu, Mem};
use sched::Sched;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use timers::{Event, Timers};

/// Addresses of the guest OS routines the runtime calls into.
#[derive(Clone, Copy, Debug)]
pub struct GuestOs {
    /// The external-interrupt dispatcher: `(exception number, context)`.
    pub dispatch_interrupt: u32,
    /// The decrementer (alarm) handler: `(exception number, context)`.
    pub decrementer_callback: u32,
}

#[derive(Clone, Debug)]
pub struct Paths {
    /// The extracted game partition (`sys/`, `files/`).
    pub disc: PathBuf,
    /// Host folder standing in for the console's internal storage.
    pub nand: PathBuf,
    /// Where the game's save as it was is kept before the game replaces it (see [`saves`]):
    /// the folder, and the save's file name in the title's data folder. `None`: no backups.
    pub save_backups: Option<(PathBuf, String)>,
    /// The console's language, as its number for it (1 English, 3 French, 4 Spanish), set in
    /// the console's settings at every start. `None`: as the settings have it.
    pub language: Option<u8>,
    /// The console's surround, and what the audio program makes of it: the console is set to
    /// surround (else stereo) at every start where it is not [`Surround::Off`].
    pub surround: Surround,
}

pub struct Machine {
    mem: Mem,
    os: GuestOs,
    irq: Irq,
    sched: Sched,
    timers: Timers,
    pub(crate) bus: Bus,
    /// Decrementer value and the guest time it was written at.
    decrementer: Mutex<(u32, u64)>,
    on_attention: fn(),
}

static MACHINE: OnceLock<Machine> = OnceLock::new();

/// When the display's next field starts, in guest time (0 before the first is timed). Kept
/// outside the locks, for the frame sink to read.
static NEXT_FIELD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Whether the display is to hold its next field back (see [`set_field_gate`]), and since when
/// it has (guest time, 0 while it has not).
static FIELD_GATE: OnceLock<fn() -> bool> = OnceLock::new();
static HELD_SINCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How often a held field looks again, and the longest it is held, in guest nanoseconds.
const GATE_LOOK: u64 = 1_000_000;
const GATE_MOST: u64 = 1_000_000_000;

/// Has the display hold its next field back while `gate` says so (the renderer has no room for
/// another frame): the game, which waits for the field before it starts its next frame, waits
/// there, where its interrupts are taken, and not as it hands that frame over, where they are
/// not (in a store to the graphics registers). Its sound goes on meanwhile: held up as it
/// handed frames over, it missed queueing its sound buffers, and the music stuttered or broke
/// off while the renderer fell behind, as in a level's first moments. (A second at most: then
/// the field comes, and the frame is waited for as it is handed over.)
pub fn set_field_gate(gate: fn() -> bool) {
    let _ = FIELD_GATE.set(gate);
}

/// Whether the field due now is held back (see [`set_field_gate`]).
fn field_held(now: u64) -> bool {
    use std::sync::atomic::Ordering::Relaxed;
    let Some(gate) = FIELD_GATE.get() else { return false };
    let since = HELD_SINCE.load(Relaxed);
    if gate() && (since == 0 || now.saturating_sub(since) < GATE_MOST) {
        if since == 0 {
            HELD_SINCE.store(now.max(1), Relaxed);
        }
        return true;
    }
    HELD_SINCE.store(0, Relaxed);
    false
}

fn set_next_field(at: u64) {
    NEXT_FIELD.store(at.max(1), std::sync::atomic::Ordering::Relaxed);
}

/// When the display starts its next field, by the host's clock: when the console would first
/// show a frame the game finishes now. `None` before the display runs, and while the game is
/// held still (no field is coming).
pub fn next_field() -> Option<Instant> {
    let at = NEXT_FIELD.load(std::sync::atomic::Ordering::Relaxed);
    if at == 0 {
        return None;
    }
    clock::host_time(at)
}

/// Holds the game still, or lets it go on: the guest's clock stops, and with it the display's
/// fields, the alarms, the audio DMA and the time base. Guest code runs on until it waits for
/// one of those, which is within the frame it is in, and goes on from there afterwards with
/// nothing to catch up on.
pub fn set_held(held: bool) {
    clock::set_held(held);
}

/// Whether the game is held still.
pub fn is_held() -> bool {
    clock::is_held()
}

/// How fast the game runs, in thousandths of its own speed (1000: as the console runs it).
pub fn set_speed(speed: u32) {
    clock::set_speed(speed);
}

pub(crate) fn machine() -> &'static Machine {
    MACHINE.get().expect("machine is installed")
}

/// Special-purpose registers with behavior: the decrementer counts down in time-base ticks and
/// interrupts when it passes zero.
fn spr_hook(_cpu: &mut Cpu, spr: u32, write: Option<u32>) -> Option<u32> {
    const DEC: u32 = 22;
    if spr != DEC {
        return None;
    }
    let m = machine();
    let mut dec = m.decrementer.lock().unwrap();
    match write {
        Some(value) => {
            let now = clock::now();
            *dec = (value, now);
            if value < 0x8000_0000 {
                m.timers.schedule(Event::Decrementer, now + clock::nanos(value as u64 + 1));
            } else {
                m.timers.cancel(Event::Decrementer);
            }
            Some(0)
        }
        None => {
            let elapsed = clock::ticks(clock::now().saturating_sub(dec.1)) as u32;
            Some(dec.0.wrapping_sub(elapsed))
        }
    }
}

#[cfg(windows)]
fn raise_timer_resolution() {
    #[link(name = "winmm")]
    unsafe extern "system" {
        fn timeBeginPeriod(period_ms: u32) -> u32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn SetProcessInformation(process: isize, class: i32, information: *const PowerThrottling, size: u32) -> i32;
    }
    /// `PROCESS_POWER_THROTTLING_STATE`: which policies the process decides itself, and what it wants of them.
    #[repr(C)]
    struct PowerThrottling {
        version: u32,
        control: u32,
        state: u32,
    }
    const PROCESS_POWER_THROTTLING: i32 = 4;
    const IGNORE_TIMER_RESOLUTION: u32 = 4;
    // Windows 11 goes back to coarse sleeps while a program's window is covered or silent, unless
    // it says otherwise. (Older ones know no such policy and refuse, which is as well.)
    let honoured = PowerThrottling { version: 1, control: IGNORE_TIMER_RESOLUTION, state: 0 };
    // Sleeps default to ~15 ms granularity, far too coarse for 60 Hz video timing.
    unsafe {
        timeBeginPeriod(1);
        SetProcessInformation(GetCurrentProcess(), PROCESS_POWER_THROTTLING, &honoured, size_of::<PowerThrottling>() as u32);
    }
}

/// Keeps macOS from napping the process or coalescing its timers while the game runs: the
/// video field and the audio frames are timed in milliseconds.
#[cfg(target_os = "macos")]
fn raise_timer_resolution() {
    use objc2_foundation::{NSActivityOptions, NSProcessInfo, ns_string};
    static ACTIVITY: OnceLock<usize> = OnceLock::new();
    ACTIVITY.get_or_init(|| {
        let options = NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical;
        let token = NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, ns_string!("The game is running"));
        // The token ends the activity when it is released, so it is kept for the whole process.
        objc2::rc::Retained::into_raw(token).cast::<()>() as usize
    });
}

#[cfg(not(any(windows, target_os = "macos")))]
fn raise_timer_resolution() {}

/// What the timer thread and the threads that run the game's code do first: where the system
/// has a way to ask, they are scheduled ahead of background work, as they must keep their pace
/// (macOS), and they are given a stack to report a fault from.
pub(crate) fn start_thread() {
    crash::prepare_thread();
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
        }
        /// `QOS_CLASS_USER_INTERACTIVE`.
        const USER_INTERACTIVE: u32 = 0x21;
        // SAFETY: the call only sets the scheduling class of the thread it is made on.
        unsafe { pthread_set_qos_class_self_np(USER_INTERACTIVE, 0) };
    }
}

/// Reads the running title's identity from the extracted disc and prepares internal storage.
fn title_environment(paths: &Paths) -> std::io::Result<ios::Environment> {
    let tmd = boot::read_file(&paths.disc.join("tmd.bin"), 0x194)?;
    let ticket = boot::read_file(&paths.disc.join("ticket.bin"), 0)?;
    let boot = boot::read_file(&paths.disc.join("sys").join("boot.bin"), 0x20)?;
    let id = u64::from_be_bytes(tmd[0x18C..0x194].try_into().unwrap());
    let maker = &boot[4..6];
    let saves = std::fs::create_dir_all(&paths.nand).and_then(|()| nand::take(&paths.nand)).and_then(|()| nand::prepare(&paths.nand, ios::es::Title::dir(id).trim_start_matches('/')));
    saves.map_err(|e| std::io::Error::new(e.kind(), format!("{e} (the folder of the saves, {})", paths.nand.display())))?;
    if let Some(language) = paths.language {
        match nand::set_language(&paths.nand, language) {
            Ok(Some(before)) => eprintln!("the console's language is now {language} (it was {before})"),
            Ok(None) => {}
            Err(e) => eprintln!("the console's language could not be set ({e}); the game starts in the one it had"),
        }
    }
    let sound = if paths.surround == Surround::Off { nand::SOUND_STEREO } else { nand::SOUND_SURROUND };
    match nand::set_sound(&paths.nand, sound) {
        Ok(Some(before)) => eprintln!("the console's sound setting is now {} (it was {before})", if sound == nand::SOUND_SURROUND { "surround" } else { "stereo" }),
        Ok(None) => {}
        Err(e) => eprintln!("the console's sound setting could not be set ({e}); the game starts with the one it had"),
    }
    // What a crash in the middle of a write left behind: the files are as they were before it.
    ios::fs::remove_unfinished_writes(&paths.nand);
    Ok(ios::Environment {
        nand: paths.nand.clone(),
        disc: paths.disc.clone(),
        title: std::sync::Arc::new(ios::es::Title { id, tmd, ticket }),
        group_id: u16::from_be_bytes([maker[0], maker[1]]),
        save_backups: paths
            .save_backups
            .as_ref()
            .map(|(dir, file)| std::sync::Arc::new(saves::SaveBackups::new(dir.clone(), &format!("{}/data/{file}", ios::es::Title::dir(id))))),
    })
}

/// How the program is ended with an exit code, when not simply by the thread that wants to.
pub static EXIT: OnceLock<fn(i32) -> !> = OnceLock::new();

/// Sets up the machine around `mem`. Call once, before running guest code.
pub fn install(mem: Mem, os: GuestOs, paths: Paths, on_attention: fn()) -> std::io::Result<()> {
    let environment = title_environment(&paths)?;
    let machine = Machine {
        mem,
        os,
        irq: Irq::default(),
        sched: Sched::default(),
        timers: Timers::default(),
        bus: Bus::default(),
        decrementer: Mutex::new((0xFFFF_FFFF, clock::now())),
        on_attention,
    };
    if MACHINE.set(machine).is_err() {
        panic!("machine installed twice");
    }
    let m = self::machine();
    m.bus.dsp.lock().unwrap().set_surround(paths.surround);
    m.bus.hollywood.lock().unwrap().ipc.ios.configure(environment);
    sb4_runtime::mem::install_hardware(m);
    install_poll_hook(sched::poll);
    install_idle_hook(sched::idle);
    install_spr_hook(spr_hook);

    // A host panic on a guest thread would otherwise strand every other guest thread. (The
    // hook in place may be the crash reports' own, which reports at once: the message is
    // printed as before it, and the report made below, with the guest's state in it.)
    let earlier = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if !crash::print_panic(info) {
            earlier(info);
        }
        sched::with_current_cpu(|cpu| {
            eprintln!("guest state at the failure:");
            diag::dump_cpu(cpu);
        });
        // Kept as a file too (see `crash`), with the lines above in it.
        crash::report_panic(info);
        // On the window's thread where there is one: ended from another while that is in the
        // graphics driver, the process may never be gone. Not waited for longer than a little.
        if let Some(exit) = EXIT.get() {
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_secs(5));
                std::process::exit(101);
            });
            exit(101);
        }
        std::process::exit(101);
    }));

    set_clock();
    raise_timer_resolution();
    clock::on_change(|| self::machine().timers.clock_changed());
    let first = clock::now() + bus::FIELD_NANOS;
    set_next_field(first);
    m.timers.schedule(Event::VideoField, first);
    std::thread::Builder::new()
        .name("timers".into())
        .spawn(move || {
            start_thread();
            m.timers.run(|event, due| match event {
                Event::Decrementer => m.irq.fire_decrementer(),
                Event::VideoField => {
                    let now = clock::now();
                    if field_held(now) {
                        m.timers.schedule(Event::VideoField, now + GATE_LOOK);
                        return;
                    }
                    // Keep a steady cadence, but do not try to catch up after a long stall.
                    let next = due + bus::FIELD_NANOS;
                    let next = if next > now { next } else { now + bus::FIELD_NANOS };
                    set_next_field(next);
                    m.video_field();
                    m.timers.schedule(Event::VideoField, next);
                }
                Event::AudioFrame => m.audio_frame(due),
            })
        })
        .expect("spawn timer thread");
    Ok(())
}

/// Sets the console's clock to the player's own, as the console's menu does before it starts a
/// game. Call before guest code runs.
pub fn set_clock() {
    sb4_runtime::cpu::set_time_base(u64::from(exi::console_seconds()) * TIMEBASE_HZ);
}

/// Asks the running guest thread to print its state at its next poll point, then calls the
/// `on_attention` callback given to [`install`].
pub fn request_state_dump() {
    machine().irq.request_attention();
}

/// Waits until the game has finished a save it is in the middle of, a few seconds at most: ended
/// there, it would leave half a save behind.
pub fn finish_saving() {
    if !ios::fs::saving() {
        return;
    }
    // Held still (the settings menu is open), the game would never finish it.
    clock::set_held(false);
    let since = Instant::now();
    while ios::fs::saving() && since.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// For a game that is about to end for a restart, after [`finish_saving`]: holds the game still, so
/// that it starts no save, and lets go of the save's storage, which the next game takes at once.
pub fn hand_over_saves() {
    clock::set_held(true);
    nand::release();
}

/// Sends every frame the game finishes to `sink` (a renderer). Without a sink, draws are
/// parsed and counted but nothing is built for display.
pub fn set_frame_sink(sink: gx::FrameSink) {
    machine().bus.graphics.lock().unwrap().stream.set_sink(sink);
}

/// Shows the HD texture pack's copies of the textures whose keys are given (see
/// `sb4_hd::texture_key`) in their place, or, with `None`, the game's own textures.
pub fn set_hd_pack(keys: Option<std::sync::Arc<std::collections::HashSet<u64>>>) {
    machine().bus.graphics.lock().unwrap().stream.set_hd_pack(keys);
}

/// The HD texture pack switched on (its keys) or off while the game runs: from the next frame,
/// every texture is decided afresh, with the pack's copies or without.
pub fn switch_hd_pack(keys: Option<std::sync::Arc<std::collections::HashSet<u64>>>) {
    machine().bus.graphics.lock().unwrap().stream.switch_hd_pack(keys);
}

/// Shows the files of the player's own texture pack (in Dolphin's format) in place of the
/// textures they are named after, before the HD pack's copies, or, with `None`, no such pack.
pub fn set_community_pack(pack: Option<std::sync::Arc<sb4_hd::community::Pack>>) {
    machine().bus.graphics.lock().unwrap().stream.set_community_pack(pack);
}

/// Writes every texture the game shows from now on to `dump`, once each, or stops doing so.
pub fn set_texture_dump(dump: Option<std::sync::Arc<sb4_hd::dump::Dumper>>) {
    machine().bus.graphics.lock().unwrap().stream.set_texture_dump(dump);
}

/// Repaints the game's textures that `replacements` names as they are uploaded (the button
/// prompts of the controller in use), or, with `None`, leaves every texture as the game has it.
pub fn set_texture_replacements(replacements: Option<std::sync::Arc<dyn gx::texture::Replacements>>) {
    machine().bus.graphics.lock().unwrap().stream.set_replacements(replacements);
}

/// Sends the sound the game plays to `sink`, a buffer at a time. Without a sink the audio
/// hardware still runs at its pace, silently.
pub fn set_audio_sink(sink: AudioSink) {
    *machine().bus.audio_sink.lock().unwrap() = Some(sink);
}

/// Development aid: prints the graphics commands of `frames` (counting from 1).
pub fn trace_frames(frames: std::ops::RangeInclusive<u64>) {
    machine().bus.graphics.lock().unwrap().stream.set_trace(frames);
}

/// Development aid: draws a frame recorded with `SB4_RECORD` (see [`gx::record`]), as if the game
/// had just sent it.
pub fn play_recording(recording: &gx::record::Recording) {
    let m = machine();
    let mem = m.mem;
    m.bus.graphics.lock().unwrap().stream.play(recording, mem);
}

/// Runs the guest from `entry` on the calling host thread, which becomes the guest's first
/// thread. Returns if the entry point returns.
pub fn run_main_thread(entry: u32) {
    start_thread();
    diag::install_crash_report(machine().mem);
    let mut cpu = Cpu::new(machine().mem);
    sched::adopt_main_thread(&cpu);
    cpu.call_indirect(entry);
}
