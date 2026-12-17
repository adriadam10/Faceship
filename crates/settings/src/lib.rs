//! Settings shared by the launcher and the game runtime. Owned by the launcher work; see PLAN.md.
//!
//! The file is TOML at `%APPDATA%\sb4-recomp\settings.toml` on Windows and at
//! `~/Library/Application Support/sb4-recomp/settings.toml` on macOS ([`Settings::default_path`]).
//! Every table and field has a default, so a missing file, a missing table or a missing field
//! all load cleanly, and an old file keeps working when fields are added.
//!
//! ```no_run
//! let mut settings = sb4_settings::Settings::load_or_default();
//! settings.graphics.msaa = 4;
//! settings.save().unwrap();
//! ```

mod bindings;
mod play;

pub use bindings::{
    Action, AxisDirection, Bindings, GamepadBind, Hand, InputBind, Key, MouseButton, PadAxis, PadButton,
    PadKind, ParseBindError, Slot, VrInput, VrPad, Way, swap_face_buttons,
};

pub use play::{Bound, FAST_FORWARD_SPEEDS, FROM_LAUNCHER, InBackground, Language, PlaySettings, RESTART_EXIT_CODE, TextSpeed, discord_application, restart_event_name};

use serde::{Deserialize, Serialize};
use std::fmt;
use std::path::{Path, PathBuf};

/// Game ID the tools and the launcher accept.
pub const GAME_ID: &str = "SB4E01";

/// Folder name under the per-user configuration directory.
pub const APP_DIR_NAME: &str = "sb4-recomp";

/// The app bundle (`Starship.app`) that the program `exe` runs from, when it is one of the
/// programs in the bundle's `Contents/MacOS` folder.
pub fn app_bundle(exe: &Path) -> Option<&Path> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let app = contents.parent()?;
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|n| n == name);
    (named(macos, "MacOS") && named(contents, "Contents") && app.extension().is_some_and(|e| e == "app")).then_some(app)
}

/// File name of the settings file inside [`APP_DIR_NAME`].
pub const SETTINGS_FILE_NAME: &str = "settings.toml";

/// Current value of [`Settings::version`]. Version 2 brought alternate bindings, new default
/// layouts, the automatic pointer and the button prompt setting; version 3 HDR's automatic max
/// brightness, version 4 its automatic midpoint (see [`Settings::from_toml`]).
pub const SCHEMA_VERSION: u32 = 4;

/// Native output of the game: 16:9 anamorphic.
pub const NATIVE_ASPECT: f32 = 16.0 / 9.0;

/// The narrowest picture: the game's own for a console set to 4:3. A screen or a window
/// narrower than that shows it with bars above and below.
pub const NARROWEST_ASPECT: f32 = 4.0 / 3.0;

// ---------------------------------------------------------------------------------------------
// Root
// ---------------------------------------------------------------------------------------------

/// Everything the launcher writes and the runtime reads.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Schema version, [`SCHEMA_VERSION`] when written by this crate.
    pub version: u32,
    pub game: GameSettings,
    pub display: DisplaySettings,
    pub graphics: GraphicsSettings,
    pub audio: AudioSettings,
    pub input: InputSettings,
    pub vr: VrSettings,
    /// How the game is played: what it does in the background, its language.
    pub play: PlaySettings,
    /// Launcher-only preferences. The runtime ignores this table.
    pub launcher: LauncherSettings,
    /// How the launcher keeps the game and itself up to date. The runtime ignores this table.
    pub updates: UpdateSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SCHEMA_VERSION,
            game: GameSettings::default(),
            display: DisplaySettings::default(),
            graphics: GraphicsSettings::default(),
            audio: AudioSettings::default(),
            input: InputSettings::default(),
            vr: VrSettings::default(),
            play: PlaySettings::default(),
            launcher: LauncherSettings::default(),
            updates: UpdateSettings::default(),
        }
    }
}

/// Why settings could not be read or written.
#[derive(Debug)]
pub enum SettingsError {
    Io(std::io::Error),
    Parse(toml::de::Error),
    Serialize(toml::ser::Error),
}

impl fmt::Display for SettingsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "settings file I/O failed: {e}"),
            Self::Parse(e) => write!(f, "settings file is not valid: {e}"),
            Self::Serialize(e) => write!(f, "settings could not be written as TOML: {e}"),
        }
    }
}

impl std::error::Error for SettingsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::Parse(e) => Some(e),
            Self::Serialize(e) => Some(e),
        }
    }
}

impl From<std::io::Error> for SettingsError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// The folder dumped textures go to (see [`Settings::texture_dump_dir`]).
pub const TEXTURE_DUMP_DIR_NAME: &str = "texture-dump";

impl Settings {
    /// The folder of the settings, and of what goes beside them (the crash reports, the saves'
    /// backups, the texture dump): `%APPDATA%\sb4-recomp` on Windows,
    /// `~/Library/Application Support/sb4-recomp` on macOS, and elsewhere
    /// `$XDG_CONFIG_HOME/sb4-recomp` or `~/.config/sb4-recomp`.
    pub fn default_dir() -> PathBuf {
        #[cfg(target_os = "macos")]
        let base = std::env::var_os("HOME")
            .filter(|v| !v.is_empty())
            .map(|h| PathBuf::from(h).join("Library").join("Application Support"))
            .unwrap_or_else(|| PathBuf::from("."));
        #[cfg(not(target_os = "macos"))]
        let base = std::env::var_os("APPDATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("XDG_CONFIG_HOME")
                    .filter(|v| !v.is_empty())
                    .map(PathBuf::from)
            })
            .or_else(|| {
                std::env::var_os("HOME")
                    .filter(|v| !v.is_empty())
                    .map(|h| PathBuf::from(h).join(".config"))
            })
            .unwrap_or_else(|| PathBuf::from("."));
        base.join(APP_DIR_NAME)
    }

    /// The settings file: `settings.toml` in [`Settings::default_dir`].
    pub fn default_path() -> PathBuf {
        Self::default_dir().join(SETTINGS_FILE_NAME)
    }

    /// The console's storage (the game's saves) of a program that runs from an app bundle:
    /// `nand` in [`Settings::default_dir`], since the bundle is signed and may be read-only.
    pub fn bundle_nand_dir() -> PathBuf {
        Self::default_dir().join("nand")
    }

    /// Where the game writes its textures when `graphics.dump_textures` is on: `texture-dump`
    /// beside the settings file `settings_file`, wherever that really is (a path given from the
    /// working folder is made whole first). The files are the player's game data and never go
    /// into a git repository: a settings file kept inside one (a checkout the game is run
    /// from) sends them to the usual settings folder instead, and where there is none of
    /// those either (no `APPDATA` or `HOME`) to the system's temporary folder. Never the
    /// working folder as such.
    pub fn texture_dump_dir(settings_file: &Path) -> PathBuf {
        let beside = std::path::absolute(settings_file).ok().and_then(|file| Some(file.parent()?.to_path_buf()));
        // Without `APPDATA` or `HOME` the usual folder is the working folder: not a place.
        let usual = Some(Self::default_dir()).filter(|dir| dir.is_absolute());
        Self::texture_dump_dir_among(beside, usual, std::env::temp_dir().join(APP_DIR_NAME))
    }

    /// The first of the folders given that is a whole path outside any git repository, with
    /// `texture-dump` in it; `last` whatever it is.
    fn texture_dump_dir_among(beside: Option<PathBuf>, usual: Option<PathBuf>, last: PathBuf) -> PathBuf {
        let in_repository = |dir: &PathBuf| dir.ancestors().any(|above| above.join(".git").exists());
        [beside, usual].into_iter().flatten().find(|dir| dir.is_absolute() && !in_repository(dir)).unwrap_or(last).join(TEXTURE_DUMP_DIR_NAME)
    }

    /// Reads the default path. A missing or unreadable file gives the defaults.
    pub fn load_or_default() -> Self {
        Self::load_or_default_from(&Self::default_path())
    }

    /// Reads `path`. A missing or unreadable file gives the defaults.
    pub fn load_or_default_from(path: &Path) -> Self {
        Self::load_from(path).unwrap_or_default()
    }

    /// Reads `path`, reporting why it could not be used.
    pub fn load_from(path: &Path) -> Result<Self, SettingsError> {
        let text = std::fs::read_to_string(path)?;
        Self::from_toml(&text)
    }

    /// Parses TOML text, brings a file of an older version up to this one, and clamps every
    /// value into its valid range. A value this version cannot use (a word only a newer version
    /// knows, a number written as text) reads as its default, and costs none of the others.
    pub fn from_toml(text: &str) -> Result<Self, SettingsError> {
        let mut settings: Settings = match toml::from_str(text) {
            Ok(settings) => settings,
            Err(_) => {
                let table: toml::Table = toml::from_str(text).map_err(SettingsError::Parse)?;
                let usable = usable_part(&table, &|part| part);
                toml::Value::Table(usable).try_into().map_err(SettingsError::Parse)?
            }
        };
        if settings.version < 2 {
            settings.input.from_version_1();
        }
        if settings.version < 3 {
            settings.display.from_version_2();
        }
        if settings.version < 4 {
            settings.display.from_version_3();
        }
        settings.sanitize();
        Ok(settings)
    }

    /// The TOML text [`Settings::save`] writes.
    pub fn to_toml(&self) -> Result<String, SettingsError> {
        toml::to_string_pretty(self).map_err(SettingsError::Serialize)
    }

    /// Writes the default path, creating the folder if needed.
    pub fn save(&self) -> Result<PathBuf, SettingsError> {
        let path = Self::default_path();
        self.save_to(&path)?;
        Ok(path)
    }

    /// Keeps a copy of a settings file that cannot be read at all, beside it, before something
    /// writes a new one over it. Returns the copy's path, `None` when there is no such file.
    pub fn keep_unreadable(path: &Path) -> Option<PathBuf> {
        if !path.is_file() || Self::load_from(path).is_ok() {
            return None;
        }
        let copy = path.with_extension("unreadable.toml");
        std::fs::copy(path, &copy).ok().map(|_| copy)
    }

    /// Writes `path` through a temporary file, so a crash never leaves half a file behind.
    pub fn save_to(&self, path: &Path) -> Result<(), SettingsError> {
        let text = self.to_toml()?;
        if let Some(dir) = path.parent() {
            if !dir.as_os_str().is_empty() {
                std::fs::create_dir_all(dir)?;
            }
        }
        // Its own for each program: the launcher and the game may be writing at the same moment.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".{}.tmp", std::process::id()));
        let tmp = PathBuf::from(tmp);
        // On the disk before it takes the old file's place: a power cut right after the rename
        // would otherwise leave an empty file under the settings' name.
        let written = std::fs::File::create(&tmp).and_then(|mut file| {
            std::io::Write::write_all(&mut file, text.as_bytes())?;
            file.sync_all()
        });
        match written.and_then(|()| std::fs::rename(&tmp, path)) {
            Ok(()) => Ok(()),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                Err(e.into())
            }
        }
    }

    /// Makes in `self` the changes that turn `before` into `after`, value by value, and leaves
    /// everything else in `self` as it is. For a program that edits settings while another may
    /// have written the file since: the game's own settings menu changes the file it reads
    /// afresh, so what the launcher saved in the meantime is kept.
    pub fn apply_changes(&mut self, before: &Settings, after: &Settings) -> Result<(), SettingsError> {
        let value = |s: &Settings| toml::Value::try_from(s).map_err(SettingsError::Serialize);
        let mut mine = value(self)?;
        merge_changes(&mut mine, &value(before)?, &value(after)?);
        let mut merged: Settings = mine.try_into().map_err(SettingsError::Parse)?;
        merged.sanitize();
        *self = merged;
        Ok(())
    }

    /// Clamps every value into its valid range. Called after loading.
    pub fn sanitize(&mut self) {
        self.version = SCHEMA_VERSION;
        self.display.sanitize();
        self.graphics.sanitize();
        self.audio.sanitize();
        self.input.sanitize();
        self.vr.sanitize();
        self.play.sanitize();
    }
}

/// The values of `table` that settings can be read from, each tried by itself (every one has a
/// default, so none needs another); `whole` puts a part of the table back in its place in the file.
fn usable_part(table: &toml::Table, whole: &dyn Fn(toml::Table) -> toml::Table) -> toml::Table {
    let mut usable = toml::Table::new();
    for (key, value) in table {
        let with = |value: toml::Value| whole(toml::Table::from_iter([(key.clone(), value)]));
        if toml::Value::Table(with(value.clone())).try_into::<Settings>().is_ok() {
            usable.insert(key.clone(), value.clone());
        } else if let toml::Value::Table(inner) = value {
            usable.insert(key.clone(), toml::Value::Table(usable_part(inner, &|part| with(toml::Value::Table(part)))));
        }
    }
    usable
}

/// Puts into `target` every value of `after` that differs from `before`'s, table by table; a
/// key `after` no longer has is taken out.
fn merge_changes(target: &mut toml::Value, before: &toml::Value, after: &toml::Value) {
    use toml::Value::Table;
    match (target, before, after) {
        (Table(target), Table(before), Table(after)) => {
            for (key, new) in after {
                match (before.get(key), target.get_mut(key)) {
                    (Some(old), _) if old == new => {}
                    (Some(old), Some(slot)) => merge_changes(slot, old, new),
                    _ => {
                        target.insert(key.clone(), new.clone());
                    }
                }
            }
            for key in before.keys().filter(|key| !after.contains_key(key.as_str())) {
                target.remove(key);
            }
        }
        (slot, _, new) => *slot = new.clone(),
    }
}

fn clamp_unit(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        1.0
    }
}

fn is_none<T>(v: &Option<T>) -> bool {
    v.is_none()
}

// ---------------------------------------------------------------------------------------------
// Game
// ---------------------------------------------------------------------------------------------

/// Where the game's files come from. Set either `extracted_dir`, or `disc_image` with
/// `common_key`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    /// The user's disc image (`.wbfs` or `.iso`).
    #[serde(skip_serializing_if = "is_none")]
    pub disc_image: Option<PathBuf>,
    /// File holding the 16-byte Wii common key, needed to read `disc_image`.
    #[serde(skip_serializing_if = "is_none")]
    pub common_key: Option<PathBuf>,
    /// File holding the key and starting value (32 bytes, or 64 hex digits) that lock a Wii's
    /// exported save (`data.bin`), needed to import one. The player's own: none is shipped.
    #[serde(skip_serializing_if = "is_none")]
    pub save_key: Option<PathBuf>,
    /// Folder holding an already extracted disc (`sys/main.dol` and `files/`).
    #[serde(skip_serializing_if = "is_none")]
    pub extracted_dir: Option<PathBuf>,
}

/// Which of the [`GameSettings`] paths the runtime should use.
#[derive(Clone, Debug, PartialEq)]
pub enum GameSource {
    /// Read files from this extracted folder.
    Extracted(PathBuf),
    /// Read the disc image with this key file.
    Disc { image: PathBuf, common_key: PathBuf },
}

impl GameSettings {
    /// The extracted folder wins when both are set; `None` when neither is complete.
    pub fn source(&self) -> Option<GameSource> {
        if let Some(dir) = &self.extracted_dir {
            return Some(GameSource::Extracted(dir.clone()));
        }
        match (&self.disc_image, &self.common_key) {
            (Some(image), Some(key)) => Some(GameSource::Disc {
                image: image.clone(),
                common_key: key.clone(),
            }),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Display
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowMode {
    Windowed,
    #[default]
    Borderless,
    Fullscreen,
}

impl WindowMode {
    pub const ALL: [Self; 3] = [Self::Windowed, Self::Borderless, Self::Fullscreen];

    pub fn label(self) -> &'static str {
        match self {
            Self::Windowed => "Windowed",
            Self::Borderless => "Borderless",
            Self::Fullscreen => "Fullscreen",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AspectRatio {
    /// Follow the window or screen shape.
    #[default]
    #[serde(rename = "auto")]
    Auto,
    /// The console's other shape: the game lays its screens out 608 units wide for it.
    #[serde(rename = "4:3")]
    Standard4x3,
    #[serde(rename = "16:10")]
    Wide16x10,
    #[serde(rename = "16:9")]
    Wide16x9,
    #[serde(rename = "21:9")]
    Ultrawide21x9,
    #[serde(rename = "32:9")]
    SuperUltrawide32x9,
    /// `custom_aspect_width : custom_aspect_height`.
    #[serde(rename = "custom")]
    Custom,
}

impl AspectRatio {
    pub const ALL: [Self; 7] = [
        Self::Auto,
        Self::Standard4x3,
        Self::Wide16x10,
        Self::Wide16x9,
        Self::Ultrawide21x9,
        Self::SuperUltrawide32x9,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Standard4x3 => "4:3",
            Self::Wide16x10 => "16:10",
            Self::Wide16x9 => "16:9",
            Self::Ultrawide21x9 => "21:9",
            Self::SuperUltrawide32x9 => "32:9",
            Self::Custom => "Custom",
        }
    }
}

/// Where the 2D HUD goes when the picture is wider than 16:9.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HudPlacement {
    /// Keep the HUD inside a centered 16:9 area.
    #[default]
    #[serde(rename = "centered_16_9")]
    Centered16x9,
    /// Anchor HUD elements to the screen edges.
    #[serde(rename = "edges")]
    Edges,
}

impl HudPlacement {
    pub const ALL: [Self; 2] = [Self::Centered16x9, Self::Edges];

    pub fn label(self) -> &'static str {
        match self {
            Self::Centered16x9 => "Centered 16:9",
            Self::Edges => "Screen edges",
        }
    }
}

/// How finely the picture's colours are kept on their way to the screen while HDR is off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
pub enum ColorDepth {
    /// 8 bits a channel, as the console's picture has: the picture is the console's bit for bit.
    #[default]
    #[serde(rename = "8")]
    Eight,
    /// The picture is drawn with 16 bits a channel and shown with 10, where the screen takes
    /// them (8, dithered, where it does not): no steps in smooth skies and glows.
    #[serde(rename = "10")]
    Ten,
}

impl ColorDepth {
    pub const ALL: [Self; 2] = [Self::Eight, Self::Ten];

    pub fn label(self) -> &'static str {
        match self {
            Self::Eight => "8-bit",
            Self::Ten => "10-bit",
        }
    }
}

/// The file has `"8"` or `"10"`; the plain numbers are taken too, and anything else is 8.
impl<'de> Deserialize<'de> for ColorDepth {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Either;
        impl serde::de::Visitor<'_> for Either {
            type Value = ColorDepth;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("8 or 10")
            }

            fn visit_i64<E: serde::de::Error>(self, bits: i64) -> Result<ColorDepth, E> {
                Ok(if bits == 10 { ColorDepth::Ten } else { ColorDepth::Eight })
            }

            fn visit_str<E: serde::de::Error>(self, word: &str) -> Result<ColorDepth, E> {
                Ok(if word.trim() == "10" { ColorDepth::Ten } else { ColorDepth::Eight })
            }
        }
        deserializer.deserialize_any(Either)
    }
}

/// The HDR settings' ranges: paper white and max brightness in nits (0 for each is automatic),
/// the midpoint in hundredths, highlights, saturation and the glow strength in percent, the
/// black level (no longer used) in its own steps.
pub const HDR_PAPER_WHITE: (u32, u32) = (80, 500);
pub const HDR_PEAK: (u32, u32) = (200, 4000);
pub const HDR_MIDPOINT: (u32, u32) = (10, 300);
pub const HDR_HIGHLIGHTS: (u32, u32) = (0, 100);
pub const HDR_SATURATION: (u32, u32) = (0, 100);
pub const HDR_BLACK_LEVEL: (i32, i32) = (-50, 50);
pub const HDR_GLOW: (u32, u32) = (100, 400);

/// HDR's reference white (ITU-R BT.2408), in nits: paper white where Windows does not say, and
/// the world's white at midpoint 1.00.
pub const HDR_REFERENCE_WHITE: f32 = 203.0;

/// Max brightness where the screen does not say its own: a common HDR screen's.
pub const HDR_PEAK_UNKNOWN: f32 = 1000.0;

/// What HDR's picture is sent to the screen as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HdrSignal {
    /// Windows' own HDR format: linear light in 16-bit floats, 1 for each 80 nits, in sRGB's
    /// primaries. The same picture; for a screen or driver that shows HDR10 wrongly.
    #[serde(rename = "scrgb")]
    ScRgb,
    /// HDR10: PQ in BT.2020's primaries, 10 bits a channel, what HDR screens take. Last, as serde
    /// wants it so: also what any word the file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Hdr10,
}

impl HdrSignal {
    pub const ALL: [Self; 2] = [Self::Hdr10, Self::ScRgb];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hdr10 => "HDR10",
            Self::ScRgb => "scRGB",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplaySettings {
    pub window_mode: WindowMode,
    /// Window or fullscreen resolution in pixels.
    pub width: u32,
    pub height: u32,
    /// Fullscreen refresh rate in Hz; 0 lets the monitor decide.
    pub refresh_rate: u32,
    /// Index into the system's monitor list; 0 is the primary monitor.
    pub monitor: u32,
    /// The monitor's system device name (`\\.\DISPLAY2` on Windows). Only for files without a
    /// `monitor_id`: Windows gives the names out anew as monitors come and go.
    pub monitor_name: String,
    /// What the system knows the monitor itself by (on Windows its device path, which goes with
    /// the monitor and the socket it is in): the one that counts (see
    /// [`DisplaySettings::choose_monitor`]). Empty in files from before it was kept.
    pub monitor_id: String,
    pub aspect_ratio: AspectRatio,
    /// Used when `aspect_ratio` is `custom`.
    pub custom_aspect_width: f32,
    pub custom_aspect_height: f32,
    pub hud: HudPlacement,
    /// Show the picture in HDR, where the screen and Windows have it on.
    pub hdr: bool,
    /// What HDR's picture is sent as.
    pub hdr_signal: HdrSignal,
    /// How bright the interface's white is in HDR (the game's HUD, menus, text and fades, and
    /// this menu), in nits; 0 is as bright as Windows shows its own windows on that screen.
    pub hdr_paper_white: u32,
    /// The brightest the picture is ever shown in HDR, in nits: the world's highlights are
    /// eased into it. 0 is what the screen says it can show.
    pub hdr_peak: u32,
    /// How bright the world (the 3D scene) is in HDR, in hundredths: at 100 its white is HDR's
    /// reference white ([`HDR_REFERENCE_WHITE`]) and its middle grey 37 nits. 0 is automatic:
    /// its white as bright as the interface's, paper white, as the picture is without HDR.
    pub hdr_midpoint: u32,
    /// How much the world's brightest colours (from half of white up) are raised in HDR, in
    /// percent; 0 shows the console's picture as it is, 100 white surfaces at twice the world's
    /// white.
    pub hdr_highlights: u32,
    /// More colour in the world in HDR, in percent: 0 is the console's colours, 100 half as
    /// much colour again.
    pub hdr_saturation: u32,
    /// How much is seen in the world's shadows in HDR, in hundredths: -50 darker, 50 more; 0 is
    /// the console's (black always stays black). For screens that hide what is near black.
    pub hdr_black_level: i32,
    /// How bright the light the game adds in its 3D scenes is in HDR (glows, sparkles, flames),
    /// in percent of what the game itself draws: 100 to 400.
    pub hdr_glow: u32,
    /// Without HDR: 8 or 10 bits a colour channel.
    pub color_depth: ColorDepth,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            window_mode: WindowMode::Borderless,
            width: 1920,
            height: 1080,
            refresh_rate: 0,
            monitor: 0,
            monitor_name: String::new(),
            monitor_id: String::new(),
            aspect_ratio: AspectRatio::Auto,
            custom_aspect_width: 21.0,
            custom_aspect_height: 9.0,
            hud: HudPlacement::Centered16x9,
            hdr: false,
            hdr_signal: HdrSignal::Hdr10,
            hdr_paper_white: 0,
            hdr_peak: 0,
            hdr_midpoint: 0,
            hdr_highlights: 40,
            hdr_saturation: 0,
            hdr_black_level: 0,
            hdr_glow: 100,
            color_depth: ColorDepth::Eight,
        }
    }
}

impl DisplaySettings {
    /// Which of the connected monitors these settings mean, as a place in `monitors`: each one's
    /// id and device name, the primary one first. The very monitor that was chosen, or the
    /// primary one while that is not connected. A file that does not say which it was has its
    /// place in the list and a name that may be another monitor's by now: the first place was
    /// the primary one, and still is; for another place the name is the better guess.
    pub fn choose_monitor(&self, monitors: &[(&str, &str)]) -> usize {
        if !self.monitor_id.is_empty() {
            return monitors.iter().position(|(id, _)| *id == self.monitor_id).unwrap_or(0);
        }
        if self.monitor == 0 {
            return 0;
        }
        let named = monitors.iter().position(|(_, name)| !self.monitor_name.is_empty() && *name == self.monitor_name);
        named.unwrap_or(self.monitor as usize).min(monitors.len().saturating_sub(1))
    }

    /// Width divided by height of the picture, for an output surface of the given size: never
    /// narrower than 4:3 ([`NARROWEST_ASPECT`]).
    pub fn aspect(&self, surface_width: u32, surface_height: u32) -> f32 {
        let value = match self.aspect_ratio {
            AspectRatio::Auto => surface_width as f32 / surface_height.max(1) as f32,
            AspectRatio::Standard4x3 => 4.0 / 3.0,
            AspectRatio::Wide16x10 => 16.0 / 10.0,
            AspectRatio::Wide16x9 => 16.0 / 9.0,
            // The marketing names are rounded: the panels are 64:27 and 32:9.
            AspectRatio::Ultrawide21x9 => 64.0 / 27.0,
            AspectRatio::SuperUltrawide32x9 => 32.0 / 9.0,
            AspectRatio::Custom => self.custom_aspect_width / self.custom_aspect_height,
        };
        if value.is_finite() && value > 0.0 {
            value.max(NARROWEST_ASPECT)
        } else {
            NATIVE_ASPECT
        }
    }

    fn sanitize(&mut self) {
        self.width = self.width.clamp(320, 16384);
        self.height = self.height.clamp(240, 16384);
        self.refresh_rate = self.refresh_rate.min(1000);
        if !(self.custom_aspect_width.is_finite() && self.custom_aspect_width >= 1.0) {
            self.custom_aspect_width = 21.0;
        }
        if !(self.custom_aspect_height.is_finite() && self.custom_aspect_height >= 1.0) {
            self.custom_aspect_height = 9.0;
        }
        self.custom_aspect_width = self.custom_aspect_width.min(100.0);
        self.custom_aspect_height = self.custom_aspect_height.min(100.0);
        if self.hdr_paper_white != 0 {
            self.hdr_paper_white = self.hdr_paper_white.clamp(HDR_PAPER_WHITE.0, HDR_PAPER_WHITE.1);
        }
        if self.hdr_peak != 0 {
            self.hdr_peak = self.hdr_peak.clamp(HDR_PEAK.0, HDR_PEAK.1);
        }
        if self.hdr_midpoint != 0 {
            self.hdr_midpoint = self.hdr_midpoint.clamp(HDR_MIDPOINT.0, HDR_MIDPOINT.1);
        }
        self.hdr_highlights = self.hdr_highlights.clamp(HDR_HIGHLIGHTS.0, HDR_HIGHLIGHTS.1);
        self.hdr_saturation = self.hdr_saturation.clamp(HDR_SATURATION.0, HDR_SATURATION.1);
        self.hdr_black_level = self.hdr_black_level.clamp(HDR_BLACK_LEVEL.0, HDR_BLACK_LEVEL.1);
        self.hdr_glow = self.hdr_glow.clamp(HDR_GLOW.0, HDR_GLOW.1);
    }

    /// Brings a version 2 file's HDR settings up to date: its max brightness of 1000 nits was
    /// never chosen (it was written for every file), and becomes automatic.
    fn from_version_2(&mut self) {
        if self.hdr_peak == 1000 {
            self.hdr_peak = 0;
        }
    }

    /// Brings a version 3 file's HDR settings up to date: its midpoint of 1.00 was written for
    /// every file (and put the world's white at 203 nits however bright the interface was, so
    /// the 3D scene looked dimmer than without HDR), and becomes automatic.
    fn from_version_3(&mut self) {
        if self.hdr_midpoint == 100 {
            self.hdr_midpoint = 0;
        }
    }

    /// Paper white in nits: the setting, or with 0 what Windows shows its own windows at on
    /// the screen (`system`, where it is known), else [`HDR_REFERENCE_WHITE`].
    pub fn paper_white(&self, system: Option<f32>) -> f32 {
        match self.hdr_paper_white {
            0 => system.filter(|n| n.is_finite()).map_or(HDR_REFERENCE_WHITE, |n| n.clamp(HDR_PAPER_WHITE.0 as f32, HDR_PAPER_WHITE.1 as f32)),
            nits => nits as f32,
        }
    }

    /// Max brightness in nits: the setting, or with 0 the brightest the screen says it shows
    /// (`screen`, where it says), else [`HDR_PEAK_UNKNOWN`].
    pub fn max_brightness(&self, screen: Option<f32>) -> f32 {
        match self.hdr_peak {
            0 => screen.filter(|n| n.is_finite()).map_or(HDR_PEAK_UNKNOWN, |n| n.clamp(HDR_PEAK.0 as f32, HDR_PEAK.1 as f32)),
            nits => nits as f32,
        }
    }

    /// The midpoint, highlights and saturation as the renderer takes them: 1 = 100. An automatic
    /// midpoint puts the world's white at `paper` white (nits).
    pub fn hdr_tone(&self, paper: f32) -> (f32, f32, f32) {
        (self.midpoint(paper), self.hdr_highlights as f32 / 100.0, self.hdr_saturation as f32 / 100.0)
    }

    /// The midpoint, 1 = 100: the setting, or with 0 what puts the world's white at `paper`
    /// white (nits).
    pub fn midpoint(&self, paper: f32) -> f32 {
        match self.hdr_midpoint {
            0 if paper.is_finite() && paper > 0.0 => paper / HDR_REFERENCE_WHITE,
            0 => 1.0,
            m => m as f32 / 100.0,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Graphics
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FramerateCap {
    #[default]
    Uncapped,
    /// Cap at the monitor's refresh rate.
    Monitor,
    /// Cap at `framerate_custom`.
    Custom,
}

impl FramerateCap {
    pub const ALL: [Self; 3] = [Self::Uncapped, Self::Monitor, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Uncapped => "Uncapped",
            Self::Monitor => "Monitor refresh",
            Self::Custom => "Custom",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureFilter {
    /// Whatever each of the game's materials asks for. A settings file from when there was a
    /// third choice, "nearest" (point sampling of every texture, which only made the game's
    /// picture blocky and was taken out), reads as this.
    #[default]
    #[serde(alias = "nearest")]
    Game,
    /// Force linear sampling with mipmaps.
    Linear,
}

impl TextureFilter {
    pub const ALL: [Self; 2] = [Self::Game, Self::Linear];

    pub fn label(self) -> &'static str {
        match self {
            Self::Game => "Game default",
            Self::Linear => "Linear",
        }
    }
}

/// What the game draws over the picture to show how it is running.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PerformanceOverlay {
    /// A small frame-rate counter in the style of the game's own counters.
    Fps,
    /// A panel with frame times, a graph of them, 1% lows, processor, graphics card and memory use.
    Dev,
    /// Last, as serde wants it so: also what any word the file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Off,
}

impl PerformanceOverlay {
    pub const ALL: [Self; 3] = [Self::Off, Self::Fps, Self::Dev];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Fps => "On",
            Self::Dev => "Dev",
        }
    }

    /// The word used in the settings file and by the game's `--overlay` option.
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Fps => "fps",
            Self::Dev => "dev",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|o| o.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The one after this, wrapping round: what the game's overlay key switches to.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Fps,
            Self::Fps => Self::Dev,
            Self::Dev => Self::Off,
        }
    }
}

/// Whether frames wait for the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Vsync {
    /// Frames are shown as they are drawn.
    #[default]
    Off,
    /// A frame for every refresh of the screen.
    On,
    /// A frame for every second refresh: half the screen's rate, evenly.
    Half,
}

impl Vsync {
    pub const ALL: [Self; 3] = [Self::Off, Self::On, Self::Half];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "On",
            Self::Half => "Half rate",
        }
    }

    /// Whether frames wait for the screen at all.
    pub fn on(self) -> bool {
        self != Self::Off
    }

    /// Refreshes of the screen a frame stays up for, when frames wait for it.
    pub fn refreshes(self) -> Option<u32> {
        match self {
            Self::Off => None,
            Self::On => Some(1),
            Self::Half => Some(2),
        }
    }
}

impl From<bool> for Vsync {
    fn from(on: bool) -> Self {
        if on { Self::On } else { Self::Off }
    }
}

/// Settings files from before there were three choices say `vsync = true` or `false`; a word
/// that is none of the three reads as off.
impl<'de> Deserialize<'de> for Vsync {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Either;
        impl serde::de::Visitor<'_> for Either {
            type Value = Vsync;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("\"off\", \"on\", \"half\", true or false")
            }

            fn visit_bool<E: serde::de::Error>(self, on: bool) -> Result<Vsync, E> {
                Ok(Vsync::from(on))
            }

            fn visit_str<E: serde::de::Error>(self, word: &str) -> Result<Vsync, E> {
                Ok(match word.trim().to_ascii_lowercase().as_str() {
                    "on" | "true" => Vsync::On,
                    "half" => Vsync::Half,
                    _ => Vsync::Off,
                })
            }
        }
        deserializer.deserialize_any(Either)
    }
}

/// NVIDIA Reflex Low Latency: frames are started just in time for the graphics card to take
/// them, so none wait in a queue. Used where the graphics card and its driver have it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reflex {
    On,
    /// On, and the graphics card kept at full clock speed while the processor is the limit.
    Boost,
    /// Last, as serde wants it so: also what any word the file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Off,
}

impl Reflex {
    pub const ALL: [Self; 3] = [Self::Off, Self::On, Self::Boost];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "On",
            Self::Boost => "On + Boost",
        }
    }
}

/// An upscaler that works over time: the game is drawn smaller than the window, and each picture
/// shown is made from it and the pictures before, which the upscaler follows by the motion of
/// what they show. Each comes from its maker's kit, fetched when the game is built and used only
/// where it is there; it is the anti-aliasing while it is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Upscaler {
    /// AMD FidelityFX Super Resolution 3.1.
    Fsr,
    /// Intel Xe Super Sampling.
    Xess,
    /// NVIDIA Deep Learning Super Sampling, through NVIDIA Streamline (an NVIDIA RTX card).
    Dlss,
    /// Last, as serde wants it so: also what any word the file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Off,
}

impl Upscaler {
    pub const ALL: [Self; 4] = [Self::Off, Self::Fsr, Self::Xess, Self::Dlss];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Fsr => "AMD FSR 3.1",
            Self::Xess => "Intel XeSS",
            Self::Dlss => "NVIDIA DLSS",
        }
    }

    /// The id of its kit, as `sb4 build` fetches it (`hd/kits/<id>/`).
    pub fn kit(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Fsr => Some("fsr"),
            Self::Xess => Some("xess"),
            Self::Dlss => Some("dlss"),
        }
    }
}

/// How much smaller than the window an upscaler has the game drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpscaleQuality {
    /// The window's own size: the upscaler only smooths edges (AMD's native AA, Intel's AA).
    Native,
    Balanced,
    Performance,
    UltraPerformance,
    /// Last, as serde wants it so: also what any word the file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Quality,
}

impl UpscaleQuality {
    pub const ALL: [Self; 5] = [Self::Native, Self::Quality, Self::Balanced, Self::Performance, Self::UltraPerformance];

    pub fn label(self) -> &'static str {
        match self {
            Self::Native => "Native",
            Self::Quality => "Quality",
            Self::Balanced => "Balanced",
            Self::Performance => "Performance",
            Self::UltraPerformance => "Ultra performance",
        }
    }

    /// The window's picture's size over the size the game is drawn at, across and down: the
    /// ratios both kits name their modes by.
    pub fn ratio(self) -> f32 {
        match self {
            Self::Native => 1.0,
            Self::Quality => 1.5,
            Self::Balanced => 1.7,
            Self::Performance => 2.0,
            Self::UltraPerformance => 3.0,
        }
    }
}

/// Frame generation: a picture made between each two the game draws, from the two and the
/// motion between them, so twice as many are shown. Each comes from its maker's kit, with the
/// upscaler of the same kit's maker (whose motion vectors and depth it takes), and replaces the
/// game's own frame interpolation while it is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameGeneration {
    /// AMD FSR 3 frame generation, with AMD FSR 3.1 or Intel XeSS upscaling.
    Fsr,
    /// NVIDIA DLSS frame generation, through NVIDIA Streamline, with DLSS upscaling (an NVIDIA
    /// RTX 40 or later card).
    Dlss,
    /// Last, as serde wants it so: also what any word the file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Off,
}

impl FrameGeneration {
    pub const ALL: [Self; 3] = [Self::Off, Self::Fsr, Self::Dlss];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Fsr => "AMD FSR 3",
            Self::Dlss => "NVIDIA DLSS",
        }
    }

    /// The id of the kit its programs come in, as `sb4 build` fetches it (`hd/kits/<id>/`).
    pub fn kit(self) -> Option<&'static str> {
        match self {
            Self::Off => None,
            Self::Fsr => Some("fsr"),
            Self::Dlss => Some("dlss"),
        }
    }

    /// It works with `upscaler`: the one whose kit's swapchain it shares (DLSS's goes through
    /// Streamline, which FSR's own swapchain cannot), and which gives it motion vectors and depth.
    pub fn works_with(self, upscaler: Upscaler) -> bool {
        match self {
            Self::Off => true,
            Self::Fsr => matches!(upscaler, Upscaler::Fsr | Upscaler::Xess),
            Self::Dlss => upscaler == Upscaler::Dlss,
        }
    }
}

/// What the game is drawn at before it is scaled to the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InternalResolution {
    /// The picture's own size on screen.
    #[serde(rename = "auto")]
    Auto,
    #[serde(rename = "480p")]
    P480,
    #[serde(rename = "720p")]
    P720,
    #[serde(rename = "1080p")]
    P1080,
    #[serde(rename = "1440p")]
    P1440,
    #[serde(rename = "2160p")]
    P2160,
    #[serde(rename = "2880p")]
    P2880,
    #[serde(rename = "4320p")]
    P4320,
    /// `internal_scale` times the picture's size on screen. Last, as serde wants it so: also
    /// what a file from before there was a choice has, and what an unknown word reads as.
    #[default]
    #[serde(rename = "scale", other)]
    Scale,
}

impl InternalResolution {
    pub const ALL: [Self; 9] =
        [Self::Auto, Self::P480, Self::P720, Self::P1080, Self::P1440, Self::P2160, Self::P2880, Self::P4320, Self::Scale];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Native",
            Self::P480 => "480p",
            Self::P720 => "720p",
            Self::P1080 => "1080p",
            Self::P1440 => "1440p",
            Self::P2160 => "2160p",
            Self::P2880 => "2880p",
            Self::P4320 => "4320p",
            // (The multiple is the slider under it.)
            Self::Scale => "Custom",
        }
    }

    /// The lines the picture is drawn with, for the named sizes (its width follows its shape).
    pub fn lines(self) -> Option<u32> {
        match self {
            Self::Auto | Self::Scale => None,
            // The console draws its 480 lines from 456 (`PICTURE_LINES` in the renderer).
            Self::P480 => Some(456),
            Self::P720 => Some(720),
            Self::P1080 => Some(1080),
            Self::P1440 => Some(1440),
            Self::P2160 => Some(2160),
            Self::P2880 => Some(2880),
            Self::P4320 => Some(4320),
        }
    }
}

/// A set of graphics settings chosen together, from the fastest to the finest. Nothing is
/// stored for it: the settings that match one show it, any other mix is "custom".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    Performance,
    Balanced,
    Quality,
    Ultra,
}

impl Preset {
    pub const ALL: [Self; 4] = [Self::Performance, Self::Balanced, Self::Quality, Self::Ultra];

    pub fn label(self) -> &'static str {
        match self {
            Self::Performance => "Performance",
            Self::Balanced => "Balanced",
            Self::Quality => "Quality",
            Self::Ultra => "Ultra",
        }
    }

    /// Internal resolution (and its multiple, for `scale`), MSAA, anisotropic filtering and HD
    /// textures.
    fn values(self) -> (InternalResolution, f32, u8, u8, bool) {
        match self {
            Self::Performance => (InternalResolution::Auto, 1.0, 1, 4, false),
            Self::Balanced => (InternalResolution::Auto, 1.0, 2, 8, true),
            Self::Quality => (InternalResolution::Auto, 1.0, 4, 16, true),
            Self::Ultra => (InternalResolution::Scale, 2.0, 8, 16, true),
        }
    }

    /// Puts this preset's values into `graphics`; everything else in it stays.
    pub fn apply(self, graphics: &mut GraphicsSettings) {
        let (resolution, scale, msaa, anisotropy, hd) = self.values();
        graphics.internal_resolution = resolution;
        graphics.internal_scale = scale;
        graphics.msaa = msaa;
        graphics.anisotropy = anisotropy;
        graphics.hd_textures = hd;
    }

    /// The preset `graphics` is, if it is one. (The window's size once over is the window's size.)
    pub fn of(graphics: &GraphicsSettings) -> Option<Preset> {
        let size = |resolution: InternalResolution, scale: f32| match resolution {
            InternalResolution::Scale if scale == 1.0 => (InternalResolution::Auto, 1.0),
            InternalResolution::Scale => (resolution, scale),
            other => (other, 1.0),
        };
        let now = (size(graphics.internal_resolution, graphics.internal_scale), graphics.msaa, graphics.anisotropy, graphics.hd_textures);
        Self::ALL.into_iter().find(|preset| {
            let (resolution, scale, msaa, anisotropy, hd) = preset.values();
            (size(resolution, scale), msaa, anisotropy, hd) == now
        })
    }
}

/// MSAA sample counts the runtime accepts.
pub const MSAA_LEVELS: [u8; 4] = [1, 2, 4, 8];
/// Anisotropic filtering levels the runtime accepts.
pub const ANISOTROPY_LEVELS: [u8; 5] = [1, 2, 4, 8, 16];
/// Largest internal resolution multiplier.
pub const MAX_INTERNAL_SCALE: f32 = 8.0;
/// The most times path-traced light may bounce.
pub const MAX_BOUNCES: u8 = 4;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphicsSettings {
    pub framerate_cap: FramerateCap,
    /// Frames per second, used when `framerate_cap` is `custom`.
    pub framerate_custom: u32,
    pub vsync: Vsync,
    /// What the game is drawn at: the window's size, a named size, or `internal_scale` times
    /// the window's.
    pub internal_resolution: InternalResolution,
    /// Internal resolution as a multiple of the output resolution (0.5 to 8.0), with
    /// `internal_resolution = "scale"`.
    pub internal_scale: f32,
    /// MSAA samples: 1 (off), 2, 4 or 8.
    pub msaa: u8,
    /// Sharpening of the picture shown, 0 (none) to 100.
    pub sharpening: u32,
    /// Mix each line of the picture shown with the line above, as the console's own picture
    /// is (its copy filter): softer, by a console line however fine the picture is drawn.
    pub console_line_blend: bool,
    /// The graphics card to draw with, by the name it gives itself; empty: the fastest there is.
    pub gpu: String,
    /// NVIDIA Reflex Low Latency, where the graphics card has it.
    pub reflex: Reflex,
    /// An upscaler that works over time, where its kit is there, and how much smaller it has
    /// the game drawn. While one is on it decides the internal resolution and is the
    /// anti-aliasing: MSAA is left off.
    pub upscaler: Upscaler,
    pub upscale_quality: UpscaleQuality,
    /// Frame generation, where its kit is there and the upscaler is one it works with (see
    /// [`FrameGeneration::works_with`]); the game's own frame interpolation is off while it is.
    pub frame_generation: FrameGeneration,
    /// Anisotropic filtering: 1 (off), 2, 4, 8 or 16.
    pub anisotropy: u8,
    pub texture_filter: TextureFilter,
    /// Show the HD texture pack's upscaled copies of the game's textures, where it has them.
    pub hd_textures: bool,
    /// Show the pictures of a texture pack made for the Dolphin emulator, from
    /// `texture_pack_folder`, in place of the textures they are named after. A texture the pack
    /// has comes before the HD pack's copy; the others are as without it.
    pub texture_pack: bool,
    /// The folder that pack is in (with any folders inside it).
    #[serde(skip_serializing_if = "is_none")]
    pub texture_pack_folder: Option<PathBuf>,
    /// Write every texture the game shows to the texture dump folder (see
    /// [`Settings::texture_dump_dir`]), once each, as PNG files named as such a pack names them.
    pub dump_textures: bool,
    /// Draw frames between game ticks by interpolating transforms.
    pub frame_interpolation: bool,
    /// The frame-rate counter drawn over the picture: off, a small counter, or the developer panel.
    pub performance_overlay: PerformanceOverlay,
    /// Light the game's 3D scenes by path tracing, where the graphics card traces rays (see
    /// PLAN.md, "Path tracing"); the times the light bounces off a surface, 1 to 4; and denoise
    /// it with NVIDIA's DLSS Ray Reconstruction where that can run (else with the game's own).
    pub path_tracing: bool,
    pub path_tracing_bounces: u8,
    pub ray_reconstruction: bool,
    // There is no graphics API choice: the PC build renders with Vulkan only. Settings files
    // written before that still say `api = ...`; the key is ignored when read.
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            framerate_cap: FramerateCap::Uncapped,
            framerate_custom: 144,
            vsync: Vsync::Off,
            internal_resolution: InternalResolution::Scale,
            internal_scale: 1.0,
            msaa: 4,
            sharpening: 0,
            console_line_blend: false,
            gpu: String::new(),
            reflex: Reflex::Off,
            upscaler: Upscaler::Off,
            upscale_quality: UpscaleQuality::Quality,
            frame_generation: FrameGeneration::Off,
            anisotropy: 16,
            texture_filter: TextureFilter::Game,
            hd_textures: true,
            texture_pack: false,
            texture_pack_folder: None,
            dump_textures: false,
            frame_interpolation: true,
            performance_overlay: PerformanceOverlay::Off,
            path_tracing: false,
            path_tracing_bounces: 2,
            ray_reconstruction: true,
        }
    }
}

impl GraphicsSettings {
    /// Frames per second to cap at, or `None` for no cap.
    pub fn framerate_limit(&self, monitor_refresh_hz: f32) -> Option<f32> {
        match self.framerate_cap {
            FramerateCap::Uncapped => None,
            FramerateCap::Monitor => Some(monitor_refresh_hz.max(1.0)),
            FramerateCap::Custom => Some(self.framerate_custom.max(1) as f32),
        }
    }

    /// The internal resolution as the renderer takes it: a multiple of the picture's size on
    /// screen, and for a named size the lines to draw the picture with in place of it.
    pub fn internal(&self) -> (f32, Option<u32>) {
        match self.internal_resolution {
            InternalResolution::Scale => (self.internal_scale, None),
            InternalResolution::Auto => (1.0, None),
            named => (1.0, named.lines()),
        }
    }

    fn sanitize(&mut self) {
        self.framerate_custom = self.framerate_custom.clamp(20, 1000);
        if !self.internal_scale.is_finite() {
            self.internal_scale = 1.0;
        }
        self.internal_scale = self.internal_scale.clamp(0.5, MAX_INTERNAL_SCALE);
        self.msaa = nearest_level(self.msaa, &MSAA_LEVELS);
        self.sharpening = self.sharpening.min(100);
        self.anisotropy = nearest_level(self.anisotropy, &ANISOTROPY_LEVELS);
        self.path_tracing_bounces = self.path_tracing_bounces.clamp(1, MAX_BOUNCES);
    }
}

/// The largest allowed level that does not exceed `value`.
fn nearest_level(value: u8, levels: &[u8]) -> u8 {
    levels
        .iter()
        .copied()
        .filter(|l| *l <= value)
        .max()
        .unwrap_or(levels[0])
}

// ---------------------------------------------------------------------------------------------
// Audio
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// 0.0 to 1.0.
    pub master_volume: f32,
    /// 0.0 to 1.0, multiplied by `master_volume`.
    pub music_volume: f32,
    /// 0.0 to 1.0, multiplied by `master_volume`.
    pub effects_volume: f32,
    /// Output device name; empty means the system default device.
    pub output_device: String,
    /// Stereo, or the console's surround (see [`Speakers`]). Applied at the next start.
    pub speakers: Speakers,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            music_volume: 0.8,
            effects_volume: 1.0,
            output_device: String::new(),
            speakers: Speakers::Stereo,
        }
    }
}

/// How the game's sound reaches the speakers. The console's sound setting follows it: set to
/// surround for the two last, with which the game mixes each sound by where it is around the
/// player, behind too.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Speakers {
    /// The console's surround with the sounds behind on the rear speakers, where the output
    /// device has them (5.1, 7.1); on a stereo device they are folded into the front.
    Surround,
    /// The console's surround folded into two channels as Dolby Pro Logic II, as the console
    /// sends it, for a receiver that decodes it.
    #[serde(rename = "pro_logic_ii")]
    ProLogic,
    /// Last, as serde wants it so: also what any word the file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Stereo,
}

impl Speakers {
    pub const ALL: [Self; 3] = [Self::Stereo, Self::Surround, Self::ProLogic];

    pub fn label(self) -> &'static str {
        match self {
            Self::Stereo => "Stereo",
            Self::Surround => "Surround",
            Self::ProLogic => "Pro Logic II",
        }
    }

    /// What the choice does, for the note under its row.
    pub fn note(self) -> &'static str {
        match self {
            Self::Stereo => "Two channels, as the console's stereo setting gives them.",
            Self::Surround => {
                "The console's surround: sounds behind you come from the rear speakers of a 5.1 or 7.1 device (folded into the front on a stereo one)."
            }
            Self::ProLogic => "The console's surround in two channels, as Dolby Pro Logic II, for a receiver that decodes it.",
        }
    }
}

impl AudioSettings {
    /// Linear gain for music.
    pub fn music_gain(&self) -> f32 {
        self.master_volume * self.music_volume
    }

    /// Linear gain for sound effects.
    pub fn effects_gain(&self) -> f32 {
        self.master_volume * self.effects_volume
    }

    fn sanitize(&mut self) {
        self.master_volume = clamp_unit(self.master_volume);
        self.music_volume = clamp_unit(self.music_volume);
        self.effects_volume = clamp_unit(self.effects_volume);
    }
}

// ---------------------------------------------------------------------------------------------
// Input
// ---------------------------------------------------------------------------------------------

/// What moves the Wii Remote pointer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointerSource {
    Mouse,
    /// The gamepad: its right stick, and turning it or its touchpad if it has them (see
    /// [`InputSettings::motion_pointer`]). Called `right_stick` in the file, as before the
    /// gamepad could point any other way.
    RightStick,
    /// The mouse or the gamepad, whichever moved last. Last, as serde wants it
    /// so: also what any word the file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Auto,
}

impl PointerSource {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Mouse, Self::RightStick];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Mouse => "Mouse",
            Self::RightStick => "Gamepad",
        }
    }
}

/// What plays the second player, whose Co-Star Luma helps Mario: it points, holds things and
/// enemies still with A, shoots Star Bits with B and spins with a shake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoStar {
    /// The mouse: its cursor is the second pointer, the left button A, the right button B and
    /// the middle button the shake. Player 1 keeps the keyboard and the gamepads, and points
    /// with the right stick.
    Mouse,
    /// The second gamepad connected: either stick moves the pointer, A (Cross) or the right
    /// trigger is A, B (Circle) or the left trigger is B, X or Y (Square or Triangle) the shake.
    /// Player 1 keeps the keyboard, the mouse and every other gamepad.
    Gamepad,
    /// A VR headset's hand controllers, for a second player in the headset: the right hand
    /// points at the screen, its lower button (A, or a wand's trackpad press) is A, its trigger
    /// B, a swing of either hand or the right hand's upper button the shake. Player 1 keeps the
    /// keyboard, the mouse and the gamepads, and plays on the computer's screen.
    Headset,
    /// No second player. Last, as serde wants it so: also what any word the file has here that
    /// is not known reads as.
    #[default]
    #[serde(other)]
    Off,
}

impl CoStar {
    pub const ALL: [Self; 4] = [Self::Off, Self::Mouse, Self::Gamepad, Self::Headset];

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Mouse => "Mouse",
            Self::Gamepad => "Second gamepad",
            Self::Headset => "Headset",
        }
    }
}

/// What the player plays on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Device {
    KeyboardMouse,
    Gamepad(PadKind),
    /// A VR headset's hand controllers.
    Vr(VrPad),
}

/// Which buttons the game's prompts show: the ones of what is played on, or one kind always.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptStyle {
    Xbox,
    #[serde(rename = "playstation")]
    PlayStation,
    /// Nintendo Switch pads' letters and their plus and minus.
    Switch,
    Keyboard,
    /// A VR headset's hand controllers: those in use, or Touch controllers while none are.
    Vr,
    /// The game's own Wii Remote and Nunchuk pictures.
    Wii,
    /// Those of the device used last. Last, as serde wants it so: also what any word the
    /// file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Auto,
}

impl PromptStyle {
    pub const ALL: [Self; 7] = [Self::Auto, Self::Xbox, Self::PlayStation, Self::Switch, Self::Keyboard, Self::Vr, Self::Wii];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Xbox => "Xbox",
            Self::PlayStation => "PlayStation",
            Self::Switch => "Nintendo Switch",
            Self::Keyboard => "Keyboard and mouse",
            Self::Vr => "VR controllers",
            Self::Wii => "Wii",
        }
    }

    /// The buttons to show while `device` is what the player uses.
    pub fn shown(self, device: Device) -> Prompts {
        match (self, device) {
            (Self::Wii, _) => Prompts::Wii,
            (Self::Xbox, _) => Prompts::Gamepad(PadKind::Xbox),
            (Self::PlayStation, _) => Prompts::Gamepad(PadKind::PlayStation),
            (Self::Switch, _) => Prompts::Gamepad(PadKind::Switch),
            (Self::Keyboard, _) | (Self::Auto, Device::KeyboardMouse) => Prompts::KeyboardMouse,
            (Self::Auto, Device::Gamepad(kind)) => Prompts::Gamepad(kind),
            (Self::Vr | Self::Auto, Device::Vr(kind)) => Prompts::Vr(kind),
            (Self::Vr, _) => Prompts::Vr(VrPad::default()),
        }
    }
}

/// The buttons the prompts show.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prompts {
    /// The game's own pictures, untouched.
    Wii,
    KeyboardMouse,
    Gamepad(PadKind),
    Vr(VrPad),
}

impl Prompts {
    pub fn label(self) -> &'static str {
        match self {
            Self::Wii => "Wii",
            Self::KeyboardMouse => "Keyboard and mouse",
            Self::Gamepad(kind) => kind.label(),
            Self::Vr(kind) => kind.label(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputSettings {
    pub pointer_source: PointerSource,
    /// Which buttons the game's prompts and the menus' hints show.
    pub prompts: PromptStyle,
    /// Speed of the pointer on the right stick, as a multiplier (0.1 to 5.0). The mouse
    /// points where its cursor is.
    pub pointer_sensitivity: f32,
    /// Left stick (Nunchuk stick) deadzone, 0.0 to 0.9.
    pub stick_deadzone: f32,
    /// Right stick deadzone when it drives the pointer, 0.0 to 0.9.
    pub pointer_deadzone: f32,
    /// How far an analog trigger or stick must travel to count as a button press, 0.05 to 0.95.
    pub trigger_threshold: f32,
    /// The stick moves the pointer the other way up and down: pushed up, the pointer goes down.
    pub invert_pointer: bool,
    /// Turning a gamepad that feels its turns (a PlayStation or Switch pad) moves the pointer
    /// as turning the Wii Remote did, while the gamepad points.
    pub motion_pointer: bool,
    /// How far a turn moves the pointer, as a multiplier (0.25 to 4.0); at 1 a turn of 35
    /// degrees crosses the picture.
    pub motion_speed: f32,
    /// A finger drawn across a gamepad's touchpad drags the pointer, while the gamepad points.
    pub touchpad_pointer: bool,
    /// A sharp shake of a gamepad that feels it is the Wii Remote's shake.
    pub motion_shake: bool,
    /// Tilting a gamepad that feels which way is up tilts the Wii Remote, for the Star Ball
    /// and Fluzzard (the stick still does too); so does turning a headset's right controller.
    pub motion_tilt: bool,
    /// The gamepad shakes when the game runs the Wii Remote's motor.
    pub rumble: bool,
    /// How hard it shakes, 0.1 to 1.0.
    pub rumble_strength: f32,
    /// What plays the second player (the Co-Star Luma), if anything. (Before the bindings: in
    /// the file a plain value comes before the tables.)
    pub co_star: CoStar,
    /// Keyboard and mouse bindings for each action.
    pub keyboard: Bindings<InputBind>,
    /// Gamepad bindings for each action.
    pub gamepad: Bindings<GamepadBind>,
    /// Held to fast-forward the game (not a Wii Remote action, so not in the tables above):
    /// a key or mouse button, and a gamepad input.
    pub fast_forward_key: Bound<InputBind>,
    pub fast_forward_button: Bound<GamepadBind>,
}

impl InputSettings {
    /// A stick at rest reads up to a fifth of its travel off centre on a worn pad (XInput's
    /// own advice is 0.24 for the left stick and 0.27 for the right); the travel beyond is
    /// rescaled, so nothing is lost at the rim.
    pub const STICK_DEADZONE: f32 = 0.2;
    /// A third of the trigger's travel: star bits are shot by tapping it.
    pub const TRIGGER_THRESHOLD: f32 = 0.35;
    /// What version 1 of the settings file had for the two above.
    const STICK_DEADZONE_V1: f32 = 0.15;
    const TRIGGER_THRESHOLD_V1: f32 = 0.5;
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            pointer_source: PointerSource::Auto,
            prompts: PromptStyle::Auto,
            pointer_sensitivity: 1.0,
            stick_deadzone: Self::STICK_DEADZONE,
            pointer_deadzone: Self::STICK_DEADZONE,
            trigger_threshold: Self::TRIGGER_THRESHOLD,
            invert_pointer: false,
            motion_pointer: true,
            motion_speed: 1.0,
            touchpad_pointer: true,
            motion_shake: true,
            motion_tilt: true,
            rumble: true,
            rumble_strength: 1.0,
            co_star: CoStar::Off,
            keyboard: bindings::default_keyboard(),
            gamepad: bindings::default_gamepad(),
            fast_forward_key: Bound(Some(InputBind::Key(Key::Backquote))),
            // The left stick's click, which no action has: held on its own (pressed with the
            // right one it opens the settings menu instead).
            fast_forward_button: Bound(Some(GamepadBind::Button(PadButton::LeftThumb))),
        }
    }
}

impl InputSettings {
    fn sanitize(&mut self) {
        let fix = |v: f32, lo: f32, hi: f32, default: f32| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                default
            }
        };
        self.pointer_sensitivity = fix(self.pointer_sensitivity, 0.1, 5.0, 1.0);
        self.stick_deadzone = fix(self.stick_deadzone, 0.0, 0.9, Self::STICK_DEADZONE);
        self.pointer_deadzone = fix(self.pointer_deadzone, 0.0, 0.9, Self::STICK_DEADZONE);
        self.trigger_threshold = fix(self.trigger_threshold, 0.05, 0.95, Self::TRIGGER_THRESHOLD);
        self.rumble_strength = fix(self.rumble_strength, 0.1, 1.0, 1.0);
        self.motion_speed = fix(self.motion_speed, 0.25, 4.0, 1.0);
        self.keep_fast_forward_apart();
    }

    /// One input does one thing: a fast-forward input that an action has as well (a file from
    /// before fast-forward, whose player had bound its default key; a page put back to its
    /// defaults) is given up, and the action keeps it.
    pub fn keep_fast_forward_apart(&mut self) {
        if self.fast_forward_key.0.is_some_and(|key| self.keyboard.user_of(key).is_some()) {
            self.fast_forward_key.0 = None;
        }
        if self.fast_forward_button.0.is_some_and(|button| self.gamepad.user_of(button).is_some()) {
            self.fast_forward_button.0 = None;
        }
    }

    /// Brings what a version 1 file held up to date. Whatever still has version 1's default
    /// takes today's: a layout that was never changed, the pointer on the mouse (the automatic
    /// pointer follows the mouse too), the dead zones and the trigger threshold. Everything the
    /// player changed stays; a changed layout keeps its bindings and gains only the alternates
    /// whose inputs it left free (see [`Bindings`]'s reading).
    fn from_version_1(&mut self) {
        if self.pointer_source == PointerSource::Mouse {
            self.pointer_source = PointerSource::Auto;
        }
        if self.keyboard.same_mains(&bindings::keyboard_v1()) {
            self.keyboard = bindings::default_keyboard();
        }
        if self.gamepad.same_mains(&bindings::gamepad_v1()) {
            self.gamepad = bindings::default_gamepad();
        }
        let was = |v: f32, old: f32| (v - old).abs() < 1e-4;
        if was(self.stick_deadzone, Self::STICK_DEADZONE_V1) {
            self.stick_deadzone = Self::STICK_DEADZONE;
        }
        if was(self.pointer_deadzone, Self::STICK_DEADZONE_V1) {
            self.pointer_deadzone = Self::STICK_DEADZONE;
        }
        if was(self.trigger_threshold, Self::TRIGGER_THRESHOLD_V1) {
            self.trigger_threshold = Self::TRIGGER_THRESHOLD;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// VR
// ---------------------------------------------------------------------------------------------

/// The place the screen stands in, in VR: a world of the game, or Starship Mario.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum VrTheme {
    World1,
    World2,
    World3,
    World4,
    World5,
    World6,
    WorldS,
    /// The deck of Starship Mario: the room a new settings file starts with.
    #[default]
    Starship,
}

impl VrTheme {
    pub const ALL: [Self; 8] =
        [Self::World1, Self::World2, Self::World3, Self::World4, Self::World5, Self::World6, Self::WorldS, Self::Starship];

    pub fn label(self) -> &'static str {
        match self {
            Self::World1 => "World 1",
            Self::World2 => "World 2",
            Self::World3 => "World 3",
            Self::World4 => "World 4",
            Self::World5 => "World 5",
            Self::World6 => "World 6",
            Self::WorldS => "World S",
            Self::Starship => "Starship Mario",
        }
    }

    /// The word in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Self::World1 => "world1",
            Self::World2 => "world2",
            Self::World3 => "world3",
            Self::World4 => "world4",
            Self::World5 => "world5",
            Self::World6 => "world6",
            Self::WorldS => "world_s",
            Self::Starship => "starship",
        }
    }

    /// The game's world map it is, 1 to 7, or `None` for Starship Mario.
    pub fn world(self) -> Option<u8> {
        match self {
            Self::Starship => None,
            other => Some(Self::ALL.iter().position(|t| *t == other).unwrap_or(0) as u8 + 1),
        }
    }
}

impl From<String> for VrTheme {
    /// A word this does not know reads as Starship Mario.
    fn from(name: String) -> Self {
        Self::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(name.trim())).unwrap_or_default()
    }
}

impl From<VrTheme> for String {
    fn from(theme: VrTheme) -> String {
        theme.name().into()
    }
}

/// How the screen curves round you, in VR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum ScreenCurve {
    Flat,
    #[default]
    Slight,
    Curved,
    Strong,
    /// Part of a circle round where you sit: every point of it is as far from you.
    AroundYou,
}

impl ScreenCurve {
    pub const ALL: [Self; 5] = [Self::Flat, Self::Slight, Self::Curved, Self::Strong, Self::AroundYou];

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::Slight => "Slight",
            Self::Curved => "Curved",
            Self::Strong => "Strong",
            Self::AroundYou => "Around you",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Slight => "slight",
            Self::Curved => "curved",
            Self::Strong => "strong",
            Self::AroundYou => "around_you",
        }
    }

    /// The radius of the circle the screen is part of, as a multiple of its distance; `None`
    /// for a flat screen.
    pub fn radius_per_distance(self) -> Option<f32> {
        match self {
            Self::Flat => None,
            Self::Slight => Some(4.0),
            Self::Curved => Some(2.0),
            Self::Strong => Some(1.4),
            Self::AroundYou => Some(1.0),
        }
    }
}

impl From<String> for ScreenCurve {
    fn from(name: String) -> Self {
        Self::ALL.into_iter().find(|c| c.name().eq_ignore_ascii_case(name.trim())).unwrap_or_default()
    }
}

impl From<ScreenCurve> for String {
    fn from(curve: ScreenCurve) -> String {
        curve.name().into()
    }
}

/// Common per-eye resolutions, with headsets that use them, for a fixed size in VR.
pub const EYE_RESOLUTIONS: [(u32, u32, &str); 8] = [
    (1440, 1600, "Valve Index, HTC Vive Pro"),
    (1832, 1920, "Meta Quest 2, Quest 3S"),
    (2064, 2208, "Meta Quest 3"),
    (2160, 2160, "Pico 4, Steam Frame"),
    (2448, 2448, "HTC Vive Pro 2"),
    (2560, 2560, "Bigscreen Beyond 2"),
    (2880, 2720, "Varjo Aero"),
    (2880, 2880, "Pimax Crystal"),
];

/// The size, in pixels, each eye is drawn at in VR.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum EyeResolution {
    /// What the VR runtime recommends (SteamVR's resolution setting, or Meta Link's).
    #[default]
    Auto,
    Fixed { width: u32, height: u32 },
}

impl EyeResolution {
    /// The smallest and largest side a fixed size may have.
    pub const SIDE: (u32, u32) = (512, 8192);

    pub fn label(self) -> String {
        match self {
            Self::Auto => "Auto".into(),
            Self::Fixed { width, height } => format!("{width} × {height}"),
        }
    }
}

impl From<String> for EyeResolution {
    /// "auto", or a size such as "2064x2208"; anything else reads as auto.
    fn from(text: String) -> Self {
        let text = text.trim().to_ascii_lowercase();
        let size = text.split_once(['x', '×']).and_then(|(w, h)| Some((w.trim().parse().ok()?, h.trim().parse().ok()?)));
        match size {
            Some((width, height)) => Self::Fixed { width, height },
            None => Self::Auto,
        }
    }
}

impl From<EyeResolution> for String {
    fn from(resolution: EyeResolution) -> String {
        match resolution {
            EyeResolution::Auto => "auto".into(),
            EyeResolution::Fixed { width, height } => format!("{width}x{height}"),
        }
    }
}

/// The named event the launcher's Recenter button sets, for the game running in VR to put the
/// screen in front of where the player is looking.
pub const VR_RECENTER_EVENT: &str = "Local\\sb4-recomp-vr-recenter";

/// Linux, in place of [`VR_RECENTER_EVENT`]: the file the game running in VR keeps, with its
/// process id, and the one the launcher's Recenter button makes beside it, which the game takes
/// away as it puts the screen in front of the player. Both are in the user's runtime folder
/// (`XDG_RUNTIME_DIR`), or the temporary folder with the user's name on them.
#[cfg(not(windows))]
pub fn vr_recenter_files() -> (PathBuf, PathBuf) {
    let (folder, user) = match std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        Some(dir) => (PathBuf::from(dir), String::new()),
        None => (std::env::temp_dir(), format!("-{}", std::env::var("USER").unwrap_or_default())),
    };
    (folder.join(format!("sb4-recomp-vr{user}")), folder.join(format!("sb4-recomp-vr-recenter{user}")))
}

/// Screen widths and distances allowed in VR, in metres.
pub const VR_SCREEN_WIDTH: (f32, f32) = (1.0, 8.0);
pub const VR_SCREEN_DISTANCE: (f32, f32) = (0.6, 6.0);
/// The most of its circle a curved screen may go round, in radians (300°).
pub const VR_MAX_ARC: f32 = 300.0 * std::f32::consts::PI / 180.0;

/// The VR theater: the game on a big screen in one of its own places, seen in a headset.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VrSettings {
    /// Play in a VR headset, through the OpenXR runtime, instead of on the monitor.
    pub enabled: bool,
    pub theme: VrTheme,
    /// The screen's width, in metres. Its height keeps the game's 16:9.
    pub screen_width: f32,
    /// How far in front of you the middle of the screen is, in metres.
    pub screen_distance: f32,
    pub curve: ScreenCurve,
    pub eye_resolution: EyeResolution,
}

impl Default for VrSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            theme: VrTheme::Starship,
            screen_width: 4.0,
            screen_distance: 3.0,
            curve: ScreenCurve::Slight,
            eye_resolution: EyeResolution::Auto,
        }
    }
}

impl VrSettings {
    /// The defaults, keeping whether VR is on: what the VR page's reset gives.
    pub fn reset(&self) -> Self {
        Self { enabled: self.enabled, ..Self::default() }
    }

    /// The screen's height, in metres.
    pub fn screen_height(&self) -> f32 {
        self.screen_width / NATIVE_ASPECT
    }

    /// The radius of the circle the curved screen is part of, in metres (never so small that
    /// the screen goes more than [`VR_MAX_ARC`] round it), or `None` for a flat screen.
    pub fn curve_radius(&self) -> Option<f32> {
        let k = self.curve.radius_per_distance()?;
        Some((k * self.screen_distance).max(self.screen_width / VR_MAX_ARC))
    }

    /// How many degrees of your view the screen fills from side to side.
    pub fn degrees_wide(&self) -> f32 {
        let (w, d) = (self.screen_width, self.screen_distance);
        let half = match self.curve_radius() {
            None => (w / 2.0).atan2(d),
            Some(r) => {
                // The circle's centre is r behind the screen's middle; the edges are half the
                // arc round from it.
                let a = w / (2.0 * r);
                let behind = r - d;
                (r * a.sin()).atan2(r * a.cos() - behind)
            }
        };
        (2.0 * half).to_degrees()
    }

    fn sanitize(&mut self) {
        let fix = |v: f32, (lo, hi): (f32, f32), default: f32| if v.is_finite() { v.clamp(lo, hi) } else { default };
        let defaults = Self::default();
        self.screen_width = fix(self.screen_width, VR_SCREEN_WIDTH, defaults.screen_width);
        self.screen_distance = fix(self.screen_distance, VR_SCREEN_DISTANCE, defaults.screen_distance);
        if let EyeResolution::Fixed { width, height } = &mut self.eye_resolution {
            *width = (*width).clamp(EyeResolution::SIDE.0, EyeResolution::SIDE.1);
            *height = (*height).clamp(EyeResolution::SIDE.0, EyeResolution::SIDE.1);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Launcher
// ---------------------------------------------------------------------------------------------

/// Launcher-only preferences; the runtime ignores them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LauncherSettings {
    /// Launcher background music muted.
    pub mute_music: bool,
    /// The game's music stream the launcher plays, as its path under the game's `files`
    /// folder (for example `AudioRes/Stream/SMG2_worldmap06_multi.ast`). Empty: the title
    /// screen's music.
    pub music_track: String,
    /// Move on through the game's tracks in a random order instead of repeating one.
    pub music_shuffle: bool,
}

impl Default for LauncherSettings {
    fn default() -> Self {
        Self {
            mute_music: false,
            music_track: String::new(),
            music_shuffle: false,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Updates
// ---------------------------------------------------------------------------------------------

/// Which new versions the launcher offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateFollow {
    /// Every change the moment it lands on the project's main branch, for those who want each
    /// one. (Called `every_change` at first: files that say so still mean it.)
    #[serde(alias = "every_change")]
    Nightly,
    /// Only the numbered releases (`v1.2.3`). Last, as serde wants it so: also what any word the
    /// file has here that is not known reads as.
    #[default]
    #[serde(other)]
    Releases,
}

impl UpdateFollow {
    pub const ALL: [Self; 2] = [Self::Releases, Self::Nightly];

    pub fn label(self) -> &'static str {
        match self {
            Self::Releases => "Releases",
            Self::Nightly => "Nightly",
        }
    }
}

/// Keeping the launcher and the game up to date from the project's GitHub page. Nothing about
/// the player is ever sent: the launcher only asks which versions exist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Look for a new version each time the launcher starts.
    pub check_at_start: bool,
    /// Install a new version as soon as one is found, instead of waiting to be asked.
    pub install_by_itself: bool,
    /// Which new versions count.
    pub follow: UpdateFollow,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            check_at_start: true,
            install_by_itself: true,
            follow: UpdateFollow::Releases,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_in_an_app_bundle_is_told_from_one_beside_it() {
        let bundle = Path::new("/Applications/Starship.app");
        assert_eq!(app_bundle(&bundle.join("Contents/MacOS/sb4-game")), Some(bundle));
        assert_eq!(app_bundle(Path::new("/code/target/release/Starship.app/Contents/MacOS/sb4-launcher")), Some(Path::new("/code/target/release/Starship.app")));
        // Beside the bundle, in a folder that only looks like one, or too near the root.
        assert_eq!(app_bundle(Path::new("/code/target/release/sb4-game")), None);
        assert_eq!(app_bundle(Path::new("/Applications/Starship.app/Contents/Resources/sb4-game")), None);
        assert_eq!(app_bundle(Path::new("/Applications/Starship/Contents/MacOS/sb4-game")), None);
        assert_eq!(app_bundle(Path::new("/sb4-game")), None);
    }

    #[test]
    fn vsync_reads_the_old_switch_and_the_three_choices() {
        let vsync = |text: &str| Settings::from_toml(&format!("[graphics]\nvsync = {text}\n")).unwrap().graphics.vsync;
        // Files from before there were three choices.
        assert_eq!(vsync("true"), Vsync::On);
        assert_eq!(vsync("false"), Vsync::Off);
        assert_eq!(vsync("\"on\""), Vsync::On);
        assert_eq!(vsync("\"half\""), Vsync::Half);
        assert_eq!(vsync("\"off\""), Vsync::Off);
        assert_eq!(vsync("\"sometimes\""), Vsync::Off, "an unknown word is off");
        assert_eq!(Settings::from_toml("").unwrap().graphics.vsync, Vsync::Off);
        // Written as a word, and read back as it was.
        let mut s = Settings::default();
        s.graphics.vsync = Vsync::Half;
        let text = s.to_toml().unwrap();
        assert!(text.contains("vsync = \"half\""), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap().graphics.vsync, Vsync::Half);
        assert_eq!((Vsync::Off.refreshes(), Vsync::On.refreshes(), Vsync::Half.refreshes()), (None, Some(1), Some(2)));
    }

    #[test]
    fn the_colour_depth_is_a_word_or_a_number() {
        let depth = |text: &str| Settings::from_toml(&format!("[display]\ncolor_depth = {text}\n")).unwrap().display.color_depth;
        assert_eq!(depth("\"10\""), ColorDepth::Ten);
        assert_eq!(depth("10"), ColorDepth::Ten);
        assert_eq!(depth("\"8\""), ColorDepth::Eight);
        assert_eq!(depth("8"), ColorDepth::Eight);
        assert_eq!(depth("12"), ColorDepth::Eight);
        assert_eq!(Settings::default().display.color_depth, ColorDepth::Eight);
        let mut s = Settings::default();
        s.display.color_depth = ColorDepth::Ten;
        assert_eq!(Settings::from_toml(&s.to_toml().unwrap()).unwrap().display.color_depth, ColorDepth::Ten);
    }

    #[test]
    fn hdr_settings_are_kept_in_range_and_automatic_paper_white_follows_the_system() {
        let s = Settings::from_toml(
            "version = 3\n[display]\nhdr = true\nhdr_paper_white = 20\nhdr_peak = 90000\nhdr_midpoint = 5000\nhdr_highlights = 900\nhdr_saturation = 101\nhdr_black_level = -400\nhdr_glow = 5\n",
        )
        .unwrap();
        let d = &s.display;
        assert!(d.hdr);
        assert_eq!((d.hdr_paper_white, d.hdr_peak, d.hdr_black_level, d.hdr_glow), (HDR_PAPER_WHITE.0, HDR_PEAK.1, HDR_BLACK_LEVEL.0, HDR_GLOW.0));
        assert_eq!((d.hdr_midpoint, d.hdr_highlights, d.hdr_saturation), (HDR_MIDPOINT.1, HDR_HIGHLIGHTS.1, HDR_SATURATION.1));
        // 0 is "automatic", and stays so: as bright as the system shows SDR, where it says, and
        // the screen's own peak.
        let auto = DisplaySettings::default();
        assert_eq!((auto.hdr, auto.hdr_paper_white, auto.hdr_peak, auto.hdr_signal), (false, 0, 0, HdrSignal::Hdr10));
        assert_eq!(auto.paper_white(Some(480.0)), 480.0);
        assert_eq!(auto.paper_white(None), HDR_REFERENCE_WHITE);
        assert_eq!(auto.paper_white(Some(f32::NAN)), HDR_REFERENCE_WHITE);
        assert_eq!(auto.paper_white(Some(5000.0)), HDR_PAPER_WHITE.1 as f32);
        assert_eq!(auto.max_brightness(Some(1000.0)), 1000.0);
        assert_eq!(auto.max_brightness(Some(329.2)), 329.2);
        assert_eq!(auto.max_brightness(None), HDR_PEAK_UNKNOWN);
        assert_eq!(auto.max_brightness(Some(f32::INFINITY)), HDR_PEAK_UNKNOWN);
        assert_eq!(auto.max_brightness(Some(50_000.0)), HDR_PEAK.1 as f32);
        assert_eq!(auto.hdr_tone(HDR_REFERENCE_WHITE), (1.0, 0.4, 0.0));
        // The automatic midpoint puts the world's white at paper white.
        assert_eq!(auto.hdr_midpoint, 0);
        assert_eq!(auto.midpoint(480.0) * HDR_REFERENCE_WHITE, 480.0);
        assert_eq!(auto.midpoint(f32::NAN), 1.0);
        assert_eq!(DisplaySettings { hdr_midpoint: 200, ..DisplaySettings::default() }.midpoint(480.0), 2.0);
        let set = DisplaySettings { hdr_paper_white: 250, hdr_peak: 600, ..DisplaySettings::default() };
        assert_eq!((set.paper_white(Some(480.0)), set.max_brightness(Some(1000.0))), (250.0, 600.0));
        // A word for the signal this version does not know is HDR10.
        assert_eq!(Settings::from_toml("[display]\nhdr_signal = \"hdr12\"\n").unwrap().display.hdr_signal, HdrSignal::Hdr10);
        assert_eq!(Settings::from_toml("[display]\nhdr_signal = \"scrgb\"\n").unwrap().display.hdr_signal, HdrSignal::ScRgb);
    }

    #[test]
    fn a_version_2_files_max_brightness_of_1000_becomes_automatic() {
        // Version 2 wrote 1000 for everyone; another number was chosen, and stays.
        let d = Settings::from_toml("version = 2\n[display]\nhdr_peak = 1000\n").unwrap().display;
        assert_eq!(d.hdr_peak, 0);
        let d = Settings::from_toml("version = 2\n[display]\nhdr_peak = 600\n").unwrap().display;
        assert_eq!(d.hdr_peak, 600);
        // From this version on, 1000 is a choice.
        let d = Settings::from_toml("version = 3\n[display]\nhdr_peak = 1000\n").unwrap().display;
        assert_eq!(d.hdr_peak, 1000);
        // A file without HDR settings gets the new ones' defaults.
        let d = Settings::from_toml("version = 2\n[display]\nwidth = 1280\n").unwrap().display;
        assert_eq!((d.hdr_peak, d.hdr_midpoint, d.hdr_highlights, d.hdr_saturation), (0, 0, 40, 0));
    }

    #[test]
    fn a_version_3_files_midpoint_of_1_becomes_automatic() {
        // Version 3 wrote 100 for everyone; another number was chosen, and stays.
        let d = Settings::from_toml("version = 3\n[display]\nhdr_midpoint = 100\n").unwrap().display;
        assert_eq!(d.hdr_midpoint, 0);
        let d = Settings::from_toml("version = 3\n[display]\nhdr_midpoint = 200\n").unwrap().display;
        assert_eq!(d.hdr_midpoint, 200);
        // From this version on, 100 is a choice, and 0 stays automatic.
        let d = Settings::from_toml("version = 4\n[display]\nhdr_midpoint = 100\n").unwrap().display;
        assert_eq!(d.hdr_midpoint, 100);
        let d = Settings::from_toml("version = 4\n[display]\nhdr_midpoint = 0\n").unwrap().display;
        assert_eq!(d.hdr_midpoint, 0);
    }

    #[test]
    fn presets_are_the_settings_they_set() {
        // A new settings file is the Quality preset.
        let mut g = GraphicsSettings::default();
        assert_eq!(Preset::of(&g), Some(Preset::Quality));
        for preset in Preset::ALL {
            preset.apply(&mut g);
            assert_eq!(Preset::of(&g), Some(preset));
        }
        // Anything else is no preset; what a preset does not set does not matter.
        g.msaa = 2;
        assert_eq!(Preset::of(&g), None);
        Preset::Performance.apply(&mut g);
        g.vsync = Vsync::Half;
        g.sharpening = 40;
        assert_eq!(Preset::of(&g), Some(Preset::Performance));
        assert_eq!((g.msaa, g.hd_textures), (1, false));
        // The window's size once over is the window's size.
        Preset::Quality.apply(&mut g);
        g.internal_resolution = InternalResolution::Scale;
        g.internal_scale = 1.0;
        assert_eq!(Preset::of(&g), Some(Preset::Quality));
        g.internal_scale = 1.5;
        assert_eq!(Preset::of(&g), None);
    }

    #[test]
    fn an_upscaler_and_its_quality_round_trip_and_unknown_words_read_as_off() {
        let read = |text: &str| Settings::from_toml(&format!("[graphics]\n{text}\n")).unwrap().graphics;
        assert_eq!(read("").upscaler, Upscaler::Off, "a file from before there were upscalers");
        assert_eq!(read("").upscale_quality, UpscaleQuality::Quality);
        assert_eq!(read("upscaler = \"fsr\"").upscaler, Upscaler::Fsr);
        assert_eq!(read("upscaler = \"dlss\"").upscaler, Upscaler::Dlss);
        assert_eq!(read("upscaler = \"metalfx\"").upscaler, Upscaler::Off, "one there is no kit for");
        assert_eq!(read("upscale_quality = \"ultra_performance\"").upscale_quality, UpscaleQuality::UltraPerformance);
        assert_eq!(read("upscale_quality = \"best\"").upscale_quality, UpscaleQuality::Quality);
        for (upscaler, quality) in Upscaler::ALL.into_iter().zip(UpscaleQuality::ALL.into_iter().cycle()) {
            let mut s = Settings::default();
            (s.graphics.upscaler, s.graphics.upscale_quality) = (upscaler, quality);
            let back = Settings::from_toml(&s.to_toml().unwrap()).unwrap().graphics;
            assert_eq!((back.upscaler, back.upscale_quality), (upscaler, quality));
        }
        assert!(UpscaleQuality::ALL.windows(2).all(|w| w[0].ratio() < w[1].ratio()), "listed from the finest");
    }

    #[test]
    fn frame_generation_round_trips_and_goes_with_its_makers_upscalers() {
        let read = |text: &str| Settings::from_toml(&format!("[graphics]\n{text}\n")).unwrap().graphics;
        assert_eq!(read("").frame_generation, FrameGeneration::Off, "a file from before there was frame generation");
        assert_eq!(read("frame_generation = \"fsr\"").frame_generation, FrameGeneration::Fsr);
        assert_eq!(read("frame_generation = \"dlss\"").frame_generation, FrameGeneration::Dlss);
        assert_eq!(read("frame_generation = \"xess\"").frame_generation, FrameGeneration::Off, "one there is no Vulkan kit for");
        for generation in FrameGeneration::ALL {
            let mut s = Settings::default();
            s.graphics.frame_generation = generation;
            assert_eq!(Settings::from_toml(&s.to_toml().unwrap()).unwrap().graphics.frame_generation, generation);
        }
        use FrameGeneration as G;
        use Upscaler as U;
        assert!(U::ALL.iter().all(|&u| G::Off.works_with(u)));
        assert_eq!(U::ALL.map(|u| G::Fsr.works_with(u)), [false, true, true, false], "FSR's with FSR and XeSS");
        assert_eq!(U::ALL.map(|u| G::Dlss.works_with(u)), [false, false, false, true], "DLSS's with DLSS");
    }

    #[test]
    fn the_speakers_round_trip_and_an_old_file_is_stereo() {
        let read = |text: &str| Settings::from_toml(&format!("[audio]\n{text}\n")).unwrap().audio;
        assert_eq!(read("").speakers, Speakers::Stereo, "a file from before there was surround");
        assert_eq!(read("speakers = \"surround\"").speakers, Speakers::Surround);
        assert_eq!(read("speakers = \"pro_logic_ii\"").speakers, Speakers::ProLogic);
        assert_eq!(read("speakers = \"quadraphonic\"").speakers, Speakers::Stereo);
        for speakers in Speakers::ALL {
            let mut s = Settings::default();
            s.audio.speakers = speakers;
            assert_eq!(Settings::from_toml(&s.to_toml().unwrap()).unwrap().audio.speakers, speakers);
        }
    }

    #[test]
    fn the_internal_resolution_is_a_multiple_or_a_number_of_lines() {
        let mut g = GraphicsSettings { internal_scale: 2.5, ..GraphicsSettings::default() };
        assert_eq!(g.internal(), (2.5, None), "a file from before there was a choice");
        g.internal_resolution = InternalResolution::Auto;
        assert_eq!(g.internal(), (1.0, None));
        g.internal_resolution = InternalResolution::P1440;
        assert_eq!(g.internal(), (1.0, Some(1440)));
        let read = |text: &str| Settings::from_toml(&format!("[graphics]\ninternal_resolution = \"{text}\"\n")).unwrap().graphics.internal_resolution;
        assert_eq!(read("2160p"), InternalResolution::P2160);
        assert_eq!(read("auto"), InternalResolution::Auto);
        assert_eq!(read("scale"), InternalResolution::Scale);
        assert_eq!(read("999p"), InternalResolution::Scale, "an unknown size is the multiple");
        for size in InternalResolution::ALL {
            let mut s = Settings::default();
            s.graphics.internal_resolution = size;
            assert_eq!(Settings::from_toml(&s.to_toml().unwrap()).unwrap().graphics.internal_resolution, size);
        }
    }

    #[test]
    fn the_picture_options_load_and_are_kept_in_range() {
        // A file from when FXAA and SMAA were offered (`post_aa`) still loads, the word left out.
        let s = Settings::from_toml("[graphics]\npost_aa = \"smaa\"\nmsaa = 4\nsharpening = 250\ngpu = \"Some Card\"\n[display]\naspect_ratio = \"4:3\"\n").unwrap();
        assert_eq!((s.graphics.msaa, s.graphics.sharpening, s.graphics.gpu.as_str()), (4, 100, "Some Card"));
        assert!(!s.to_toml().unwrap().contains("post_aa"), "and is not written again");
        assert!((s.display.aspect(1920, 1080) - 4.0 / 3.0).abs() < 1e-6);
        let s = Settings::from_toml("[graphics]\npost_aa = \"fxaa\"\n[display]\naspect_ratio = \"16:10\"\n").unwrap();
        assert!((s.display.aspect(1920, 1080) - 1.6).abs() < 1e-6);
        let d = GraphicsSettings::default();
        assert_eq!((d.sharpening, d.gpu.as_str()), (0, ""));
    }

    fn temp_file(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("sb4-settings-test-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("nested").join(SETTINGS_FILE_NAME)
    }

    fn customized() -> Settings {
        let mut s = Settings::default();
        s.game.disc_image = Some(PathBuf::from(r"D:\Games\My Disc\game.wbfs"));
        s.game.common_key = Some(PathBuf::from(r"D:\Games\keys\common-key.bin"));
        s.game.extracted_dir = Some(PathBuf::from(r"D:\Games\extracted"));
        s.display.window_mode = WindowMode::Fullscreen;
        s.display.width = 5120;
        s.display.height = 1440;
        s.display.refresh_rate = 240;
        s.display.monitor = 1;
        s.display.monitor_name = r"\\.\DISPLAY2".into();
        s.display.aspect_ratio = AspectRatio::Custom;
        s.display.custom_aspect_width = 48.0;
        s.display.custom_aspect_height = 9.0;
        s.display.hud = HudPlacement::Edges;
        s.graphics.framerate_cap = FramerateCap::Custom;
        s.graphics.framerate_custom = 240;
        s.graphics.vsync = Vsync::On;
        s.graphics.internal_scale = 2.5;
        s.graphics.msaa = 8;
        s.graphics.anisotropy = 4;
        s.graphics.texture_filter = TextureFilter::Linear;
        s.graphics.hd_textures = false;
        s.graphics.texture_pack = true;
        s.graphics.texture_pack_folder = Some(PathBuf::from(r"D:\Games\Packs\SB4E01"));
        s.graphics.dump_textures = true;
        s.graphics.frame_interpolation = false;
        s.graphics.performance_overlay = PerformanceOverlay::Dev;
        s.audio.master_volume = 0.5;
        s.audio.music_volume = 0.25;
        s.audio.effects_volume = 0.75;
        s.audio.output_device = "Speakers (USB Audio)".into();
        s.input.pointer_source = PointerSource::RightStick;
        s.input.pointer_sensitivity = 2.0;
        s.input.stick_deadzone = 0.3;
        s.input.pointer_deadzone = 0.05;
        s.input.trigger_threshold = 0.7;
        s.input.prompts = PromptStyle::PlayStation;
        s.input.keyboard.assign(Action::A, InputBind::Key(Key::Enter));
        s.input.keyboard.set(Action::Shake, None);
        s.input.keyboard.assign(Action::Minus, InputBind::Mouse(MouseButton::Extra2));
        s.input.keyboard.assign_slot(Action::Z, Slot::Alt, InputBind::Key(Key::KeyV));
        s.input.gamepad.assign(Action::Shake, GamepadBind::Axis(PadAxis::RightZ, AxisDirection::Positive));
        s.input.gamepad.set(Action::C, None);
        s.vr.enabled = true;
        s.vr.theme = VrTheme::WorldS;
        s.vr.screen_width = 6.5;
        s.vr.screen_distance = 1.25;
        s.vr.curve = ScreenCurve::AroundYou;
        s.vr.eye_resolution = EyeResolution::Fixed { width: 2064, height: 2208 };
        s.launcher.mute_music = true;
        s.launcher.music_track = "AudioRes/Stream/SMG2_galaxy07_strm.ast".into();
        s.launcher.music_shuffle = true;
        s
    }

    #[test]
    fn rumble_is_on_at_full_strength_unless_the_file_says_otherwise() {
        let s = Settings::from_toml("").unwrap();
        assert_eq!((s.input.rumble, s.input.rumble_strength, s.input.invert_pointer), (true, 1.0, false));
        let s = Settings::from_toml("[input]\nrumble = false\nrumble_strength = 0.4\ninvert_pointer = true\n").unwrap();
        assert_eq!((s.input.rumble, s.input.rumble_strength, s.input.invert_pointer), (false, 0.4, true));
        // A strength out of range is brought into it; one that is no number is the default.
        for (text, strength) in [("7.0", 1.0), ("0.0", 0.1), ("-3.0", 0.1), ("nan", 1.0)] {
            let s = Settings::from_toml(&format!("[input]\nrumble_strength = {text}\n")).unwrap();
            assert_eq!(s.input.rumble_strength, strength, "{text}");
        }
    }

    #[test]
    fn a_gamepad_points_and_shakes_by_motion_unless_the_file_says_otherwise() {
        let s = Settings::from_toml("").unwrap();
        let i = &s.input;
        assert_eq!((i.motion_pointer, i.motion_speed, i.touchpad_pointer, i.motion_shake, i.motion_tilt), (true, 1.0, true, true, true));
        let s = Settings::from_toml("[input]\nmotion_pointer = false\nmotion_speed = 2.5\ntouchpad_pointer = false\nmotion_shake = false\nmotion_tilt = false\n").unwrap();
        let i = &s.input;
        assert_eq!((i.motion_pointer, i.motion_speed, i.touchpad_pointer, i.motion_shake, i.motion_tilt), (false, 2.5, false, false, false));
        for (text, speed) in [("9.0", 4.0), ("0.0", 0.25), ("nan", 1.0)] {
            let s = Settings::from_toml(&format!("[input]\nmotion_speed = {text}\n")).unwrap();
            assert_eq!(s.input.motion_speed, speed, "{text}");
        }
    }

    #[test]
    fn the_consoles_line_blending_is_off_unless_the_file_turns_it_on() {
        assert!(!Settings::default().graphics.console_line_blend);
        let s = Settings::from_toml("[graphics]\nconsole_line_blend = true\n").unwrap();
        assert!(s.graphics.console_line_blend);
    }

    #[test]
    fn the_second_player_is_off_unless_the_file_says_who_plays_it() {
        assert_eq!(Settings::default().input.co_star, CoStar::Off);
        assert_eq!(Settings::from_toml("").unwrap().input.co_star, CoStar::Off);
        for (word, who) in
            [("mouse", CoStar::Mouse), ("gamepad", CoStar::Gamepad), ("headset", CoStar::Headset), ("off", CoStar::Off), ("wii_remote", CoStar::Off)]
        {
            let s = Settings::from_toml(&format!("[input]\nco_star = \"{word}\"\n")).unwrap();
            assert_eq!(s.input.co_star, who, "{word}");
        }
        // It is written before the binding tables, and read back as it was.
        let mut s = Settings::default();
        s.input.co_star = CoStar::Mouse;
        let text = s.to_toml().unwrap();
        assert!(text.contains("co_star = \"mouse\""), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap().input.co_star, CoStar::Mouse);
    }

    #[test]
    fn a_file_with_the_old_nearest_texture_filter_reads_as_game_default() {
        // "nearest" was a third choice once; it is gone, and a file that names it still loads.
        let s = Settings::from_toml("[graphics]\ntexture_filter = \"nearest\"\nmsaa = 2\n").unwrap();
        assert_eq!(s.graphics.texture_filter, TextureFilter::Game);
        assert_eq!(s.graphics.msaa, 2, "the rest of the file is read");
        // It is written back as the choice it now is.
        assert!(s.to_toml().unwrap().contains("texture_filter = \"game\""));
        assert_eq!(Settings::from_toml("[graphics]\ntexture_filter = \"linear\"\n").unwrap().graphics.texture_filter, TextureFilter::Linear);
        assert_eq!(TextureFilter::ALL, [TextureFilter::Game, TextureFilter::Linear]);
    }

    #[test]
    fn update_settings_default_to_checking_and_installing_releases_and_survive_a_round_trip() {
        let d = Settings::default().updates;
        assert!(d.check_at_start && d.install_by_itself);
        assert_eq!(d.follow, UpdateFollow::Releases);
        // A file from before the table existed reads as the defaults.
        assert_eq!(Settings::from_toml("[launcher]\nmute_music = true\n").unwrap().updates, d);
        let mut s = Settings::default();
        s.updates = UpdateSettings { check_at_start: false, install_by_itself: false, follow: UpdateFollow::Nightly };
        let text = s.to_toml().unwrap();
        assert!(text.contains("[updates]") && text.contains("follow = \"nightly\""), "{text}");
        assert_eq!(Settings::from_toml(&text).unwrap().updates, s.updates);
        // Its first name is still read.
        assert_eq!(Settings::from_toml("[updates]\nfollow = \"every_change\"\n").unwrap().updates.follow, UpdateFollow::Nightly);
        // A word the file has that is not known reads as the default, and the rest is kept.
        let odd = Settings::from_toml("[updates]\nfollow = \"weekly\"\ncheck_at_start = false\n").unwrap().updates;
        assert_eq!((odd.follow, odd.check_at_start, odd.install_by_itself), (UpdateFollow::Releases, false, true));
        for follow in UpdateFollow::ALL {
            assert!(!follow.label().is_empty());
        }
        // The game's own settings menu writes only what it changed: the launcher's table stays.
        let mut theirs = s.clone();
        theirs.graphics.msaa = 2;
        let mut mine = s.clone();
        mine.updates.follow = UpdateFollow::Releases;
        mine.apply_changes(&s, &theirs).unwrap();
        assert_eq!((mine.graphics.msaa, mine.updates.follow), (2, UpdateFollow::Releases));
    }

    #[test]
    fn defaults_match_the_plan() {
        let s = Settings::default();
        assert_eq!(s.graphics.framerate_cap, FramerateCap::Uncapped);
        assert!(s.graphics.frame_interpolation);
        assert!(s.graphics.hd_textures, "the HD texture pack is on by default");
        assert!(!s.graphics.texture_pack && s.graphics.texture_pack_folder.is_none(), "no pack of the player's own until they choose one");
        assert!(!s.graphics.dump_textures);
        assert_eq!(s.graphics.performance_overlay, PerformanceOverlay::Off);
        assert_eq!(s.display.aspect_ratio, AspectRatio::Auto);
        assert_eq!(s.display.hud, HudPlacement::Centered16x9);
        assert_eq!(s.input.pointer_source, PointerSource::Auto);
        assert_eq!(s.input.prompts, PromptStyle::Auto);
        assert_eq!(s.game.source(), None);
        assert!(!s.vr.enabled, "VR is off until asked for");
        assert_eq!(s.vr.eye_resolution, EyeResolution::Auto);
        for action in Action::ALL {
            assert!(
                s.input.keyboard.get(action).is_some(),
                "no default keyboard binding for {action:?}"
            );
        }
    }

    #[test]
    fn default_round_trips_through_toml() {
        let s = Settings::default();
        let text = s.to_toml().unwrap();
        assert_eq!(Settings::from_toml(&text).unwrap(), s);
    }

    #[test]
    fn customized_round_trips_through_toml() {
        let s = customized();
        let text = s.to_toml().unwrap();
        let back = Settings::from_toml(&text).unwrap();
        assert_eq!(back, s, "TOML was:\n{text}");
    }

    #[test]
    fn round_trips_through_a_file() {
        let path = temp_file("file");
        let s = customized();
        s.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), s);
        assert_eq!(Settings::load_or_default_from(&path), s);
        // Saving again replaces the file rather than failing on the existing one.
        let mut changed = s.clone();
        changed.graphics.msaa = 2;
        changed.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap().graphics.msaa, 2);
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn vr_words_read_leniently() {
        let s = Settings::from_toml(
            "[vr]\nenabled = true\ntheme = \"starship\"\ncurve = \"around_you\"\neye_resolution = \"2880X2720\"\n",
        )
        .unwrap();
        assert!(s.vr.enabled);
        assert_eq!(s.vr.theme, VrTheme::Starship);
        assert_eq!(s.vr.curve, ScreenCurve::AroundYou);
        assert_eq!(s.vr.eye_resolution, EyeResolution::Fixed { width: 2880, height: 2720 });
        // Words it does not know keep the rest of the file.
        let s = Settings::from_toml("[vr]\ntheme = \"world9\"\ncurve = \"wavy\"\neye_resolution = \"big\"\n[graphics]\nmsaa = 2\n")
            .unwrap();
        assert_eq!(s.vr.theme, VrTheme::Starship);
        assert_eq!(s.vr.curve, ScreenCurve::Slight);
        assert_eq!(s.vr.eye_resolution, EyeResolution::Auto);
        assert_eq!(s.graphics.msaa, 2);
        for theme in VrTheme::ALL {
            assert_eq!(VrTheme::from(String::from(theme)), theme);
        }
        assert_eq!(VrTheme::WorldS.world(), Some(7));
        assert_eq!(VrTheme::Starship.world(), None);
    }

    #[test]
    fn vr_values_are_clamped_and_reset_keeps_the_mode() {
        let mut s = Settings::default();
        s.vr.enabled = true;
        s.vr.screen_width = 50.0;
        s.vr.screen_distance = f32::NAN;
        s.vr.eye_resolution = EyeResolution::Fixed { width: 100, height: 99_999 };
        s.sanitize();
        assert_eq!(s.vr.screen_width, VR_SCREEN_WIDTH.1);
        assert_eq!(s.vr.screen_distance, VrSettings::default().screen_distance);
        assert_eq!(s.vr.eye_resolution, EyeResolution::Fixed { width: 512, height: 8192 });
        s.vr.theme = VrTheme::World4;
        let reset = s.vr.reset();
        assert!(reset.enabled);
        assert_eq!(reset, VrSettings { enabled: true, ..VrSettings::default() });
    }

    #[test]
    fn vr_screen_angles() {
        let flat = VrSettings { screen_width: 2.0, screen_distance: 1.0, curve: ScreenCurve::Flat, ..VrSettings::default() };
        assert!((flat.degrees_wide() - 90.0).abs() < 0.01);
        assert_eq!(flat.curve_radius(), None);
        // Round you: every point as far, so the arc's angle is what you see.
        let around = VrSettings { curve: ScreenCurve::AroundYou, ..flat.clone() };
        assert_eq!(around.curve_radius(), Some(1.0));
        assert!((around.degrees_wide() - 2.0f32.to_degrees()).abs() < 0.01);
        // Curving it brings the edges nearer, so it fills more than flat.
        let curved = VrSettings { curve: ScreenCurve::Curved, ..flat.clone() };
        assert!(curved.degrees_wide() > flat.degrees_wide() && curved.degrees_wide() < around.degrees_wide());
        // Too wide to go round you: the circle grows so the screen keeps its width.
        let wide = VrSettings { screen_width: 8.0, screen_distance: 0.6, curve: ScreenCurve::AroundYou, ..VrSettings::default() };
        let r = wide.curve_radius().unwrap();
        assert!((8.0 / r - VR_MAX_ARC).abs() < 1e-4);
        assert!(wide.degrees_wide() > 300.0 && wide.degrees_wide() < 360.0, "{}", wide.degrees_wide());
        assert!((wide.screen_height() - 4.5).abs() < 1e-5);
    }

    #[test]
    fn missing_file_gives_defaults() {
        let path = temp_file("missing");
        assert!(matches!(
            Settings::load_from(&path),
            Err(SettingsError::Io(_))
        ));
        assert_eq!(Settings::load_or_default_from(&path), Settings::default());
    }

    #[test]
    fn invalid_file_gives_defaults() {
        assert!(matches!(
            Settings::from_toml("this is = not [valid"),
            Err(SettingsError::Parse(_))
        ));
        let path = temp_file("invalid");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "display = 7").unwrap();
        assert_eq!(Settings::load_or_default_from(&path), Settings::default());
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn a_value_that_cannot_be_used_costs_none_of_the_others() {
        let mut mine = customized();
        mine.game.extracted_dir = Some(PathBuf::from("D:/My Games/extracted"));
        let text = mine.to_toml().unwrap();
        // A word from a newer version, a number as text, a table that is none, and a key that is not a key.
        let mut table: toml::Table = toml::from_str(&text).unwrap();
        table["display"].as_table_mut().unwrap().insert("window_mode".into(), "holographic".into());
        table["graphics"].as_table_mut().unwrap().insert("msaa".into(), "four".into());
        table["vr"] = toml::Value::Integer(7);
        let read = Settings::from_toml(&toml::to_string(&table).unwrap()).unwrap();
        mine.display.window_mode = DisplaySettings::default().window_mode;
        mine.graphics.msaa = GraphicsSettings::default().msaa;
        mine.vr = VrSettings::default();
        mine.sanitize();
        assert_eq!(read, mine);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_kept_as_a_copy() {
        let path = temp_file("unreadable");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(Settings::keep_unreadable(&path), None, "no file, nothing to keep");
        customized().save_to(&path).unwrap();
        assert_eq!(Settings::keep_unreadable(&path), None, "a good file needs no copy");
        // Cut off in the middle of a line, and filled with zeros as after a power cut.
        for broken in ["[display]\nwindow_mode = \"bor", "\0\0\0\0"] {
            std::fs::write(&path, broken).unwrap();
            let copy = Settings::keep_unreadable(&path).expect("a copy");
            assert_ne!(copy, path);
            assert_eq!(std::fs::read_to_string(copy).unwrap(), broken);
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn partial_file_fills_in_defaults() {
        let s = Settings::from_toml(
            r#"
            [display]
            aspect_ratio = "32:9"

            [graphics]
            msaa = 2
            # Written before the PC build went Vulkan-only: ignored.
            api = "dx12"

            [input.keyboard]
            a = "Space"
            # Written before the PC port dropped the HOME button: ignored.
            home = "Escape"

            [input.gamepad]
            home = "Guide"

            [launcher]
            music_track = "AudioRes/Stream/SMG2_worldmap06_multi.ast"
            "#,
        )
        .unwrap();
        assert_eq!(s.display.aspect_ratio, AspectRatio::SuperUltrawide32x9);
        assert_eq!(s.display.width, DisplaySettings::default().width);
        assert_eq!(s.graphics.msaa, 2);
        assert!(s.graphics.frame_interpolation);
        assert_eq!(
            s.launcher.music_track,
            "AudioRes/Stream/SMG2_worldmap06_multi.ast"
        );
        assert!(!s.launcher.music_shuffle);
        assert!(!s.to_toml().unwrap().contains("\napi ="));
        assert!(!s.to_toml().unwrap().contains("\nhome ="));
        assert_eq!(
            s.input.keyboard.get(Action::A),
            Some(InputBind::Key(Key::Space))
        );
        // Actions the file does not mention keep their default binding.
        assert_eq!(
            s.input.keyboard.get(Action::B),
            Settings::default().input.keyboard.get(Action::B)
        );
        // A gamepad table holding only the dropped HOME button is all defaults.
        assert_eq!(s.input.gamepad, Settings::default().input.gamepad);
    }

    #[test]
    fn a_texture_pack_folder_is_kept_until_it_is_cleared() {
        let text = customized().to_toml().unwrap();
        assert!(text.contains("texture_pack = true") && text.contains("dump_textures = true"), "{text}");
        assert!(text.contains(r"texture_pack_folder = 'D:\Games\Packs\SB4E01'") || text.contains(r#"texture_pack_folder = "D:\\Games\\Packs\\SB4E01""#), "{text}");
        // A file from before these settings reads as no pack and no dump.
        let old = Settings::from_toml("[graphics]\nhd_textures = true\n").unwrap();
        assert_eq!((old.graphics.texture_pack, old.graphics.texture_pack_folder.clone(), old.graphics.dump_textures), (false, None, false));
        assert!(!old.to_toml().unwrap().contains("texture_pack_folder"));
        // The game's menu turning the pack off leaves the folder the launcher chose; clearing
        // the folder takes it out of the file.
        let before = customized();
        let mut after = before.clone();
        after.graphics.texture_pack = false;
        let mut on_disk = before.clone();
        on_disk.apply_changes(&before, &after).unwrap();
        assert_eq!(on_disk.graphics.texture_pack_folder, before.graphics.texture_pack_folder);
        assert!(!on_disk.graphics.texture_pack);
        after.graphics.texture_pack_folder = None;
        on_disk.apply_changes(&before, &after).unwrap();
        assert_eq!(on_disk.graphics.texture_pack_folder, None);
        // The dump folder is beside the settings file, wherever that is.
        let folder = std::env::temp_dir().join("sb4-recomp-dump-beside");
        assert_eq!(Settings::texture_dump_dir(&folder.join("settings.toml")), folder.join("texture-dump"));
        #[cfg(windows)]
        assert_eq!(Settings::texture_dump_dir(Path::new(r"C:\Users\me\AppData\Roaming\sb4-recomp\settings.toml")), PathBuf::from(r"C:\Users\me\AppData\Roaming\sb4-recomp\texture-dump"));
        #[cfg(not(windows))]
        assert_eq!(Settings::texture_dump_dir(Path::new("/home/me/.config/sb4-recomp/settings.toml")), PathBuf::from("/home/me/.config/sb4-recomp/texture-dump"));
    }

    #[test]
    fn dumped_textures_never_go_into_a_repository_or_the_working_folder() {
        // A checkout (it has `.git`) with a settings file somewhere inside it, the usual
        // settings folder, and a last resort.
        let root = temp_file("dump-dir");
        let _ = std::fs::remove_dir_all(&root);
        let (checkout, usual, last) = (root.join("checkout"), root.join("usual"), root.join("last"));
        std::fs::create_dir_all(checkout.join(".git")).unwrap();
        std::fs::create_dir_all(checkout.join("game")).unwrap();
        let among = Settings::texture_dump_dir_among;
        // Beside the settings file, where that is not in a repository.
        assert_eq!(among(Some(root.join("mine")), Some(usual.clone()), last.clone()), root.join("mine").join("texture-dump"));
        // A settings file in a checkout, at its top or deeper: the usual folder instead.
        for inside in [checkout.clone(), checkout.join("game")] {
            assert_eq!(among(Some(inside), Some(usual.clone()), last.clone()), usual.join("texture-dump"));
        }
        // No usual folder (no `APPDATA`, no `HOME`), or one that is itself in a checkout: the
        // last resort. A path that is not whole is never used: it would be the working folder.
        assert_eq!(among(Some(checkout.clone()), None, last.clone()), last.join("texture-dump"));
        assert_eq!(among(Some(checkout.clone()), Some(checkout.join("game")), last.clone()), last.join("texture-dump"));
        assert_eq!(among(Some(PathBuf::from("settings")), Some(PathBuf::from(".")), last.clone()), last.join("texture-dump"));
        assert_eq!(among(None, None, last.clone()), last.join("texture-dump"));
        // A settings file named from the working folder is found where it really is: these
        // tests run inside the project's own repository, so its dump goes elsewhere.
        let named = Settings::texture_dump_dir(Path::new("test-settings.toml"));
        assert!(named.is_absolute() && named.ends_with("texture-dump"));
        if std::env::current_dir().is_ok_and(|here| here.ancestors().any(|above| above.join(".git").exists())) {
            assert!(!named.starts_with(std::env::current_dir().unwrap()), "{}", named.display());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn enum_spellings_are_stable() {
        let text = customized().to_toml().unwrap();
        for needle in [
            "window_mode = \"fullscreen\"",
            "aspect_ratio = \"custom\"",
            "hud = \"edges\"",
            "framerate_cap = \"custom\"",
            "texture_filter = \"linear\"",
            "hd_textures = false",
            "performance_overlay = \"dev\"",
            "music_shuffle = true",
            "pointer_source = \"right_stick\"",
            "prompts = \"playstation\"",
            "z_alt = \"KeyV\"",
            "a = \"Enter\"",
            "shake = \"\"",
            "minus = \"Mouse:Extra2\"",
            "shake = \"Axis:RightZ+\"",
        ] {
            assert!(text.contains(needle), "missing `{needle}` in:\n{text}");
        }
        let defaults = Settings::default().to_toml().unwrap();
        for needle in [
            "aspect_ratio = \"auto\"",
            "hud = \"centered_16_9\"",
            "framerate_cap = \"uncapped\"",
            "performance_overlay = \"off\"",
            "window_mode = \"borderless\"",
        ] {
            assert!(
                defaults.contains(needle),
                "missing `{needle}` in:\n{defaults}"
            );
        }
    }

    #[test]
    fn performance_overlay_names_and_cycle() {
        for overlay in PerformanceOverlay::ALL {
            assert_eq!(PerformanceOverlay::from_name(overlay.name()), Some(overlay));
        }
        assert_eq!(PerformanceOverlay::from_name(" DEV "), Some(PerformanceOverlay::Dev));
        assert_eq!(PerformanceOverlay::from_name("on"), None);
        let mut seen = vec![PerformanceOverlay::Off];
        for _ in 0..3 {
            seen.push(seen.last().unwrap().next());
        }
        assert_eq!(seen, [PerformanceOverlay::Off, PerformanceOverlay::Fps, PerformanceOverlay::Dev, PerformanceOverlay::Off]);
        let s = Settings::from_toml("[graphics]\nperformance_overlay = \"fps\"").unwrap();
        assert_eq!(s.graphics.performance_overlay, PerformanceOverlay::Fps);
        let s = Settings::from_toml("[graphics]\nmsaa = 4\nperformance_overlay = \"loud\"").unwrap();
        assert_eq!(s.graphics.performance_overlay, PerformanceOverlay::Off);
    }

    #[test]
    fn the_overlay_key_cannot_collide_with_a_default_binding() {
        let s = Settings::default();
        for action in Action::ALL {
            assert_ne!(s.input.keyboard.get(action), Some(InputBind::Key(Key::F3)), "{action:?}");
        }
    }

    #[test]
    fn out_of_range_values_are_clamped() {
        let s = Settings::from_toml(
            r#"
            [display]
            width = 1
            custom_aspect_height = 0.0

            [graphics]
            msaa = 3
            anisotropy = 200
            internal_scale = 99.0
            framerate_custom = 5

            [audio]
            master_volume = 4.0
            music_volume = -1.0

            [input]
            stick_deadzone = 2.0
            "#,
        )
        .unwrap();
        assert_eq!(s.display.width, 320);
        assert_eq!(s.display.custom_aspect_height, 9.0);
        assert_eq!(s.graphics.msaa, 2);
        assert_eq!(s.graphics.anisotropy, 16);
        assert_eq!(s.graphics.internal_scale, MAX_INTERNAL_SCALE);
        assert_eq!(s.graphics.framerate_custom, 20);
        assert_eq!(s.audio.master_volume, 1.0);
        assert_eq!(s.audio.music_volume, 0.0);
        assert_eq!(s.input.stick_deadzone, 0.9);
    }

    /// A settings file as version 1 of the launcher wrote it, with these input values.
    fn version_1_file(input: &str, keyboard: &Bindings<InputBind>, gamepad: &Bindings<GamepadBind>) -> String {
        let table = |name: &str, lines: Vec<String>| format!("[input.{name}]\n{}\n", lines.join("\n"));
        let line = |action: Action, bind: Option<String>| format!("{} = \"{}\"", action.name(), bind.unwrap_or_default());
        format!(
            "version = 1\n[input]\n{input}\n{}{}",
            table("keyboard", keyboard.iter().map(|(a, b)| line(a, b.map(|b| b.to_string()))).collect()),
            table("gamepad", gamepad.iter().map(|(a, b)| line(a, b.map(|b| b.to_string()))).collect()),
        )
    }

    const VERSION_1_INPUT: &str =
        "pointer_source = \"mouse\"\npointer_sensitivity = 1.0\nstick_deadzone = 0.15\npointer_deadzone = 0.15\ntrigger_threshold = 0.5";

    #[test]
    fn a_version_1_file_on_the_old_defaults_takes_the_new_ones() {
        let text = version_1_file(VERSION_1_INPUT, &bindings::keyboard_v1(), &bindings::gamepad_v1());
        let s = Settings::from_toml(&text).unwrap();
        assert_eq!(s.version, SCHEMA_VERSION);
        assert_eq!(s.input, InputSettings::default());
        // Written back, it is a file of this version that reads the same.
        let again = Settings::from_toml(&s.to_toml().unwrap()).unwrap();
        assert_eq!(again, s);
        assert!(s.to_toml().unwrap().contains("version = 4"));
    }

    #[test]
    fn a_version_1_file_the_player_changed_keeps_what_they_chose() {
        let mut keyboard = bindings::keyboard_v1();
        keyboard.assign(Action::A, InputBind::Key(Key::KeyJ));
        let mut gamepad = bindings::gamepad_v1();
        gamepad.set(Action::One, None);
        let input = "pointer_source = \"right_stick\"\npointer_sensitivity = 2.5\nstick_deadzone = 0.3\npointer_deadzone = 0.15\ntrigger_threshold = 0.5";
        let s = Settings::from_toml(&version_1_file(input, &keyboard, &gamepad)).unwrap();
        assert_eq!(s.input.pointer_source, PointerSource::RightStick);
        assert_eq!(s.input.pointer_sensitivity, 2.5);
        assert_eq!(s.input.stick_deadzone, 0.3);
        // What still had the old default takes the new one.
        assert_eq!(s.input.pointer_deadzone, InputSettings::STICK_DEADZONE);
        assert_eq!(s.input.trigger_threshold, InputSettings::TRIGGER_THRESHOLD);
        // Every binding of theirs is as it was.
        assert!(s.input.keyboard.same_mains(&keyboard));
        assert!(s.input.gamepad.same_mains(&gamepad));
        assert_eq!(s.input.keyboard.get(Action::Plus), Some(InputBind::Key(Key::Enter)));
        // Alternates come only on inputs their layout left free: Enter, Backspace and the
        // arrows are taken, E and Left Ctrl are not; East and North are taken on the pad.
        assert_eq!(s.input.keyboard.alt(Action::A), None);
        assert_eq!(s.input.keyboard.alt(Action::B), None);
        assert_eq!(s.input.keyboard.alt(Action::StickUp), None);
        assert_eq!(s.input.keyboard.alt(Action::Shake), Some(InputBind::Key(Key::KeyE)));
        assert_eq!(s.input.keyboard.alt(Action::Z), Some(InputBind::Key(Key::ControlLeft)));
        assert_eq!(s.input.gamepad.alt(Action::B), None);
        // North was freed by the player, so Spin's alternate may have it.
        assert_eq!(s.input.gamepad.alt(Action::Shake), Some(GamepadBind::Button(PadButton::North)));
        assert_eq!(s.input.gamepad.alt(Action::A), Some(GamepadBind::Button(PadButton::RightTrigger)));
        // No input is left with two actions.
        for (action, slot, bind) in s.input.keyboard.iter_all() {
            if let Some(bind) = bind {
                assert_eq!(s.input.keyboard.user_of(bind), Some((action, slot)));
            }
        }
    }

    #[test]
    fn a_file_of_this_version_is_read_as_it_is() {
        let mut s = Settings::default();
        s.input.pointer_source = PointerSource::Mouse;
        s.input.keyboard = bindings::keyboard_v1();
        s.input.gamepad = bindings::gamepad_v1();
        s.input.stick_deadzone = 0.15;
        s.input.trigger_threshold = 0.5;
        let back = Settings::from_toml(&s.to_toml().unwrap()).unwrap();
        assert_eq!(back, s);
        // Changes made by the game's menu to a version 1 file leave a file of this version.
        let text = version_1_file(VERSION_1_INPUT, &bindings::keyboard_v1(), &bindings::gamepad_v1());
        let mut on_disk = Settings::from_toml(&text).unwrap();
        let before = on_disk.clone();
        let mut after = before.clone();
        after.input.prompts = PromptStyle::Wii;
        on_disk.apply_changes(&before, &after).unwrap();
        assert_eq!(on_disk, after);
        assert_eq!(on_disk.version, SCHEMA_VERSION);
    }

    #[test]
    fn words_this_version_does_not_know_read_as_automatic() {
        let s = Settings::from_toml("[input]\npointer_source = \"gyro\"\nprompts = \"steam_deck\"\n").unwrap();
        assert_eq!(s.input.pointer_source, PointerSource::Auto);
        assert_eq!(s.input.prompts, PromptStyle::Auto);
        let s = Settings::from_toml("[input]\nprompts = \"switch\"\n").unwrap();
        assert_eq!(s.input.prompts, PromptStyle::Switch);
        assert_eq!(s.input.prompts.shown(Device::KeyboardMouse), Prompts::Gamepad(PadKind::Switch));
        let defaults = Settings::default().to_toml().unwrap();
        assert!(defaults.contains("pointer_source = \"auto\"") && defaults.contains("prompts = \"auto\""), "{defaults}");
        for style in PromptStyle::ALL {
            let mut s = Settings::default();
            s.input.prompts = style;
            assert_eq!(Settings::from_toml(&s.to_toml().unwrap()).unwrap().input.prompts, style);
        }
    }

    #[test]
    fn prompts_follow_the_device_only_when_automatic() {
        let pad = Device::Gamepad(PadKind::PlayStation);
        assert_eq!(PromptStyle::Auto.shown(pad), Prompts::Gamepad(PadKind::PlayStation));
        assert_eq!(PromptStyle::Auto.shown(Device::KeyboardMouse), Prompts::KeyboardMouse);
        assert_eq!(PromptStyle::Xbox.shown(pad), Prompts::Gamepad(PadKind::Xbox));
        assert_eq!(PromptStyle::Keyboard.shown(pad), Prompts::KeyboardMouse);
        assert_eq!(PromptStyle::Wii.shown(Device::KeyboardMouse), Prompts::Wii);
        assert_eq!(PromptStyle::PlayStation.shown(Device::KeyboardMouse), Prompts::Gamepad(PadKind::PlayStation));
        // A headset's controllers: their own kind when they are what is in use.
        let hands = Device::Vr(VrPad::Index);
        assert_eq!(PromptStyle::Auto.shown(hands), Prompts::Vr(VrPad::Index));
        assert_eq!(PromptStyle::Vr.shown(hands), Prompts::Vr(VrPad::Index));
        assert_eq!(PromptStyle::Vr.shown(pad), Prompts::Vr(VrPad::Touch));
        assert_eq!(PromptStyle::Xbox.shown(hands), Prompts::Gamepad(PadKind::Xbox));
        assert_eq!(PromptStyle::Wii.shown(hands), Prompts::Wii);
    }

    #[test]
    fn vr_controllers_have_an_input_for_what_they_can_do() {
        use bindings::{Hand, VrInput, Way};
        assert_eq!(VrPad::detect("/interaction_profiles/oculus/touch_controller"), VrPad::Touch);
        assert_eq!(VrPad::detect("/interaction_profiles/valve/index_controller"), VrPad::Index);
        assert_eq!(VrPad::detect("/interaction_profiles/htc/vive_controller"), VrPad::Wand);
        assert_eq!(VrPad::detect("/interaction_profiles/microsoft/motion_controller"), VrPad::Wmr);
        assert_eq!(VrPad::detect("/interaction_profiles/khr/simple_controller"), VrPad::Simple);
        assert_eq!(VrPad::detect("/interaction_profiles/somebody/new_controller"), VrPad::Touch);
        // Touch and Index do everything but 2: the left stick's click is fast-forward.
        for kind in [VrPad::Touch, VrPad::Index] {
            assert!(Action::ALL.iter().all(|&a| kind.shown(a).is_some() == (a != Action::Two)), "{kind:?}");
            assert_eq!(kind.shown(Action::Shake), Some(VrInput::Secondary(Hand::Right)));
            assert_eq!(kind.menu(false), VrInput::Secondary(Hand::Right));
        }
        assert_eq!(VrPad::Touch.shown(Action::DpadDown), Some(VrInput::Push(Hand::Right, Way::Down)));
        assert_eq!(VrPad::Touch.shown(Action::StickLeft), Some(VrInput::Push(Hand::Left, Way::Left)));
        // A wand has no second button: the spin is a swing, plus and going back the menu button.
        assert_eq!(VrPad::Wand.shown(Action::Shake), Some(VrInput::Itself(Hand::Right)));
        assert_eq!(VrPad::Wand.shown(Action::Plus), Some(VrInput::Menu(Hand::Right)));
        assert_eq!((VrPad::Wand.shown(Action::One), VrPad::Wand.shown(Action::Minus)), (None, None));
        assert_eq!(VrPad::Wand.menu(false), VrInput::Menu(Hand::Right));
        assert_eq!(VrPad::Wmr.shown(Action::Minus), Some(VrInput::Primary(Hand::Left)));
        // A simple controller: A, Z, plus and a swing.
        let simple: Vec<_> = Action::ALL.into_iter().filter(|&a| VrPad::Simple.shown(a).is_some()).collect();
        assert_eq!(simple, [Action::A, Action::Z, Action::Plus, Action::Shake]);
        for kind in VrPad::ALL {
            assert_eq!(kind.menu(true), VrInput::Primary(Hand::Right));
        }
    }

    #[test]
    fn game_source_prefers_the_extracted_folder() {
        let mut g = GameSettings::default();
        g.disc_image = Some("a.wbfs".into());
        assert_eq!(g.source(), None, "a disc image alone needs a key");
        g.common_key = Some("key.bin".into());
        assert_eq!(
            g.source(),
            Some(GameSource::Disc {
                image: "a.wbfs".into(),
                common_key: "key.bin".into()
            })
        );
        g.extracted_dir = Some("extracted".into());
        assert_eq!(g.source(), Some(GameSource::Extracted("extracted".into())));
    }

    #[test]
    fn the_monitor_that_was_chosen_is_found_whatever_windows_calls_it_now() {
        // As one desk had them one evening, and the next morning: the names have changed places.
        let evening = [("wide", r"\\.\DISPLAY1"), ("upright", r"\\.\DISPLAY2")];
        let morning = [("wide", r"\\.\DISPLAY2"), ("upright", r"\\.\DISPLAY1")];
        let chosen = |monitor, name: &str, id: &str| DisplaySettings { monitor, monitor_name: name.into(), monitor_id: id.into(), ..Default::default() };
        for now in [&evening, &morning] {
            assert_eq!(chosen(0, r"\\.\DISPLAY1", "wide").choose_monitor(now), 0);
            assert_eq!(chosen(1, r"\\.\DISPLAY2", "upright").choose_monitor(now), 1);
            // A file from before the id was kept: the primary one was chosen, and is meant.
            assert_eq!(chosen(0, r"\\.\DISPLAY1", "").choose_monitor(now), 0);
        }
        // Another one than the primary, by the name it had.
        assert_eq!(chosen(1, r"\\.\DISPLAY2", "").choose_monitor(&evening), 1);
        // The other one is the primary one now: the monitor counts, not its place.
        assert_eq!(chosen(0, "", "wide").choose_monitor(&[("upright", "a"), ("wide", "b")]), 1);
        // Not connected, or no monitor known at all.
        assert_eq!(chosen(1, r"\\.\DISPLAY2", "gone").choose_monitor(&morning), 0);
        assert_eq!(chosen(5, "", "").choose_monitor(&morning), 1);
        assert_eq!(chosen(5, "", "").choose_monitor(&[]), 0);
    }

    #[test]
    fn helpers_compute_limits_and_aspect() {
        let mut s = Settings::default();
        assert_eq!(s.graphics.framerate_limit(144.0), None);
        s.graphics.framerate_cap = FramerateCap::Monitor;
        assert_eq!(s.graphics.framerate_limit(144.0), Some(144.0));
        s.graphics.framerate_cap = FramerateCap::Custom;
        s.graphics.framerate_custom = 90;
        assert_eq!(s.graphics.framerate_limit(144.0), Some(90.0));

        assert!((s.display.aspect(3440, 1440) - 3440.0 / 1440.0).abs() < 1e-6);
        s.display.aspect_ratio = AspectRatio::SuperUltrawide32x9;
        assert!((s.display.aspect(1920, 1080) - 32.0 / 9.0).abs() < 1e-6);
        s.display.aspect_ratio = AspectRatio::Custom;
        s.display.custom_aspect_width = 4.0;
        s.display.custom_aspect_height = 3.0;
        assert!((s.display.aspect(1920, 1080) - 4.0 / 3.0).abs() < 1e-6);
        // Nothing narrower than 4:3: a screen on its side, or a custom 9:16, gets the 4:3
        // picture with bars above and below.
        s.display.custom_aspect_width = 9.0;
        s.display.custom_aspect_height = 16.0;
        assert!((s.display.aspect(1920, 1080) - 4.0 / 3.0).abs() < 1e-6);
        s.display.aspect_ratio = AspectRatio::Auto;
        assert!((s.display.aspect(1080, 1920) - 4.0 / 3.0).abs() < 1e-6);
        assert!((s.display.aspect(1280, 1024) - 4.0 / 3.0).abs() < 1e-6, "5:4");

        assert!((s.audio.music_gain() - 0.8).abs() < 1e-6);
    }

    #[test]
    fn changes_are_applied_value_by_value_over_what_another_program_wrote() {
        // The game's menu opened on these, and changed three things.
        let before = customized();
        let mut after = before.clone();
        after.graphics.msaa = 2;
        after.audio.master_volume = 0.25;
        after.input.keyboard.set(Action::A, None);
        after.game.common_key = None;
        // Meanwhile the launcher wrote other things to the file.
        let mut on_disk = before.clone();
        on_disk.graphics.vsync = Vsync::from(!before.graphics.vsync.on());
        on_disk.vr.screen_width = 6.5;
        on_disk.launcher.mute_music = !before.launcher.mute_music;
        on_disk.input.keyboard.set(Action::B, Some(InputBind::Key(Key::KeyQ)));
        let theirs = on_disk.clone();

        on_disk.apply_changes(&before, &after).unwrap();
        assert_eq!(on_disk.graphics.msaa, 2);
        assert_eq!(on_disk.audio.master_volume, 0.25);
        assert_eq!(on_disk.input.keyboard.get(Action::A), None);
        assert_eq!(on_disk.game.common_key, None, "a value taken away is taken away");
        // Everything else is as the file had it.
        let mut expected = theirs;
        expected.graphics.msaa = 2;
        expected.audio.master_volume = 0.25;
        expected.input.keyboard.set(Action::A, None);
        expected.game.common_key = None;
        assert_eq!(on_disk, expected);

        // Nothing changed: nothing is touched.
        let mut same = expected.clone();
        same.apply_changes(&after, &after).unwrap();
        assert_eq!(same, expected);
    }

    #[test]
    fn default_path_ends_with_the_documented_name() {
        let path = Settings::default_path();
        assert!(path.ends_with(Path::new(APP_DIR_NAME).join(SETTINGS_FILE_NAME)));
    }
}
