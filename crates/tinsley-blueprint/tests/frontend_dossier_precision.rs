//! Frontend precision coverage for the PostgreSQL dossier wire shape.
//!
//! Bundles a tiny probe around the real `normalizePlayerDetail` and equipment
//! render components with the project's own esbuild dependency, then runs it
//! through Node so identifiers cross an actual browser-compatible `JSON.parse`
//! and React server render. Skips cleanly when Node or web/node_modules is not
//! installed.

use serde_json::{json, Value};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

const PROBE: &str = r#"
import * as React from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { normalizePlayerDetail } from "./src/normalize.ts";
import {
  EquipmentReference,
  CharacterEquipmentList,
  CharacterTechnicalDetails,
} from "./src/components/EquipmentBits.tsx";

(async () => {
const input = JSON.parse(await new Promise((resolve, reject) => {
  let data = "";
  process.stdin.setEncoding("utf8");
  process.stdin.on("data", (chunk) => (data += chunk));
  process.stdin.on("end", () => resolve(data));
  process.stdin.on("error", reject);
}));

const rawChar = input.characters?.[0] ?? {};
const detail = normalizePlayerDetail(input);
const ch = detail.characters?.[0] ?? null;
const html = ch
  ? renderToStaticMarkup(
      React.createElement(
        "div",
        null,
        React.createElement(EquipmentReference, {
          label: "Motive stone",
          reference: ch.motive,
          rawId: ch.motive_uniq_id,
          kind: "motive",
        }),
        React.createElement(CharacterEquipmentList, { equipment: ch.equipment }),
        React.createElement(CharacterTechnicalDetails, {
          instId: ch.inst_id,
          characterId: ch.character_id,
          motiveUniqId: ch.motive_uniq_id,
          motive: ch.motive,
          equipment: ch.equipment,
        }),
      ),
    )
  : "";

console.log(
  JSON.stringify({
    raw_parsed_motive: rawChar.motive_uniq_id ?? null,
    raw_parsed_equipment: rawChar.equipment?.[0]?.uniq_id ?? null,
    inst_id: ch?.inst_id ?? null,
    motive_uniq_id: ch?.motive_uniq_id ?? null,
    skin_id: ch?.skin_id ?? null,
    motive_uniq: ch?.motive?.uniq_id ?? null,
    motive_name: ch?.motive?.name ?? null,
    motive_status: ch?.motive?.status ?? null,
    motive_verified: ch?.motive?.verified ?? null,
    equip_uniq: ch?.equipment?.[0]?.uniq_id ?? null,
    equip_name: ch?.equipment?.[0]?.name ?? null,
    equip_verified: ch?.equipment?.[0]?.verified ?? null,
    html,
  }),
);
})().catch((err) => { console.error(err); process.exit(1); });
"#;

fn web_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("web")
}

fn node_available() -> bool {
    Command::new("node")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn build_probe() -> Option<PathBuf> {
    let web = web_dir();
    let esbuild = web.join("node_modules/esbuild/bin/esbuild");
    if !esbuild.is_file() || !node_available() {
        eprintln!("SKIP: frontend dossier probe requires node and web/node_modules/esbuild");
        return None;
    }
    let out = std::env::temp_dir().join(format!(
        "tinsley_bp_dossier_probe_{}_{}_{}.cjs",
        std::process::id(),
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed),
        tinsley_blueprint::util::now_ms()
    ));
    let mut child = Command::new("node")
        .current_dir(&web)
        .arg(&esbuild)
        .arg("--bundle")
        .arg("--format=cjs")
        .arg("--platform=node")
        .arg("--loader=tsx")
        .arg("--sourcefile=probe.tsx")
        .arg(format!("--outfile={}", out.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn esbuild probe");
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(PROBE.as_bytes())
        .expect("write probe source");
    let result = child.wait_with_output().expect("esbuild wait");
    assert!(
        result.status.success(),
        "esbuild probe failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Some(out)
}

fn run_probe(bundle: &PathBuf, payload: &Value) -> Value {
    let mut child = Command::new("node")
        .arg(bundle)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn node probe");
    let text = serde_json::to_vec(payload).unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(&text)
        .expect("write probe payload");
    let output = child.wait_with_output().expect("node probe wait");
    assert!(
        output.status.success(),
        "node probe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("probe JSON output")
}

#[test]
fn frontend_renders_true_collision_pair_ids_exactly() {
    let Some(bundle) = build_probe() else { return };
    let payload = json!({
        "account": "bpfxprobe",
        "database_mode": true,
        "characters": [{
            "inst_id": "1234001001",
            "character_id": "1001",
            "level": 10,
            "break_level": 2,
            "motive_uniq_id": "9007199254740995",
            "skin_id": "9007199254740997",
            "motive": {
                "status": "equipped",
                "uniq_id": "9007199254740995",
                "kind": "motive",
                "item_id": "12053003",
                "name": "Test Motive Stone",
                "icon_url": null,
                "level": 20,
                "rarity": 5,
                "verified": true,
                "resolved": true,
                "source": "game.v_player_unique_items",
                "metadata": {"owner_uid": "1234001001"}
            },
            "equipment": [{
                "status": "equipped",
                "uniq_id": "9007199254740997",
                "kind": "equipment",
                "item_id": "72205015",
                "name": "Test Equipment Blade",
                "icon_url": null,
                "level": null,
                "rarity": 4,
                "verified": true,
                "resolved": true,
                "source": "game.v_player_unique_items",
                "metadata": {"owner_uid": "1234001001"}
            }]
        }]
    });
    let out = run_probe(&bundle, &payload);
    let _ = std::fs::remove_file(&bundle);
    assert_eq!(out["inst_id"], "1234001001");
    assert_eq!(out["motive_uniq_id"], "9007199254740995");
    assert_eq!(out["skin_id"], "9007199254740997");
    assert_eq!(out["motive_uniq"], "9007199254740995");
    assert_eq!(out["motive_name"], "Test Motive Stone");
    assert_eq!(out["motive_status"], "equipped");
    assert_eq!(out["motive_verified"], true);
    assert_eq!(out["equip_uniq"], "9007199254740997");
    assert_eq!(out["equip_name"], "Test Equipment Blade");
    assert_eq!(out["equip_verified"], true);
    let html = out["html"].as_str().unwrap_or("");
    assert!(html.contains("Test Motive Stone"), "html: {html}");
    assert!(html.contains("Test Equipment Blade"), "html: {html}");
    assert!(html.contains("Verified"), "html: {html}");
    assert!(html.contains("Technical IDs"), "html: {html}");
    // Raw IDs stay available in the collapsed technical details.
    assert!(html.contains("1234001001"), "html: {html}");
    assert!(html.contains("9007199254740995"), "html: {html}");
    assert!(html.contains("9007199254740997"), "html: {html}");
    assert!(html.contains("12053003"), "html: {html}");
    assert!(html.contains("72205015"), "html: {html}");
    assert!(
        !html.contains("9007199254740996"),
        "rounded collision value must never render: {html}"
    );
}

#[test]
fn frontend_rejects_unsafe_numeric_id_fallbacks() {
    let Some(bundle) = build_probe() else { return };
    // Emit JSON *numbers* for the collision pair. JavaScript JSON.parse rounds
    // both to 9007199254740996; the normalizer must reject them, not stringify
    // the rounded value as if it were the persisted identifier.
    let raw = r#"{"characters":[{
        "inst_id":"1234001001","character_id":"1001","level":10,"break_level":0,
        "motive_uniq_id":9007199254740995,"skin_id":9007199254740997,
        "motive":{"status":"equipped","uniq_id":9007199254740995,"kind":"motive","item_id":12053003,"name":"Test Motive Stone","level":20,"rarity":5,"verified":true,"resolved":true,"metadata":{"owner_uid":9007199254740995}},
        "equipment":[{"status":"equipped","uniq_id":9007199254740997,"kind":"equipment","item_id":72205015,"name":"Test Equipment Blade","rarity":4,"verified":true,"resolved":true,"metadata":{"owner_uid":9007199254740997}}]
    }]}"#;
    let payload: Value = serde_json::from_str(raw).unwrap();
    let out = run_probe(&bundle, &payload);
    let _ = std::fs::remove_file(&bundle);
    // Sanity: the parsed JSON numbers truly collide in JavaScript.
    assert_eq!(out["raw_parsed_motive"], 9007199254740996u64);
    assert_eq!(out["raw_parsed_equipment"], 9007199254740996u64);
    assert_eq!(out["raw_parsed_motive"], out["raw_parsed_equipment"]);
    // Normalized wire identifiers reject the unsafe numbers instead of
    // presenting the rounded collision value as a real ID.
    assert_eq!(out["motive_uniq_id"], Value::Null);
    assert_eq!(out["skin_id"], Value::Null);
    assert_eq!(out["motive_uniq"], Value::Null);
    assert_eq!(out["equip_uniq"], Value::Null);
    let html = out["html"].as_str().unwrap_or("");
    assert!(
        !html.contains("9007199254740996"),
        "unsafe rounded ID leaked into rendered dossier: {html}"
    );
}
