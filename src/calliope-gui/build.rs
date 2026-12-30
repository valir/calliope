//! Computes `CALLIOPE_VERSION` (`YY.MM.BBBB`) at build time.

#[path = "src/version.rs"]
mod version;

use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Every command the app registers in `generate_handler!` (src/gui.rs). A test keeps this list,
/// that macro and capabilities/main.json identical.
const COMMANDS: &[&str] = &[
    "app_version",
    "get_settings",
    "set_theme",
    "frontend_log",
    "get_repository",
    "choose_repository_root",
    "set_repository_root",
    "reset_repository_root",
    "list_tracks",
    "pick_tablature",
    "save_track",
    "delete_track",
    "update_tracks",
    "delete_tracks",
    "export_track",
    "export_tablature",
    "read_tablature",
    "get_tablature_view",
    "set_tablature_view",
    "add_tablature",
    "get_tab_sync",
    "start_tab_sync",
    "cancel_tab_sync",
    "set_tab_point",
    "set_player_hidden",
    "set_tab_zoom",
    "set_edge_ai_url",
    "set_keep_original",
    "check_edge_ai",
    "check_tools",
    "prepare_url_import",
    "start_url_import",
    "pick_import_file",
    "import_path",
    "import_directory",
    "start_stem_extraction",
    "cancel_import",
    "discard_import",
    "get_import_job",
    "watch_import",
    "open_editor",
    "close_editor",
    "get_editor",
    "watch_editor",
    "editor_play",
    "editor_lane_play",
    "editor_end_solo",
    "editor_pause",
    "editor_stop",
    "editor_seek",
    "editor_nudge",
    "editor_set_stem",
    "editor_detect",
    "editor_cancel_detect",
    "editor_tempo",
    "save_backing",
    "normalize_backing",
    "cancel_backing_save",
    "open_player",
    "close_player",
    "get_player",
    "watch_player",
    "player_select_source",
    "player_play",
    "player_pause",
    "player_seek",
    "player_nudge",
    "player_skip",
    "player_jump",
    "player_leave",
    "player_tempo",
    "player_detect_bpm",
    "player_cancel_detect",
    "player_loop",
    "player_bookmark",
    "export_info",
    "prepare_export",
    "choose_rc5_folder",
    "choose_rc500_folder",
    "prepare_loop_export",
    "choose_tascam_folder",
    "set_slow_count_in",
    "start_export",
    "cancel_export",
    "get_export",
    "watch_export",
];

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn fail(msg: &str) -> ! {
    eprintln!("error: {msg}");
    std::process::exit(1);
}

fn build_number() -> u32 {
    if let Ok(v) = std::env::var("CALLIOPE_BUILD_NUMBER") {
        return match v.trim().parse::<u32>() {
            Ok(n) if n <= 9999 => n,
            _ => fail(&format!(
                "CALLIOPE_BUILD_NUMBER must be an integer between 0 and 9999, got '{v}'"
            )),
        };
    }
    if let Some(n) = git(&["rev-list", "--count", "HEAD"]).and_then(|s| s.parse::<u32>().ok()) {
        if n > 9999 {
            fail(&format!(
                "git commit count {n} does not fit in 4 digits; set CALLIOPE_BUILD_NUMBER"
            ));
        }
        return n;
    }
    println!("cargo:warning=git commit count unavailable; using build number 0");
    0
}

fn newest_mtime(dir: &std::path::Path) -> Option<SystemTime> {
    let mut newest = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.file_name().is_some_and(|n| n == "node_modules") {
            continue;
        }
        let t = if path.is_dir() {
            newest_mtime(&path)
        } else {
            entry.metadata().ok().and_then(|m| m.modified().ok())
        };
        newest = newest.max(t);
    }
    newest
}

/// Guards against dev configuration in release builds. Returns true when a debug build
/// runs in dev mode (`TAURI_CONFIG` sets a `devUrl`), where `dist/` is not embedded.
fn dev_mode() -> bool {
    println!("cargo:rerun-if-env-changed=TAURI_CONFIG");
    let cfg = std::env::var("TAURI_CONFIG").unwrap_or_default();
    let release = std::env::var("PROFILE").is_ok_and(|p| p == "release");
    if release && (cfg.contains("devUrl") || cfg.contains("devCsp")) {
        fail(
            "dev configuration (devUrl/devCsp) must not be used in a release build; use npm run build:app",
        );
    }
    !release && cfg.contains("devUrl")
}

fn check_frontend() {
    println!("cargo:rerun-if-changed=src/ui");
    println!("cargo:rerun-if-changed=dist/index.html");
    let index = std::path::Path::new("dist/index.html");
    let Ok(built) = std::fs::metadata(index).and_then(|m| m.modified()) else {
        fail(
            "the frontend is not built (dist/index.html is missing). Build the app with: \
             npm ci && npm run build:app   (or only the frontend: npm run build)",
        );
    };
    if newest_mtime(std::path::Path::new("src/ui")).is_some_and(|t| t > built) {
        if std::env::var("PROFILE").is_ok_and(|p| p == "release") {
            fail(
                "the frontend in dist/ is out of date (src/ui is newer than dist/index.html), \
                 and a release build must embed the current frontend. Run: npm run build:app",
            );
        }
        println!(
            "cargo:warning=the frontend in dist/ is stale (src/ui is newer than dist/index.html); run: npm run build"
        );
    }
}

/// The scripted dialog picker is a test hook; it must never ship.
fn guard_e2e_hooks() {
    println!("cargo:rerun-if-env-changed=CARGO_FEATURE_E2E_HOOKS");
    let release = std::env::var("PROFILE").is_ok_and(|p| p == "release");
    if release && std::env::var_os("CARGO_FEATURE_E2E_HOOKS").is_some() {
        fail("the e2e-hooks feature must never be in a release build");
    }
}

fn main() {
    guard_e2e_hooks();
    if !dev_mode() {
        check_frontend();
    }
    println!("cargo:rerun-if-env-changed=CALLIOPE_BUILD_NUMBER");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-changed=src/version.rs");
    for p in ["HEAD", "refs/"] {
        if let Some(path) = git(&["rev-parse", "--git-path", p]) {
            println!("cargo:rerun-if-changed={path}");
        }
    }

    let secs: i64 = match std::env::var("SOURCE_DATE_EPOCH") {
        Ok(v) => v
            .trim()
            .parse()
            .unwrap_or_else(|_| fail(&format!("SOURCE_DATE_EPOCH must be an integer, got '{v}'"))),
        Err(_) => SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
    };
    let (yy, mm) = version::yymm_from_unix(secs);
    let v = version::format_version(yy, mm, build_number());
    println!("cargo:rustc-env=CALLIOPE_VERSION={v}");

    let attrs = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    if let Err(e) = tauri_build::try_build(attrs) {
        fail(&format!("tauri build failed: {e:#}"));
    }
}
