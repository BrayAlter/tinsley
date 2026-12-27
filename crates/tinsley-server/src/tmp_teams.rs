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

    /// Resolve the authored P_MapTeamTable field-4 override key that applies
    /// when the player enters this map while the active main task is at
    /// `current_step` of `steps` (the task's authored step order).
    ///
    /// Override keys are step ids (or action ids, mapped to their owning step).
    /// Step ids are not monotonic, so positions in `steps` are compared rather
    /// than numeric values. The greatest override position <= the current step
    /// wins; when no override applies the default map context 0 is returned.
    pub fn effective_context(
        &self,
        map_id: u64,
        current_task_id: u32,
        current_step: u64,
        steps: &[String],
        tables: Option<&crate::tasks::Tables>,
    ) -> u64 {
        let Some(team) = self.maps.get(&map_id) else {
            return 0;
        };
        if team.overrides.is_empty() || current_task_id == 0 || steps.is_empty() {
            return 0;
        }
        let cur_step = current_step.to_string();
        let Some(cur_pos) = steps.iter().position(|s| s.trim() == cur_step) else {
            return 0;
        };
        let step_pos = |key: u64| -> Option<usize> {
            let key_s = key.to_string();
            if let Some(pos) = steps.iter().position(|s| s.trim() == key_s) {
                return Some(pos);
            }
            // Override key may be an action id: map it to its owning step's
            // position within the active task's authored step list.
            let action = tables?.action(key)?;
            steps
                .iter()
                .position(|s| s.trim() == action.step_id.trim())
        };
        let mut best: Option<(usize, u64)> = None;
        for key in team.overrides.keys() {
            let Ok(id) = key.trim().parse::<u64>() else {
                continue;
            };
            let Some(pos) = step_pos(id) else {
                continue;
            };
            if pos > cur_pos {
                continue;
            }
            if best.map(|(bp, bid)| (pos, id) > (bp, bid)).unwrap_or(true) {
                best = Some((pos, id));
            }
        }
        best.map(|(_, id)| id).unwrap_or(0)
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

    fn custom_map(key: &str, team_id: u32) -> MapTmpTeams {
        let mut overrides = HashMap::new();
        overrides.insert(
            key.to_string(),
            TmpTeamOverride {
                team_id,
                select_main: 1,
                members: vec![TmpMember {
                    tmp_char_id: team_id + 1000,
                    character_id: 1001,
                    gender_adaptive: 0,
                }],
            },
        );
        let team = TmpTeam {
            team_id: 1,
            select_main: 1,
            step_start: 0,
            step_end: 0,
            task_id: 0,
            map_id: 999_001_001_001,
            map_team_id: 0,
            overrides,
            members: vec![TmpMember {
                tmp_char_id: 9001,
                character_id: 1001,
                gender_adaptive: 0,
            }],
        };
        MapTmpTeams {
            maps: HashMap::from([(999_001_001_001u64, team)]),
        }
    }

    #[test]
    fn effective_context_resolves_map_entry_override_from_task_step() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let Some(t) = MapTmpTeams::load(&dir) else { return };
        let Some(engine) = crate::tasks::TaskEngine::load(&dir) else { return };
        let steps = engine.tables.task(11004).expect("task 11004").steps.clone();
        let ctx = |step: u64| {
            t.effective_context(
                213_001_001_001,
                11004,
                step,
                &steps,
                Some(&engine.tables),
            )
        };
        // Before the first authored override the map default team applies.
        assert_eq!(ctx(11004001), 0);
        assert_eq!(ctx(11004028), 0);
        // At and after step 11004029 (resume step 11004041 included) team 8.
        assert_eq!(ctx(11004029), 11004029);
        assert_eq!(ctx(11004041), 11004029);
        assert_eq!(ctx(11004047), 11004029);
        // From step 11004048 onward the later authored override wins.
        assert_eq!(ctx(11004048), 11004048);
        assert_eq!(ctx(11004073), 11004048);
        // Unknown/current step not in the task has no effective override.
        assert_eq!(ctx(99999999), 0);
        // Maps without authored overrides always use default context 0.
        assert_eq!(
            t.effective_context(212_001_001_001, 11004, 11004041, &steps, Some(&engine.tables)),
            0
        );
        // Missing task/step list falls back to default context 0.
        assert_eq!(t.effective_context(213_001_001_001, 0, 11004041, &steps, Some(&engine.tables)), 0);
        assert_eq!(t.effective_context(213_001_001_001, 11004, 11004041, &[], Some(&engine.tables)), 0);
    }

    #[test]
    fn effective_context_maps_action_override_keys_to_step_position() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
        let Some(engine) = crate::tasks::TaskEngine::load(&dir) else { return };
        let steps = engine.tables.task(11004).expect("task 11004").steps.clone();
        // 1100402900 is an authored action of step 11004029.
        let t = custom_map("1100402900", 8);
        assert_eq!(
            t.effective_context(999_001_001_001, 11004, 11004028, &steps, Some(&engine.tables)),
            0
        );
        assert_eq!(
            t.effective_context(999_001_001_001, 11004, 11004029, &steps, Some(&engine.tables)),
            1100402900
        );
        assert_eq!(
            t.effective_context(999_001_001_001, 11004, 11004041, &steps, Some(&engine.tables)),
            1100402900
        );
    }

    #[test]
    fn effective_context_uses_authored_positions_not_numeric_step_ids() {
        let Some(engine) = crate::tasks::TaskEngine::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data"),
        ) else {
            return;
        };
        // Authored order puts step 100 after step 300 so 100 is numerically
        // smaller but positionally later; the positional winner must be 100.
        let steps: Vec<String> = vec!["300", "150", "100", "200"]
            .into_iter()
            .map(String::from)
            .collect();
        let mut t = custom_map("300", 8);
        let ov = TmpTeamOverride {
            team_id: 9,
            select_main: 1,
            members: vec![TmpMember {
                tmp_char_id: 9002,
                character_id: 1001,
                gender_adaptive: 0,
            }],
        };
        t.maps
            .get_mut(&999_001_001_001)
            .unwrap()
            .overrides
            .insert("100".to_string(), ov);
        let ctx = |step: u64| {
            t.effective_context(
                999_001_001_001,
                11004,
                step,
                &steps,
                Some(&engine.tables),
            )
        };
        assert_eq!(ctx(300), 300);
        assert_eq!(ctx(150), 300);
        // Step 100 is at position 2 (> 300's position 0), so it wins despite
        // 100 < 300 numerically.
        assert_eq!(ctx(100), 100);
        assert_eq!(ctx(200), 100);
    }
}
