//! Story temp teams, resolved the same way the official tables define them.
//!
//! The client asks for a story team with `CS_Set_Tmp_Team_Req {team_type,
//! team_src {src, src_ext}}`, where `src` is the id of the task persistent
//! object (an AreaControl entry) that enabled the team. The official chain is:
//!
//!   P_TaskPersistentTable_QuestMain (ID = src, SystemType 12 AreaControl)
//!       -> ObjectParam (decimal string) = P_TmpTeamTable.ID
//!   P_TmpTeamTable (ID)
//!       -> TmpCharacters = P_TmpCharacterTable.ID list
//!       -> SelectMainCharacter = using_member_slot
//!   P_TmpCharacterTable (ID)
//!       -> CharacterID, GenderAdaptiveType
//!            0 = fixed character id
//!            1 = the player's own detective (main)
//!            2 = the partner detective (the other one)
//!
//! `data/tmp_teams.json` is produced from those sheets by
//! `recon/extract_tmp_teams.py` and stays local (game data).

use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;

use crate::proto;

#[derive(Deserialize, Clone, Debug)]
pub struct TmpMember {
    pub tmp_char_id: u32,
    pub character_id: u32,
    #[serde(default)]
    pub gender_adaptive: u32,
}

#[derive(Deserialize, Clone, Debug)]
pub struct TmpTeam {
    pub team_id: u32,
    #[serde(default)]
    pub select_main: u32,
    #[serde(default)]
    pub step_start: u64,
    #[serde(default)]
    pub step_end: u64,
    #[serde(default)]
    pub task_id: u32,
    #[serde(default)]
    pub map_id: u64,
    #[serde(default)]
    pub map_team_id: u32,
    /// P_MapTeamTable field 4 context overrides: context id (step/action id)
    /// -> authored temporary team. Empty for story teams.
    #[serde(default)]
    pub overrides: HashMap<String, TmpTeamOverride>,
    pub members: Vec<TmpMember>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct TmpTeamOverride {
    pub team_id: u32,
    #[serde(default)]
    pub select_main: u32,
    pub members: Vec<TmpMember>,
}

#[derive(Deserialize, Debug)]
struct File {
    teams: HashMap<String, TmpTeam>,
}

pub struct TmpTeams {
    teams: HashMap<u64, TmpTeam>,
}

#[derive(Deserialize, Debug)]
struct MapFile {
    maps: HashMap<String, TmpTeam>,
}

/// Map-entry temporary teams (P_MapDataTable -> P_MapTeamTable ->
/// P_TmpTeamTable). Keyed by map id; e.g. Mind Palace 212001001001 uses
/// temporary team 6 with P_TmpCharacterTable 1006001.
pub struct MapTmpTeams {
    maps: HashMap<u64, TmpTeam>,
}

impl TmpTeam {
    /// True when this story source is owned by `current_task_id` and its
    /// `[step_start, step_end]` interval (by position in the task's authored
    /// step list, since step ids are not monotonic) contains `current_step`.
    pub fn is_active_at(&self, current_task_id: u32, current_step: u64, steps: &[String]) -> bool {
        if self.task_id == 0 || self.task_id != current_task_id {
            return false;
        }
        let pos = |id: u64| steps.iter().position(|s| s.trim() == id.to_string());
        let (Some(cur), Some(start), Some(end)) = (
            pos(current_step),
            pos(self.step_start),
            pos(self.step_end),
        ) else {
            return false;
        };
        cur >= start && cur <= end
    }
}

impl MapTmpTeams {
    pub fn load(data_dir: &Path) -> Option<MapTmpTeams> {
        let data = std::fs::read(data_dir.join("map_teams.json")).ok()?;
        let file: MapFile = serde_json::from_slice(&data).ok()?;
        let maps = file
            .maps
            .into_iter()
            .filter_map(|(k, v)| k.parse::<u64>().ok().map(|id| (id, v)))
            .collect();
        Some(MapTmpTeams { maps })
    }

    pub fn len(&self) -> usize {
        self.maps.len()
    }

    /// Resolve a map's entry temporary team to (team_id, members, using slot).
    /// `context` is the CS_Set_Tmp_Team src_ext (authored step/action id); when
    /// the map team row defines a matching P_MapTeamTable field-4 override, the
    /// override team replaces the default map-entry team.
    pub fn resolve(&self, map_id: u64, context: u64, gender: u64) -> Option<(u32, Vec<(u32, u32)>, u32)> {
        let team = self.maps.get(&map_id)?;
        let (team_id, select_main, src_members) = match team.overrides.get(&context.to_string()) {
            Some(ov) if !ov.members.is_empty() => (ov.team_id, ov.select_main, &ov.members),
            _ => (team.team_id, team.select_main, &team.members),
        };
        let members: Vec<(u32, u32)> = src_members
            .iter()
            .map(|m| {
                let cid = match m.gender_adaptive {
                    1 => proto::main_character_id(gender),
                    2 => proto::sibling_character_id(gender),
                    _ => m.character_id,
                };
                (m.tmp_char_id, cid)
            })
            .collect();
        if members.is_empty() {
            return None;
        }
        let slot = if select_main == 0 { 1 } else { select_main };
        Some((team_id, members, slot))
    }
}

impl TmpTeams {
    pub fn load(data_dir: &Path) -> Option<TmpTeams> {
        let data = std::fs::read(data_dir.join("tmp_teams.json")).ok()?;
        let file: File = serde_json::from_slice(&data).ok()?;
        let teams = file
            .teams
            .into_iter()
            .filter_map(|(k, v)| k.parse::<u64>().ok().map(|id| (id, v)))
            .collect();
        Some(TmpTeams { teams })
    }

    pub fn len(&self) -> usize {
        self.teams.len()
    }

    /// Owning P_TmpTeamTable row for a persistent task object id, if any.
    pub fn team(&self, src: u64) -> Option<&TmpTeam> {
        self.teams.get(&src)
    }

    /// True when `src` is a configured story source owned by `current_task_id`
    /// and its authored active step interval contains `current_step`.
    /// Returns `None` when the source is not configured (ownership rejected).
    pub fn source_active_at(
        &self,
        src: u64,
        current_task_id: u32,
        current_step: u64,
        steps: &[String],
    ) -> Option<bool> {
        self.teams
            .get(&src)
            .map(|t| t.is_active_at(current_task_id, current_step, steps))
    }

    /// Last task step of the persistent object that grants this story team.
    pub fn step_end(&self, src: u64) -> Option<u64> {
        self.teams.get(&src).map(|t| t.step_end)
    }

    /// First task step / owning task id of the persistent object (from
    /// data/tmp_teams.json; previously dropped by deserialization).
    pub fn step_start(&self, src: u64) -> Option<u64> {
        self.teams.get(&src).map(|t| t.step_start)
    }

    pub fn task_id(&self, src: u64) -> Option<u32> {
        self.teams.get(&src).map(|t| t.task_id)
    }

    pub fn map_id(&self, src: u64) -> Option<u64> {
        self.teams.get(&src).map(|t| t.map_id)
    }

    /// Resolve the story source to (team_id, members, using slot). Each member
    /// is (tmp_char_id, character_id). The temp character instance id is
    /// allocated per role and team by the caller, separate from the
    /// P_TmpCharacterTable id: the official server uses a unique instance id
    /// for every pushed temp character while the client still keys the
    /// template by tmp_character_id.
    pub fn resolve(&self, src: u64, gender: u64) -> Option<(u32, Vec<(u32, u32)>, u32)> {
        let team = self.teams.get(&src)?;
        let members: Vec<(u32, u32)> = team
            .members
            .iter()
            .map(|m| {
                let cid = match m.gender_adaptive {
                    1 => proto::main_character_id(gender),
                    2 => proto::sibling_character_id(gender),
                    _ => m.character_id,
                };
                (m.tmp_char_id, cid)
            })
            .collect();
        if members.is_empty() {
            return None;
        }
        let slot = if team.select_main == 0 { 1 } else { team.select_main };
        Some((team.team_id, members, slot))
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn load() -> Option<TmpTeams> {
        TmpTeams::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"))
    }

    #[test]
    fn prologue_team_resolves_selected_main_for_both_genders() {
        let Some(t) = load() else {
            eprintln!("skipping: data/tmp_teams.json not present");
            return;
        };
        // Male account selected Hugin (1002): team 13 slot 1 must be Hugin,
        // slot 2 the sibling Munin; both temp ids come from P_TmpCharacterTable.
        let (team_id, members, slot) = t.resolve(100010135, 1).expect("team 13");
        assert_eq!(team_id, 13);
        assert_eq!(slot, 1);
        assert_eq!(members, vec![(1011001, 1002), (1011002, 1001)]);

        // Female account selected Munin (1001): same team swaps the
        // gender-adaptive roles, slot 1 is Munin and slot 2 Hugin.
        let (team_id, members, slot) = t.resolve(100010135, 2).expect("team 13");
        assert_eq!(team_id, 13);
        assert_eq!(slot, 1);
        assert_eq!(members, vec![(1011001, 1001), (1011002, 1002)]);

        // Opening team 12: partner only, still the opposite of the selection.
        let (team_id, members, slot) = t.resolve(100010146, 1).expect("team 12");
        assert_eq!(team_id, 12);
        assert_eq!(slot, 1);
        assert_eq!(members, vec![(1009001, 1001)]);
        let (_, members, _) = t.resolve(100010146, 2).expect("team 12 female");
        assert_eq!(members, vec![(1009001, 1002)]);
    }

    #[test]
    fn mind_palace_map_team_resolves_official_tmp_team_6() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let Some(t) = MapTmpTeams::load(&dir) else {
            eprintln!("skipping: data/map_teams.json not present");
            return;
        };
        assert!(t.len() >= 39, "map team table rows: {}", t.len());
        let (team_id, members, slot) = t.resolve(212_001_001_001, 0, 1).expect("Mind Palace team 6");
        assert_eq!(team_id, 6);
        assert_eq!(slot, 1);
        assert_eq!(members, vec![(1006001, 1002)]);
        let (_, members2, _) = t.resolve(212_001_001_001, 0, 2).expect("Mind Palace team 6 female");
        assert_eq!(members2, vec![(1006001, 1001)]);
    }

    #[test]
    fn map_team_context_override_returns_authored_members() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let Some(t) = MapTmpTeams::load(&dir) else { return };
        // Map 213 row 7 default team 10 (one temp character); step 11004029
        // overrides to team 8 with three members (1008001/1008002/1008003).
        let (default_id, default_members, _) = t.resolve(213_001_001_001, 0, 1).expect("default map 213");
        assert_eq!(default_id, 10);
        assert_eq!(default_members, vec![(1004001, 1002)]);
        let (team_id, members, slot) = t.resolve(213_001_001_001, 11004029, 1).expect("step override");
        assert_eq!(team_id, 8);
        assert_eq!(slot, 1);
        assert_eq!(members, vec![(1008001, 1002), (1008002, 1004), (1008003, 1006)]);
        let (team48, members48, _) = t.resolve(213_001_001_001, 11004048, 1).expect("step 11004048");
        assert_eq!(team48, 10);
        assert_eq!(members48, vec![(1004001, 1002)]);
    }

    #[test]
    fn resolved_team_never_uses_template_id_as_instance_id() {
        let Some(t) = load() else { return };
        let (team_id, members, _) = t.resolve(100010135, 1).unwrap();
        for (idx, (tmp_id, cid)) in members.iter().enumerate() {
            let inst = proto::temp_character_inst_id(3_648_667_684, team_id, idx as u32);
            assert_ne!(inst, *tmp_id as u64);
            assert!(inst > 74_000_000_000_000_000);
            assert_ne!(inst, proto::owned_inst_id(*cid));
        }
    }

    #[test]
    fn story_source_interval_ownership_and_task_type() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let Some(t) = load() else { return };
        let Some(engine) = crate::tasks::TaskEngine::load(&dir) else { return };
        let td = engine.tables.task(10001).expect("task 10001");
        // Team 12: step_start 1000139, step_end 1000177.
        assert_eq!(t.source_active_at(100010146, 10001, 1000139, &td.steps), Some(true));
        assert_eq!(t.source_active_at(100010146, 10001, 1000177, &td.steps), Some(true));
        // Team 13 spans [1000177, 1000188]; team 12 is stale after 1000177.
        assert_eq!(t.source_active_at(100010146, 10001, 1000188, &td.steps), Some(false));
        assert_eq!(t.source_active_at(100010135, 10001, 1000188, &td.steps), Some(true));
        // Wrong owning task or unconfigured source is not owned.
        assert_eq!(t.source_active_at(100010146, 11002, 1000177, &td.steps), Some(false));
        assert_eq!(t.source_active_at(999999, 10001, 1000177, &td.steps), None);
    }
}
