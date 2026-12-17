//! The game's recorded music as a list of tracks for the launcher, each named in the game's own
//! words.
//!
//! The game keeps a table of which music each galaxy and world map plays (by an id such as
//! `MBGM_SMG2_GALAXY_07`), a second table from those ids to stream names (`STM_SMG2_GALAXY_07`),
//! and the galaxies' names in its message files ("Fluffy Bluff Galaxy"). Following them from a
//! stream file back to the place that plays it gives every track the name a player knows it by.

use crate::assets::{languages, open_archive};
use crate::formats::{bcsv::Table, msbt};
use crate::gamefiles::GameDir;
use std::collections::HashMap;

/// One piece of the game's music.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// What the game calls the place that plays it.
    pub name: String,
    /// The stream file, as its path under `files/`.
    pub stream: String,
    /// The world (1 to 7, 7 being World S) whose map plays it.
    pub world: Option<u8>,
}

pub const STREAM_FOLDER: &str = "AudioRes/Stream";
const STAGE_TABLE: (&str, &str) = ("AudioRes/Info/StageBgmInfo.arc", "ScenarioBgmInfo.bcsv");
const MULTI_TABLE: (&str, &str) = ("AudioRes/Info/MultiBgmInfo.arc", "MultiBgmInfo.bcsv");
const MESSAGES: &str = "MessageData/SystemMessage.arc";
const GALAXY_NAMES: &str = "GalaxyName.msbt";
const GALAXY_LABEL: &str = "GalaxyName_";

/// Music the game's program chooses itself, overriding its table: World 1's map has its own
/// theme (the program names this pair together; the table lists World 2's for both maps).
const PROGRAM_CHOICES: [(&str, &str); 1] = [("WorldMap01Galaxy", "MBGM_SMG2_WORLDMAP_05")];

/// Music no galaxy plays, named here: the title screen and the player's ship as it grows.
const OWN_TRACKS: [(&str, &str); 4] = [
    ("STM_TITLE", "Title Screen"),
    ("STM_SMG2_MARIO_SHIP01", "Starship Mario"),
    ("STM_SMG2_MARIO_SHIP02", "Starship Mario II"),
    ("STM_SMG2_MARIO_SHIP03", "Starship Mario III"),
];

/// Letters and digits only, lower case: the common form of a stream's id and its file name.
fn key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// The world a world-map stage belongs to: `WorldMap03Galaxy` is 3.
pub fn world_of(stage: &str) -> Option<u8> {
    let digits = stage.strip_prefix("WorldMap")?.strip_suffix("Galaxy")?;
    digits.parse::<u8>().ok().filter(|n| (1..=8).contains(n))
}

fn table(game: &GameDir, (archive, file): (&str, &str)) -> Option<Table> {
    let archive = open_archive(game, archive)?;
    Table::decode(archive.bytes(archive.find_suffix(file)?))
}

/// The galaxies' names in the first language that has them.
pub fn galaxy_names(game: &GameDir) -> HashMap<String, String> {
    for lang in languages(game) {
        let Some(archive) = open_archive(game, &format!("LocalizeData/{lang}/{MESSAGES}")) else {
            continue;
        };
        let Some(file) = archive.find_suffix(GALAXY_NAMES) else {
            continue;
        };
        if let Some(messages) = msbt::decode(archive.bytes(file)) {
            return messages
                .into_iter()
                .filter_map(|(label, text)| {
                    let stage = label.strip_prefix(GALAXY_LABEL)?.to_string();
                    let text = text.trim().to_string();
                    (!text.is_empty()).then_some((stage, text))
                })
                .collect();
        }
    }
    HashMap::new()
}

/// The soundtrack as the Music screen lists it: the album's titles in the album's order, each
/// with the recording in the game's files that it is. `None` where no recording was found for a
/// title: the game plays that piece from notes (jingles, some bosses and galaxies), or it is
/// not among the game's recordings at all. Those titles are left off the list. The pairings
/// follow the game's own stage table and the recordings' lengths.
pub const SOUNDTRACK: [(&str, Option<&str>); 59] = [
    ("Overture", Some("SMG2_title_strm")),
    ("A New Story", Some("SMG2_ev_prolo02_strm")),
    ("The Lost Luma", None),
    ("Sky Station Galaxy", Some("SMG2_galaxy06_strm")),
    ("Peewee Piranha", Some("SMG2_boss05a_strm")),
    ("Unknown Star", Some("SMG2_galaxy_inter_strm")),
    ("The Starship Appears", None),
    ("Starship Mario, Blasting Off!", None),
    ("Yoshi Star Galaxy", Some("SMG2_galaxy32_strm")),
    ("Starship Mario 1", Some("SMG2_mario_ship01_strm")),
    ("Worlds 1 & 2", Some("SMG2_worldmap06_multi")),
    ("The Starship's Journey", None),
    ("Spin-Dig Galaxy", Some("SMG2_galaxy09_strm")),
    ("Digga-Leg", Some("SMG2_boss08a_strm")),
    ("Flip-Swap Galaxy", Some("SMG2_galaxy04_strm")),
    ("Puzzle Plank Galaxy", Some("SMG2_galaxy29_strm")),
    ("Wild Glide Galaxy", Some("SMG2_ev_glider_strm")),
    ("You Got a Star!", None),
    ("Cosmic Cove Galaxy", Some("SMG2_galaxy02_strm")),
    ("Hightail Falls Galaxy", None),
    ("World 3", Some("SMG2_worldmap00_multi")),
    ("Slider", None),
    ("Freezy Flake Galaxy", Some("SMG2_galaxy19_strm")),
    ("Cloudy Court Galaxy", Some("SMG2_galaxy07_strm")),
    ("Megahammer", Some("SMG2_boss03a_multi")),
    ("Starship Mario 2", Some("SMG2_mario_ship02_strm")),
    ("World 4", Some("SMG2_worldmap04_multi")),
    ("Honeyhop Galaxy", Some("SMG2_galaxy13_strm")),
    ("Chompworks Galaxy", Some("SMG2_galaxy14_strm")),
    ("Glamdozer", Some("SMG2_boss02a_strm")),
    ("Starshine Beach Galaxy", Some("SMG2_galaxy27_multi")),
    ("Bowser's Lava Lair", Some("SMG2_galaxy15_strm")),
    ("You Got a Grand Star!", None),
    ("World 5", Some("SMG2_worldmap08_multi")),
    ("Space Storm Galaxy", Some("SMG2_galaxy12_strm")),
    ("Upside Dizzy Galaxy", Some("SMG2_galaxy03_multi")),
    ("Haunty Halls Galaxy", Some("SMG2_galaxy11_strm")),
    ("Slipsand Galaxy", Some("SMG2_galaxy01_multi")),
    ("Squizzard", None),
    ("Bowser Jr.'s Fiery Flotilla", Some("SMG2_galaxy31_strm")),
    ("Starship Mario 3", Some("SMG2_mario_ship03_strm")),
    ("World 6", Some("SMG2_worldmap07_multi")),
    ("Melty Monster Galaxy", Some("SMG2_galaxy30_strm")),
    ("Throwback Galaxy", Some("SMG2_galaxy21_strm")),
    ("Sweet Mystery Galaxy", Some("SMG2_galaxy10_strm")),
    ("Fleet Glide Galaxy", Some("SMG2_galaxy28_strm")),
    ("Gobblegut", Some("SMG2_boss01a_strm")),
    ("Boss Blitz Galaxy", None),
    ("Speed Run", Some("SMG2_galaxy_hurry_strm")),
    ("World S", Some("SMG2_worldmap03_multi")),
    ("A Tense Moment", Some("SMG2_galaxy_danger_strm")),
    ("Bowser's Galaxy Generator", Some("SMG2_galaxy20_strm")),
    ("King Bowser's Might", Some("SMG2_boss07_multi")),
    ("Fated Battle", Some("SMG2_boss10_multi")),
    ("Precious One", Some("SMG2_ev_epilogue01_strm")),
    ("Super Mario Galaxy 2 Credits", Some("SMG2_staffroll_strm")),
    ("The Luma and the Hat", Some("SMG2_ev_ending01_strm")),
    ("Green Star", Some("SMG2_worldmap05_multi")),
    ("Super Mario Galaxy 2 Trailer Theme", None),
];

/// The Music screen's list: the titles of [`SOUNDTRACK`] whose recording this game folder has,
/// in the album's order. A title with no recording is left out, so the list holds only music
/// that plays and its numbers run without gaps.
pub fn find_tracks(game: &GameDir) -> Vec<Track> {
    let files = game.files_in(STREAM_FOLDER);
    SOUNDTRACK
        .iter()
        .filter_map(|(name, stem)| {
            let wanted = format!("{}.ast", (*stem)?);
            let file = files.iter().find(|n| n.eq_ignore_ascii_case(&wanted))?;
            Some(Track {
                name: name.to_string(),
                stream: format!("{STREAM_FOLDER}/{file}"),
                world: None,
            })
        })
        .collect()
}

/// Every recording the game's own tables name, under the game's own names: the title and ship
/// themes, then the world maps in order, then the galaxies by name.
pub fn tracks_from_tables(game: &GameDir) -> Vec<Track> {
    // Stream files by their common form, without the `_strm` / `_multi` ending.
    let files: HashMap<String, String> = game
        .files_in(STREAM_FOLDER)
        .into_iter()
        .filter(|n| n.to_ascii_lowercase().ends_with(".ast"))
        .map(|n| {
            let stem = n[..n.len() - 4].to_ascii_lowercase();
            let stem = stem
                .strip_suffix("_strm")
                .or_else(|| stem.strip_suffix("_multi"))
                .unwrap_or(&stem)
                .to_string();
            (key(&stem), format!("{STREAM_FOLDER}/{n}"))
        })
        .collect();
    let stream_file = |stream_id: &str| -> Option<String> {
        let k = key(stream_id.strip_prefix("STM_").unwrap_or(stream_id));
        files
            .get(&k)
            .or_else(|| files.get(&format!("smg2{k}")))
            .cloned()
    };
    let multi: HashMap<String, String> = table(game, MULTI_TABLE)
        .map(|t| {
            (0..t.len())
                .filter_map(|r| {
                    Some((
                        t.text(r, "MultiBgmName")?.to_string(),
                        t.text(r, "StreamName")?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let resolve = |bgm: &str| -> Option<String> {
        if bgm.starts_with("STM_") {
            stream_file(bgm)
        } else if bgm.starts_with("MBGM_") {
            stream_file(multi.get(bgm)?)
        } else {
            // Sequenced music the game plays from notes, not a recording.
            None
        }
    };
    let names = galaxy_names(game);

    let mut out: Vec<Track> = Vec::new();
    let add = |out: &mut Vec<Track>, name: String, stream: String, world: Option<u8>| {
        if !out.iter().any(|t| t.stream == stream) {
            out.push(Track {
                name,
                stream,
                world,
            });
        }
    };
    for (stream_id, name) in OWN_TRACKS {
        if let Some(stream) = stream_file(stream_id) {
            add(&mut out, name.to_string(), stream, None);
        }
    }

    // Which music each stage plays: its main scenario first, then the others.
    let mut rows: Vec<(String, i64, String)> = Vec::new();
    for (stage, bgm) in PROGRAM_CHOICES {
        rows.push((stage.to_string(), -1, bgm.to_string()));
    }
    if let Some(t) = table(game, STAGE_TABLE) {
        for r in 0..t.len() {
            let (Some(stage), Some(bgm)) = (t.text(r, "StageName"), t.text(r, "BgmIdName")) else {
                continue;
            };
            let scenario = t.int(r, "ScenarioNo").unwrap_or(0);
            rows.push((stage.to_string(), scenario, bgm.to_string()));
        }
    }
    rows.sort_by_key(|(_, scenario, _)| *scenario);

    // World maps, one track each, in world order.
    let mut worlds: Vec<(u8, String, String)> = Vec::new();
    for (stage, _, bgm) in &rows {
        let Some(world) = world_of(stage) else { continue };
        if worlds.iter().any(|(w, _, _)| *w == world) {
            continue;
        }
        if let (Some(name), Some(stream)) = (names.get(stage), resolve(bgm)) {
            worlds.push((world, name.clone(), stream));
        }
    }
    worlds.sort_by_key(|(world, _, _)| *world);
    for (world, name, stream) in worlds {
        add(&mut out, name, stream, Some(world));
    }

    // Galaxies, named by the first stage that plays each stream.
    let mut galaxies: Vec<Track> = Vec::new();
    for (stage, _, bgm) in &rows {
        if world_of(stage).is_some() {
            continue;
        }
        let (Some(name), Some(stream)) = (names.get(stage), resolve(bgm)) else {
            continue;
        };
        if out.iter().chain(&galaxies).any(|t| t.stream == stream) {
            continue;
        }
        let taken = galaxies.iter().filter(|t| t.name.starts_with(name.as_str())).count();
        let name = if taken == 0 {
            name.clone()
        } else {
            format!("{name} {}", taken + 1)
        };
        galaxies.push(Track {
            name,
            stream,
            world: None,
        });
    }
    galaxies.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    for track in galaxies {
        add(&mut out, track.name, track.stream, None);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formats::bcsv::{Value, tests::build as table_build};
    use crate::formats::encode::rarc_build;
    use crate::formats::msbt::tests::build as messages_build;

    fn text(s: &str) -> Value {
        Value::Text(s.into())
    }

    #[test]
    fn tracks_are_named_from_the_games_own_tables_and_text() {
        let root = std::env::temp_dir().join(format!("sb4-launcher-jukebox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |rel: &str, bytes: Vec<u8>| {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        for name in [
            "SMG2_title_strm.ast",
            "SMG2_mario_ship01_strm.ast",
            "SMG2_worldmap05_multi.ast",
            "SMG2_worldmap06_multi.ast",
            "SMG2_galaxy07_strm.ast",
            "SMG2_galaxy_inter_strm.ast",
            "SMG2_galaxy22_multi.ast",
            "SMG2_unused_strm.ast",
        ] {
            put(&format!("files/AudioRes/Stream/{name}"), vec![0; 4]);
        }
        let stage = table_build(
            &["StageName", "ScenarioNo", "BgmIdName"],
            &[
                vec![text("ChaosGravityGalaxy"), Value::Int(0), text("MBGM_SMG2_GALAXY_INTER")],
                // A later scenario of a galaxy is named after the galaxy whose main music it is.
                vec![text("CloudGardenGalaxy"), Value::Int(2), text("MBGM_SMG2_GALAXY_22")],
                vec![text("MokumokuValleyGalaxy"), Value::Int(0), text("MBGM_SMG2_GALAXY_07")],
                vec![text("CloudGardenGalaxy"), Value::Int(0), text("MBGM_SMG2_GALAXY_07")],
                vec![text("MadnessOnimasuGalaxy"), Value::Int(0), text("MBGM_SMG2_GALAXY_22")],
                vec![text("WorldMap01Galaxy"), Value::Int(0), text("MBGM_SMG2_WORLDMAP_06")],
                vec![text("WorldMap02Galaxy"), Value::Int(0), text("MBGM_SMG2_WORLDMAP_06")],
                // Sequenced music has no stream.
                vec![text("BigWaterFallGalaxy"), Value::Int(0), text("BGM_DASH_YOSHI")],
                // No name for this stage: left out.
                vec![text("TestGalaxy"), Value::Int(0), text("STM_SMG2_UNUSED")],
            ],
        );
        put(
            "files/AudioRes/Info/StageBgmInfo.arc",
            rarc_build("StageBgmInfo", &[("ScenarioBgmInfo.bcsv", stage)]),
        );
        let multi_rows: Vec<Vec<Value>> = [
            "SMG2_GALAXY_INTER",
            "SMG2_GALAXY_07",
            "SMG2_GALAXY_22",
            "SMG2_WORLDMAP_05",
            "SMG2_WORLDMAP_06",
        ]
        .iter()
        .map(|id| vec![text(&format!("MBGM_{id}")), text(&format!("STM_{id}"))])
        .collect();
        put(
            "files/AudioRes/Info/MultiBgmInfo.arc",
            rarc_build(
                "MultiBgmInfo",
                &[(
                    "MultiBgmInfo.bcsv",
                    table_build(&["MultiBgmName", "StreamName"], &multi_rows),
                )],
            ),
        );
        let names = messages_build(&[
            ("GalaxyName_ChaosGravityGalaxy", "Upside Dizzy Galaxy"),
            ("GalaxyName_CloudGardenGalaxy", "Cloudy Court Galaxy"),
            ("GalaxyName_MokumokuValleyGalaxy", "Fluffy Bluff Galaxy"),
            ("GalaxyName_MadnessOnimasuGalaxy", "Stone Cyclone Galaxy"),
            ("GalaxyName_BigWaterFallGalaxy", "Hightail Falls Galaxy"),
            ("GalaxyName_WorldMap01Galaxy", "World 1"),
            ("GalaxyName_WorldMap02Galaxy", "World 2"),
        ]);
        put(
            "files/LocalizeData/UsEnglish/MessageData/SystemMessage.arc",
            rarc_build("SystemMessage", &[("GalaxyName.msbt", names)]),
        );
        let mut boot = vec![0u8; 0x60];
        boot[..6].copy_from_slice(sb4_settings::GAME_ID.as_bytes());
        put("sys/boot.bin", boot);
        for name in ["main.dol", "bi2.bin", "fst.bin"] {
            put(&format!("sys/{name}"), b"x".to_vec());
        }
        for folder in ["LayoutData", "ObjectData"] {
            std::fs::create_dir_all(root.join("files").join(folder)).unwrap();
        }

        let game = GameDir::locate(&root).unwrap();
        let tracks = tracks_from_tables(&game);
        let listed: Vec<(&str, &str, Option<u8>)> = tracks
            .iter()
            .map(|t| (t.name.as_str(), t.stream.rsplit('/').next().unwrap(), t.world))
            .collect();
        assert_eq!(
            listed,
            vec![
                ("Title Screen", "SMG2_title_strm.ast", None),
                ("Starship Mario", "SMG2_mario_ship01_strm.ast", None),
                ("World 1", "SMG2_worldmap05_multi.ast", Some(1)),
                ("World 2", "SMG2_worldmap06_multi.ast", Some(2)),
                ("Fluffy Bluff Galaxy", "SMG2_galaxy07_strm.ast", None),
                ("Stone Cyclone Galaxy", "SMG2_galaxy22_multi.ast", None),
                ("Upside Dizzy Galaxy", "SMG2_galaxy_inter_strm.ast", None),
            ]
        );
        assert_eq!(tracks[0].stream, "AudioRes/Stream/SMG2_title_strm.ast");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn worlds_and_keys() {
        assert_eq!(world_of("WorldMap01Galaxy"), Some(1));
        assert_eq!(world_of("WorldMap07Galaxy"), Some(7));
        assert_eq!(world_of("MokumokuValleyGalaxy"), None);
        assert_eq!(world_of("WorldMapGalaxy"), None);
        assert_eq!(key("STM_SMG2_GALAXY_07"), "stmsmg2galaxy07");
    }
}
