//! `tinsley-db`: small operational CLI for the Tinsley database.
//!
//! Commands:
//!   tinsley-db migrate        [--url <database-url>] [--max-connections N]
//!   tinsley-db health         [--url <database-url>] [--max-connections N]
//!   tinsley-db schema-version [--url <database-url>]
//!
//! URL resolution (never printed): `--url`, then `TINSLEY_MIGRATOR_DATABASE_URL`
//! (migrate only), then `TINSLEY_DATABASE_URL`.

use std::process::ExitCode;
use std::str::FromStr;

use serde_json::json;
use tinsley_store::{expected_schema_version, run_migrations, AccountId, Store, StoreConfig};
use uuid::Uuid;

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|a| a == flag)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn resolve_url(args: &[String], command: &str) -> Result<String, String> {
    if let Some(url) = arg_value(args, "--url") {
        return Ok(url);
    }
    if command == "migrate" || command == "g3-import-state" {
        if let Ok(url) = std::env::var("TINSLEY_MIGRATOR_DATABASE_URL") {
            if !url.trim().is_empty() {
                return Ok(url);
            }
        }
    }
    if let Ok(url) = std::env::var("TINSLEY_DATABASE_URL") {
        if !url.trim().is_empty() {
            return Ok(url);
        }
    }
    Err(format!(
        "no database url: pass --url or set {}",
        if command == "migrate" || command == "g3-import-state" {
            "TINSLEY_MIGRATOR_DATABASE_URL / TINSLEY_DATABASE_URL"
        } else {
            "TINSLEY_DATABASE_URL"
        }
    ))
}

fn max_connections(args: &[String]) -> Result<u32, String> {
    match arg_value(args, "--max-connections") {
        None => Ok(4),
        Some(v) => v
            .parse::<u32>()
            .map(|n| n.max(1))
            .map_err(|_| "--max-connections must be a positive integer".to_string()),
    }
}

fn usage() -> String {
    "usage: tinsley-db <migrate|health|schema-version|g3-import-state> [--url <url>] [--max-connections N]\n\
     \n       tinsley-db g3-import-state --account-id UUID --file envelope.json --import-run UUID \\\n\
       --source-sha256 HEX [--source-file NAME] [--url <url>] [--max-connections N]"
        .to_string()
}

#[tokio::main]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(command) = args.first().cloned() else {
        eprintln!("{}", usage());
        return ExitCode::from(2);
    };
    let url = match resolve_url(&args, &command) {
        Ok(u) => u,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };

    match command.as_str() {
        "migrate" => match run_migrations(&url).await {
            Ok(report) => {
                println!(
                    "{}",
                    json!({
                        "command": "migrate",
                        "from_version": report.from_version,
                        "to_version": report.to_version,
                        "expected_version": report.expected_version,
                        "applied_versions": report.applied_versions,
                        "already_current": report.already_current,
                    })
                );
                if report.to_version == report.expected_version {
                    ExitCode::SUCCESS
                } else {
                    eprintln!(
                        "error: schema version {} does not match expected {}",
                        report.to_version, report.expected_version
                    );
                    ExitCode::from(1)
                }
            }
            Err(e) => {
                eprintln!("migrate failed: {e}");
                ExitCode::from(1)
            }
        },
        "health" => {
            let max = match max_connections(&args) {
                Ok(n) => n,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(2);
                }
            };
            let config = StoreConfig::default().with_max_connections(max);
            match Store::connect(&url, config).await {
                Ok(store) => match store.health().await {
                    Ok(h) => {
                        println!(
                            "{}",
                            json!({
                                "command": "health",
                                "ok": h.ok,
                                "server_version": h.server_version,
                                "schema_version": h.schema_version,
                                "expected_schema_version": h.expected_schema_version,
                                "schema_ok": h.schema_ok,
                            })
                        );
                        if h.ok {
                            ExitCode::SUCCESS
                        } else {
                            ExitCode::from(1)
                        }
                    }
                    Err(e) => {
                        eprintln!("health check failed: {e}");
                        ExitCode::from(1)
                    }
                },
                Err(e) => {
                    eprintln!("connect failed: {e}");
                    ExitCode::from(1)
                }
            }
        }
        "schema-version" => {
            let config = StoreConfig::default().with_max_connections(1);
            match Store::connect(&url, config).await {
                Ok(store) => {
                    let applied = store.schema_version().await;
                    let expected = expected_schema_version();
                    match applied {
                        Ok(v) => {
                            println!(
                                "{}",
                                json!({
                                    "command": "schema-version",
                                    "schema_version": v,
                                    "expected_schema_version": expected,
                                    "match": v == expected,
                                })
                            );
                            if v == expected {
                                ExitCode::SUCCESS
                            } else {
                                ExitCode::from(1)
                            }
                        }
                        Err(e) => {
                            eprintln!("schema version check failed: {e}");
                            ExitCode::from(1)
                        }
                    }
                }
                Err(e) => {
                    eprintln!("connect failed: {e}");
                    ExitCode::from(1)
                }
            }
        }
        "g3-import-state" => {
            let required = |flag: &str| -> Result<String, String> {
                arg_value(&args, flag).ok_or_else(|| format!("missing required {flag}"))
            };
            let account_s = match required("--account-id") {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(2);
                }
            };
            let account_id = match AccountId::from_str(&account_s) {
                Ok(a) => a,
                Err(_) => {
                    eprintln!("error: --account-id must be a UUID");
                    return ExitCode::from(2);
                }
            };
            let file = match required("--file") {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(2);
                }
            };
            let run_s = match required("--import-run") {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(2);
                }
            };
            let import_run = match Uuid::parse_str(&run_s) {
                Ok(u) => u,
                Err(_) => {
                    eprintln!("error: --import-run must be a UUID");
                    return ExitCode::from(2);
                }
            };
            let source_sha256 = match required("--source-sha256") {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(2);
                }
            };
            let source_file = arg_value(&args, "--source-file");
            let envelope: serde_json::Value = match std::fs::read_to_string(&file)
                .map_err(|e| format!("cannot read envelope file: {e}"))
                .and_then(|s| serde_json::from_str(&s).map_err(|e| format!("invalid envelope JSON: {e}")))
            {
                Ok(v) => v,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(2);
                }
            };
            let max = match max_connections(&args) {
                Ok(n) => n,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::from(2);
                }
            };
            let config = StoreConfig::default().with_max_connections(max);
            match Store::connect(&url, config).await {
                Ok(store) => match store
                    .import_account_state(
                        account_id,
                        &envelope,
                        import_run,
                        &source_sha256,
                        source_file.as_deref(),
                    )
                    .await
                {
                    Ok(revision) => {
                        println!(
                            "{}",
                            json!({
                                "command": "g3-import-state",
                                "ok": true,
                                "account_id": account_id.to_string(),
                                "revision": revision.value(),
                                "source_sha256": source_sha256.to_ascii_lowercase(),
                                "source_file": source_file,
                            })
                        );
                        ExitCode::SUCCESS
                    }
                    Err(e) => {
                        eprintln!("g3-import-state failed: {e}");
                        ExitCode::from(1)
                    }
                },
                Err(e) => {
                    eprintln!("connect failed: {e}");
                    ExitCode::from(1)
                }
            }
        }
        other => {
            eprintln!("unknown command: {other}\n{}", usage());
            ExitCode::from(2)
        }
    }
}
