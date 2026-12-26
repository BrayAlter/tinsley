"""Extract map-entry temporary teams into data/map_teams.json.

Official chain (client BaseTable data):
  P_MapDataTable row (ID = map_id) -> field 19 = MapTeamId
      -> P_MapTeamTable row (ID = MapTeamId) -> field 2 = InitTmpTeam
      -> P_TmpTeamTable row (ID = InitTmpTeam)
             -> field 2 = TmpCharacters (P_TmpCharacterTable IDs)
             -> field 6 = SelectMainCharacter (slot)
      -> P_TmpCharacterTable row
             -> field 2 CharacterID, field 3 GenderAdaptiveType
"""

import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
sys.path.insert(0, os.path.join(ROOT, "recon"))
import extract_unlock as eu  # noqa: E402

OUT = os.path.join(ROOT, "data", "map_teams.json")


def one(row, f, default=None):
    return eu.one(row, f) if eu.one(row, f) is not None else default


def load_rows(name):
    import glob
    for p in [os.path.join(ROOT, "recon", "tables", name + ".data"),
              *sorted(glob.glob(os.path.join(ROOT, "recon", "tables*", name + ".data")))]:
        if not os.path.exists(p):
            continue
        d = open(p, "rb").read()
        top = eu.parse(d)
        arr = [v for f, wt, v in top if f == 2 and wt == 2][-1]
        rows = []
        for f, wt, it in eu.parse(arr):
            if wt != 2:
                continue
            row = {}
            for ff, ww, vv in eu.parse(it):
                row.setdefault(ff, []).append(vv)
            rows.append(row)
        return rows
    raise FileNotFoundError(name)


def main():
    maps = {eu.one(r, 1): eu.one(r, 19, 0) for r in load_rows("p_mapdatatable")}
    map_rows = {eu.one(r, 1): r for r in load_rows("p_mapteamtable")}
    map_teams = {mid: eu.one(r, 2, 0) for mid, r in map_rows.items()}
    tmp_teams = {eu.one(r, 1): r for r in load_rows("p_tmpteamtable")}
    tmp_chars = {eu.one(r, 1): r for r in load_rows("p_tmpcharactertable")}

    def members_for(team_id):
        team = tmp_teams.get(team_id)
        if not team:
            return None
        out = []
        for tc_id in team.get(2, []):
            tc = tmp_chars.get(tc_id)
            if not tc:
                continue
            out.append({
                "tmp_char_id": tc_id,
                "character_id": eu.one(tc, 2, 0),
                "gender_adaptive": eu.one(tc, 3, 0),
            })
        if not out:
            return None
        return {
            "team_id": team_id,
            "select_main": eu.one(team, 6, 0) or 1,
            "members": out,
        }

    def parse_overrides(row):
        # P_MapTeamTable field 4 carries context overrides "step_or_action_id=tmp_team_id".
        out = {}
        for raw in row.get(4, []):
            text = raw.decode("utf-8", "ignore") if isinstance(raw, (bytes, bytearray)) else str(raw)
            for part in text.split(";") if ";" in text else [text]:
                if "=" not in part:
                    continue
                key, val = part.split("=", 1)
                key = key.strip()
                try:
                    tid = int(val.strip())
                except ValueError:
                    continue
                info = members_for(tid)
                if key and info:
                    out[key] = info
        return out

    out = {}
    for map_id, map_team_id in maps.items():
        if not map_id or not map_team_id:
            continue
        tmp_team_id = map_teams.get(map_team_id, 0)
        if not tmp_team_id:
            continue
        team = tmp_teams.get(tmp_team_id)
        if not team:
            continue
        base = members_for(tmp_team_id)
        if not base:
            continue
        entry = {
            "map_team_id": map_team_id,
            "team_id": base["team_id"],
            "select_main": base["select_main"],
            "members": base["members"],
        }
        overrides = parse_overrides(map_rows.get(map_team_id, {}))
        if overrides:
            entry["overrides"] = overrides
        out[str(map_id)] = entry

    with open(OUT, "w", encoding="utf-8") as f:
        json.dump({"maps": out}, f, indent=1, sort_keys=True)
    print("wrote", OUT, "maps:", len(out))
    print("212001001001", out.get("212001001001"))


if __name__ == "__main__":
    main()
