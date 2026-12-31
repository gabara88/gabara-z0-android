//! z0-updater: checks GitHub for newer releases and writes a small JSON report for the tablet
//! dashboard.
//!
//! Two independent modes (run as separate invocations — Gabara app updates and official z0
//! upstream releases are never mixed):
//!
//!   (default) upstream   — newer official z0 releases (z0, z0-Miner, z0-Wallet) from their
//!                          public Atom feeds, compared with data/installed-releases.json and
//!                          written to run/updates.json. Official releases ship x86_64 binaries
//!                          only, so the tablet cannot install them by itself: the report tells
//!                          the user when a newer release exists; the PC script
//!                          `scripts/update_android.sh` rebuilds the ARM64 binaries from the new
//!                          tag and deploys them.
//!
//!   --app                — Gabara Z0 Node application updates from a GitHub Releases
//!                          repository: run/app-update-source.txt = OWNER/REPO or a
//!                          https://github.com/OWNER/REPO URL; when the file does not exist
//!                          the default project repository (DEFAULT_APP_REPO,
//!                          gabara88/gabara-z0-android) is used. Reads the repository's releases
//!                          (the newest published, non-draft release — standard releases such as
//!                          v2.2.1, v2.2.2 and v2.3.0, with pre-releases included if published),
//!                          compares its tag with the installed version (run/app-version) and writes
//!                          run/app-updates.json including the release notes and the APK +
//!                          SHA-256 sidecar asset URLs. The dashboard downloads and verifies
//!                          the APK (SHA-256, package name, signing identity) and Android asks
//!                          the user to approve the install. Nothing is installed by this tool.
//!                          With the source cleared (an existing but empty source file) it
//!                          writes {"configured":false,...} and never touches the network.
//!                          Tests may set Z0_UPDATER_API_BASE to a loopback mock server
//!                          (http://127.0.0.1:... or http://localhost:... only; any other
//!                          value falls back to https://api.github.com).
//!
//! Usage:
//!   z0-updater [--out run/updates.json] [--installed data/installed-releases.json]
//!   z0-updater --app [--out run/app-updates.json] [--source-file run/app-update-source.txt]
//!             [--version-file run/app-version] [--source OWNER/REPO] [--current 2.2.0]

use serde_json::{json, Value};
use std::cmp::Ordering;
use std::cmp::Ordering::{Equal, Greater, Less};
use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const REPOS: &[&str] = &["z0-Network/z0", "z0-Network/z0-Miner", "z0-Network/z0-Wallet"];
/// Default Gabara app update repository (used when run/app-update-source.txt does not exist).
const DEFAULT_APP_REPO: &str = "gabara88/gabara-z0-android";

fn ver(s: &str) -> Vec<u64> {
    s.trim_start_matches('v')
        .split(|c: char| !c.is_ascii_digit())
        .filter(|x| !x.is_empty())
        .filter_map(|x| x.parse::<u64>().ok())
        .collect()
}

/// First (newest) entry of a GitHub releases Atom feed: (tag, updated, html url).
fn parse_atom(body: &str) -> Option<(String, String, String)> {
    let entry = body.split_once("<entry>")?.1;
    let entry = entry.split("</entry>").next().unwrap_or(entry);
    let href = entry.split("href=\"").nth(1)?.split('"').next()?.to_string();
    let tag = href.split("releases/tag/").nth(1)?.to_string();
    let updated = entry.split("<updated>").nth(1).and_then(|x| x.split('<').next()).unwrap_or("").to_string();
    Some((tag, updated, href))
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// --app mode: Gabara application updates
// ---------------------------------------------------------------------------------------------

/// Accept `OWNER/REPO`, `github.com/OWNER/REPO`, `https://github.com/OWNER/REPO(.git)` and the
/// repository's releases pages. Returns the normalised `OWNER/REPO`.
fn normalize_repo(raw: &str) -> Option<String> {
    let s = raw.trim().trim_end_matches('/');
    let s = s
        .strip_prefix("https://github.com/")
        .or_else(|| s.strip_prefix("http://github.com/"))
        .or_else(|| s.strip_prefix("github.com/"))
        .unwrap_or(s);
    let s = s.strip_suffix(".git").unwrap_or(s);
    let mut parts = s.split('/');
    let owner = parts.next()?;
    let repo = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    let rest_ok = rest.is_empty()
        || rest == ["releases"]
        || rest == ["releases", "latest"]
        || (rest.len() >= 3 && rest[0] == "releases" && rest[1] == "tag");
    if !rest_ok || owner.is_empty() || repo.is_empty() {
        return None;
    }
    let ok = |x: &str| x.len() <= 100 && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') && !x.starts_with('.');
    if ok(owner) && ok(repo) {
        Some(format!("{owner}/{repo}"))
    } else {
        None
    }
}

/// Parsed version: numeric core (dot separated) and optional pre-release identifiers.
#[derive(Debug, PartialEq, Eq)]
struct Ver {
    nums: Vec<u64>,
    pre: Vec<String>,
}

fn parse_ver(s: &str) -> Option<Ver> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    if s.is_empty() {
        return None;
    }
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let core = core.split('+').next().unwrap_or(core);
    // allow a 4th numeric component like 2.2.0.19 (versionCode suffix)
    let mut nums = Vec::new();
    for part in core.split('.') {
        if part.is_empty() {
            return None;
        }
        nums.push(part.parse::<u64>().ok()?);
    }
    let pre: Vec<String> = match pre {
        None => vec![],
        Some(p) => {
            let p = p.split('+').next().unwrap_or(p).to_ascii_lowercase();
            let mut out: Vec<String> = Vec::new();
            let mut cur = String::new();
            let mut cur_digit: Option<bool> = None;
            for ch in p.chars() {
                if ch == '.' || ch == '-' || ch == '_' {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                    cur_digit = None;
                    continue;
                }
                let d = ch.is_ascii_digit();
                if let Some(prev_d) = cur_digit {
                    if prev_d != d && !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                }
                cur.push(ch);
                cur_digit = Some(d);
            }
            if !cur.is_empty() {
                out.push(cur);
            }
            out
        }
    };
    Some(Ver { nums, pre })
}

fn cmp_ver(a: &Ver, b: &Ver) -> Ordering {
    let n = a.nums.len().max(b.nums.len());
    for i in 0..n {
        let x = a.nums.get(i).copied().unwrap_or(0);
        let y = b.nums.get(i).copied().unwrap_or(0);
        if x != y {
            return x.cmp(&y);
        }
    }
    match (a.pre.is_empty(), b.pre.is_empty()) {
        (true, true) => Equal,
        (true, false) => Greater, // 2.2.0 > 2.2.0-rc5
        (false, true) => Less,
        (false, false) => {
            for i in 0..a.pre.len().max(b.pre.len()) {
                match (a.pre.get(i), b.pre.get(i)) {
                    (Some(x), Some(y)) => {
                        let ord = match (x.parse::<u64>(), y.parse::<u64>()) {
                            (Ok(p), Ok(q)) => p.cmp(&q),
                            _ => x.cmp(y),
                        };
                        if ord != Equal {
                            return ord;
                        }
                    }
                    (Some(_), None) => return Greater,
                    (None, Some(_)) => return Less,
                    (None, None) => break,
                }
            }
            Equal
        }
    }
}

/// Compare two version strings (semver-like, prereleases sort before the release).
fn version_cmp(latest: &str, current: &str) -> Option<Ordering> {
    Some(cmp_ver(&parse_ver(latest)?, &parse_ver(current)?))
}

/// Installed app version from run/app-version ("2.2.0 (29)" -> "2.2.0").
fn strip_app_version(raw: &str) -> String {
    let s = raw.trim();
    let s = s.split(" (").next().unwrap_or(s);
    s.trim().trim_start_matches(['v', 'V']).to_string()
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push('…');
    out
}

fn pick_assets(assets: &[Value]) -> (Option<Value>, Option<Value>) {
    let name_of = |a: &Value| a.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let url_of = |a: &Value| a.get("browser_download_url").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut apk: Option<&Value> = None;
    for a in assets {
        let n = name_of(a).to_ascii_lowercase();
        if n.ends_with(".apk") && !url_of(a).is_empty() {
            // prefer an asset that looks like the Gabara app APK
            if apk.is_none() || n.contains("gabara") {
                apk = Some(a);
                if n.contains("gabara") {
                    break;
                }
            }
        }
    }
    let Some(apk) = apk else { return (None, None) };
    let apk_name = name_of(apk);
    let mut checksum: Option<&Value> = None;
    for a in assets {
        let n = name_of(a);
        let nl = n.to_ascii_lowercase();
        if url_of(a).is_empty() {
            continue;
        }
        if n == format!("{apk_name}.sha256") || nl == "sha256sums" || nl == "sha256sums.txt" || nl == "sha256sums.txt.sha256" {
            checksum = Some(a);
            if n == format!("{apk_name}.sha256") {
                break;
            }
        }
    }
    let asset_json = |a: &Value| json!({"name": name_of(a), "url": url_of(a), "size": a.get("size").cloned().unwrap_or(Value::Null)});
    (Some(asset_json(apk)), checksum.map(asset_json))
}

/// Build the report from the GitHub releases list JSON (`/releases?per_page=30`).
fn app_report_from_releases(releases_json: &str, source: &str, current: &str) -> Value {
    let parsed: Result<Value, _> = serde_json::from_str(releases_json);
    let arr = match parsed {
        Ok(Value::Array(a)) => a,
        Ok(_) => {
            return json!({"configured": true, "ok": false, "source": source, "current": current,
                "error": "unexpected response from GitHub (not a release list)"});
        }
        Err(e) => {
            return json!({"configured": true, "ok": false, "source": source, "current": current,
                "error": format!("invalid JSON from GitHub: {e}")});
        }
    };
    // Newest published release; drafts are ignored, prereleases are accepted.
    let rel = arr.iter().find(|r| r.get("draft").and_then(|v| v.as_bool()) != Some(true));
    let Some(rel) = rel else {
        return json!({"configured": true, "ok": true, "error": null, "source": source,
            "current": current, "latest": null, "tag": null, "update_available": false,
            "release": null, "assets": [], "apk": null, "checksum": null,
            "message": "No published releases yet"});
    };
    let tag = rel.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let latest = tag.trim_start_matches(['v', 'V']).to_string();
    let update_available = if latest.is_empty() || current.is_empty() {
        Value::Null
    } else {
        match version_cmp(&latest, current) {
            Some(Ordering::Greater) => Value::Bool(true),
            Some(_) => Value::Bool(false),
            None => Value::Null,
        }
    };
    let assets_arr: Vec<Value> = rel.get("assets").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let assets: Vec<Value> = assets_arr
        .iter()
        .map(|a| {
            json!({
                "name": a.get("name").cloned().unwrap_or(Value::Null),
                "url": a.get("browser_download_url").cloned().unwrap_or(Value::Null),
                "size": a.get("size").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    let (apk, checksum) = pick_assets(&assets_arr);
    let notes = rel.get("body").and_then(|v| v.as_str()).unwrap_or("");
    json!({
        "configured": true,
        "ok": true,
        "error": null,
        "source": source,
        "current": current,
        "latest": if latest.is_empty() { Value::Null } else { json!(latest) },
        "tag": if tag.is_empty() { Value::Null } else { json!(tag) },
        "update_available": update_available,
        "release": {
            "name": rel.get("name").and_then(|v| v.as_str()).unwrap_or(""),
            "tag": tag,
            "published_at": rel.get("published_at").cloned().unwrap_or(Value::Null),
            "html_url": rel.get("html_url").cloned().unwrap_or(Value::Null),
            "prerelease": rel.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false),
            "notes": truncate_chars(notes, 20_000),
        },
        "assets": assets,
        "apk": apk,
        "checksum": checksum,
    })
}

fn write_report(path: &str, report: &Value) {
    let text = serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".into());
    if let Some(dir) = std::path::Path::new(path).parent() {
        let _ = fs::create_dir_all(dir);
    }
    let tmp = format!("{path}.tmp");
    if fs::write(&tmp, &text).is_ok() {
        let _ = fs::rename(&tmp, path);
    }
}

/// Source selection for --app: an explicit --source wins; otherwise the source file; a missing
/// file means the default project repository, while an existing empty file means "cleared".
fn app_source_raw(source_arg: &str, source_file: &str) -> String {
    if !source_arg.is_empty() {
        return source_arg.to_string();
    }
    match fs::read_to_string(source_file) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => DEFAULT_APP_REPO.to_string(),
        Err(_) => String::new(),
    }
}

/// API base for --app: the official GitHub API, unless the test-only loopback override
/// Z0_UPDATER_API_BASE is set (http://127.0.0.1:... or http://localhost:...). Non-loopback
/// values are ignored so release metadata can never be redirected off the device by the
/// environment.
fn app_api_base() -> String {
    const DEFAULT: &str = "https://api.github.com";
    let Ok(v) = std::env::var("Z0_UPDATER_API_BASE") else { return DEFAULT.to_string() };
    let t = v.trim().trim_end_matches('/');
    let Some(rest) = t.strip_prefix("http://") else { return DEFAULT.to_string() };
    let Some((host, port)) = rest.split_once(':') else { return DEFAULT.to_string() };
    // Strict host:port only: no userinfo, path, query or fragment can slip through.
    let loopback = host == "127.0.0.1" || host == "localhost";
    let port_ok = !port.is_empty() && port.len() <= 5 && port.chars().all(|c| c.is_ascii_digit());
    if loopback && port_ok && !t.contains('@') && !t.contains('?') && !t.contains('#') && !t.contains(char::is_whitespace) {
        t.to_string()
    } else {
        DEFAULT.to_string()
    }
}

fn app_mode(args: &AppArgs) -> i32 {
    let source_raw = app_source_raw(&args.source, &args.source_file);
    let current = if !args.current.is_empty() {
        strip_app_version(&args.current)
    } else {
        strip_app_version(&fs::read_to_string(&args.version_file).unwrap_or_default())
    };
    let report;
    if source_raw.trim().is_empty() {
        // Cleared (empty source file): no network request, no error — the dashboard shows the message.
        report = json!({"configured": false, "checked_at": now_unix(), "ok": true, "error": null, "current": current});
    } else {
        match normalize_repo(&source_raw) {
            None => {
                report = json!({"configured": true, "checked_at": now_unix(), "ok": false, "current": current,
                    "source": source_raw.trim(),
                    "error": "Update source is not a GitHub repository URL (use https://github.com/OWNER/REPO)"});
            }
            Some(repo) => {
                let agent = ureq::AgentBuilder::new()
                    .timeout_connect(Duration::from_secs(8))
                    .timeout_read(Duration::from_secs(15))
                    .user_agent("gabara-z0-node-updater")
                    .build();
                let url = format!("{}/repos/{repo}/releases?per_page=30", app_api_base());
                let resp = agent
                    .get(&url)
                    .set("Accept", "application/vnd.github+json")
                    .set("X-GitHub-Api-Version", "2022-11-28")
                    .call();
                report = match resp {
                    Ok(r) => {
                        let body = r.into_string().unwrap_or_default();
                        let mut j = app_report_from_releases(&body, &repo, &current);
                        if let Value::Object(ref mut m) = j {
                            m.insert("checked_at".into(), json!(now_unix()));
                        }
                        j
                    }
                    Err(ureq::Error::Status(404, _)) => json!({"configured": true, "checked_at": now_unix(), "ok": false,
                        "source": repo, "current": current,
                        "error": "repository not found (or it is private) — check the update source URL"}),
                    Err(ureq::Error::Status(403, _)) | Err(ureq::Error::Status(429, _)) => json!({"configured": true, "checked_at": now_unix(), "ok": false,
                        "source": repo, "current": current,
                        "error": "GitHub API rate limit reached — try again later"}),
                    Err(ureq::Error::Status(code, _)) => json!({"configured": true, "checked_at": now_unix(), "ok": false,
                        "source": repo, "current": current, "error": format!("GitHub answered HTTP {code}")}),
                    Err(e) => json!({"configured": true, "checked_at": now_unix(), "ok": false,
                        "source": repo, "current": current, "error": format!("network error: {e}")}),
                };
            }
        }
    }
    write_report(&args.out, &report);
    let ok = report.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let configured = report.get("configured").and_then(|v| v.as_bool()).unwrap_or(false);
    let upd = report.get("update_available").and_then(|v| v.as_bool()).unwrap_or(false);
    println!(
        "z0-updater --app: configured={configured} ok={ok} current={current} latest={} update_available={upd}",
        report.get("latest").and_then(|v| v.as_str()).unwrap_or("-")
    );
    if let Some(e) = report.get("error").and_then(|x| x.as_str()) {
        eprintln!("z0-updater --app: {e}");
    }
    0
}

struct AppArgs {
    out: String,
    source_file: String,
    version_file: String,
    source: String,
    current: String,
}

fn main() {
    let mut app = false;
    let mut out = "/data/local/tmp/z0/run/updates.json".to_string();
    let mut installed_path = "/data/local/tmp/z0/data/installed-releases.json".to_string();
    let mut aargs = AppArgs {
        out: "/data/local/tmp/z0/run/app-updates.json".into(),
        source_file: "/data/local/tmp/z0/run/app-update-source.txt".into(),
        version_file: "/data/local/tmp/z0/run/app-version".into(),
        source: String::new(),
        current: String::new(),
    };
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--app" => app = true,
            "--out" if i + 1 < args.len() => {
                out = args[i + 1].clone();
                aargs.out = args[i + 1].clone();
                i += 1;
            }
            "--installed" if i + 1 < args.len() => {
                installed_path = args[i + 1].clone();
                i += 1;
            }
            "--source-file" if i + 1 < args.len() => {
                aargs.source_file = args[i + 1].clone();
                i += 1;
            }
            "--version-file" if i + 1 < args.len() => {
                aargs.version_file = args[i + 1].clone();
                i += 1;
            }
            "--source" if i + 1 < args.len() => {
                aargs.source = args[i + 1].clone();
                i += 1;
            }
            "--current" if i + 1 < args.len() => {
                aargs.current = args[i + 1].clone();
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }
    if app {
        std::process::exit(app_mode(&aargs));
    }

    let installed: Value = fs::read_to_string(&installed_path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null);
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(8))
        .timeout_read(Duration::from_secs(15))
        .user_agent("z0-updater (tablet)")
        .build();

    let mut items = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for repo in REPOS {
        let have = installed.get(*repo).and_then(|v| v.as_str()).unwrap_or("").to_string();
        // The public releases Atom feed of the repository (no API token, no API rate limit).
        let url = format!("https://github.com/{repo}/releases.atom");
        match agent.get(&url).call() {
            Ok(resp) => {
                let body = resp.into_string().unwrap_or_default();
                match parse_atom(&body) {
                    Some((latest, updated, html)) => {
                        let update = if have.is_empty() { None } else { Some(ver(&latest) > ver(&have)) };
                        items.push(json!({
                            "repo": repo,
                            "installed": have,
                            "latest": latest,
                            "update_available": update,
                            "published_at": updated,
                            "html_url": html,
                        }));
                    }
                    None => items.push(json!({"repo": repo, "installed": have, "latest": "(no releases)", "update_available": false})),
                }
            }
            Err(ureq::Error::Status(404, _)) => {
                // repository without releases (e.g. z0-Voter is docs only)
                items.push(json!({"repo": repo, "installed": have, "latest": "(no releases)", "update_available": false}));
            }
            Err(e) => {
                errors.push(format!("{repo}: {e}"));
                items.push(json!({"repo": repo, "installed": have, "latest": Value::Null, "update_available": Value::Null}));
            }
        }
    }
    let any_update = items.iter().any(|x| x.get("update_available").and_then(|v| v.as_bool()) == Some(true));
    let report = json!({
        "checked_at": now_unix(),
        "ok": errors.is_empty(),
        "error": if errors.is_empty() { Value::Null } else { json!(errors.join("; ")) },
        "update_available": any_update,
        "items": items,
    });
    write_report(&out, &report);
    println!("z0-updater: checked {} repos, update_available={}", REPOS.len(), any_update);
    if let Some(e) = report.get("error").and_then(|x| x.as_str()) {
        eprintln!("z0-updater: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_normalisation() {
        for (raw, want) in [
            ("owner/repo", Some("owner/repo")),
            ("  owner/repo/ ", Some("owner/repo")),
            ("https://github.com/owner/repo", Some("owner/repo")),
            ("https://github.com/owner/repo.git", Some("owner/repo")),
            ("https://github.com/owner/repo/releases", Some("owner/repo")),
            ("https://github.com/owner/repo/releases/latest", Some("owner/repo")),
            ("github.com/owner/repo", Some("owner/repo")),
            ("https://gitlab.com/owner/repo", None),
            ("https://github.com/owner", None),
            ("owner/repo/extra", None),
            ("owner/..", None),
            ("", None),
        ] {
            assert_eq!(normalize_repo(raw).as_deref(), want.as_deref(), "input {raw:?}");
        }
    }

    #[test]
    fn app_source_defaults_to_project_repo_when_file_is_missing() {
        let dir = std::env::temp_dir().join(format!("z0-updater-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing-source.txt");
        let empty = dir.join("empty-source.txt");
        let custom = dir.join("custom-source.txt");
        fs::write(&empty, "").unwrap();
        fs::write(&custom, "owner/repo\n").unwrap();
        let m = missing.to_string_lossy().to_string();
        let e = empty.to_string_lossy().to_string();
        let c = custom.to_string_lossy().to_string();
        // Missing file = default project repository; existing empty file = cleared; a saved
        // source is used as written; an explicit --source always wins.
        assert_eq!(app_source_raw("", &m), DEFAULT_APP_REPO);
        assert_eq!(app_source_raw("", &e), "");
        assert_eq!(app_source_raw("", &c), "owner/repo\n");
        assert_eq!(app_source_raw("other/repo", &e), "other/repo");
        assert_eq!(app_source_raw("other/repo", &m), "other/repo");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn version_ordering() {
        use Ordering::*;
        let c = |a: &str, b: &str| version_cmp(a, b);
        assert_eq!(c("2.2.0-rc5", "2.2.0-rc4"), Some(Greater));
        assert_eq!(c("v2.2.0-rc5", "2.2.0-rc4"), Some(Greater));
        assert_eq!(c("2.2.0", "2.2.0-rc5"), Some(Greater));
        assert_eq!(c("2.2.0-rc5", "2.2.0"), Some(Less));
        assert_eq!(c("2.2.0", "v2.2.0"), Some(Equal));
        assert_eq!(c("2.2.0-rc10", "2.2.0-rc9"), Some(Greater));
        assert_eq!(c("2.2.0-rc1", "2.2.0-rc"), Some(Greater));
        assert_eq!(c("2.10.0", "2.9.9"), Some(Greater));
        assert_eq!(c("2.2.1", "2.2.0-rc9"), Some(Greater));
        assert_eq!(c("2.2.0-rc4", "2.2.0-rc3"), Some(Greater));
        assert_eq!(c("v2.2.0-rc11", "2.2.0-rc11"), Some(Equal));
        // Official release line: 2.2.0 -> 2.2.1 -> 2.2.2 -> 2.3.0 (never backwards)
        assert_eq!(c("v2.2.0", "2.2.0"), Some(Equal));
        assert_eq!(c("v2.2.0", "2.2.0-rc11"), Some(Greater));
        assert_eq!(c("2.2.1", "2.2.0"), Some(Greater));
        assert_eq!(c("2.2.0", "2.2.1"), Some(Less));
        assert_eq!(c("2.2.2", "2.2.1"), Some(Greater));
        assert_eq!(c("2.3.0", "2.2.2"), Some(Greater));
        assert_eq!(c("v2.2.1", "v2.2.0"), Some(Greater));
        assert_eq!(c("2.2.0-rc2", "2.2.0-rc4"), Some(Less));
        assert_eq!(c("not-a-version", "2.2.0"), None);
        assert_eq!(strip_app_version("2.2.0-rc4 (18)"), "2.2.0-rc4");
        assert_eq!(strip_app_version("2.2.0 (29)\n"), "2.2.0");
        assert_eq!(strip_app_version("v2.2.0 (19)\n"), "2.2.0");
    }

    #[test]
    fn release_report_picks_newest_published_and_apk_checksum() {
        let releases = r#"[
          {"tag_name":"v2.2.1-rc1","name":"Draft","draft":true,"prerelease":true,"body":"draft","assets":[]},
          {"tag_name":"v2.2.0-rc5","name":"Gabara Z0 Node v2.2.0-rc5","draft":false,"prerelease":true,
           "published_at":"2026-12-29T10:00:00Z","html_url":"https://github.com/o/r/releases/tag/v2.2.0-rc5",
           "body":"Fixes and security notes ✓",
           "assets":[
             {"name":"OTHER-tool.zip","browser_download_url":"https://github.com/o/r/releases/download/v2.2.0-rc5/OTHER-tool.zip","size":10},
             {"name":"GabaraZ0Node-v2.2.0-rc5.apk","browser_download_url":"https://github.com/o/r/releases/download/v2.2.0-rc5/GabaraZ0Node-v2.2.0-rc5.apk","size":60324432},
             {"name":"GabaraZ0Node-v2.2.0-rc5.apk.sha256","browser_download_url":"https://github.com/o/r/releases/download/v2.2.0-rc5/GabaraZ0Node-v2.2.0-rc5.apk.sha256","size":94}
           ]},
          {"tag_name":"v2.2.0-rc4","name":"old","draft":false,"prerelease":true,"body":"old","assets":[]}
        ]"#;
        let r = app_report_from_releases(releases, "o/r", "2.2.0-rc4");
        assert_eq!(r.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("latest").and_then(|v| v.as_str()), Some("2.2.0-rc5"));
        assert_eq!(r.get("tag").and_then(|v| v.as_str()), Some("v2.2.0-rc5"));
        assert_eq!(r.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("apk").and_then(|v| v.get("name")).and_then(|v| v.as_str()), Some("GabaraZ0Node-v2.2.0-rc5.apk"));
        assert_eq!(r.get("checksum").and_then(|v| v.get("name")).and_then(|v| v.as_str()), Some("GabaraZ0Node-v2.2.0-rc5.apk.sha256"));
        assert_eq!(r.pointer("/release/notes").and_then(|v| v.as_str()), Some("Fixes and security notes ✓"));
        assert_eq!(r.pointer("/release/prerelease").and_then(|v| v.as_bool()), Some(true));
        // same version -> not an update; older -> not an update
        let r2 = app_report_from_releases(releases, "o/r", "2.2.0-rc5");
        assert_eq!(r2.get("update_available").and_then(|v| v.as_bool()), Some(false));
        let r3 = app_report_from_releases(releases, "o/r", "2.2.1");
        assert_eq!(r3.get("update_available").and_then(|v| v.as_bool()), Some(false));
        // no assets / missing checksum / empty release list / invalid JSON / API error object
        let no_assets = r#"[{"tag_name":"v2.3.0","draft":false,"assets":[]}]"#;
        let r4 = app_report_from_releases(no_assets, "o/r", "2.2.0");
        assert_eq!(r4.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert!(r4.get("apk").map(|v| v.is_null()).unwrap_or(false));
        assert!(r4.get("checksum").map(|v| v.is_null()).unwrap_or(false));
        let r5 = app_report_from_releases("[]", "o/r", "2.2.0");
        assert_eq!(r5.get("latest").map(|v| v.is_null()), Some(true));
        assert_eq!(r5.get("update_available").and_then(|v| v.as_bool()), Some(false));
        let r6 = app_report_from_releases("not json", "o/r", "2.2.0");
        assert_eq!(r6.get("ok").and_then(|v| v.as_bool()), Some(false));
        let r7 = app_report_from_releases(r#"{"message":"API rate limit exceeded"}"#, "o/r", "2.2.0");
        assert_eq!(r7.get("ok").and_then(|v| v.as_bool()), Some(false));
        // SHA256SUMS fallback for the checksum asset
        let sums = r#"[{"tag_name":"v2.3.0","draft":false,"assets":[
            {"name":"GabaraZ0Node-v2.3.0.apk","browser_download_url":"https://example/a.apk","size":1},
            {"name":"SHA256SUMS","browser_download_url":"https://example/SHA256SUMS","size":1}]}]"#;
        let r8 = app_report_from_releases(sums, "o/r", "2.2.0");
        assert_eq!(r8.get("checksum").and_then(|v| v.get("name")).and_then(|v| v.as_str()), Some("SHA256SUMS"));
        // Simulated standard (non-prerelease) release, as the official channel publishes it.
        let official = |tag: &str, name: &str, prerelease: bool, size: u64| {
            format!(
                "[{{\"tag_name\":\"{tag}\",\"name\":\"{name}\",\"draft\":false,\"prerelease\":{prerelease},\"published_at\":\"2026-12-30T03:00:00Z\",\"html_url\":\"https://github.com/gabara88/gabara-z0-android/releases/tag/{tag}\",\"body\":\"Notes for {name}\",\"assets\":[{{\"name\":\"GabaraZ0Node-{tag}-release.apk\",\"browser_download_url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/{tag}/GabaraZ0Node-{tag}-release.apk\",\"size\":{size}}},{{\"name\":\"GabaraZ0Node-{tag}-release.apk.sha256\",\"browser_download_url\":\"https://github.com/gabara88/gabara-z0-android/releases/download/{tag}/GabaraZ0Node-{tag}-release.apk.sha256\",\"size\":103}}]}}]"
            )
        };
        let o0 = app_report_from_releases(&official("v2.2.0", "Gabara Z0 Android v2.2.0", false, 57732018), "gabara88/gabara-z0-android", "2.2.0");
        assert_eq!(o0.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(o0.get("latest").and_then(|v| v.as_str()), Some("2.2.0"));
        assert_eq!(o0.get("tag").and_then(|v| v.as_str()), Some("v2.2.0"));
        assert_eq!(o0.get("update_available").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(o0.pointer("/release/prerelease").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(o0.pointer("/release/name").and_then(|v| v.as_str()), Some("Gabara Z0 Android v2.2.0"));
        assert_eq!(o0.pointer("/apk/name").and_then(|v| v.as_str()), Some("GabaraZ0Node-v2.2.0-release.apk"));
        assert_eq!(o0.pointer("/apk/size").and_then(|v| v.as_f64()), Some(57732018.0));
        assert_eq!(o0.pointer("/checksum/name").and_then(|v| v.as_str()), Some("GabaraZ0Node-v2.2.0-release.apk.sha256"));
        // Simulated future standard releases: offered forward, never as a downgrade.
        let o1 = app_report_from_releases(&official("v2.2.1", "Gabara Z0 Android v2.2.1", false, 57733000), "gabara88/gabara-z0-android", "2.2.0");
        assert_eq!(o1.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(o1.pointer("/apk/name").and_then(|v| v.as_str()), Some("GabaraZ0Node-v2.2.1-release.apk"));
        assert_eq!(o1.pointer("/apk/size").and_then(|v| v.as_f64()), Some(57733000.0));
        let o0_after = app_report_from_releases(&official("v2.2.0", "Gabara Z0 Android v2.2.0", false, 57732018), "gabara88/gabara-z0-android", "2.2.1");
        assert_eq!(o0_after.get("update_available").and_then(|v| v.as_bool()), Some(false));
        let o2 = app_report_from_releases(&official("v2.2.2", "Gabara Z0 Android v2.2.2", false, 57734000), "gabara88/gabara-z0-android", "2.2.1");
        assert_eq!(o2.get("update_available").and_then(|v| v.as_bool()), Some(true));
        let o3 = app_report_from_releases(&official("v2.3.0", "Gabara Z0 Android v2.3.0", false, 58000000), "gabara88/gabara-z0-android", "2.2.2");
        assert_eq!(o3.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(o3.pointer("/apk/size").and_then(|v| v.as_f64()), Some(58000000.0));
    }
}
