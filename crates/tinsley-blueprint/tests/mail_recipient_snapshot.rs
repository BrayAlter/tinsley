mod common;

use axum::http::StatusCode;
use common::{Fixture, TestCtx};
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tinsley_blueprint::api_mail::{
    admin_mail_visible_to, migrate_mail_file_if_needed, snapshot_from_data_dir, AdminMailFile,
};
use tinsley_blueprint::{build_router, AppState};

fn mail_path(fx: &Fixture) -> PathBuf {
    fx.data.join("blueprint").join("mail.json")
}

fn read_json(path: &PathBuf) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn write_text(fx: &Fixture, rel: &str, text: &str) {
    fs::write(fx.data.join(rel), text).unwrap();
}

fn schema1_wildcard_row(mail_id: u64, batch_id: &str, subject: &str) -> Value {
    json!({
        "mail_id": mail_id,
        "account": "*",
        "subject": subject,
        "body": "YOW",
        "sender": "Sparrow Post",
        "attachments": [{"item_id": "11051501", "count": 1}],
        "created_at_ms": 1798398596987i64,
        "expires_at_ms": null,
        "created_by": "owner",
        "batch_id": batch_id,
    })
}

fn delivery_row(batch_id: &str, mail_id: u64, recipients: Vec<Value>, broadcast: bool) -> Value {
    json!({
        "batch_id": batch_id,
        "created_at_ms": 1798398596987i64,
        "created_by": "owner",
        "subject": "Legacy broadcast",
        "body": "YOW",
        "recipients": recipients,
        "recipient_count": recipients.len(),
        "attachments": [],
        "expires_at_ms": null,
        "mail_ids": [mail_id],
        "broadcast": broadcast,
    })
}

fn read_http_request(stream: &mut TcpStream) -> String {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let mut data = Vec::new();
    let mut buf = [0u8; 1024];
    let mut header_end: Option<usize> = None;
    let mut content_length = 0usize;
    loop {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                data.extend_from_slice(&buf[..n]);
                if header_end.is_none() {
                    if let Some(pos) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                        header_end = Some(pos + 4);
                        let headers = String::from_utf8_lossy(&data[..pos]);
                        for line in headers.lines() {
                            if let Some((k, v)) = line.split_once(':') {
                                if k.trim().eq_ignore_ascii_case("content-length") {
                                    content_length = v.trim().parse().unwrap_or(0);
                                }
                            }
                        }
                    }
                }
                if let Some(he) = header_end {
                    if data.len() >= he + content_length {
                        break;
                    }
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&data).into_owned()
}

fn spawn_mock_notify(statuses: Vec<u16>) -> (u16, Receiver<String>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(8);
        for status in statuses {
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(pair) => break pair,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        if Instant::now() >= deadline {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => return,
                }
            };
            let req = read_http_request(&mut stream);
            let _ = tx.send(req);
            let response = format!(
                "HTTP/1.1 {status} Mock\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            let _ = stream.shutdown(Shutdown::Both);
        }
    });
    (port, rx, handle)
}

#[tokio::test]
async fn all_accounts_freezes_snapshot_and_excludes_later_account() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": "all",
                "subject": "All Hands",
                "body": "News",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    assert_eq!(send.body["sent_to"], 3);
    assert_eq!(send.body["mail_ids"], json!([1000]));

    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["schema"], 2);
    let row = &mail["mails"][0];
    assert_eq!(row["mail_id"], 1000);
    assert_eq!(row["account"], "*");
    assert_eq!(
        row["recipient_snapshot"]["accounts"],
        json!(["alice", "bob", "qa_tester"])
    );
    assert_eq!(row["recipient_snapshot"]["source"], "all_accounts_dispatch");
    assert_eq!(row["recipient_snapshot"]["needs_review"], false);
    assert_eq!(row["recipient_snapshot"]["resolved_at_ms"], row["created_at_ms"]);

    // A late account appears after dispatch and must not gain access.
    ctx.fixture.write_json(
        &ctx.fixture.data.join("progress_late.json"),
        &json!({"role_id": 55, "map_id": 100, "items": [], "task": null}),
    );
    let file: AdminMailFile = serde_json::from_slice(&fs::read(mail_path(&ctx.fixture)).unwrap()).unwrap();
    let stored = &file.mails[0];
    assert!(!admin_mail_visible_to(stored, "late"));
    assert!(admin_mail_visible_to(stored, "alice"));
    assert!(admin_mail_visible_to(stored, "bob"));
    assert!(admin_mail_visible_to(stored, "qa_tester"));

    // Player detail uses the same snapshot visibility rule.
    let late = ctx.get("/api/players/late", &owner).await;
    assert_eq!(late.status, StatusCode::OK, "{}", late.raw);
    assert_eq!(late.body["mail"]["admin_mails"], json!([]));
    let alice = ctx.get("/api/players/alice", &owner).await;
    assert_eq!(alice.status, StatusCode::OK);
    assert!(alice.body["mail"]["admin_mails"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m["mail_id"] == 1000));
}

#[tokio::test]
async fn offline_account_in_snapshot_and_claim_view() {
    let fx = Fixture::new();
    fx.write_json(
        &fx.data.join("progress_offline.json"),
        &json!({"role_id": 77, "map_id": 100, "items": [], "task": null}),
    );
    let ctx = fx.start().await;
    let owner = ctx.owner().await;
    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": "all",
                "subject": "Offline Included",
                "body": "News",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    assert_eq!(send.body["sent_to"], 4);

    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(
        mail["mails"][0]["recipient_snapshot"]["accounts"],
        json!(["alice", "bob", "offline", "qa_tester"])
    );

    let history = ctx.get("/api/mail", &owner).await;
    assert_eq!(history.status, StatusCode::OK);
    let claims = history.body["deliveries"][0]["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 4);
    let offline = claims.iter().find(|c| c["account"] == "offline").unwrap();
    assert_eq!(offline["mail_id"], 1000);
    assert_eq!(offline["claimed"], false);
    assert_eq!(offline["deleted"], false);
    assert_eq!(offline["delivered"], false);
}

#[tokio::test]
async fn snapshot_survives_blueprint_restart_and_later_sends() {
    let mut ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let first = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": "all",
                "subject": "First",
                "body": "News",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.raw);
    let first_batch = first.body["batch_id"].as_str().unwrap().to_string();

    ctx.fixture.write_json(
        &ctx.fixture.data.join("progress_late.json"),
        &json!({"role_id": 88, "map_id": 100, "items": [], "task": null}),
    );
    ctx.restart().await;
    let owner2 = ctx.owner().await;
    let second = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": "all",
                "subject": "Second",
                "body": "News",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner2,
        )
        .await;
    assert_eq!(second.status, StatusCode::OK, "{}", second.raw);
    assert_eq!(second.body["mail_ids"], json!([1001]));

    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["schema"], 2);
    let mails = mail["mails"].as_array().unwrap();
    assert_eq!(mails.len(), 2);
    assert_eq!(mails[0]["batch_id"], first_batch);
    assert_eq!(
        mails[0]["recipient_snapshot"]["accounts"],
        json!(["alice", "bob", "qa_tester"])
    );
    assert_eq!(
        mails[1]["recipient_snapshot"]["accounts"],
        json!(["alice", "bob", "late", "qa_tester"])
    );
}

#[tokio::test]
async fn send_snapshot_capture_is_locked_against_concurrent_sends() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let body = json!({
        "recipients": "all",
        "subject": "Concurrent",
        "body": "News",
        "attachments": [],
        "confirm": "SEND"
    });
    let (r1, r2) = tokio::join!(
        ctx.send("POST", "/api/mail/send", body.clone(), &owner),
        ctx.send("POST", "/api/mail/send", body, &owner)
    );
    assert_eq!(r1.status, StatusCode::OK, "{}", r1.raw);
    assert_eq!(r2.status, StatusCode::OK, "{}", r2.raw);
    let b1 = r1.body["batch_id"].as_str().unwrap().to_string();
    let b2 = r2.body["batch_id"].as_str().unwrap().to_string();
    assert_ne!(b1, b2);
    let mut ids: Vec<u64> = Vec::new();
    ids.extend(r1.body["mail_ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()));
    ids.extend(r2.body["mail_ids"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()));
    ids.sort_unstable();
    assert_eq!(ids, vec![1000, 1001]);

    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["schema"], 2);
    let mails = mail["mails"].as_array().unwrap();
    assert_eq!(mails.len(), 2);
    for row in mails {
        assert_eq!(row["account"], "*");
        assert_eq!(
            row["recipient_snapshot"]["accounts"],
            json!(["alice", "bob", "qa_tester"])
        );
        assert_eq!(row["recipient_snapshot"]["source"], "all_accounts_dispatch");
        assert_eq!(row["recipient_snapshot"]["needs_review"], false);
    }
    assert_eq!(mail["next_id"], 1002);
}

#[tokio::test]
async fn registration_race_linearized_at_discovery() {
    let fx = Fixture::new();
    let before = snapshot_from_data_dir(&fx.data, 111);
    assert_eq!(before.resolved_at_ms, 111);
    assert_eq!(before.source, "all_accounts_dispatch");
    assert!(!before.needs_review);
    assert_eq!(before.accounts, vec!["alice", "bob", "qa_tester"]);

    fx.write_json(
        &fx.data.join("progress_late.json"),
        &json!({"role_id": 1, "map_id": 100, "items": [], "task": null}),
    );
    assert!(!before.accounts.iter().any(|a| a == "late"));
    let after = snapshot_from_data_dir(&fx.data, 222);
    assert_eq!(after.resolved_at_ms, 222);
    assert_eq!(after.accounts, vec!["alice", "bob", "late", "qa_tester"]);
}

#[tokio::test]
async fn migration_uses_delivery_history_not_current_discovery() {
    let fx = Fixture::new();
    fx.write_json(
        &mail_path(&fx),
        &json!({
            "schema": 1,
            "next_id": 1006,
            "mails": [schema1_wildcard_row(1005, "batch_legacy", "TESTESS ALL ACCOUNT")]
        }),
    );
    fx.write_json(
        &fx.data.join("blueprint").join("mail_deliveries.json"),
        &json!({
            "schema": 1,
            "deliveries": [
                delivery_row(
                    "batch_legacy",
                    1005,
                    vec![json!("accept_a"), json!("accept_b")],
                    true
                )
            ]
        }),
    );
    // Post-dispatch account with stale state and an existing recipient.
    fx.write_json(
        &fx.data.join("progress_accept_new.json"),
        &json!({"role_id": 2, "map_id": 100, "items": [], "task": null}),
    );
    fx.write_json(
        &fx.data.join("mail_accept_new.json"),
        &json!({"claimed": [1005], "deleted": [], "delivered": [1005]}),
    );
    let mail_a_path = fx.data.join("mail_accept_a.json");
    fx.write_json(
        &mail_a_path,
        &json!({"claimed": [1005], "deleted": [], "delivered": [1005]}),
    );
    let mail_a_before = fs::read(&mail_a_path).unwrap();

    let ctx = fx.start().await;
    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["schema"], 2);
    let row = &mail["mails"][0];
    assert_eq!(row["mail_id"], 1005);
    assert_eq!(row["created_at_ms"], 1798398596987i64);
    assert_eq!(
        row["recipient_snapshot"]["accounts"],
        json!(["accept_a", "accept_b"])
    );
    assert_eq!(
        row["recipient_snapshot"]["resolved_at_ms"],
        1798398596987i64
    );
    assert_eq!(
        row["recipient_snapshot"]["source"],
        "migration_delivery_history"
    );
    assert_eq!(row["recipient_snapshot"]["needs_review"], false);
    assert_eq!(fs::read(&mail_a_path).unwrap(), mail_a_before);

    let owner = ctx.owner().await;
    let history = ctx.get("/api/mail", &owner).await;
    assert_eq!(history.status, StatusCode::OK);
    let newest = &history.body["deliveries"][0];
    let claims = newest["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 2);
    let a = claims.iter().find(|c| c["account"] == "accept_a").unwrap();
    assert_eq!(a["mail_id"], 1005);
    assert_eq!(a["claimed"], true);
    assert_eq!(a["delivered"], true);
    let b = claims.iter().find(|c| c["account"] == "accept_b").unwrap();
    assert_eq!(b["mail_id"], 1005);
    assert_eq!(b["claimed"], false);
    assert_eq!(b["deleted"], false);
    assert_eq!(b["delivered"], false);
    assert!(claims.iter().all(|c| c["account"] != "accept_new"));

    // Idempotent second run: no write, no backup, no new audit entry.
    let mail_bytes_before = fs::read(mail_path(&ctx.fixture)).unwrap();
    let backup_dir = ctx.fixture.bp.join("backups");
    let backups_before = fs::read_dir(&backup_dir)
        .map(|rd| rd.flatten().count())
        .unwrap_or(0);
    let audits_before = ctx
        .state
        .store
        .read_audit()
        .iter()
        .filter(|e| e.action == "mail.migrate_schema")
        .count();
    assert_eq!(audits_before, 1);
    let report = migrate_mail_file_if_needed(&ctx.state);
    assert!(!report.migrated);
    assert_eq!(fs::read(mail_path(&ctx.fixture)).unwrap(), mail_bytes_before);
    let backups_after = fs::read_dir(&backup_dir)
        .map(|rd| rd.flatten().count())
        .unwrap_or(0);
    assert_eq!(backups_before, backups_after);
    let audits_after = ctx
        .state
        .store
        .read_audit()
        .iter()
        .filter(|e| e.action == "mail.migrate_schema")
        .count();
    assert_eq!(audits_before, audits_after);
}

#[tokio::test]
async fn migration_missing_history_preserves_only_proven_accounts() {
    let fx = Fixture::new();
    fx.write_json(
        &mail_path(&fx),
        &json!({
            "schema": 1,
            "next_id": 1006,
            "mails": [schema1_wildcard_row(1005, "batch_no_history", "No History")]
        }),
    );
    // Only alice proves prior delivery through her own MailState.
    fx.write_json(
        &fx.data.join("mail_alice.json"),
        &json!({"claimed": [1005], "deleted": [], "delivered": [1005]}),
    );
    // Bob has progress files (and an empty mail file from the fixture) but no proof.
    let ctx = fx.start().await;
    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["schema"], 2);
    let row = &mail["mails"][0];
    assert_eq!(row["recipient_snapshot"]["accounts"], json!(["alice"]));
    assert_eq!(
        row["recipient_snapshot"]["source"],
        "migration_mail_state_fallback"
    );
    assert_eq!(row["recipient_snapshot"]["needs_review"], true);
    assert_eq!(
        row["recipient_snapshot"]["resolved_at_ms"],
        1798398596987i64
    );

    let owner = ctx.owner().await;
    let history = ctx.get("/api/mail", &owner).await;
    assert_eq!(history.status, StatusCode::OK);
    let warnings = history.body["migration_warnings"].as_array().unwrap();
    assert!(!warnings.is_empty());
    assert!(warnings
        .iter()
        .any(|w| w.as_str().unwrap().contains("needs review")));
    let file: AdminMailFile =
        serde_json::from_slice(&fs::read(mail_path(&ctx.fixture)).unwrap()).unwrap();
    assert!(admin_mail_visible_to(&file.mails[0], "alice"));
    assert!(!admin_mail_visible_to(&file.mails[0], "bob"));
    assert!(!admin_mail_visible_to(&file.mails[0], "qa_tester"));
    assert!(!admin_mail_visible_to(&file.mails[0], "new_account"));
}

#[tokio::test]
async fn migration_ambiguous_or_unsafe_history() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    ctx.fixture.write_json(
        &mail_path(&ctx.fixture),
        &json!({
            "schema": 1,
            "next_id": 1006,
            "mails": [schema1_wildcard_row(1005, "batch_unsafe", "Unsafe History")]
        }),
    );
    ctx.fixture.write_json(
        &ctx.fixture.data.join("blueprint").join("mail_deliveries.json"),
        &json!({
            "schema": 1,
            "deliveries": [
                delivery_row(
                    "batch_unsafe",
                    1005,
                    vec![
                        json!("accept_a"),
                        json!("bad name!"),
                        json!("../evil"),
                        json!("accept_b"),
                        json!("")
                    ],
                    true
                )
            ]
        }),
    );
    let report = migrate_mail_file_if_needed(&ctx.state);
    assert!(report.migrated);
    assert_eq!(report.delivery_history_rows, 1);
    assert_eq!(report.needs_review_rows, 1);
    assert!(report
        .warnings
        .iter()
        .any(|w| w.contains("unsafe recipient")));

    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["schema"], 2);
    let snap = &mail["mails"][0]["recipient_snapshot"];
    assert_eq!(snap["accounts"], json!(["accept_a", "accept_b"]));
    assert_eq!(snap["source"], "migration_delivery_history");
    assert_eq!(snap["needs_review"], true);

    let history = ctx.get("/api/mail", &owner).await;
    assert_eq!(history.status, StatusCode::OK);
    assert!(!history.body["migration_warnings"].as_array().unwrap().is_empty());
    assert_eq!(history.body["deliveries"][0]["needs_review"], true);
    let audits = ctx.state.store.read_audit();
    assert!(audits.iter().any(|e| e.action == "mail.migrate_schema"));
}

#[tokio::test]
async fn targeted_mail_shape_unchanged() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["alice", "bob"],
                "subject": "Targeted",
                "body": "Hello",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    assert_eq!(send.body["mail_ids"], json!([1000, 1001]));

    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["schema"], 2);
    assert_eq!(mail["next_id"], 1002);
    let mails = mail["mails"].as_array().unwrap();
    assert_eq!(mails.len(), 2);
    assert_eq!(mails[0]["account"], "alice");
    assert_eq!(mails[0]["mail_id"], 1000);
    assert!(mails[0]
        .get("recipient_snapshot")
        .map(|v| v.is_null())
        .unwrap_or(true));
    assert_eq!(mails[1]["account"], "bob");
    assert_eq!(mails[1]["mail_id"], 1001);
    assert!(mails[1]
        .get("recipient_snapshot")
        .map(|v| v.is_null())
        .unwrap_or(true));

    let history = ctx.get("/api/mail", &owner).await;
    let d = &history.body["deliveries"][0];
    assert_eq!(d["broadcast"], false);
    assert_eq!(d["recipients"], json!(["alice", "bob"]));
    assert_eq!(d["recipient_snapshot"], false);
    assert_eq!(d["needs_review"], false);
}

#[tokio::test]
async fn test_welcome_mail_writes_schema2_targeted_row() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    let draft = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome","body":"Hello new player.","attachments":[]}),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::OK, "{}", draft.raw);
    let act = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm":"ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(act.status, StatusCode::OK, "{}", act.raw);
    let test = ctx
        .send(
            "POST",
            "/api/mail/welcome/test",
            json!({"account":"alice","confirm":"SEND TEST WELCOME MAIL","source":"active"}),
            &owner,
        )
        .await;
    assert_eq!(test.status, StatusCode::OK, "{}", test.raw);
    assert!(test.body["batch_id"].as_str().unwrap().starts_with("welcome_test_"));

    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["schema"], 2);
    let mails = mail["mails"].as_array().unwrap();
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0]["account"], "alice");
    assert_eq!(mails[0]["batch_id"], test.body["batch_id"]);
    assert!(mails[0]
        .get("recipient_snapshot")
        .map(|v| v.is_null())
        .unwrap_or(true));
    assert!(!ctx
        .fixture
        .data
        .join("blueprint")
        .join("welcome_deliveries.json")
        .is_file());
}

#[tokio::test]
async fn live_notify_posts_accounts_and_token_for_send_and_welcome_test() {
    let (port, rx, handle) = spawn_mock_notify(vec![200, 200]);
    let fx = Fixture::new();
    write_text(&fx, "blueprint/.internal_notify_token", "  tok-local-123 \n");
    let mut cfg = fx.config();
    cfg.game_http_port = port;
    let state = AppState::new(cfg).await.unwrap();
    let router = build_router(state.clone());
    let ctx = TestCtx {
        fixture: fx,
        state,
        router,
    };
    let owner = ctx.owner().await;

    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["alice"],
                "subject": "Notify",
                "body": "Ping",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    let first = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(first.starts_with("POST /internal/mail/notify HTTP/1.1"), "{first}");
    assert!(first.contains("X-Tinsley-Internal-Token: tok-local-123\r\n"), "{first}");
    assert!(first.contains("\"accounts\":[\"alice\"]"), "{first}");

    // Welcome test send also notifies the recipient account.
    let draft = ctx
        .send(
            "PUT",
            "/api/mail/welcome/draft",
            json!({"sender":"Steward","subject":"Welcome","body":"Hello","attachments":[]}),
            &owner,
        )
        .await;
    assert_eq!(draft.status, StatusCode::OK, "{}", draft.raw);
    let act = ctx
        .send(
            "POST",
            "/api/mail/welcome/activate",
            json!({"confirm":"ACTIVATE WELCOME MAIL"}),
            &owner,
        )
        .await;
    assert_eq!(act.status, StatusCode::OK, "{}", act.raw);
    let test = ctx
        .send(
            "POST",
            "/api/mail/welcome/test",
            json!({"account":"alice","confirm":"SEND TEST WELCOME MAIL","source":"active"}),
            &owner,
        )
        .await;
    assert_eq!(test.status, StatusCode::OK, "{}", test.raw);
    let second = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(second.starts_with("POST /internal/mail/notify HTTP/1.1"), "{second}");
    assert!(second.contains("X-Tinsley-Internal-Token: tok-local-123\r\n"), "{second}");
    assert!(second.contains("\"accounts\":[\"alice\"]"), "{second}");
    let _ = handle.join();
}

#[tokio::test]
async fn live_notify_missing_token_and_offline_server_do_not_fail_send() {
    let ctx = Fixture::new().start().await;
    let owner = ctx.owner().await;
    // No token file: skip notify, send still succeeds and persists.
    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["alice"],
                "subject": "Offline",
                "body": "Ping",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["mails"].as_array().unwrap().len(), 1);

    // Token present but no game server listening: still succeeds.
    write_text(&ctx.fixture, "blueprint/.internal_notify_token", "tok-offline\n");
    let send2 = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["bob"],
                "subject": "Offline 2",
                "body": "Ping",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(send2.status, StatusCode::OK, "{}", send2.raw);
    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["mails"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn live_notify_403_is_best_effort() {
    let (port, rx, handle) = spawn_mock_notify(vec![403]);
    let fx = Fixture::new();
    write_text(&fx, "blueprint/.internal_notify_token", "tok-reject\n");
    let mut cfg = fx.config();
    cfg.game_http_port = port;
    let state = AppState::new(cfg).await.unwrap();
    let router = build_router(state.clone());
    let ctx = TestCtx {
        fixture: fx,
        state,
        router,
    };
    let owner = ctx.owner().await;
    let send = ctx
        .send(
            "POST",
            "/api/mail/send",
            json!({
                "recipients": ["alice"],
                "subject": "Rejected",
                "body": "Ping",
                "attachments": [],
                "confirm": "SEND"
            }),
            &owner,
        )
        .await;
    assert_eq!(send.status, StatusCode::OK, "{}", send.raw);
    let req = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(req.contains("X-Tinsley-Internal-Token: tok-reject\r\n"), "{req}");
    let mail = read_json(&mail_path(&ctx.fixture));
    assert_eq!(mail["mails"].as_array().unwrap().len(), 1);
    let _ = handle.join();
}
