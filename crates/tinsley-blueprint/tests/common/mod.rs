//! Shared test fixtures and HTTP helpers. Everything lives in temp dirs; the
//! repository data/ directory is never touched.

#![allow(dead_code)]

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tinsley_blueprint::config::Config;
use tinsley_blueprint::{build_router, AppState};
use tower::ServiceExt;

static COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap_or(46000)
}

pub const OWNER_PW: &str = "ownerpass123";

pub struct Fixture {
    pub root: PathBuf,
    pub data: PathBuf,
    pub bp: PathBuf,
    pub repo: PathBuf,
    pub web: PathBuf,
}

impl Fixture {
    pub fn new() -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "tinsley_bp_test_{}_{}_{}",
            std::process::id(),
            tinsley_blueprint::util::now_ms(),
            id
        ));
        let data = root.join("data");
        let bp = data.join("blueprint");
        let repo = root.join("repo");
        let web = root.join("web");
        fs::create_dir_all(&data).unwrap();
        fs::create_dir_all(&bp).unwrap();
        fs::create_dir_all(repo.join("docs").join("reports")).unwrap();
        fs::create_dir_all(repo.join("docs").join("blueprint")).unwrap();
        fs::create_dir_all(repo.join("recordings").join("official")).unwrap();
        fs::create_dir_all(&web).unwrap();
        let fx = Self {
            root,
            data,
            bp,
            repo,
            web,
        };
        fx.write_base_data();
        fx
    }

    pub fn write_json(&self, path: &Path, v: &Value) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(path, serde_json::to_vec_pretty(v).unwrap()).unwrap();
    }

    fn write_base_data(&self) {
        let progression = json!({
            "schema": 1,
            "items": {
                "1": {"id":1,"show_type":1,"use_type":9,"rare":3,"hold_limit":999999},
                "101": {"id":101,"show_type":2,"use_type":8,"rare":5,"hold_limit":10,"param":[101]},
                "5001": {"id":5001,"show_type":20,"use_type":0,"rare":4,"hold_limit":99},
                "5002": {"id":5002,"show_type":20,"use_type":0,"rare":2,"hold_limit":99},
                "6001": {"id":6001,"show_type":4,"use_type":0,"rare":1,"hold_limit":99},
                "6002": {"id":6002,"show_type":4,"use_type":0,"rare":2,"hold_limit":99},
                "12053003": {"id":12053003,"show_type":7,"use_type":0,"rare":5,"hold_limit":99,"name":"Test Motive Stone"},
                "72205015": {"id":72205015,"show_type":20,"use_type":0,"rare":4,"hold_limit":99,"name":"Test Equipment Blade"},
                "770001": {"id":770001,"show_type":1,"use_type":9,"rare":5,"hold_limit":999999}
            },
            "money": {"1": {"money_type":1,"item_id":1,"premium":0}},
            "characters": {"101": {"id":101,"rare_type":4}},
            "motives": {"12053003": {"id":12053003}}
        });
        self.write_json(&self.data.join("progression.json"), &progression);
        let items = json!({
            "1": {"show_type":1,"rare":3},
            "101": {"show_type":2,"rare":5},
            "5001": {"show_type":20,"rare":4},
            "5002": {"show_type":20,"rare":2},
            "6001": {"show_type":4,"rare":1},
            "6002": {"show_type":4,"rare":2},
            "12053003": {"show_type":7,"rare":5},
            "72205015": {"show_type":20,"rare":4},
            "770001": {"show_type":1,"rare":5}
        });
        self.write_json(&self.data.join("items.json"), &items);
        let tasks = json!({
            "tasks": {
                "100": {"task_type":1,"steps":["1001","1002"],"next":[200],"reward":0,"active":1},
                "200": {"task_type":1,"steps":["2001"],"next":[],"reward":0,"active":1}
            },
            "steps": {
                "1001": {"task_id":100,"task_type":1,"actions":["100101","100102","100103"],"fail_action":0,"rollback_step":0},
                "1002": {"task_id":100,"task_type":1,"actions":["100201"],"fail_action":0,"rollback_step":0},
                "2001": {"task_id":200,"task_type":1,"actions":["200101"],"fail_action":0,"rollback_step":0}
            },
            "actions": {
                "100101": {"task_type":1,"step_id":"1001","necessary":true,"target_type":0,"server_target_type":0,"client_param1":"","client_param2":"","client_param3":"","client_param4":"","server_param1":"5001","server_param2":"1","server_param3":"","map_id":100},
                "100102": {"task_type":1,"step_id":"1001","necessary":true,"target_type":0,"server_target_type":54,"client_param1":"","client_param2":"","client_param3":"","client_param4":"","server_param1":"101","server_param2":"1","server_param3":"0","map_id":100},
                "100103": {"task_type":1,"step_id":"1001","necessary":false,"target_type":0,"server_target_type":54,"client_param1":"","client_param2":"","client_param3":"","client_param4":"","server_param1":"200","server_param2":"1","server_param3":"1","map_id":100},
                "100201": {"task_type":1,"step_id":"1002","necessary":true,"target_type":0,"server_target_type":17,"client_param1":"","client_param2":"","client_param3":"","client_param4":"","server_param1":"3001216","server_param2":"2","server_param3":"","map_id":100},
                "200101": {"task_type":1,"step_id":"2001","necessary":true,"target_type":0,"server_target_type":20,"client_param1":"","client_param2":"","client_param3":"","client_param4":"","server_param1":"91001","server_param2":"1","server_param3":"","map_id":100}
            }
        });
        self.write_json(&self.data.join("tasks.json"), &tasks);

        // Real-ish accounts.
        let progress_alice = json!({
            "role_id": 12345,
            "gender": 1,
            "role_name": "Alice",
            "second_role_name": "Alice2",
            "named": true,
            "map_id": 100001001001u64,
            "task": {
                "task_id": 100,
                "task_type": 1,
                "step_idx": 0,
                "progress": [[100101, 1]],
                "finished": []
            },
            "items": [[5001, 2], [1, 100]]
        });
        self.write_json(&self.data.join("progress_alice.json"), &progress_alice);
        let prog_alice = json!({
            "stamina": 42,
            "wallet": {"1": 1000, "2": 50},
            "team_level": 12,
            "team_exp": 50,
            "world_level": 2,
            "accepted_tasks": [200],
            "completed_tasks": [999],
            "side_tasks": {"200": {"task_id":200,"task_type":1,"step_idx":0,"progress":[],"finished":[],"subquest":false}},
            "chars": {"1234001001": {"level":10,"exp":0,"break_level":2,"claimed_break_lvs":[],"motive_uniq_id":9007199254740993u64,"skin_id":0}},
            "motives": {
                "9007199254740993": {
                    "uniq_id": 9007199254740993u64,
                    "motive_id": 12053003,
                    "level": 20,
                    "exp": 0,
                    "refine": 5,
                    "break_level": 1,
                    "lock_state": false,
                    "claim_time": 0,
                    "skin_id": 0,
                    "owner": 1234001001u64
                }
            },
            "equipment": {
                "9007199254740995": {
                    "uid": 9007199254740995u64,
                    "tid": 72205015,
                    "owner_uid": 1234001001u64,
                    "is_lock": false,
                    "refine": [0, 0, 0],
                    "enchant_slots": [],
                    "enchant_candidate": 0,
                    "total_enchant": 0
                }
            },
            "tracked_tasks": [[100, 1, 100]],
            "temp_team": {"allocations": {}},
            "profile": {"role_name": "Alice"}
        });
        self.write_json(&self.data.join("prog_alice.json"), &prog_alice);
        self.write_json(
            &self.data.join("progress_alice_chars.json"),
            &json!([1001]),
        );
        self.write_json(
            &self.data.join("progress_alice_team.json"),
            &json!({"slot":1,"members":[[1234001001u64,1001,[[1,5001,1]]]]}),
        );
        self.write_json(
            &self.data.join("mail_alice.json"),
            &json!({"claimed":[],"deleted":[],"delivered":[]}),
        );

        self.write_json(
            &self.data.join("progress_bob.json"),
            &json!({
                "role_id": 67890,
                "gender": 2,
                "role_name": "Bob",
                "second_role_name": "Bob2",
                "named": true,
                "map_id": 100001001002u64,
                "task": {"task_id":200,"task_type":1,"step_idx":0,"progress":[],"finished":[]},
                "items": [[6001, 1]]
            }),
        );
        self.write_json(
            &self.data.join("prog_bob.json"),
            &json!({"wallet":{"1":10},"team_level":1,"team_exp":0,"world_level":1,"completed_tasks":[],"chars":{},"side_tasks":{}}),
        );
        self.write_json(
            &self.data.join("mail_bob.json"),
            &json!({"claimed":[],"deleted":[],"delivered":[]}),
        );

        // Synthetic fixture account.
        self.write_json(
            &self.data.join("progress_qa_tester.json"),
            &json!({"role_id": 1, "map_id": 100, "task": null, "items": []}),
        );
        self.write_json(
            &self.data.join("prog_qa_tester.json"),
            &json!({"wallet":{},"team_level":1,"world_level":1,"completed_tasks":[],"chars":{},"side_tasks":{}}),
        );

        // Repo docs fixtures.
        let registry = "# Consolidated evidence blocker registry\n\n| Severity | System | Affected | Exact missing mechanism | Existing evidence | Why speculation is required | Additional evidence needed | Alpha impact |\n|---|---|---|---|---|---|---|---|\n| P0 | Cross-task wait variant | 80712, 80715 | Meaning of type54 p2=1,p3=0 | Official capture proves p3=1 only | Unknown referenced task state | Official capture of p3=0 | Blocks 17 direct quests |\n| P2 | Scene predicates | Types23/33/37/43 | Exact scene event that satisfies each authored wait | Rows known | Authored step shape does not prove event | Normal-play sequence | Particular scene paths pending |\n";
        fs::write(self.repo.join("docs").join("EVIDENCE-BLOCKER-REGISTRY.md"), registry).unwrap();
        let compat = json!({
            "schema_version": 1,
            "counts": {"tasks": 2},
            "server_target_types": {
                "0": {"status":"not_applicable_client_driven"},
                "20": {"status":"implemented_auto_tested"},
                "17": {"status":"insufficient_evidence"},
                "54": {"status":"partially_implemented"}
            }
        });
        self.write_json(&self.repo.join("docs").join("reports").join("quest-compatibility-report.json"), &compat);
        fs::write(self.repo.join("docs").join("blueprint").join("API-CONTRACT.md"), "# contract\n").unwrap();
        fs::write(self.repo.join("recordings").join("official").join("rec1.wav"), b"RIFFtest").unwrap();
    }

    pub fn config(&self) -> Config {
        let dist = self.web.join("dist");
        let mut cfg = Config::test(&self.data, &self.bp, &dist, &self.repo);
        cfg.bootstrap_password = Some(OWNER_PW.to_string());
        cfg.game_gate_port = free_port();
        cfg.game_http_port = free_port();
        cfg.recorder_gate_port = free_port();
        cfg.recorder_http_port = free_port();
        cfg
    }

    pub async fn start(self) -> TestCtx {
        let cfg = self.config();
        let state = AppState::new(cfg).await.unwrap();
        let router = build_router(state.clone());
        TestCtx {
            fixture: self,
            state,
            router,
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub struct TestCtx {
    pub fixture: Fixture,
    pub state: Arc<AppState>,
    pub router: Router,
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
    pub raw: String,
}

impl Resp {
    pub fn error_code(&self) -> Option<String> {
        self.body
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(|c| c.as_str())
            .map(|s| s.to_string())
    }
    pub fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string())
    }
}

#[derive(Clone)]
pub struct Session {
    pub cookie: String,
    pub csrf: String,
    pub user: Value,
}

impl TestCtx {
    /// Restart the Blueprint AppState/router on the same fixture data
    /// directory. Existing sessions are cleared, so callers log in again.
    pub async fn restart(&mut self) {
        let state = AppState::new(self.state.cfg.clone()).await.unwrap();
        self.router = build_router(state.clone());
        self.state = state;
    }

    pub async fn raw_request(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
        cookie: Option<&str>,
        csrf: Option<&str>,
        xff: Option<&str>,
    ) -> Resp {
        let mut b = Request::builder().method(Method::from_bytes(method.as_bytes()).unwrap()).uri(uri);
        if let Some(c) = cookie {
            b = b.header("cookie", format!("bp_session={c}"));
        }
        if let Some(t) = csrf {
            b = b.header("x-csrf-token", t);
        }
        if let Some(ip) = xff {
            b = b.header("x-forwarded-for", ip);
        }
        let body = match body {
            Some(v) => {
                b = b.header("content-type", "application/json");
                Body::from(serde_json::to_vec(&v).unwrap())
            }
            None => Body::empty(),
        };
        let req = b.body(body).unwrap();
        let resp = self.router.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let headers = resp.headers().clone();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let raw = String::from_utf8_lossy(&bytes).into_owned();
        let parsed = serde_json::from_str(&raw).unwrap_or(Value::Null);
        Resp {
            status,
            headers,
            body: parsed,
            raw,
        }
    }

    pub async fn get(&self, uri: &str, sess: &Session) -> Resp {
        self.raw_request("GET", uri, None, Some(&sess.cookie), None, None).await
    }

    pub async fn send(&self, method: &str, uri: &str, body: Value, sess: &Session) -> Resp {
        self.raw_request(method, uri, Some(body), Some(&sess.cookie), Some(&sess.csrf), None)
            .await
    }

    pub async fn login_raw(&self, user: &str, pw: &str, xff: Option<&str>) -> Resp {
        self.raw_request(
            "POST",
            "/api/auth/login",
            Some(json!({"username": user, "password": pw})),
            None,
            None,
            xff,
        )
        .await
    }

    pub async fn login(&self, user: &str, pw: &str) -> Session {
        let r = self.login_raw(user, pw, None).await;
        assert_eq!(r.status, StatusCode::OK, "login failed: {}", r.raw);
        let set_cookie = r.header("set-cookie").expect("set-cookie header");
        let cookie = set_cookie
            .split(';')
            .next()
            .unwrap()
            .trim_start_matches("bp_session=")
            .to_string();
        Session {
            cookie,
            csrf: r.body["csrf_token"].as_str().unwrap().to_string(),
            user: r.body["user"].clone(),
        }
    }

    pub async fn owner(&self) -> Session {
        self.login("owner", OWNER_PW).await
    }

    pub async fn enable_dev(&self, sess: &Session) -> Session {
        let r = self
            .send(
                "POST",
                "/api/auth/developer-mode",
                json!({"enable": true, "password": OWNER_PW}),
                sess,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "dev mode failed: {}", r.raw);
        // Same session id, developer_mode changed in server-side session.
        sess.clone()
    }

    pub async fn create_admin(&self, owner: &Session, username: &str, pw: &str, role: &str) -> Session {
        let r = self
            .send(
                "POST",
                "/api/admins",
                json!({"username": username, "password": pw, "role": role}),
                owner,
            )
            .await;
        assert_eq!(r.status, StatusCode::OK, "create admin failed: {}", r.raw);
        self.login(username, pw).await
    }
}
