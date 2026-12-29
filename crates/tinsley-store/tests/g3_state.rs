//! Phase III G3 gameplay persistence tests against the real PostgreSQL instance.
//!
//! Skipped with a clear message when the documented TINSLEY_TEST_* URLs are unset.

#![recursion_limit = "512"]

mod common;

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use common::*;
use serde_json::{json, Value};
use sqlx::Row;
use tinsley_store::*;
use uuid::Uuid;

const INST_1001: i64 = 7_362_406_472_674_001_001;
const INST_1002: i64 = 7_362_406_472_674_001_002;
const MOTIVE_1: i64 = 8_000_000_000_000_000_001;
const EQUIP_1: i64 = 9_000_000_000_000_000_001;

async fn new_server_instance(env: &TestEnv) -> Uuid {
    env.server
        .register_server_instance("server", Some(4242), None, json!({"gate": 7000}))
        .await
        .expect("register server instance")
}

async fn register_and_login(
    env: &TestEnv,
    policy: SecondLoginPolicy,
    lease_secs: i64,
) -> (AccountId, String, SessionLease) {
    let uname = unique_name("g3");
    let resp = register_operator(env, &uname)
        .await
        .expect("register operator account");
    let instance = new_server_instance(env).await;
    let lease = env
        .server
        .login_with_password(&uname, TEST_PASSWORD, instance, 1, policy, lease_secs)
        .await
        .expect("login")
        .lease;
    (resp.account_id, uname, lease)
}

fn sample_envelope(tag: &str) -> Value {
    json!({
        "schema_version": 1,
        "progress": {
            "role_id": 1234567890,
            "gender": 1,
            "role_name": format!("Role{tag}"),
            "second_role_name": "AltName",
            "named": true,
            "map_id": 1001,
            "task": {
                "task_id": 10001,
                "task_type": 1,
                "step_idx": 2,
                "progress": [[11, 3]],
                "finished": [[22, 1]]
            },
            "items": [[1001, 2], [2002, 5]]
        },
        "progression": {
            "wallet": {"1": 500, "2": 77},
            "chars": {
                INST_1001.to_string(): {
                    "level": 5,
                    "exp": 120,
                    "break_level": 1,
                    "claimed_break_lvs": [1],
                    "motive_uniq_id": MOTIVE_1,
                    "skin_id": 7
                }
            },
            "motives": {
                MOTIVE_1.to_string(): {
                    "uniq_id": MOTIVE_1,
                    "motive_id": 501,
                    "level": 3,
                    "exp": 10,
                    "refine": 2,
                    "break_level": 1,
                    "lock_state": true,
                    "claim_time": 123,
                    "skin_id": 0,
                    "owner": INST_1001
                }
            },
            "equipment": {
                EQUIP_1.to_string(): {
                    "uid": EQUIP_1,
                    "tid": 601,
                    "owner_uid": INST_1001,
                    "is_lock": true,
                    "refine": [1, 2, 0],
                    "enchant_slots": [[1, 9001]],
                    "enchant_candidate": 0,
                    "total_enchant": 5
                }
            },
            "next_motive_id": 8_000_000_000_000_000_011_i64,
            "next_equip_id": 9_000_000_000_000_000_011_i64,
            "side_tasks": {
                "90001": {
                    "task_id": 90001,
                    "task_type": 2,
                    "step_idx": 1,
                    "progress": [[11, 2]],
                    "finished": [[33, 1]],
                    "subquest": true
                }
            },
            "accepted_tasks": [10001, 90001],
            "completed_tasks": [10001],
            "task_finish_claimed": [10001],
            "task_rewards_claimed": ["10001:10", "90001:11"],
            "team_level": 4,
            "team_exp": 250,
            "pending_team_exp": 12,
            "claimed_levels": [1, 2],
            "world_level": 2,
            "world_level_max": 3,
            "profile": {"head_icon_id": 1, "title_id": 2, "display_chars": [1001]},
            "activity": {"signed_in": {}, "daily": {"day_key": "2026-12-28"}},
            "gacha": {"1001": {"total_draws": 3}},
            "store": {"period_key": "2026-12-28"},
            "shop_counts": {"1001": {"period": "daily", "count": 2}},
            "shop_purchases": {"1001": 1},
            "house": {"level": 2},
            "affinity": {"levels": {"1001": 3}},
            "constellation": {"activated": {"1": [1, 2]}},
            "world_skill": {"node_levels": {"1": 2}},
            "talents": {"1001": {"1": 2}},
            "observe_collection": {"1001": 1},
            "urban_memory_exp": 10,
            "urban_memory_level": 1,
            "expose_counts": {"1": 2},
            "wind_roads": [1, 2],
            "coffee": {"best": {"1": 100}, "active_stage": 1},
            "intel": {"level": 1},
            "case": {"stages": {"1": 2}},
            "world_time": 500,
            "world_weather": 1,
            "world_time_locked": false,
            "world_time_anchor_ms": 12345,
            "stamina": 200,
            "stamina_fulltime_ms": 99999,
            "buffs": [{"id": 1, "attach_time": 10, "left_time": 20, "left_battle": 1}],
            "temp_team": {"active": null},
            "red_points": {"read": [1, 2]},
            "letters_read": [1],
            "letters_replied": [[1, 2]],
            "letters_rewarded": [1],
            "blind_draws": [[1, 2]],
            "exchanges_done": [3],
            "client_accept_conds": [5],
            "unlock_notified": [6],
            "tracked_tasks": [[1, 2, 3]],
            "dungeon": {"dungeons_id": 1},
            "guide_reads": [1],
            "recovered_creation_reward": true,
            "tutorial_gacha_reconciled": false,
            "migrated": 2,
            "gm_seq": 4,
            "patrol_kills": [{"monster_id": 1, "killed_at_ms": 99}],
            "future_unknown_field": {"keep": true}
        },
        "achievements": {
            "progress": {"10": 3, "20": 0},
            "completed": [10, 20],
            "claimed": [10],
            "claimed_groups": [30],
            "finish_time": {"10": 1_700_000_000_000_i64}
        },
        "mail_state": {
            "claimed": [900000001],
            "deleted": [12],
            "delivered": [11, 900000001],
            "read": [11]
        },
        "roster": [1001, 1002],
        "team": {
            "slot": 1,
            "members": [
                [INST_1001, 1001, [[1, 5001, 1]]],
                [INST_1002, 1002]
            ]
        },
        "chars": {
            INST_1001.to_string(): [5, 120],
            INST_1002.to_string(): [2, 30]
        },
        "wallet": 500,
        "documents": {
            "unlock_read": [1, 2],
            "collect": {"1001": 1},
            "interact": {"npc1": 2},
            "npc_interact": {"npc2": 3},
            "guide": {"step": 4},
            "world": {"zone": 1},
            "events": 7,
            "newbie": {"step": 2},
            "acttask": {"task": 1},
            "affinity_quest": {"q": 1},
            "story_letters": {"read": [1]}
        }
    })
}

fn fresh_defaults() -> Value {
    json!({
        "schema_version": 1,
        "progress": null,
        "progression": null,
        "achievements": {
            "progress": {},
            "completed": [],
            "claimed": [],
            "claimed_groups": [],
            "finish_time": {}
        },
        "mail_state": {"claimed": [], "deleted": [], "delivered": [], "read": []},
        "roster": [],
        "team": {"slot": 1, "members": []},
        "chars": {},
        "wallet": 0,
        "documents": {
            "unlock_read": [],
            "collect": {},
            "interact": {},
            "npc_interact": {},
            "guide": {},
            "world": {},
            "events": 0,
            "newbie": {},
            "acttask": {},
            "affinity_quest": {},
            "story_letters": {}
        }
    })
}

async fn state_rev(env: &TestEnv, account_id: AccountId) -> i64 {
    sqlx::query_scalar("SELECT state_rev FROM game.accounts WHERE account_id = $1")
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .expect("read state_rev")
}

#[tokio::test]
async fn migration_0004_0005_applied_repeat_noop_schema_current() {
    with_env(|env| async move {
        let expected = expected_schema_version();
        assert!(expected >= 5);
        let first = run_migrations(&env.migrator_url).await.expect("migrate 1");
        assert_eq!(first.from_version, expected);
        assert_eq!(first.to_version, expected);
        assert!(first.already_current);
        assert!(first.applied_versions.is_empty());
        let second = run_migrations(&env.migrator_url).await.expect("migrate 2");
        assert!(second.already_current);
        assert!(second.applied_versions.is_empty());
        assert_eq!(second.from_version, expected);
        assert_eq!(second.to_version, expected);

        let versions: Vec<i64> = sqlx::query_scalar(
            "SELECT version FROM public._sqlx_migrations WHERE success ORDER BY version",
        )
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        let expected_versions: Vec<i64> = (1..=expected).collect();
        assert_eq!(versions, expected_versions);

        for store in [&env.server, &env.blueprint] {
            assert_eq!(store.schema_version().await.unwrap(), expected);
            let h = store.health().await.expect("health");
            assert!(h.ok);
            assert!(h.schema_ok);
            assert_eq!(h.schema_version, expected);
            assert_eq!(h.expected_schema_version, expected);
        }

        for table in [
            "game.wallet_legacy",
            "game.character_levels",
            "game.team_state",
            "game.team_members",
            "game.quest_states",
            "game.quest_accepted",
            "game.quest_completions",
            "game.achievement_state",
            "game.account_operations",
        ] {
            let reg: Option<String> = sqlx::query_scalar("SELECT to_regclass($1)::text")
                .bind(table)
                .fetch_one(env.migrator.pool())
                .await
                .unwrap();
            assert_eq!(reg.as_deref(), Some(table), "missing G3 table {table}");
        }
        // updated_at triggers exist on key new tables
        let trigger_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid \
             JOIN pg_namespace n ON n.oid = c.relnamespace \
             WHERE n.nspname = 'game' AND NOT t.tgisinternal \
               AND c.relname IN ('wallet_legacy','character_levels','team_state','team_members', \
                                 'quest_states','quest_completions','achievement_state')",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert!(trigger_count >= 7, "expected updated_at triggers, got {trigger_count}");
    })
    .await;
}

#[tokio::test]
async fn role_enforcement_on_g3_tables() {
    with_env(|env| async move {
        let (account_id, _, _) = register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;

        let g3_writes = [
            "INSERT INTO game.wallet_legacy (account_id, amount) VALUES ($1, 1)",
            "UPDATE game.wallet_legacy SET amount = 9",
            "DELETE FROM game.wallet_legacy",
            "INSERT INTO game.character_levels (account_id, inst_id, level, exp) VALUES ($1, 1, 1, 0)",
            "UPDATE game.character_levels SET level = 2",
            "DELETE FROM game.character_levels",
            "INSERT INTO game.team_state (account_id, slot) VALUES ($1, 1)",
            "UPDATE game.team_state SET slot = 2",
            "DELETE FROM game.team_state",
            "INSERT INTO game.team_members (account_id, position, inst_id, char_id) VALUES ($1, 0, 1, 1)",
            "UPDATE game.team_members SET char_id = 2",
            "DELETE FROM game.team_members",
            "INSERT INTO game.quest_states (account_id, scope, task_key, task_id) VALUES ($1, 'main', 'main', 1)",
            "UPDATE game.quest_states SET step_idx = 1",
            "DELETE FROM game.quest_states",
            "INSERT INTO game.quest_accepted (account_id, task_id, position) VALUES ($1, 1, 0)",
            "UPDATE game.quest_accepted SET position = 2",
            "DELETE FROM game.quest_accepted",
            "INSERT INTO game.quest_completions (account_id, task_id, completed) VALUES ($1, 1, true)",
            "UPDATE game.quest_completions SET completed = false",
            "DELETE FROM game.quest_completions",
            "INSERT INTO game.achievement_state (account_id, achievement_id, progress) VALUES ($1, 1, 0)",
            "UPDATE game.achievement_state SET progress = 1",
            "DELETE FROM game.achievement_state",
            "INSERT INTO game.account_operations (operation_id, account_id, operation_kind, request_hash, result_revision) \
             VALUES (gen_random_uuid(), $1, 'test', 'hash', 0)",
            "UPDATE game.account_operations SET result_revision = 1",
            "DELETE FROM game.account_operations",
        ];
        for stmt in g3_writes {
            let res = if stmt.contains("$1") {
                sqlx::query(stmt).bind(account_id).execute(env.blueprint.pool()).await
            } else {
                sqlx::query(stmt).execute(env.blueprint.pool()).await
            };
            assert!(res.is_err(), "blueprint must be denied: {stmt}");
        }
        assert!(sqlx::query("CREATE TABLE game.bp_g3_ddl (id int)")
            .execute(env.blueprint.pool())
            .await
            .is_err());
        assert!(sqlx::query("ALTER TABLE game.wallet_legacy ADD COLUMN evil text")
            .execute(env.blueprint.pool())
            .await
            .is_err());

        // Server has DML but no DDL.
        sqlx::query("INSERT INTO game.wallet_legacy (account_id, amount) VALUES ($1, 0)")
            .bind(account_id)
            .execute(env.server.pool())
            .await
            .expect("server inserts wallet_legacy");
        let amount: i64 = sqlx::query_scalar(
            "UPDATE game.wallet_legacy SET amount = 3 WHERE account_id = $1 RETURNING amount",
        )
        .bind(account_id)
        .fetch_one(env.server.pool())
        .await
        .expect("server updates wallet_legacy");
        assert_eq!(amount, 3);
        sqlx::query("DELETE FROM game.wallet_legacy WHERE account_id = $1")
            .bind(account_id)
            .execute(env.server.pool())
            .await
            .expect("server deletes wallet_legacy");
        for ddl in [
            "CREATE TABLE game.srv_g3_ddl (id int)",
            "ALTER TABLE game.wallet_legacy ADD COLUMN evil text",
            "DROP TABLE game.quest_states",
            "TRUNCATE game.achievement_state",
        ] {
            assert!(
                sqlx::query(ddl).execute(env.server.pool()).await.is_err(),
                "server must be denied DDL: {ddl}"
            );
        }
        // Server may read admin mail tables for the DB mailbox helper.
        sqlx::query("SELECT count(*) FROM admin.mail_messages")
            .fetch_one(env.server.pool())
            .await
            .expect("server reads admin.mail_messages");
        sqlx::query("SELECT count(*) FROM admin.mail_recipients")
            .fetch_one(env.server.pool())
            .await
            .expect("server reads admin.mail_recipients");

        // PUBLIC gets nothing on new tables; backup can read them.
        for table in [
            "game.wallet_legacy",
            "game.character_levels",
            "game.team_state",
            "game.team_members",
            "game.quest_states",
            "game.quest_accepted",
            "game.quest_completions",
            "game.achievement_state",
            "game.account_operations",
        ] {
            let public_any: bool = sqlx::query_scalar(&format!(
                "SELECT has_table_privilege('public', '{table}', 'SELECT') \
                     OR has_table_privilege('public', '{table}', 'INSERT') \
                     OR has_table_privilege('public', '{table}', 'UPDATE') \
                     OR has_table_privilege('public', '{table}', 'DELETE')"
            ))
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
            assert!(!public_any, "PUBLIC must have no privileges on {table}");
            let backup_read: bool = sqlx::query_scalar(&format!(
                "SELECT has_table_privilege('tinsley_backup', '{table}', 'SELECT')"
            ))
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
            assert!(backup_read, "backup must read {table}");
            let backup_write: bool = sqlx::query_scalar(&format!(
                "SELECT has_table_privilege('tinsley_backup', '{table}', 'INSERT')"
            ))
            .fetch_one(env.migrator.pool())
            .await
            .unwrap();
            assert!(!backup_write, "backup must not write {table}");
        }
    })
    .await;
}

#[tokio::test]
async fn fresh_account_loads_explicit_defaults_and_null_legacy_rows() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, _, _) = register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let loaded = env
            .server
            .load_account_state(account_id)
            .await
            .expect("load fresh");
        assert_eq!(loaded, fresh_defaults());

        // Unknown account is NotFound, not fabricated defaults.
        let err = env
            .server
            .load_account_state(AccountId::new_v7())
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::NotFound), "{err:?}");
    })
    .await;
}

#[tokio::test]
async fn commit_round_trip_all_g3_domains_and_document_split() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, _, mut lease) = register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let envelope = sample_envelope("Full");

        let result = env
            .server
            .commit_account_state(&lease, &envelope, &G3WriteOptions::default())
            .await
            .expect("initial commit");
        assert_eq!(result.revision, Revision(1));
        assert_eq!(result.operation_id, None);
        assert!(!result.idempotent_replay);
        assert_eq!(state_rev(&env, account_id).await, 1);

        // Relational core populated.
        let bag: Vec<(i64, i32)> = sqlx::query_as(
            "SELECT item_id, count FROM game.bag_items WHERE account_id = $1 ORDER BY position",
        )
        .bind(account_id)
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(bag, vec![(1001, 2), (2002, 5)]);
        let wallets: Vec<(i32, i64)> = sqlx::query_as(
            "SELECT money_type, amount FROM game.wallets WHERE account_id = $1 ORDER BY money_type",
        )
        .bind(account_id)
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(wallets, vec![(1, 500), (2, 77)]);
        let legacy_wallet: i64 =
            sqlx::query_scalar("SELECT amount FROM game.wallet_legacy WHERE account_id = $1")
                .bind(account_id)
                .fetch_one(env.migrator.pool())
                .await
                .unwrap();
        assert_eq!(legacy_wallet, 500);
        let chars: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.characters WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(chars, 1);
        let legacy_levels: Vec<(i64, i32, i64)> = sqlx::query_as(
            "SELECT inst_id, level, exp FROM game.character_levels WHERE account_id = $1 ORDER BY inst_id",
        )
        .bind(account_id)
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(legacy_levels, vec![(INST_1001, 5, 120), (INST_1002, 2, 30)]);
        let unique_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.unique_items WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(unique_count, 2);
        let roster: Vec<i64> = sqlx::query_scalar(
            "SELECT char_id FROM game.account_roster WHERE account_id = $1 ORDER BY position",
        )
        .bind(account_id)
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(roster, vec![1001, 1002]);
        let team_state: (i32, i32, i64, i64) = sqlx::query_as(
            "SELECT slot, team_level, team_exp, pending_team_exp FROM game.team_state WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(team_state, (1, 4, 250, 12));
        let team_members: Vec<(i32, i64, i64, bool)> = sqlx::query_as(
            "SELECT position, inst_id, char_id, has_gems FROM game.team_members \
             WHERE account_id = $1 ORDER BY position",
        )
        .bind(account_id)
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(team_members, vec![(0, INST_1001, 1001, true), (1, INST_1002, 1002, false)]);
        let quest_states: Vec<(String, String, i64)> = sqlx::query_as(
            "SELECT scope, task_key, task_id FROM game.quest_states WHERE account_id = $1 ORDER BY scope, task_key",
        )
        .bind(account_id)
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(
            quest_states,
            vec![
                ("main".into(), "main".into(), 10001),
                ("side".into(), "90001".into(), 90001)
            ]
        );
        let accepted: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.quest_accepted WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(accepted, 2);
        let completions: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.quest_completions WHERE account_id = $1 AND completed AND finish_claimed",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(completions, 1);
        let claims: Vec<(String, i32)> = sqlx::query_as(
            "SELECT claim_key, position FROM game.account_claims \
             WHERE account_id = $1 AND claim_domain = 'quest_reward' ORDER BY position",
        )
        .bind(account_id)
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(
            claims,
            vec![("10001:10".to_string(), 0), ("90001:11".to_string(), 1)]
        );
        let ach: (i64, bool, bool) = sqlx::query_as(
            "SELECT progress, completed, claimed FROM game.achievement_state \
             WHERE account_id = $1 AND achievement_id = 10",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(ach, (3, true, true));
        let mail_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_mail WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(mail_count, 3);

        // Explicit named documents, no giant prog document.
        let domains: Vec<String> = sqlx::query_scalar(
            "SELECT domain FROM game.account_documents WHERE account_id = $1 ORDER BY domain",
        )
        .bind(account_id)
        .fetch_all(env.migrator.pool())
        .await
        .unwrap();
        for expected in [
            "progression.profile",
            "progression.activity",
            "progression.gacha",
            "progression.store",
            "progression.house",
            "progression.affinity",
            "progression.constellation",
            "progression.world_skill",
            "progression.talents",
            "progression.observe",
            "progression.coffee",
            "progression.intel",
            "progression.case",
            "progression.world_clock",
            "progression.vitality",
            "progression.buffs",
            "progression.team_temp",
            "progression.social",
            "progression.misc",
            "progression.overflow",
            "unlock_read",
            "collect",
            "interact",
            "npc_interact",
            "guide",
            "world",
            "events",
            "newbie",
            "acttask",
            "affinity_quest",
            "story_letters",
        ] {
            assert!(domains.iter().any(|d| d == expected), "missing document domain {expected}");
        }
        assert!(!domains.iter().any(|d| d == "prog" || d == "progression"));

        // Round trip exact.
        let loaded = env
            .server
            .load_account_state(account_id)
            .await
            .expect("load after commit");
        assert_eq!(loaded, envelope, "commit/load round trip must preserve the envelope");

        // Second commit bumps revision and doc_rev.
        lease.revision_seen = result.revision;
        let mut envelope2 = envelope.clone();
        envelope2["progression"]["profile"]["head_icon_id"] = json!(9);
        let r2 = env
            .server
            .commit_account_state(&lease, &envelope2, &G3WriteOptions::default())
            .await
            .expect("second commit");
        assert_eq!(r2.revision, Revision(2));
        let doc_rev: i64 = sqlx::query_scalar(
            "SELECT doc_rev FROM game.account_documents WHERE account_id = $1 AND domain = 'progression.profile'",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(doc_rev, 2, "every document write increments doc_rev");
        let loaded2 = env.server.load_account_state(account_id).await.unwrap();
        assert_eq!(loaded2, envelope2);
    })
    .await;
}

#[tokio::test]
async fn constraint_and_validation_rejections() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, _, lease) = register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let base = sample_envelope("Bad");

        let mut cases: Vec<(&str, Value)> = Vec::new();
        let mut v = base.clone();
        v["schema_version"] = json!(2);
        cases.push(("schema version 2", v));
        let mut v = base.clone();
        v["extra_key"] = json!(true);
        cases.push(("unknown top-level key", v));
        let mut v = base.clone();
        v["progress"]["items"] = json!([[1001, 0]]);
        cases.push(("zero bag count", v));
        let mut v = base.clone();
        v["progress"]["items"] = json!([[1001, -2]]);
        cases.push(("negative bag count", v));
        let mut v = base.clone();
        v["progress"]["items"] = json!([[1001, 2], [1001, 3]]);
        cases.push(("duplicate bag item", v));
        let mut v = base.clone();
        v["progression"]["wallet"] = json!({"1": -5});
        cases.push(("negative wallet amount", v));
        let mut v = base.clone();
        v["progression"]["chars"][INST_1001.to_string()]["level"] = json!(0);
        cases.push(("bad character level", v));
        let mut v = base.clone();
        v["progression"]["chars"][INST_1001.to_string()]["exp"] = json!(-1);
        cases.push(("negative character exp", v));
        let mut v = base.clone();
        v["roster"] = json!([1001, 1001]);
        cases.push(("duplicate roster", v));
        let mut v = base.clone();
        v["team"]["members"] = json!([[INST_1001, 1001], [INST_1001, 1002]]);
        cases.push(("duplicate team member", v));
        let mut v = base.clone();
        v["achievements"]["completed"] = json!([10, 10]);
        cases.push(("duplicate achievement id", v));
        let mut v = base.clone();
        v["documents"]["evil"] = json!({});
        cases.push(("unknown document key", v));
        let mut v = base.clone();
        v["progression"] = json!("not-an-object");
        cases.push(("invalid progression type", v));
        let mut v = base.clone();
        v["wallet"] = json!(-3);
        cases.push(("negative scalar wallet", v));
        let mut v = base.clone();
        v["chars"][INST_1001.to_string()] = json!([0, 0]);
        cases.push(("bad legacy char level", v));
        let mut v = base.clone();
        v["progress"]["role_id"] = json!("abc");
        cases.push(("invalid progress type", v));

        for (name, envlp) in &cases {
            let err = env
                .server
                .commit_account_state(&lease, envlp, &G3WriteOptions::default())
                .await
                .err()
                .unwrap_or_else(|| panic!("case {name} must be rejected"));
            assert!(
                matches!(err, StoreError::Conflict(_)),
                "case {name}: expected Conflict, got {err:?}"
            );
        }
        assert_eq!(state_rev(&env, account_id).await, 0, "rejected envelopes change nothing");
        assert_eq!(env.server.load_account_state(account_id).await.unwrap(), fresh_defaults());

        // Direct database constraints reject invalid rows even via migrator.
        let direct_bad = [
            "INSERT INTO game.bag_items (account_id, item_id, count) VALUES ($1, 50, 0)",
            "INSERT INTO game.wallets (account_id, money_type, amount) VALUES ($1, 1, -1)",
            "INSERT INTO game.wallet_legacy (account_id, amount) VALUES ($1, -1)",
            "INSERT INTO game.character_levels (account_id, inst_id, level, exp) VALUES ($1, 55, 0, 0)",
            "INSERT INTO game.achievement_state (account_id, achievement_id, progress) VALUES ($1, 9, -1)",
            "INSERT INTO game.team_state (account_id, slot) VALUES ($1, -1)",
        ];
        for stmt in direct_bad {
            assert!(
                sqlx::query(stmt).bind(account_id).execute(env.migrator.pool()).await.is_err(),
                "DB constraint must reject: {stmt}"
            );
        }
        // Duplicate roster char and team member inst are rejected by unique keys.
        sqlx::query("INSERT INTO game.account_roster (account_id, position, char_id) VALUES ($1, 0, 1001)")
            .bind(account_id)
            .execute(env.migrator.pool())
            .await
            .expect("first roster row");
        assert!(sqlx::query("INSERT INTO game.account_roster (account_id, position, char_id) VALUES ($1, 1, 1001)")
            .bind(account_id)
            .execute(env.migrator.pool())
            .await
            .is_err());
        sqlx::query("INSERT INTO game.team_members (account_id, position, inst_id, char_id) VALUES ($1, 0, 77, 1)")
            .bind(account_id)
            .execute(env.migrator.pool())
            .await
            .expect("first team member");
        assert!(sqlx::query("INSERT INTO game.team_members (account_id, position, inst_id, char_id) VALUES ($1, 1, 77, 2)")
            .bind(account_id)
            .execute(env.migrator.pool())
            .await
            .is_err());
        assert_eq!(state_rev(&env, account_id).await, 0);
    })
    .await;
}

#[tokio::test]
async fn injected_failure_rolls_back_all_g3_changes() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, _, mut lease) = register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let base = sample_envelope("Before");
        let first = env
            .server
            .commit_account_state(&lease, &base, &G3WriteOptions::default())
            .await
            .expect("initial commit");
        assert_eq!(first.revision, Revision(1));
        let before = env.server.load_account_state(account_id).await.unwrap();
        let doc_rev_before: i64 = sqlx::query_scalar(
            "SELECT doc_rev FROM game.account_documents WHERE account_id = $1 AND domain = 'progression.profile'",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        let mail_before: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_mail WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();

        sqlx::query(
            "CREATE OR REPLACE FUNCTION game.g3_test_inject_failure() RETURNS trigger \
             LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected g3 failure'; END $$",
        )
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query("DROP TRIGGER IF EXISTS g3_test_inject_failure ON game.achievement_state")
            .execute(env.migrator.pool())
            .await
            .unwrap();
        sqlx::query(
            "CREATE TRIGGER g3_test_inject_failure BEFORE INSERT ON game.achievement_state \
             FOR EACH ROW EXECUTE FUNCTION game.g3_test_inject_failure()",
        )
        .execute(env.migrator.pool())
        .await
        .unwrap();

        lease.revision_seen = first.revision;
        let mut changed = base.clone();
        changed["progress"]["role_name"] = json!("Mutated");
        changed["progress"]["items"] = json!([[3003, 9]]);
        changed["progression"]["wallet"] = json!({"1": 9999});
        changed["progression"]["profile"]["head_icon_id"] = json!(77);
        changed["mail_state"]["claimed"] = json!([77]);
        changed["documents"]["collect"] = json!({"mutated": true});
        let outcome = env
            .server
            .commit_account_state(
                &lease,
                &changed,
                &G3WriteOptions {
                    operation_kind: Some("test.fail".into()),
                    operation_key: Some("injected-key".into()),
                    request_hash: Some("a".repeat(64)),
                    expected_revision: None,
                },
            )
            .await;
        sqlx::query("DROP TRIGGER IF EXISTS g3_test_inject_failure ON game.achievement_state")
            .execute(env.migrator.pool())
            .await
            .unwrap();
        sqlx::query("DROP FUNCTION IF EXISTS game.g3_test_inject_failure()")
            .execute(env.migrator.pool())
            .await
            .unwrap();
        assert!(outcome.is_err(), "injected failure must fail the commit");

        assert_eq!(state_rev(&env, account_id).await, 1, "state_rev unchanged");
        let after = env.server.load_account_state(account_id).await.unwrap();
        assert_eq!(after, before, "no partial relational or document changes survive");
        let doc_rev_after: i64 = sqlx::query_scalar(
            "SELECT doc_rev FROM game.account_documents WHERE account_id = $1 AND domain = 'progression.profile'",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(doc_rev_after, doc_rev_before);
        let mail_after: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_mail WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(mail_after, mail_before);
        let op_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_operations WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(op_count, 0, "operation row rolls back with the transaction");
    })
    .await;
}

#[tokio::test]
async fn stale_superseded_expired_inactive_fencing_rejects_without_changes() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, uname, lease1) = register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let base = sample_envelope("Fence");
        let r1 = env
            .server
            .commit_account_state(&lease1, &base, &G3WriteOptions::default())
            .await
            .expect("commit 1");
        assert_eq!(r1.revision, Revision(1));
        let committed = env.server.load_account_state(account_id).await.unwrap();

        let mut mutated = base.clone();
        mutated["progress"]["role_name"] = json!("ShouldNotCommit");

        // Stale lease revision_seen (still 0).
        let err = env
            .server
            .commit_account_state(&lease1, &mutated, &G3WriteOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::StaleRevision { .. }), "{err:?}");

        // expected_revision mismatch.
        let mut lease_current = lease1.clone();
        lease_current.revision_seen = r1.revision;
        let err = env
            .server
            .commit_account_state(
                &lease_current,
                &mutated,
                &G3WriteOptions {
                    expected_revision: Some(Revision(99)),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::StaleRevision { .. }), "{err:?}");

        // Superseded session (takeover) rejects the old lease.
        let instance = new_server_instance(&env).await;
        let lease2 = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, instance, 2, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("takeover login")
            .lease;
        let err = env
            .server
            .commit_account_state(&lease_current, &mutated, &G3WriteOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::SessionSuperseded), "{err:?}");

        // Expired lease (lease_secs = 0 test hook).
        let lease_exp = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, instance, 3, SecondLoginPolicy::Takeover, 0)
            .await
            .expect("expired login")
            .lease;
        let err = env
            .server
            .commit_account_state(&lease_exp, &mutated, &G3WriteOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::SessionExpired), "{err:?}");

        // Inactive account with a still-active session row.
        let lease4 = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, instance, 4, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("login for inactive check")
            .lease;
        sqlx::query("UPDATE game.accounts SET status = 'suspended' WHERE account_id = $1")
            .bind(account_id)
            .execute(env.migrator.pool())
            .await
            .unwrap();
        let err = env
            .server
            .commit_account_state(&lease4, &mutated, &G3WriteOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::AccountInactive), "{err:?}");

        assert_eq!(state_rev(&env, account_id).await, 1);
        let after = env.server.load_account_state(account_id).await.unwrap();
        assert_eq!(after, committed, "failed fencing commits leave state untouched");
        let _ = lease2;
    })
    .await;
}

#[tokio::test]
async fn concurrent_commits_serialize_and_loser_gets_fencing_conflict() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, _, lease) = register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let env_a = sample_envelope("ThreadA");
        let env_b = sample_envelope("ThreadB");
        let opts = G3WriteOptions::default();

        let s1 = env.server.clone();
        let s2 = env.server.clone();
        let l1 = lease.clone();
        let l2 = lease.clone();
        let opts1 = opts.clone();
        let opts2 = opts;
        let t1 = tokio::spawn(async move {
            s1.commit_account_state(&l1, &env_a, &opts1).await
        });
        let t2 = tokio::spawn(async move {
            s2.commit_account_state(&l2, &env_b, &opts2).await
        });
        let (r1, r2) = tokio::join!(t1, t2);
        let r1 = r1.expect("join 1");
        let r2 = r2.expect("join 2");
        let successes = usize::from(r1.is_ok()) + usize::from(r2.is_ok());
        assert_eq!(successes, 1, "exactly one concurrent commit may win: {r1:?} / {r2:?}");
        let losing = if r1.is_ok() { &r2 } else { &r1 };
        assert!(
            matches!(losing, Err(StoreError::StaleRevision { .. })),
            "loser must get fencing conflict, got {losing:?}"
        );
        let winning_tag = if r1.is_ok() { "ThreadA" } else { "ThreadB" };
        assert_eq!(state_rev(&env, account_id).await, 1);
        let loaded = env.server.load_account_state(account_id).await.unwrap();
        assert_eq!(loaded["progress"]["role_name"], json!(format!("Role{winning_tag}")));
        assert_eq!(loaded, if r1.is_ok() { sample_envelope("ThreadA") } else { sample_envelope("ThreadB") });
    })
    .await;
}

#[tokio::test]
async fn idempotent_operation_key_replays_and_hash_conflict() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, _, mut lease) = register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let state = sample_envelope("Idem");
        let opts = G3WriteOptions {
            operation_kind: Some("quest.reward.claim".into()),
            operation_key: Some("op-key-1".into()),
            request_hash: Some("a".repeat(64)),
            expected_revision: Some(Revision(0)),
        };
        let first = env
            .server
            .commit_account_state(&lease, &state, &opts)
            .await
            .expect("first commit");
        assert_eq!(first.revision, Revision(1));
        assert!(!first.idempotent_replay);
        let op_id = first.operation_id.expect("operation id present");
        let doc_rev1: i64 = sqlx::query_scalar(
            "SELECT doc_rev FROM game.account_documents WHERE account_id = $1 AND domain = 'progression.profile'",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();

        lease.revision_seen = first.revision;
        let replay = env
            .server
            .commit_account_state(&lease, &state, &opts)
            .await
            .expect("idempotent replay");
        assert_eq!(replay.revision, Revision(1));
        assert_eq!(replay.operation_id, Some(op_id));
        assert!(replay.idempotent_replay);
        assert_eq!(replay.welcome_delivered, 0);
        assert_eq!(replay.welcome_claimed, 0);
        assert_eq!(state_rev(&env, account_id).await, 1);
        let doc_rev2: i64 = sqlx::query_scalar(
            "SELECT doc_rev FROM game.account_documents WHERE account_id = $1 AND domain = 'progression.profile'",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(doc_rev2, doc_rev1, "replay must not rewrite documents");
        let op_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_operations WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(op_count, 1);

        let mut conflict_opts = opts.clone();
        conflict_opts.request_hash = Some("b".repeat(64));
        let err = env
            .server
            .commit_account_state(&lease, &state, &conflict_opts)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Conflict(_)), "{err:?}");
        assert_eq!(state_rev(&env, account_id).await, 1);
        let op_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_operations WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(op_count, 1);
    })
    .await;
}

#[tokio::test]
async fn welcome_delivery_claim_and_admin_mail_read() {
    with_env(|env| async move {
        baseline(&env).await;
        let rev = env
            .blueprint
            .publish_welcome_template(&sample_template("g3welcome"), "g3-test")
            .await
            .expect("publish template");
        env.blueprint
            .set_welcome_active(Some(rev.revision), true, "g3-test")
            .await
            .expect("activate template");
        let uname = unique_name("g3w");
        let resp = register_operator(&env, &uname).await.expect("register");
        let account_id = resp.account_id;
        assert!(resp.welcome.is_some(), "registration creates automatic welcome entitlement");
        baseline(&env).await;

        // Simulate an undelivered automatic row (legacy/imported projection).
        sqlx::query("UPDATE game.welcome_deliveries SET delivered_at = NULL WHERE account_id = $1")
            .bind(account_id)
            .execute(env.migrator.pool())
            .await
            .unwrap();
        let delivered = env
            .server
            .deliver_welcome_notices(account_id)
            .await
            .expect("deliver welcome");
        assert_eq!(delivered.len(), 1, "one due automatic row delivered");
        let row = &delivered[0];
        assert_eq!(row["template_revision"], json!(rev.revision));
        assert_eq!(row["sender"], json!(sample_template("g3welcome").sender));
        assert_eq!(row["subject"], json!(sample_template("g3welcome").subject));
        assert_eq!(row["body"], json!(sample_template("g3welcome").body));
        assert_eq!(row["attachments"], json!(sample_template("g3welcome").attachments));
        assert!(row["delivered_at"].is_string());
        let mail_id = row["mail_id"].as_i64().expect("mail id");
        let first_delivered_at = row["delivered_at"].clone();

        // Repeated deliver is a no-op and never duplicates the entitlement.
        let again = env
            .server
            .deliver_welcome_notices(account_id)
            .await
            .expect("deliver again");
        assert!(again.is_empty(), "already delivered rows are not returned again");
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.welcome_deliveries WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(count, 1);
        let notices = env.server.load_welcome_notices(account_id).await.unwrap();
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0]["delivered_at"], first_delivered_at);
        assert_eq!(notices[0]["subject"], json!(sample_template("g3welcome").subject));

        // Commit mail_state claiming the welcome mail together with bag/wallet.
        let instance = new_server_instance(&env).await;
        let mut lease = env
            .server
            .login_with_password(&uname, TEST_PASSWORD, instance, 1, SecondLoginPolicy::Takeover, 60)
            .await
            .expect("login")
            .lease;
        let mut state = sample_envelope("Welcome");
        state["mail_state"] = json!({
            "claimed": [mail_id],
            "deleted": [],
            "delivered": [mail_id],
            "read": [mail_id]
        });
        let res = env
            .server
            .commit_account_state(&lease, &state, &G3WriteOptions::default())
            .await
            .expect("commit welcome claim");
        assert_eq!(res.revision, Revision(1));
        assert_eq!(res.welcome_claimed, 1, "welcome claimed_at marked once");
        assert_eq!(res.welcome_delivered, 0, "already delivered before commit");
        let claimed: Option<DateTime<Utc>> = sqlx::query_scalar(
            "SELECT claimed_at FROM game.welcome_deliveries WHERE account_id = $1 AND mail_id = $2",
        )
        .bind(account_id)
        .bind(mail_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert!(claimed.is_some());
        let loaded = env.server.load_account_state(account_id).await.unwrap();
        assert_eq!(loaded["mail_state"]["claimed"], json!([mail_id]));
        lease.revision_seen = res.revision;
        let res2 = env
            .server
            .commit_account_state(&lease, &state, &G3WriteOptions::default())
            .await
            .expect("repeat claim");
        assert_eq!(res2.welcome_claimed, 0, "claim timestamp is set exactly once");

        // Admin mail: account_id and legacy label matches.
        let batch = format!("g3-test-batch-{}", Uuid::now_v7());
        sqlx::query("INSERT INTO admin.mail_batches (batch_id, created_by, mode) VALUES ($1, 'g3-test', 'test')")
            .bind(&batch)
            .execute(env.blueprint.pool())
            .await
            .expect("insert batch");
        let now_ms = Utc::now().timestamp_millis();
        let mail1: i64 = sqlx::query_scalar(
            "INSERT INTO admin.mail_messages \
             (batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by) \
             VALUES ($1, 'Admin', 'By Id', 'Body one', $2, $3, $4, 'g3-test') RETURNING mail_id",
        )
        .bind(&batch)
        .bind(json!([{"item_id": 40001, "count": 1}]))
        .bind(now_ms)
        .bind(now_ms + 86_400_000)
        .fetch_one(env.blueprint.pool())
        .await
        .expect("insert mail1");
        let mail2: i64 = sqlx::query_scalar(
            "INSERT INTO admin.mail_messages \
             (batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by) \
             VALUES ($1, 'Admin', 'By Label', 'Body two', '[]'::jsonb, $2, $3, 'g3-test') RETURNING mail_id",
        )
        .bind(&batch)
        .bind(now_ms)
        .bind(now_ms + 86_400_000)
        .fetch_one(env.blueprint.pool())
        .await
        .expect("insert mail2");
        sqlx::query("INSERT INTO admin.mail_recipients (mail_id, account_id) VALUES ($1, $2)")
            .bind(mail1)
            .bind(account_id)
            .execute(env.blueprint.pool())
            .await
            .expect("recipient by id");
        sqlx::query("INSERT INTO admin.mail_recipients (mail_id, account_label) VALUES ($1, $2)")
            .bind(mail2)
            .bind(&uname)
            .execute(env.blueprint.pool())
            .await
            .expect("recipient by label");
        let mails = env
            .server
            .load_admin_mail_for_account(account_id)
            .await
            .expect("load admin mail");
        let mut by_id: HashMap<i64, &Value> = HashMap::new();
        for m in &mails {
            by_id.insert(m["mail_id"].as_i64().unwrap(), m);
        }
        assert!(by_id.contains_key(&mail1), "account_id recipient joined");
        assert!(by_id.contains_key(&mail2), "account_label recipient joined");
        assert_eq!(by_id[&mail1]["subject"], json!("By Id"));
        assert_eq!(by_id[&mail1]["body"], json!("Body one"));
        assert_eq!(by_id[&mail1]["attachments"], json!([{"item_id": 40001, "count": 1}]));
        assert_eq!(by_id[&mail1]["created_by"], json!("g3-test"));
        assert_eq!(by_id[&mail2]["subject"], json!("By Label"));
        // Cleanup admin rows.
        sqlx::query("DELETE FROM admin.mail_recipients WHERE mail_id = ANY($1)")
            .bind(vec![mail1, mail2])
            .execute(env.blueprint.pool())
            .await
            .unwrap();
        sqlx::query("DELETE FROM admin.mail_messages WHERE mail_id = ANY($1)")
            .bind(vec![mail1, mail2])
            .execute(env.blueprint.pool())
            .await
            .unwrap();
        sqlx::query("DELETE FROM admin.mail_batches WHERE batch_id = $1")
            .bind(&batch)
            .execute(env.blueprint.pool())
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn cli_g3_import_state_prints_safe_json_and_imports_envelope() {
    with_env(|env| async move {
        baseline(&env).await;
        let uname = unique_name("g3cli");
        let resp = register_operator(&env, &uname).await.expect("register");
        let account_id = resp.account_id;
        let envelope = sample_envelope("Cli");
        let path = std::env::temp_dir().join(format!(
            "tinsley_g3_cli_envelope_{}.json",
            Uuid::now_v7()
        ));
        std::fs::write(&path, serde_json::to_vec(&envelope).unwrap()).unwrap();
        let sha = sha256_hex(b"cli-legacy-source");
        let run = Uuid::now_v7();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_tinsley-db"))
            .args([
                "g3-import-state",
                "--account-id",
                &account_id.to_string(),
                "--file",
                &path.to_string_lossy(),
                "--import-run",
                &run.to_string(),
                "--source-sha256",
                &sha,
                "--source-file",
                "prog_cli.json",
            ])
            .output()
            .expect("run tinsley-db");
        let _ = std::fs::remove_file(&path);
        assert!(
            output.status.success(),
            "cli failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let parsed: Value = serde_json::from_str(stdout.trim()).expect("cli JSON output");
        assert_eq!(parsed["command"], json!("g3-import-state"));
        assert_eq!(parsed["ok"], json!(true));
        assert_eq!(parsed["account_id"], json!(account_id.to_string()));
        assert_eq!(parsed["revision"], json!(1));
        assert_eq!(parsed["source_sha256"], json!(sha));
        assert_eq!(parsed["source_file"], json!("prog_cli.json"));
        assert!(!stdout.contains("postgresql://") && !stdout.contains("password"));
        assert!(!stderr.contains("postgresql://") && !stderr.contains("password"));
        let loaded = env.server.load_account_state(account_id).await.unwrap();
        assert_eq!(loaded, envelope);
        let jobs: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ops.legacy_import_log WHERE import_run = $1 AND account_id = $2",
        )
        .bind(run)
        .bind(account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(jobs, 1);
    })
    .await;
}

#[tokio::test]
async fn legacy_import_is_idempotent_by_source_hash_and_requires_account() {
    with_env(|env| async move {
        baseline(&env).await;
        let uname = unique_name("g3imp");
        let resp = register_operator(&env, &uname).await.expect("register");
        let account_id = resp.account_id;
        let envelope = sample_envelope("Imported");
        let source_sha = sha256_hex(b"legacy-file-bytes-v1");
        let import_run = Uuid::now_v7();
        let rev = env
            .server
            .import_account_state(
                account_id,
                &envelope,
                import_run,
                &source_sha,
                Some("prog_g3imp.json"),
            )
            .await
            .expect("import");
        assert_eq!(rev, Revision(1));
        let loaded = env.server.load_account_state(account_id).await.unwrap();
        assert_eq!(loaded, envelope);
        let log_row = sqlx::query(
            "SELECT domain, legacy_key, account_id, source_file, source_sha256, outcome, detail \
             FROM ops.legacy_import_log WHERE import_run = $1",
        )
        .bind(import_run)
        .fetch_one(env.server.pool())
        .await
        .expect("legacy import log row");
        assert_eq!(log_row.get::<String, _>("domain"), "account_state");
        assert_eq!(log_row.get::<String, _>("legacy_key"), "envelope");
        assert_eq!(log_row.get::<Uuid, _>("account_id"), account_id.0);
        assert_eq!(log_row.get::<String, _>("source_file"), "prog_g3imp.json");
        assert_eq!(log_row.get::<String, _>("source_sha256"), source_sha);
        assert_eq!(log_row.get::<String, _>("outcome"), "imported");
        let detail: Value = log_row.get("detail");
        assert_eq!(detail["revision"], json!(1));
        let doc_rev1: i64 = sqlx::query_scalar(
            "SELECT doc_rev FROM game.account_documents WHERE account_id = $1 AND domain = 'progression.profile'",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();

        // Repeat with the same source hash is idempotent (same or new run id).
        let repeat1 = env
            .server
            .import_account_state(account_id, &envelope, import_run, &source_sha, Some("prog_g3imp.json"))
            .await
            .expect("repeat import");
        assert_eq!(repeat1, Revision(1));
        let repeat2 = env
            .server
            .import_account_state(
                account_id,
                &envelope,
                Uuid::now_v7(),
                &source_sha,
                Some("prog_g3imp.json"),
            )
            .await
            .expect("repeat import new run id");
        assert_eq!(repeat2, Revision(1));
        assert_eq!(state_rev(&env, account_id).await, 1);
        let doc_rev2: i64 = sqlx::query_scalar(
            "SELECT doc_rev FROM game.account_documents WHERE account_id = $1 AND domain = 'progression.profile'",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(doc_rev2, doc_rev1);
        let total_logs: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ops.legacy_import_log WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(total_logs, 1);

        // Missing target account is rejected.
        let missing = AccountId::new_v7();
        let err = env
            .server
            .import_account_state(missing, &envelope, Uuid::now_v7(), &source_sha, None)
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::NotFound), "{err:?}");

        // Invalid envelope is rejected without changing state or logging.
        let mut bad = envelope.clone();
        bad["schema_version"] = json!(9);
        let err = env
            .server
            .import_account_state(
                account_id,
                &bad,
                Uuid::now_v7(),
                &sha256_hex(b"other-source"),
                None,
            )
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Conflict(_)), "{err:?}");
        assert_eq!(state_rev(&env, account_id).await, 1);
        assert_eq!(env.server.load_account_state(account_id).await.unwrap(), envelope);
        let logs_after: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ops.legacy_import_log WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.server.pool())
        .await
        .unwrap();
        assert_eq!(logs_after, 1);
    })
    .await;
}

#[tokio::test]
async fn mail_timestamps_and_unchanged_doc_rev_survive_unrelated_commits() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, _, mut lease) =
            register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let envelope = sample_envelope("stable");
        let r1 = env
            .server
            .commit_account_state(&lease, &envelope, &G3WriteOptions::default())
            .await
            .expect("first commit");
        assert_eq!(r1.revision, Revision(1));
        let stamp = |env: &TestEnv| {
            let pool = env.migrator.pool().clone();
            async move {
                sqlx::query_as::<_, (Option<String>, Option<String>)>(
                    "SELECT read_at::text, delivered_at::text FROM game.account_mail \
                     WHERE account_id = $1 AND mail_id = 11",
                )
                .bind(account_id)
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };
        let (read1, delivered1) = stamp(&env).await;
        assert!(read1.is_some() && delivered1.is_some());
        let doc_rev = |env: &TestEnv, domain: &'static str| {
            let pool = env.migrator.pool().clone();
            async move {
                sqlx::query_scalar::<_, i64>(
                    "SELECT doc_rev FROM game.account_documents WHERE account_id = $1 AND domain = $2",
                )
                .bind(account_id)
                .bind(domain)
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };
        let gacha_rev1 = doc_rev(&env, "progression.gacha").await;
        let profile_rev1 = doc_rev(&env, "progression.profile").await;

        lease.revision_seen = r1.revision;
        let mut envelope2 = envelope.clone();
        envelope2["progress"]["map_id"] = json!(1002);
        let r2 = env
            .server
            .commit_account_state(&lease, &envelope2, &G3WriteOptions::default())
            .await
            .expect("second commit");
        assert_eq!(r2.revision, Revision(2));
        let (read2, delivered2) = stamp(&env).await;
        assert_eq!(read2, read1, "read_at must survive unrelated commit");
        assert_eq!(delivered2, delivered1, "delivered_at must survive unrelated commit");
        assert_eq!(
            doc_rev(&env, "progression.gacha").await,
            gacha_rev1,
            "unchanged document doc_rev must not increment"
        );
        assert_eq!(doc_rev(&env, "progression.profile").await, profile_rev1);

        lease.revision_seen = r2.revision;
        let mut envelope3 = envelope2.clone();
        envelope3["progression"]["gacha"]["1001"]["total_draws"] = json!(4);
        let r3 = env
            .server
            .commit_account_state(&lease, &envelope3, &G3WriteOptions::default())
            .await
            .expect("third commit");
        assert_eq!(r3.revision, Revision(3));
        assert_eq!(
            doc_rev(&env, "progression.gacha").await,
            gacha_rev1 + 1,
            "changed document increments doc_rev once"
        );
        assert_eq!(doc_rev(&env, "progression.profile").await, profile_rev1);
        let (read3, delivered3) = stamp(&env).await;
        assert_eq!(read3, read1);
        assert_eq!(delivered3, delivered1);
        assert_eq!(env.server.load_account_state(account_id).await.unwrap(), envelope3);
    })
    .await;
}

#[tokio::test]
async fn admin_mail_recipient_delivered_at_projection_and_rollback() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, uname, mut lease) =
            register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let batch = format!("g3-test-maildeliv-{}", Uuid::now_v7());
        sqlx::query(
            "INSERT INTO admin.mail_batches (batch_id, created_by, mode) VALUES ($1, 'g3-test', 'test')",
        )
        .bind(&batch)
        .execute(env.blueprint.pool())
        .await
        .expect("insert batch");
        let now_ms = Utc::now().timestamp_millis();
        let mut ids: Vec<i64> = Vec::new();
        for (subject, label) in [("By Id", None), ("By Label", Some(uname.clone()))] {
            let mid: i64 = sqlx::query_scalar(
                "INSERT INTO admin.mail_messages \
                 (batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by) \
                 VALUES ($1, 'Admin', $2, 'Body', '[]'::jsonb, $3, $4, 'g3-test') RETURNING mail_id",
            )
            .bind(&batch)
            .bind(subject)
            .bind(now_ms)
            .bind(now_ms + 86_400_000)
            .fetch_one(env.blueprint.pool())
            .await
            .expect("insert mail");
            if label.is_some() {
                sqlx::query("INSERT INTO admin.mail_recipients (mail_id, account_label) VALUES ($1, $2)")
                    .bind(mid)
                    .bind(&uname)
                    .execute(env.blueprint.pool())
                    .await
                    .expect("recipient label");
            } else {
                sqlx::query("INSERT INTO admin.mail_recipients (mail_id, account_id) VALUES ($1, $2)")
                    .bind(mid)
                    .bind(account_id)
                    .execute(env.blueprint.pool())
                    .await
                    .expect("recipient id");
            }
            ids.push(mid);
        }
        let (m1, m2) = (ids[0], ids[1]);
        let m3: i64 = sqlx::query_scalar(
            "INSERT INTO admin.mail_messages \
             (batch_id, sender, subject, body, attachments, created_at_ms, expires_at, created_by) \
             VALUES ($1, 'Admin', 'Rollback', 'Body', '[]'::jsonb, $2, $3, 'g3-test') RETURNING mail_id",
        )
        .bind(&batch)
        .bind(now_ms)
        .bind(now_ms + 86_400_000)
        .fetch_one(env.blueprint.pool())
        .await
        .expect("insert m3");
        sqlx::query("INSERT INTO admin.mail_recipients (mail_id, account_id) VALUES ($1, $2)")
            .bind(m3)
            .bind(account_id)
            .execute(env.blueprint.pool())
            .await
            .expect("recipient m3");

        let had_grant: bool = sqlx::query_scalar(
            "SELECT has_column_privilege('tinsley_server', 'admin.mail_recipients', \
             'delivered_at', 'UPDATE') \
             OR has_table_privilege('tinsley_server', 'admin.mail_recipients', 'UPDATE')",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        if !had_grant {
            // Forward migration grants this column update to the runtime role.
            // Test the projection path end-to-end and restore least privilege.
            sqlx::query(
                "GRANT UPDATE (delivered_at) ON admin.mail_recipients TO tinsley_server",
            )
            .execute(env.migrator.pool())
            .await
            .expect("temporary delivered_at grant");
        }
        let delivered_at = |pool: sqlx::PgPool, mid: i64| async move {
            let v: Option<DateTime<Utc>> = sqlx::query_scalar(
                "SELECT delivered_at FROM admin.mail_recipients WHERE mail_id = $1",
            )
            .bind(mid)
            .fetch_one(&pool)
            .await
            .unwrap();
            v
        };

        // Claim/read side effects in mail_state without an explicit delivery id
        // must not stamp admin.mail_recipients.delivered_at.
        let mut state = sample_envelope("MailDeliv");
        state["mail_state"] = json!({
            "claimed": [m1], "deleted": [], "delivered": [m1, m2], "read": [m1]
        });
        let r1 = env
            .server
            .commit_account_state(&lease, &state, &G3WriteOptions::default())
            .await
            .expect("claim-only commit");
        assert_eq!(r1.revision, Revision(1));
        assert!(delivered_at(env.migrator.pool().clone(), m1).await.is_none());
        assert!(delivered_at(env.migrator.pool().clone(), m2).await.is_none());

        // Delivery projection stamps both account_id and legacy-label recipient
        // rows in the same transaction as the account state.
        lease.revision_seen = r1.revision;
        let mut state2 = state.clone();
        state2["progress"]["map_id"] = json!(1002);
        let r2 = env
            .server
            .commit_account_state_with_mail_deliveries(
                &lease,
                &state2,
                &G3WriteOptions::default(),
                &[m1, m2],
            )
            .await
            .expect("delivery commit");
        assert_eq!(r2.revision, Revision(2));
        let ts1 = delivered_at(env.migrator.pool().clone(), m1)
            .await
            .expect("m1 delivered_at stamped");
        let ts2 = delivered_at(env.migrator.pool().clone(), m2)
            .await
            .expect("m2 delivered_at stamped");

        // Repeated delivery projection never re-stamps an existing timestamp.
        lease.revision_seen = r2.revision;
        let mut state3 = state2.clone();
        state3["progress"]["map_id"] = json!(1003);
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        let r3 = env
            .server
            .commit_account_state_with_mail_deliveries(
                &lease,
                &state3,
                &G3WriteOptions::default(),
                &[m1, m2],
            )
            .await
            .expect("repeat delivery commit");
        assert_eq!(r3.revision, Revision(3));
        assert_eq!(delivered_at(env.migrator.pool().clone(), m1).await, Some(ts1));
        assert_eq!(delivered_at(env.migrator.pool().clone(), m2).await, Some(ts2));

        // A failed transaction rolls back the delivered_at projection too.
        sqlx::query(
            "CREATE OR REPLACE FUNCTION game.g3_test_inject_failure() RETURNS trigger \
             LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'injected g3 failure'; END $$",
        )
        .execute(env.migrator.pool())
        .await
        .unwrap();
        sqlx::query(
            "CREATE TRIGGER g3_test_inject_failure BEFORE INSERT ON game.achievement_state \
             FOR EACH ROW EXECUTE FUNCTION game.g3_test_inject_failure()",
        )
        .execute(env.migrator.pool())
        .await
        .unwrap();
        lease.revision_seen = r3.revision;
        let mut state4 = state3.clone();
        state4["progress"]["map_id"] = json!(1004);
        let failed = env
            .server
            .commit_account_state_with_mail_deliveries(
                &lease,
                &state4,
                &G3WriteOptions::default(),
                &[m1, m2, m3],
            )
            .await;
        sqlx::query("DROP TRIGGER IF EXISTS g3_test_inject_failure ON game.achievement_state")
            .execute(env.migrator.pool())
            .await
            .unwrap();
        sqlx::query("DROP FUNCTION IF EXISTS game.g3_test_inject_failure()")
            .execute(env.migrator.pool())
            .await
            .unwrap();
        assert!(failed.is_err(), "injected failure must reject the commit");
        assert!(
            delivered_at(env.migrator.pool().clone(), m3).await.is_none(),
            "failed commit must roll back admin mail delivered_at"
        );
        let rev: i64 = sqlx::query_scalar(
            "SELECT state_rev FROM game.accounts WHERE account_id = $1",
        )
        .bind(account_id)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(rev, 3, "failed commit leaves state_rev unchanged");

        if !had_grant {
            sqlx::query("REVOKE UPDATE (delivered_at) ON admin.mail_recipients FROM tinsley_server")
                .execute(env.migrator.pool())
                .await
                .unwrap();
        }
        sqlx::query("DELETE FROM admin.mail_recipients WHERE mail_id = ANY($1)")
            .bind(vec![m1, m2, m3])
            .execute(env.blueprint.pool())
            .await
            .unwrap();
        sqlx::query("DELETE FROM admin.mail_messages WHERE mail_id = ANY($1)")
            .bind(vec![m1, m2, m3])
            .execute(env.blueprint.pool())
            .await
            .unwrap();
        sqlx::query("DELETE FROM admin.mail_batches WHERE batch_id = $1")
            .bind(&batch)
            .execute(env.blueprint.pool())
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn active_policy_and_economy_snapshot_reads_current_admin_rows() {
    with_env(|env| async move {
        baseline(&env).await;
        let prev_version: Option<i64> = sqlx::query_scalar(
            "SELECT active_version FROM admin.reward_policy_active WHERE singleton",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        let prev_profile: Option<String> =
            sqlx::query_scalar("SELECT profile_id FROM admin.economy_active WHERE singleton")
                .fetch_one(env.migrator.pool())
                .await
                .unwrap();
        let v1: i64 = sqlx::query_scalar(
            "SELECT COALESCE(MAX(version), 0) + 1 FROM admin.reward_policy_versions",
        )
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        let v2 = v1 + 1;
        let p1 = format!("g3_policy_{}", Uuid::now_v7());
        let p2 = format!("g3_policy_{}", Uuid::now_v7());
        sqlx::query(
            "INSERT INTO admin.reward_policy_versions (version, policy, created_by) \
             VALUES ($1, $2, 'g3-test'), ($3, $4, 'g3-test')",
        )
        .bind(v1)
        .bind(json!({"global": {"item_multiplier": 2.0}}))
        .bind(v2)
        .bind(json!({"global": {"item_multiplier": 3.0}}))
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO admin.economy_profiles (profile_id, profile, created_by) \
             VALUES ($1, $2, 'g3-test')",
        )
        .bind(&p1)
        .bind(json!({"schema": 1, "fields": {"max_stamina": 500, "stamina_regen_max": 240}}))
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO admin.economy_profiles (profile_id, profile, created_by) \
             VALUES ($1, $2, 'g3-test')",
        )
        .bind(&p2)
        .bind(json!({"schema": 1, "fields": {"max_stamina": 640, "stamina_regen_max": 240}}))
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE admin.reward_policy_active SET active_version = $1, updated_by = 'g3-test' \
             WHERE singleton",
        )
        .bind(v1)
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE admin.economy_active SET profile_id = $1, updated_by = 'g3-test' \
             WHERE singleton",
        )
        .bind(&p1)
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        let (rp1, eco1) = env
            .server
            .load_active_policy_and_economy_docs()
            .await
            .expect("first snapshot");
        assert_eq!(rp1.as_ref().unwrap()["version"], json!(v1));
        assert_eq!(rp1.as_ref().unwrap()["policy"]["global"]["item_multiplier"], json!(2.0));
        assert_eq!(eco1.as_ref().unwrap()["fields"]["max_stamina"], json!(500));

        // Activate a new version/profile and verify the next read sees it (no
        // store-side caching; server session refresh uses this each command).
        sqlx::query(
            "UPDATE admin.reward_policy_active SET active_version = $1, updated_by = 'g3-test' \
             WHERE singleton",
        )
        .bind(v2)
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE admin.economy_active SET profile_id = $1, updated_by = 'g3-test' \
             WHERE singleton",
        )
        .bind(&p2)
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        let (rp2, eco2) = env
            .server
            .load_active_policy_and_economy_docs()
            .await
            .expect("second snapshot");
        assert_eq!(rp2.as_ref().unwrap()["version"], json!(v2));
        assert_eq!(rp2.as_ref().unwrap()["policy"]["global"]["item_multiplier"], json!(3.0));
        assert_eq!(eco2.as_ref().unwrap()["fields"]["max_stamina"], json!(640));

        sqlx::query(
            "UPDATE admin.reward_policy_active SET active_version = $1, updated_by = 'g3-test' \
             WHERE singleton",
        )
        .bind(prev_version)
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        sqlx::query(
            "UPDATE admin.economy_active SET profile_id = $1, updated_by = 'g3-test' \
             WHERE singleton",
        )
        .bind(prev_profile)
        .execute(env.blueprint.pool())
        .await
        .unwrap();
        sqlx::query("DELETE FROM admin.reward_policy_versions WHERE version = ANY($1)")
            .bind(vec![v1, v2])
            .execute(env.blueprint.pool())
            .await
            .unwrap();
        sqlx::query("DELETE FROM admin.economy_profiles WHERE profile_id = ANY($1)")
            .bind(vec![p1, p2])
            .execute(env.blueprint.pool())
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn encounter_rewards_document_roundtrips_through_g3_commit_and_reload() {
    with_env(|env| async move {
        baseline(&env).await;
        let (account_id, _, mut lease) =
            register_and_login(&env, SecondLoginPolicy::Takeover, 60).await;
        let key = "encounter_rewards:g3-acct_1";
        let doc = json!({
            "objects": [{"uniq": 1000000005, "status": 1, "rewarded": false}],
            "risk": {"value": 9}
        });
        let mut envelope = sample_envelope("encdoc");
        envelope["documents"][key] = doc.clone();
        let r1 = env
            .server
            .commit_account_state(&lease, &envelope, &G3WriteOptions::default())
            .await
            .expect("commit dynamic encounter doc");
        lease.revision_seen = r1.revision;
        let loaded = env.server.load_account_state(account_id).await.unwrap();
        assert_eq!(loaded["documents"][key], doc, "dynamic encounter doc loads after commit");
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_documents WHERE account_id = $1 AND domain = $2",
        )
        .bind(account_id)
        .bind(key)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(count, 1, "dynamic encounter doc stored in account_documents");

        let mut removed = loaded.clone();
        removed["documents"].as_object_mut().unwrap().remove(key);
        let r2 = env
            .server
            .commit_account_state(&lease, &removed, &G3WriteOptions::default())
            .await
            .expect("commit removal of dynamic encounter doc");
        lease.revision_seen = r2.revision;
        let loaded2 = env.server.load_account_state(account_id).await.unwrap();
        assert!(loaded2["documents"].get(key).is_none(), "removed dynamic doc no longer loads");
        let count2: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM game.account_documents WHERE account_id = $1 AND domain = $2",
        )
        .bind(account_id)
        .bind(key)
        .fetch_one(env.migrator.pool())
        .await
        .unwrap();
        assert_eq!(count2, 0, "orphaned dynamic doc deleted on commit");

        let mut bad = removed.clone();
        bad["documents"]["encounter_rewards:../bad"] = json!({});
        let err = env
            .server
            .commit_account_state(&lease, &bad, &G3WriteOptions::default())
            .await
            .unwrap_err();
        assert!(matches!(err, StoreError::Conflict(_)), "unsafe dynamic key rejected: {err:?}");
        assert_eq!(state_rev(&env, account_id).await, r2.revision.0);
    })
    .await;
}
