//! The stage the game is in, as the disc drive sees it: the last one whose map it read
//! (`StageData/<Stage>/<Stage>Map.arc`, as `IslandFleetGalaxy`, `MarioFaceShipGalaxy` or
//! `FileSelect`). For what is shown of the game outside it, such as Discord's presence
//! (`game/app/src/presence.rs`); nothing in the game depends on it.
//!
//! The map, not the scenario: at start the game reads every galaxy's `<Galaxy>Scenario.arc`
//! (their star lists), while it reads a stage's map only as it loads that stage. A stage's
//! zones (`…Zone`) have maps of their own, read with it; they are not where Mario is said to be.

use std::path::Path;
use std::sync::Mutex;

static CURRENT: Mutex<Option<String>> = Mutex::new(None);

/// The stage's folder name in `StageData`, or `None` before the first.
pub fn current() -> Option<String> {
    CURRENT.lock().ok()?.clone()
}

/// The stage a file read from the disc says the game loads, if it says one.
fn stage_of(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    let folder = path.parent()?;
    let stage = folder.file_name()?.to_str()?;
    let in_stage_data = folder.parent()?.file_name()? == "StageData";
    (in_stage_data && !stage.ends_with("Zone") && name.strip_suffix("Map.arc") == Some(stage)).then_some(stage)
}

/// Called by the disc drive for each file it begins a read of.
pub(crate) fn read(path: &Path) {
    if let Some(stage) = stage_of(path)
        && let Ok(mut current) = CURRENT.lock()
        && current.as_deref() != Some(stage)
    {
        *current = Some(stage.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stages_map_names_it() {
        assert_eq!(stage_of(Path::new("/g/files/StageData/IslandFleetGalaxy/IslandFleetGalaxyMap.arc")), Some("IslandFleetGalaxy"));
        assert_eq!(stage_of(Path::new("/g/files/StageData/FileSelect/FileSelectMap.arc")), Some("FileSelect"));
        assert_eq!(stage_of(Path::new("/g/files/StageData/IslandFleetGalaxy/IslandFleetGalaxyScenario.arc")), None);
        assert_eq!(stage_of(Path::new("/g/files/StageData/BigTreePlanetWideZone/BigTreePlanetWideZoneMap.arc")), None);
        assert_eq!(stage_of(Path::new("/g/files/ObjectData/IslandFleetGalaxy/IslandFleetGalaxyMap.arc")), None);
    }
}
