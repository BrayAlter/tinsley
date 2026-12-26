# Tutorial gacha / Lorin recruitment conformance requirement

Status: **separate gameplay conformance requirement**, not satisfied by the provisional step-entry scripted unlock.

## Official captured behavior (capture `mitm-1797997335-1`)

- `811838`: task 11002 action `1100205900` advances to step `11002061` (guide `11201` action `1100206100`, type3 ownership wait `1100206101` for item `11041004` = character 1004 unlock).
- `811939`-`816059`: client sends rookie-guide completion `22402` for guide `11201`; server replies `22403` only. No character newcomer notification.
- `814797`: client opens gacha pool info `10722` -> `10723` (`is_first_gacha:true`).
- `817393`: client sends `10720 CS_Do_Gacha_Req {pool_id:1001, action_id:1797998151000}`.
- `817598`: server emits gacha result `10721`, item bag/money changes, `10107 SC_NTF_CHARACTER_NEWCOMER {character_id:1004}`, head icon unlock `23916`, precious award `10206`, award `10217` (including `11041004`), outside attributes `20802`, and unlock-condition updates; then task step `1100206101` progresses and reply `10304` is sent.

## Required system split

1. **Tutorial recruitment (deterministic)** — the first-pull / tutorial pool `1001` path shown above. Need official protocol/semantics for pool state, first-gacha flags, guaranteed SR/SSR outcome, action_id handling, cost deduction, duplicate conversion, and notification ordering. Not implemented yet.
2. **Ordinary randomized gacha** — banners with probabilities/pity/duplicate tables. `data/gacha_rules.json` is explicitly `scope: local-default-not-official`; do not treat its weights as official evidence.
3. **Provisional compatibility behavior in server** — `grant_step_scripted_characters` grants the authored character-unlock item on entering the step containing the type3 ownership wait. Retained only to keep task 11002 playable; explicitly not official-conformant and must not be expanded to other quests without evidence.

## Non-goals

- Do not hardcode a Lorin-only grant for task 11002.
- Do not seed character 1004.
- Do not fabricate gacha probabilities or reward rules.
- Keep type3 as an ownership condition in protocol semantics.
