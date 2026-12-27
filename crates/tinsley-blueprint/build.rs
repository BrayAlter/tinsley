//! Embed build provenance at compile time so Blueprint never reports the
//! repository's current HEAD as the running binary's build commit.
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let mut cmd = Command::new("git");
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn git_dirty() -> Option<bool> {
    let mut cmd = Command::new("git");
    cmd.args(["status", "--porcelain"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(!String::from_utf8_lossy(&out.stdout).trim().is_empty())
}

fn main() {
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/index");
    println!("cargo:rerun-if-env-changed=GIT_REFLOG_ACTION");
    let full = git(&["rev-parse", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let short = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let branch = git(&["branch", "--show-current"]).unwrap_or_else(|| "detached".into());
    let dirty = git_dirty();
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let out_dir = std::env::var("OUT_DIR").unwrap_or_default();
    let content = format!(
        "pub const BUILD_COMMIT: &str = \"{}\";\n\
         pub const BUILD_COMMIT_SHORT: &str = \"{}\";\n\
         pub const BUILD_BRANCH: &str = \"{}\";\n\
         pub const BUILD_WORKING_TREE_DIRTY: Option<bool> = {};\n\
         pub const BUILD_TIME_MS: u64 = {};\n",
        esc(&full),
        esc(&short),
        esc(&branch),
        match dirty {
            Some(true) => "Some(true)",
            Some(false) => "Some(false)",
            None => "None",
        },
        now_ms
    );
    std::fs::write(
        std::path::Path::new(&out_dir).join("build_info.rs"),
        content,
    )
    .expect("write build_info.rs");
}
