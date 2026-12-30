use std::fs;
use std::path::{Path, PathBuf};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The repository root (workspace): `target/`, `docs/`, `specs/` and the workspace Cargo.toml.
fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn tauri_conf_points_at_frontend() {
    let text = fs::read_to_string(root().join("tauri.conf.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["build"]["frontendDist"], "dist");
    assert_eq!(v["productName"], "calliope-gui");
    assert_eq!(v["app"]["windows"].as_array().unwrap().len(), 1);
}

#[test]
fn tauri_conf_has_strict_csp() {
    let text = fs::read_to_string(root().join("tauri.conf.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let csp = v["app"]["security"]["csp"]
        .as_str()
        .expect("csp must be a string");
    assert!(csp.contains("default-src 'self'"));
    assert!(csp.contains("object-src 'none'"));
    assert!(!csp.contains("unsafe-inline"));
    assert!(!csp.contains("unsafe-eval"));
}

#[test]
fn index_html_has_no_inline_code() {
    let html = fs::read_to_string(root().join("src/ui/index.html")).unwrap();
    for part in html.split("<script").skip(1) {
        let tag = &part[..part.find('>').unwrap()];
        assert!(tag.contains("src="), "inline <script> found: <script{tag}>");
    }
    assert!(!html.contains("<style"));
    assert!(!html.contains("style="));
}

fn conf() -> serde_json::Value {
    let text = fs::read_to_string(root().join("tauri.conf.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn window_config_has_min_size_and_title() {
    let v = conf();
    let w = &v["app"]["windows"][0];
    assert_eq!(w["title"], "calliope");
    assert_eq!(w["minWidth"], 1024);
    assert_eq!(w["minHeight"], 640);
    assert_eq!(w["visible"], false);
}

#[test]
fn tauri_conf_has_no_dev_settings() {
    let v = conf();
    assert!(
        v["build"].get("devUrl").is_none(),
        "devUrl belongs in tauri.dev.conf.json"
    );
    assert!(
        v["app"]["security"].get("devCsp").is_none(),
        "devCsp belongs in tauri.dev.conf.json"
    );
}

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "node_modules") {
                continue;
            }
            walk(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn files_under(dir: &Path, ext: &str) -> Vec<std::path::PathBuf> {
    let mut all = Vec::new();
    walk(dir, &mut all);
    all.retain(|p| p.extension().is_some_and(|e| e == ext));
    all
}

#[test]
fn no_static_style_attributes_in_svelte() {
    for f in files_under(&root().join("src/ui"), "svelte") {
        let text = fs::read_to_string(&f).unwrap();
        assert!(
            !text.contains("style=\"") && !text.contains("style='"),
            "static style attribute in {} (blocked by CSP; use classes or style: directives)",
            f.display()
        );
    }
}

#[test]
fn dist_has_no_inline_code() {
    let html =
        fs::read_to_string(root().join("dist/index.html")).expect("run `npm run build` first");
    for part in html.split("<script").skip(1) {
        let tag = &part[..part.find('>').unwrap()];
        assert!(
            tag.contains("src="),
            "inline <script> in dist/index.html: <script{tag}>"
        );
    }
    assert!(!html.contains("<style"));
    assert!(!html.contains("style="));
}

fn strip_css_comments(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find("/*") {
        out.push_str(&rest[..i]);
        rest = match rest[i + 2..].find("*/") {
            Some(j) => &rest[i + 2 + j + 2..],
            None => "",
        };
    }
    out.push_str(rest);
    out
}

#[test]
fn dist_assets_are_local() {
    let dist = root().join("dist");
    let html = fs::read_to_string(dist.join("index.html")).expect("run `npm run build` first");
    assert!(!html.contains("http://") && !html.contains("https://"));
    for f in files_under(&dist, "css") {
        let css = strip_css_comments(&fs::read_to_string(&f).unwrap());
        let compact: String = css
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
            .collect();
        for bad in [
            "url(http",
            "url(//",
            "url(data:",
            "@importhttp",
            "@import//",
            "@importurl(http",
            "@importurl(//",
        ] {
            assert!(!compact.contains(bad), "{} contains `{bad}`", f.display());
        }
    }
    assert!(
        !files_under(&dist.join("assets"), "woff2").is_empty(),
        "no .woff2 font under dist/assets"
    );
}

fn dev_conf() -> serde_json::Value {
    let text = fs::read_to_string(root().join("tauri.dev.conf.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

fn parse_csp(csp: &str) -> std::collections::BTreeMap<String, std::collections::BTreeSet<String>> {
    csp.split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(|d| {
            let mut it = d.split_whitespace();
            let name = it.next().unwrap().to_string();
            (name, it.map(str::to_string).collect())
        })
        .collect()
}

#[test]
fn production_csp_has_no_dev_relaxations() {
    let text = fs::read_to_string(root().join("tauri.conf.json")).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let csp = v["app"]["security"]["csp"].as_str().unwrap();
    for bad in ["unsafe-inline", "unsafe-eval", "ws:", "localhost:5173"] {
        assert!(!csp.contains(bad), "production CSP contains {bad}");
    }
    for key in ["devUrl", "devCsp", "beforeDevCommand"] {
        assert!(
            !text.contains(key),
            "tauri.conf.json must not contain {key}"
        );
    }
}

#[test]
fn dev_csp_is_minimal_and_separate() {
    let dev = dev_conf();
    assert_eq!(dev["build"]["devUrl"], "http://localhost:5173");
    assert!(
        dev["app"]["security"].get("csp").is_none(),
        "dev overlay must not override csp"
    );
    let dev_csp = dev["app"]["security"]["devCsp"]
        .as_str()
        .expect("devCsp must be a string");
    assert!(!dev_csp.contains("unsafe-eval"));
    let prod = conf();
    let mut expected = parse_csp(prod["app"]["security"]["csp"].as_str().unwrap());
    expected
        .get_mut("style-src")
        .unwrap()
        .insert("'unsafe-inline'".into());
    expected
        .get_mut("connect-src")
        .unwrap()
        .insert("ws://localhost:5173".into());
    assert_eq!(parse_csp(dev_csp), expected);
}

#[test]
fn e2e_hooks_feature_is_never_default_or_in_release_scripts() {
    let cargo = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let features = &cargo[cargo.find("[features]").expect("[features] section")..];
    assert!(features.contains("e2e-hooks = []"));
    if let Some(i) = features
        .lines()
        .position(|l| l.trim_start().starts_with("default"))
    {
        let start: usize = features.lines().take(i).map(|l| l.len() + 1).sum();
        let rest = &features[start..];
        let list = &rest[..rest.find(']').expect("default list end")];
        assert!(
            !list.contains("e2e-hooks"),
            "e2e-hooks must not be a default feature"
        );
    }
    let pkg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root().join("package.json")).unwrap()).unwrap();
    for name in ["app", "build:app", "build"] {
        let s = pkg["scripts"][name].as_str().unwrap();
        assert!(
            !s.contains("e2e-hooks"),
            "script {name} must not use e2e-hooks: {s}"
        );
    }
}

fn names_between(text: &str, start: &str, end: &str) -> std::collections::BTreeSet<String> {
    let s = text.find(start).expect("start marker") + start.len();
    let e = s + text[s..].find(end).expect("end marker");
    text[s..e]
        .split(',')
        .map(|n| {
            n.trim()
                .trim_matches('"')
                .rsplit("::")
                .next()
                .unwrap()
                .to_string()
        })
        .filter(|n| !n.is_empty())
        .collect()
}

#[test]
fn handler_list_build_list_and_capability_agree() {
    let gui = fs::read_to_string(root().join("src/gui.rs")).unwrap();
    let handlers = names_between(&gui, "generate_handler![", "]");
    let build = fs::read_to_string(root().join("build.rs")).unwrap();
    let commands = names_between(&build, "const COMMANDS: &[&str] = &[", "];");
    let cap: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root().join("capabilities/main.json")).unwrap())
            .unwrap();
    let perms: Vec<&str> = cap["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .collect();
    let allow: std::collections::BTreeSet<String> = perms
        .iter()
        .map(|p| {
            p.strip_prefix("allow-")
                .expect("only allow-* entries")
                .replace('-', "_")
        })
        .collect();
    assert_eq!(perms.len(), allow.len(), "duplicate permission");
    assert!(handlers.len() >= 26);
    assert_eq!(handlers, commands, "generate_handler! vs build.rs COMMANDS");
    assert_eq!(
        handlers, allow,
        "generate_handler! vs capabilities/main.json"
    );
    assert_eq!(cap["windows"], serde_json::json!(["main"]));
    assert_eq!(cap["local"], true);
    for p in perms {
        // only Calliope's own `allow-*` commands: no core or plugin permission at all
        assert!(p.starts_with("allow-") && !p.contains(':'), "{p}");
        for bad in ["core:", "dialog:", "fs:", "event:", "shell:", "http:"] {
            assert!(!p.contains(bad), "{p}");
        }
    }
    assert!(cap.get("remote").is_none());
}

/// Names declared in the given tables of a Cargo.toml (simple `name = ...` lines).
fn cargo_dependency_names(toml: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut in_deps = false;
    for line in toml.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_deps = matches!(
                line,
                "[dependencies]" | "[build-dependencies]" | "[dev-dependencies]"
            ) || (line.starts_with("[target.") && line.ends_with(".dependencies]"));
        } else if in_deps && !line.is_empty() && !line.starts_with('#') {
            if let Some((name, _)) = line.split_once('=') {
                names.push(name.trim().to_string());
            }
        }
    }
    names
}

#[test]
fn licence_record_lists_every_direct_dependency() {
    let record = fs::read_to_string(repo().join("docs/licences.md")).expect("docs/licences.md");
    let gui_toml = fs::read_to_string(root().join("Cargo.toml")).unwrap();
    let mut names = cargo_dependency_names(&gui_toml);
    assert!(
        names.len() >= 8,
        "Cargo.toml parsing found too few dependencies: {names:?}"
    );
    // Every workspace member's manifest too (the `members = [...]` list of the workspace root).
    let workspace_toml = fs::read_to_string(repo().join("Cargo.toml")).unwrap();
    let members = names_between(&workspace_toml, "members = [", "]");
    assert!(
        members.len() >= 3,
        "workspace members not found: {members:?}"
    );
    for m in &members {
        let toml = fs::read_to_string(repo().join(m).join("Cargo.toml"))
            .unwrap_or_else(|e| panic!("{m}/Cargo.toml: {e}"));
        let member_names = cargo_dependency_names(&toml);
        assert!(
            !member_names.is_empty(),
            "no dependencies parsed in {m}/Cargo.toml"
        );
        names.extend(member_names);
    }
    for n in ["libc", "ureq", "tiny_http"] {
        assert!(
            names.iter().any(|x| x == n),
            "member dependency {n} not found by the parser"
        );
    }
    let pkg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root().join("package.json")).unwrap()).unwrap();
    for section in ["dependencies", "devDependencies"] {
        names.extend(pkg[section].as_object().unwrap().keys().cloned());
    }
    let missing: Vec<_> = names
        .iter()
        .filter(|n| !record.contains(&format!("`{n}`")))
        .collect();
    assert!(
        missing.is_empty(),
        "docs/licences.md is missing: {missing:?}"
    );
}

#[test]
fn dist_ships_the_inter_font_licence() {
    let src =
        fs::read_to_string(root().join("node_modules/@fontsource-variable/inter/LICENSE")).unwrap();
    let shipped = fs::read_to_string(root().join("dist/licenses/Inter-OFL-1.1.txt"))
        .expect("dist/licenses/Inter-OFL-1.1.txt missing; run `npm run build` first");
    assert_eq!(shipped, src);
    assert!(shipped.contains("SIL OPEN FONT LICENSE Version 1.1"));
}

/// The tablature's music font is bundled with its licence; alphaTab's sound fonts are not.
#[test]
fn dist_ships_the_bravura_font_and_licence_and_no_sound_font() {
    let dist = root().join("dist");
    assert!(
        files_under(&dist.join("assets"), "woff2").iter().any(|p| p
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("Bravura")),
        "no Bravura font under dist/assets; run `npm run build` first"
    );
    let src = fs::read_to_string(
        root().join("node_modules/@coderline/alphatab/dist/font/Bravura-OFL.txt"),
    )
    .unwrap();
    let shipped = fs::read_to_string(dist.join("licenses/Bravura-OFL-1.1.txt"))
        .expect("dist/licenses/Bravura-OFL-1.1.txt missing; run `npm run build` first");
    assert_eq!(shipped, src);
    assert!(shipped.contains("SIL OPEN FONT LICENSE Version 1.1"));
    for ext in ["sf2", "sf3"] {
        let found = files_under(&dist, ext);
        assert!(found.is_empty(), "sound font in dist: {found:?}");
    }
}

/// Every third-party crate linked into calliope-gui (normal dependencies, host platform) and the
/// main bundled npm packages must be listed in the notices file the build embeds, with licence texts.
#[test]
fn dist_ships_third_party_notices_for_every_linked_crate() {
    let notices = fs::read_to_string(root().join("dist/licenses/THIRD-PARTY-NOTICES.txt"))
        .expect("dist/licenses/THIRD-PARTY-NOTICES.txt missing; run `npm run build` first");
    let rustc = std::process::Command::new("rustc")
        .arg("-vV")
        .output()
        .expect("run rustc -vV");
    let host = String::from_utf8(rustc.stdout).unwrap();
    let host = host
        .lines()
        .find_map(|l| l.strip_prefix("host: "))
        .unwrap()
        .to_string();
    let out = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--filter-platform",
            &host,
        ])
        .current_dir(root())
        .output()
        .expect("run cargo metadata");
    assert!(
        out.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let members = meta["workspace_members"].as_array().unwrap();
    let packages = meta["packages"].as_array().unwrap();
    let nodes = meta["resolve"]["nodes"].as_array().unwrap();
    let start = packages
        .iter()
        .find(|p| p["name"] == "calliope-gui")
        .unwrap()["id"]
        .clone();
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = vec![start];
    while let Some(id) = todo.pop() {
        if !seen.insert(id.to_string()) {
            continue;
        }
        let node = nodes.iter().find(|n| n["id"] == id).unwrap();
        for d in node["deps"].as_array().unwrap() {
            if d["dep_kinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k["kind"].is_null())
            {
                todo.push(d["pkg"].clone());
            }
        }
    }
    let mut missing = Vec::new();
    for p in packages
        .iter()
        .filter(|p| seen.contains(&p["id"].to_string()) && !members.contains(&p["id"]))
    {
        let line = format!(
            "\n{} {}  [",
            p["name"].as_str().unwrap(),
            p["version"].as_str().unwrap()
        );
        if !notices.contains(&line) {
            missing.push(line.trim().to_string());
        }
    }
    assert!(
        missing.is_empty(),
        "crates missing from THIRD-PARTY-NOTICES.txt: {missing:?}"
    );
    for needle in ["signalsmith-stretch", "Geraint Luff", "Signalsmith Audio"] {
        assert!(
            notices.contains(needle),
            "{needle} missing from the notices"
        );
    }
    assert!(seen.len() > 100, "suspiciously few crates: {}", seen.len());
    for pkg in [
        "@tauri-apps/api",
        "@fontsource-variable/inter",
        "svelte",
        "bits-ui",
        "tailwindcss",
    ] {
        assert!(
            notices.contains(&format!("\n{pkg} ")),
            "npm package {pkg} missing from the notices"
        );
    }
    for text in [
        "Apache License",
        "Permission is hereby granted",
        "Mozilla Public License Version 2.0",
        "SIL OPEN FONT LICENSE",
    ] {
        assert!(
            notices.contains(text),
            "licence text {text:?} missing from the notices"
        );
    }
}

/// Names of the packages reachable from `start` through normal, build and dev dependencies.
fn reachable_packages(meta: &serde_json::Value, start: &str) -> std::collections::BTreeSet<String> {
    let nodes = meta["resolve"]["nodes"].as_array().unwrap();
    let packages = meta["packages"].as_array().unwrap();
    let name_of = |id: &str| -> String {
        packages.iter().find(|p| p["id"] == id).unwrap()["name"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let start_id = packages
        .iter()
        .find(|p| p["name"] == start)
        .unwrap_or_else(|| panic!("no package {start}"))["id"]
        .as_str()
        .unwrap()
        .to_string();
    let mut seen = std::collections::BTreeSet::new();
    let mut todo = vec![start_id];
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let node = nodes.iter().find(|n| n["id"] == id.as_str()).unwrap();
        for d in node["deps"].as_array().unwrap() {
            todo.push(d["pkg"].as_str().unwrap().to_string());
        }
    }
    seen.iter().map(|id| name_of(id)).collect()
}

#[test]
fn server_side_crates_stay_separate_from_the_gui() {
    let out = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--locked",
            "--all-features",
        ])
        .current_dir(root())
        .output()
        .expect("run cargo metadata");
    assert!(
        out.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let members: Vec<&str> = meta["packages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| {
            meta["workspace_members"]
                .as_array()
                .unwrap()
                .contains(&p["id"])
        })
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert!(
        members.contains(&"calliope-gui") && members.contains(&"calliope-lib"),
        "{members:?}"
    );

    let is_ui = |n: &str| n.starts_with("tauri") || n.starts_with("gtk") || n.starts_with("webkit");
    // calliope-stems is added by a later task; check it as soon as it exists.
    for krate in ["calliope-lib", "calliope-stems", "calliope-tabsync"] {
        if !members.contains(&krate) {
            assert_eq!(
                krate, "calliope-stems",
                "{krate} must be a workspace member"
            );
            continue;
        }
        let bad: Vec<_> = reachable_packages(&meta, krate)
            .into_iter()
            .filter(|n| is_ui(n))
            .collect();
        assert!(
            bad.is_empty(),
            "{krate} must not depend on the GUI stack: {bad:?}"
        );
    }
    let gui = reachable_packages(&meta, "calliope-gui");
    assert!(
        !gui.contains("calliope-stems"),
        "calliope-gui must not depend on calliope-stems"
    );
    assert!(!reachable_packages(&meta, "calliope-lib").contains("calliope-gui"));
    assert!(!reachable_packages(&meta, "calliope-tabsync").contains("calliope-gui"));
    for server in ["tiny_http", "hyper", "axum", "actix-web", "warp"] {
        assert!(
            !reachable_packages(&meta, "calliope-lib").contains(server),
            "calliope-lib must not contain an HTTP server ({server})"
        );
    }
}

#[test]
fn cpal_backend_is_only_named_in_audio_out_and_gui() {
    let mut files = files_under(&root().join("src"), "rs");
    files.extend(files_under(&root().join("tests"), "rs"));
    for f in files {
        let name = f.file_name().unwrap().to_str().unwrap().to_string();
        let in_src = f.starts_with(root().join("src"));
        if (in_src && (name == "audio_out.rs" || name == "gui.rs")) || name == "frontend.rs" {
            continue;
        }
        let text = fs::read_to_string(&f).unwrap();
        assert!(
            !text.contains("CpalBackend"),
            "{} must not name CpalBackend",
            f.display()
        );
    }
}

#[test]
fn project_licence_is_mpl_2_0() {
    let cargo = fs::read_to_string(repo().join("Cargo.toml")).unwrap();
    assert!(
        cargo
            .lines()
            .any(|l| l.starts_with("package.license = \"MPL-2.0\"")),
        "root Cargo.toml must set package.license = \"MPL-2.0\""
    );
    let pkg: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(root().join("package.json")).unwrap()).unwrap();
    assert_eq!(pkg["license"], "MPL-2.0");
    let licence = fs::read(repo().join("LICENSE")).unwrap();
    assert!(licence.starts_with(b"Mozilla Public License Version 2.0"));
    let template = fs::read(root().join("licence-templates/MPL-2.0.txt")).unwrap();
    assert!(
        licence == template,
        "LICENSE must equal licence-templates/MPL-2.0.txt byte for byte"
    );
    let apache = fs::read_to_string(root().join("licence-templates/Apache-2.0.txt")).unwrap();
    assert!(apache.trim_start().starts_with("Apache License"));
}
