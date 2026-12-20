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
    pub step_end: u64,
    pub members: Vec<TmpMember>,
}

#[derive(Deserialize, Debug)]
struct File {
    teams: HashMap<String, TmpTeam>,
}

pub struct TmpTeams {
    teams: HashMap<u64, TmpTeam>,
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

    /// Last task step of the persistent object that grants this story team.
    pub fn step_end(&self, src: u64) -> Option<u64> {
        self.teams.get(&src).map(|t| t.step_end)
    }

    /// Resolve the story source to (members, using slot). Each member is
    /// (inst_id, character_id); the inst id is the P_TmpCharacterTable id,
    /// which is also the tmp_character_id the client keys temp characters by.
    pub fn resolve(&self, src: u64, gender: u64) -> Option<(Vec<(u64, u32)>, u32)> {
        let team = self.teams.get(&src)?;
        let members: Vec<(u64, u32)> = team
            .members
            .iter()
            .map(|m| {
                let cid = match m.gender_adaptive {
                    1 => proto::main_character_id(gender),
                    2 => proto::sibling_character_id(gender),
                    _ => m.character_id,
                };
                (m.tmp_char_id as u64, cid)
            })
            .collect();
        if members.is_empty() {
            return None;
        }
        let slot = if team.select_main == 0 { 1 } else { team.select_main };
        Some((members, slot))
    }
}
