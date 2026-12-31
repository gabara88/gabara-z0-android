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
//!                          gabara88/gabara-z0-android) is used. Reads the repository's releases,
//!                          ignores drafts and selects the HIGHEST semantic version among all
//!                          published releases (cmp_ver; equal versions tie-break by the later
//!                          published_at) — not simply the newest-created entry. Tags accept an
//!                          optional `android-` prefix (any case) and an optional `v`/`V`
//!                          (vX.Y.Z, X.Y.Z, android-vX.Y.Z, pre-releases like v4.0.0-rc1);
//!                          a release tag needs at least a major.minor core, and a year-like
//!                          first component (date/CalVer tags such as 2026-12-31 or 2026.12.31)
//!                          is not a version; unparsable tags are excluded and listed in
//!                          ignored_tags. A release is classified as a pre-release when GitHub
//!                          marks it prerelease OR its tag carries a pre-release suffix (a
//!                          release whose tag carries a pre-release suffix is treated as a
//!                          pre-release too); that one classification decides whether a stable
//!                          installation is offered it and is reported as release.prerelease.
//!                          A stable installation is offered stable (non-prerelease) releases
//!                          only when any exist (when only pre-releases are published and the
//!                          newest is newer, it is reported as prerelease_only and never
//!                          offered); an installed pre-release considers every candidate.
//!                          The selected tag is compared with the installed version
//!                          (run/app-version). When the installed version cannot be read as a
//!                          version, or no published release tag can be read as a version,
//!                          update_available is null and version_error explains why (never
//!                          reported as up to date); when some tags parse and others do not,
//!                          the parsed ones are compared and the others are listed in
//!                          ignored_tags.
//!                          Writes run/app-updates.json including the release notes and the
//!                          APK + SHA-256 sidecar asset URLs (additive diagnostic fields:
//!                          version_error, ignored_tags, candidates, prerelease_only, message).
//!                          The dashboard downloads and verifies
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

/// Strip the project's optional tag prefixes: `android-` (any case) then `v`/`V`.
fn strip_tag_prefix(s: &str) -> &str {
    let s = s.trim();
    let rest = match s.get(..8) {
        Some(p) if p.eq_ignore_ascii_case("android-") => &s[8..],
        _ => s,
    };
    rest.trim_start_matches(['v', 'V'])
}

/// Release tag or installed version: v3.1.0, 3.1.0, android-v3.1.0, v4.0.0-rc1.
///
/// Stricter than the permissive `parse_ver` (which the upstream Atom comparison keeps using):
/// a release version needs at least a `major.minor` core, and a year-like first component
/// (>= 1000) is rejected so date/CalVer tags such as `2026-12-31`, `2026.12.31` or
/// `android-2026-12-31` are ignored instead of outranking real semver releases.
fn parse_tag_ver(tag: &str) -> Option<Ver> {
    let s = strip_tag_prefix(tag);
    if s.is_empty() {
        return None;
    }
    let ver = parse_ver(s)?;
    if ver.nums.len() < 2 || ver.nums[0] >= 1000 {
        return None;
    }
    Some(ver)
}

/// One published (non-draft) release whose tag parsed as a version.
struct ReleaseCand<'a> {
    rel: &'a Value,
    tag: String,
    ver: Ver,
    prerelease: bool,
    published: String,
}

fn published_key(r: &Value) -> String {
    r.get("published_at").and_then(|v| v.as_str()).unwrap_or("").trim().to_string()
}

/// a preferred over b: higher version; equal versions -> later published_at; else keep b.
fn cand_better(a: &ReleaseCand, b: &ReleaseCand) -> bool {
    match cmp_ver(&a.ver, &b.ver) {
        Greater => true,
        Less => false,
        Equal => a.published > b.published,
    }
}

/// Compare two version strings (semver-like, prereleases sort before the release; both accept
/// the optional tag prefixes handled by `parse_tag_ver`).
fn version_cmp(latest: &str, current: &str) -> Option<Ordering> {
    Some(cmp_ver(&parse_tag_ver(latest)?, &parse_tag_ver(current)?))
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
    // Every published (non-draft) release whose tag parses as a version is a candidate; drafts
    // are always ignored and unparsable tags are excluded and listed in ignored_tags.
    let mut cands: Vec<ReleaseCand> = Vec::new();
    let mut ignored: Vec<String> = Vec::new();
    let mut non_draft = 0usize;
    for r in &arr {
        if r.get("draft").and_then(|v| v.as_bool()) == Some(true) {
            continue;
        }
        non_draft += 1;
        let tag = r.get("tag_name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        match parse_tag_ver(&tag) {
            Some(ver) => {
                // One classification for every consumer (prefer_stable, prerelease_only,
                // release.prerelease): GitHub's prerelease flag OR a pre-release tag suffix
                // (v4.0.0-rc1). Conservative, so a stable tag mistakenly flagged prerelease on
                // GitHub is withheld from stable installations, and an unflagged rc tag is too.
                let tag_pre = !ver.pre.is_empty();
                cands.push(ReleaseCand {
                    rel: r,
                    tag,
                    ver,
                    published: published_key(r),
                    prerelease: r.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false) || tag_pre,
                });
            }
            None => ignored.push(if tag.is_empty() { "(empty tag)".into() } else { tag }),
        }
    }
    if non_draft == 0 {
        // Drafts only or [] -> unchanged meaning: nothing has been published yet.
        return json!({"configured": true, "ok": true, "error": null, "source": source, "current": current,
            "latest": null, "tag": null, "update_available": false, "release": null, "assets": [], "apk": null,
            "checksum": null, "version_error": null, "ignored_tags": [], "candidates": 0,
            "prerelease_only": false, "message": "No published releases yet"});
    }
    let cur_ver = parse_tag_ver(current);
    let mut reasons: Vec<String> = Vec::new();
    if cur_ver.is_none() {
        reasons.push(if current.trim().is_empty() {
            "installed version could not be read (run/app-version is missing or empty)".into()
        } else {
            format!("installed version '{current}' could not be read as a version")
        });
    }
    if cands.is_empty() {
        let list = ignored.iter().map(|t| format!("'{t}'")).collect::<Vec<_>>().join(", ");
        reasons.push(format!(
            "release tag{} {} could not be read as a version",
            if ignored.len() == 1 { "" } else { "s" },
            list
        ));
    }
    // Highest semantic version wins (cmp_ver, then later published_at). A stable installation
    // prefers non-prerelease candidates when any exist; an installed pre-release considers all.
    // Candidate.prerelease is true when GitHub marks the release prerelease OR its tag carries a
    // pre-release suffix, so prefer_stable, the prerelease_only branch and release.prerelease
    // all use that single flag.
    let inst_is_pre = cur_ver.as_ref().map(|v| !v.pre.is_empty()).unwrap_or(false);
    let prefer_stable = !inst_is_pre && cands.iter().any(|c| !c.prerelease);
    let mut best: Option<&ReleaseCand> = None;
    for c in cands.iter().filter(|c| !prefer_stable || !c.prerelease) {
        if best.map(|b| cand_better(c, b)).unwrap_or(true) {
            best = Some(c);
        }
    }
    let version_error: Option<String> =
        if reasons.is_empty() { None } else { Some(format!("could not compare versions: {}", reasons.join("; "))) };
    let mut update_available = Value::Null;
    let mut prerelease_only = false;
    let mut message: Option<String> = version_error.clone();
    if let (Some(sel), Some(cur)) = (best, cur_ver.as_ref()) {
        let newer = version_cmp(&sel.tag, current) == Some(Greater);
        if newer && sel.prerelease && cur.pre.is_empty() {
            // Only pre-releases exist and one is newer: not offered to a stable installation.
            prerelease_only = true;
            update_available = Value::Bool(false);
            message = Some(format!(
                "Only pre-release versions are newer ({}); pre-releases are not offered to a stable installation",
                sel.tag
            ));
        } else {
            update_available = Value::Bool(newer);
        }
    }
    // best None -> latest/tag/release null, assets [], apk/checksum null (only unparsable tags).
    let (latest_opt, tag_opt, release_val, assets, apk, checksum) = match best {
        Some(c) => {
            let rel = c.rel;
            let latest = strip_tag_prefix(&c.tag).to_string();
            let tag = c.tag.clone();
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
            let release_val = json!({
                "name": rel.get("name").and_then(|v| v.as_str()).unwrap_or(""),
                "tag": tag,
                "published_at": rel.get("published_at").cloned().unwrap_or(Value::Null),
                "html_url": rel.get("html_url").cloned().unwrap_or(Value::Null),
                "prerelease": c.prerelease,
                "notes": truncate_chars(notes, 20_000),
            });
            (json!(latest), json!(tag), release_val, assets, apk, checksum)
        }
        None => (Value::Null, Value::Null, Value::Null, Vec::new(), None, None),
    };
    json!({
        "configured": true,
        "ok": true,
        "error": null,
        "source": source,
        "current": current,
        "latest": latest_opt,
        "tag": tag_opt,
        "update_available": update_available,
        "release": release_val,
        "assets": assets,
        "apk": apk,
        "checksum": checksum,
        "version_error": version_error,
        "ignored_tags": ignored,
        "candidates": cands.len(),
        "prerelease_only": prerelease_only,
        "message": message,
    })
}

/// WP4 F145: the report is written to a per-process, per-write temp name and renamed over the
/// final path, so the 12 h automatic check (NodeService) and a manual check (POST
/// /api/app-update/check) running at the same time can never truncate or overwrite each other's
/// temp file; the last complete report wins and the JSON is always parseable.
fn write_report(path: &str, report: &Value) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let text = serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".into());
    if let Some(dir) = std::path::Path::new(path).parent() {
        if !dir.as_os_str().is_empty() {
            let _ = fs::create_dir_all(dir);
        }
    }
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = format!("{path}.tmp-{}-{seq}", std::process::id());
    if fs::write(&tmp, &text).is_ok() {
        if fs::rename(&tmp, path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
    } else {
        let _ = fs::remove_file(&tmp);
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
    // true / false / null (null = the versions could not be compared, see version_error)
    let upd = match report.get("update_available") {
        Some(Value::Bool(true)) => "true",
        Some(Value::Bool(false)) => "false",
        _ => "null",
    };
    println!(
        "z0-updater --app: configured={configured} ok={ok} current={current} latest={} update_available={upd}",
        report.get("latest").and_then(|v| v.as_str()).unwrap_or("-")
    );
    if let Some(e) = report.get("error").and_then(|x| x.as_str()) {
        eprintln!("z0-updater --app: {e}");
    }
    if let Some(e) = report.get("version_error").and_then(|x| x.as_str()) {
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

    // ---- WP2 C4 (F097/F098): release selection and comparison-failure reporting ----------------
    fn rel_json(tag: &str, name: &str, draft: bool, prerelease: bool, published: &str, with_apk: bool) -> String {
        let assets = if with_apk {
            format!(
                r#"[{{"name":"GabaraZ0Node-{tag}-release.apk","browser_download_url":"https://example.test/{tag}/GabaraZ0Node-{tag}-release.apk","size":57733000}},{{"name":"GabaraZ0Node-{tag}-release.apk.sha256","browser_download_url":"https://example.test/{tag}/GabaraZ0Node-{tag}-release.apk.sha256","size":103}}]"#
            )
        } else {
            "[]".to_string()
        };
        format!(
            r#"{{"tag_name":"{tag}","name":"{name}","draft":{draft},"prerelease":{prerelease},"published_at":"{published}","html_url":"https://github.com/o/r/releases/tag/{tag}","body":"Notes for {name}","assets":{assets}}}"#
        )
    }
    fn rel_list(items: &[String]) -> String {
        format!("[{}]", items.join(","))
    }

    #[test]
    fn release_selection_uses_highest_version_not_list_order() {
        // GitHub lists releases in creation order: v3.0.2 has the later published_at, but the
        // highest semantic version (v3.0.3) must win regardless of list order.
        let releases = rel_list(&[
            rel_json("v3.0.2", "Gabara Z0 Android v3.0.2", false, false, "2026-12-31T09:00:00Z", true),
            rel_json("v3.0.3", "Gabara Z0 Android v3.0.3", false, false, "2026-12-30T09:00:00Z", true),
        ]);
        let r = app_report_from_releases(&releases, "o/r", "3.0.1");
        assert_eq!(r.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("latest").and_then(|v| v.as_str()), Some("3.0.3"));
        assert_eq!(r.get("tag").and_then(|v| v.as_str()), Some("v3.0.3"));
        assert_eq!(r.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("version_error").map(|v| v.is_null()), Some(true));
        assert_eq!(r.pointer("/apk/name").and_then(|v| v.as_str()), Some("GabaraZ0Node-v3.0.3-release.apk"));
        assert_eq!(r.pointer("/release/name").and_then(|v| v.as_str()), Some("Gabara Z0 Android v3.0.3"));
        assert_eq!(r.get("candidates").and_then(|v| v.as_u64()), Some(2));
        assert_eq!(r.get("prerelease_only").and_then(|v| v.as_bool()), Some(false));
        // same version -> not an update; newer installed -> not an update (never a downgrade)
        let r2 = app_report_from_releases(&releases, "o/r", "3.0.3");
        assert_eq!(r2.get("latest").and_then(|v| v.as_str()), Some("3.0.3"));
        assert_eq!(r2.get("update_available").and_then(|v| v.as_bool()), Some(false));
        let r3 = app_report_from_releases(&releases, "o/r", "3.1.0");
        assert_eq!(r3.get("latest").and_then(|v| v.as_str()), Some("3.0.3"));
        assert_eq!(r3.get("update_available").and_then(|v| v.as_bool()), Some(false));
    }

    #[test]
    fn stable_installations_are_not_offered_pre_releases() {
        // A newer pre-release is listed first, but a stable installation prefers stable releases.
        let mixed = rel_list(&[
            rel_json("v4.0.0-rc1", "rc1", false, true, "2026-12-31T10:00:00Z", true),
            rel_json("v3.0.3", "stable", false, false, "2026-12-30T10:00:00Z", true),
        ]);
        let r = app_report_from_releases(&mixed, "o/r", "3.0.3");
        assert_eq!(r.get("latest").and_then(|v| v.as_str()), Some("3.0.3"));
        assert_eq!(r.get("tag").and_then(|v| v.as_str()), Some("v3.0.3"));
        assert_eq!(r.get("update_available").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r.get("prerelease_only").and_then(|v| v.as_bool()), Some(false));
        let r2 = app_report_from_releases(&mixed, "o/r", "3.0.2");
        assert_eq!(r2.get("latest").and_then(|v| v.as_str()), Some("3.0.3"));
        assert_eq!(r2.get("update_available").and_then(|v| v.as_bool()), Some(true));
        // Only pre-releases exist and one is newer: reported, but never offered to stable.
        let pre_only = rel_list(&[rel_json("v4.0.0-rc1", "rc1", false, true, "2026-12-31T10:00:00Z", true)]);
        let r3 = app_report_from_releases(&pre_only, "o/r", "3.0.3");
        assert_eq!(r3.get("latest").and_then(|v| v.as_str()), Some("4.0.0-rc1"));
        assert_eq!(r3.pointer("/release/prerelease").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r3.get("update_available").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r3.get("prerelease_only").and_then(|v| v.as_bool()), Some(true));
        assert!(r3.get("message").and_then(|v| v.as_str()).unwrap_or("").contains("pre-releases are not offered"));
        assert_eq!(r3.get("version_error").map(|v| v.is_null()), Some(true));
        // An installed pre-release considers stable and pre-release candidates.
        let mixed2 = rel_list(&[
            rel_json("v4.0.0-rc2", "rc2", false, true, "2026-12-31T10:00:00Z", true),
            rel_json("v3.9.0", "stable-older", false, false, "2026-12-29T10:00:00Z", true),
        ]);
        let r4 = app_report_from_releases(&mixed2, "o/r", "4.0.0-rc1");
        assert_eq!(r4.get("latest").and_then(|v| v.as_str()), Some("4.0.0-rc2"));
        assert_eq!(r4.get("update_available").and_then(|v| v.as_bool()), Some(true));
        let final_rel = rel_list(&[rel_json("v4.0.0", "final", false, false, "2026-12-31T12:00:00Z", true)]);
        let r5 = app_report_from_releases(&final_rel, "o/r", "4.0.0-rc2");
        assert_eq!(r5.get("latest").and_then(|v| v.as_str()), Some("4.0.0"));
        assert_eq!(r5.get("update_available").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn equal_versions_tie_break_by_published_at() {
        let older = rel_json("v3.1.0", "older", false, false, "2026-12-30T10:00:00Z", true);
        let newer = rel_json("android-v3.1.0", "newer", false, false, "2026-12-31T10:00:00Z", true);
        for order in [vec![older.clone(), newer.clone()], vec![newer.clone(), older.clone()]] {
            let r = app_report_from_releases(&rel_list(&order), "o/r", "3.0.3");
            assert_eq!(r.pointer("/release/name").and_then(|v| v.as_str()), Some("newer"));
            assert_eq!(r.get("tag").and_then(|v| v.as_str()), Some("android-v3.1.0"));
            assert_eq!(r.get("latest").and_then(|v| v.as_str()), Some("3.1.0"));
            assert_eq!(r.get("update_available").and_then(|v| v.as_bool()), Some(true));
            assert_eq!(r.get("candidates").and_then(|v| v.as_u64()), Some(2));
        }
        // A missing published_at sorts oldest.
        let no_date = rel_json("v3.1.0", "no-date", false, false, "", true).replace(r#""published_at":"""#, r#""published_at":null"#);
        let dated = rel_json("v3.1.0", "dated", false, false, "2026-12-30T10:00:00Z", true);
        for order in [vec![no_date.clone(), dated.clone()], vec![dated.clone(), no_date.clone()]] {
            let r = app_report_from_releases(&rel_list(&order), "o/r", "3.0.3");
            assert_eq!(r.pointer("/release/name").and_then(|v| v.as_str()), Some("dated"));
        }
    }

    #[test]
    fn version_tags_accept_android_prefix_and_ignore_drafts() {
        let releases = rel_list(&[
            rel_json("android-v3.1.0", "android tag", false, false, "2026-12-31T10:00:00Z", true),
            rel_json("v9.9.9", "draft", true, false, "2026-12-31T11:00:00Z", true),
        ]);
        let r = app_report_from_releases(&releases, "o/r", "3.0.3");
        assert_eq!(r.get("latest").and_then(|v| v.as_str()), Some("3.1.0"));
        assert_eq!(r.get("tag").and_then(|v| v.as_str()), Some("android-v3.1.0"));
        assert_eq!(r.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("candidates").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(r.get("ignored_tags"), Some(&json!([])));
        assert_eq!(r.get("version_error").map(|v| v.is_null()), Some(true));
        // parser: optional "android-" (any case) then optional v/V, then a version.
        assert_eq!(parse_tag_ver("android-v3.1.0"), parse_ver("3.1.0"));
        assert_eq!(parse_tag_ver("ANDROID-V3.1.0-rc1"), parse_ver("3.1.0-rc1"));
        assert_eq!(parse_tag_ver("android-3.1.0"), parse_ver("3.1.0"));
        assert_eq!(parse_tag_ver("v3.1.0"), parse_ver("3.1.0"));
        assert_eq!(parse_tag_ver("3.1.0"), parse_ver("3.1.0"));
        for bad in ["release-3.1.0", "nightly-2026-12-31", "", "v", "android-v", "android-", "vv"] {
            assert!(parse_tag_ver(bad).is_none(), "tag {bad:?} must not parse as a version");
        }
    }

    #[test]
    fn unparsable_tags_or_installed_version_report_comparison_failure() {
        // Only an unparsable tag: no comparison; latest/tag/release are null, the tag is listed.
        let nightly = rel_list(&[rel_json("nightly-2026-12-31", "nightly", false, false, "2026-12-31T10:00:00Z", true)]);
        let r = app_report_from_releases(&nightly, "o/r", "3.0.3");
        assert_eq!(r.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("update_available").map(|v| v.is_null()), Some(true));
        assert_eq!(r.get("latest").map(|v| v.is_null()), Some(true));
        assert_eq!(r.get("tag").map(|v| v.is_null()), Some(true));
        assert_eq!(r.get("release").map(|v| v.is_null()), Some(true));
        let ve = r.get("version_error").and_then(|v| v.as_str()).unwrap_or("");
        assert!(ve.contains("nightly-2026-12-31"), "version_error names the tag: {ve}");
        assert!(ve.contains("could not be read as a version"), "version_error explains: {ve}");
        assert_eq!(r.get("ignored_tags"), Some(&json!(["nightly-2026-12-31"])));
        assert_eq!(r.get("candidates").and_then(|v| v.as_u64()), Some(0));
        assert_eq!(r.get("prerelease_only").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r.get("message").and_then(|v| v.as_str()), Some(ve));
        // One valid tag + one unparsable tag: the valid release is selected, the other is listed.
        let mixed = rel_list(&[
            rel_json("nightly-2026-12-31", "nightly", false, false, "2026-12-31T10:00:00Z", true),
            rel_json("android-v3.1.0", "android tag", false, false, "2026-12-31T09:00:00Z", true),
        ]);
        let r2 = app_report_from_releases(&mixed, "o/r", "3.0.3");
        assert_eq!(r2.get("latest").and_then(|v| v.as_str()), Some("3.1.0"));
        assert_eq!(r2.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r2.get("version_error").map(|v| v.is_null()), Some(true));
        assert_eq!(r2.get("ignored_tags"), Some(&json!(["nightly-2026-12-31"])));
        assert_eq!(r2.get("candidates").and_then(|v| v.as_u64()), Some(1));
        // Unreadable installed version: the release is still reported, no comparison is made.
        let stable = rel_list(&[rel_json("v3.1.0", "stable", false, false, "2026-12-31T09:00:00Z", true)]);
        for cur in ["", "?", "not-a-version"] {
            let r3 = app_report_from_releases(&stable, "o/r", cur);
            assert_eq!(r3.get("update_available").map(|v| v.is_null()), Some(true), "current {cur:?}");
            assert_eq!(r3.get("latest").and_then(|v| v.as_str()), Some("3.1.0"), "current {cur:?}");
            assert_eq!(r3.get("tag").and_then(|v| v.as_str()), Some("v3.1.0"), "current {cur:?}");
            let ve3 = r3.get("version_error").and_then(|v| v.as_str()).unwrap_or("");
            assert!(ve3.contains("installed version"), "current {cur:?}: {ve3}");
            assert_eq!(r3.get("message").and_then(|v| v.as_str()), Some(ve3));
        }
        // Both unreadable: both reasons are joined.
        let r4 = app_report_from_releases(&nightly, "o/r", "");
        let ve4 = r4.get("version_error").and_then(|v| v.as_str()).unwrap_or("");
        assert!(ve4.contains("installed version") && ve4.contains("nightly-2026-12-31"), "{ve4}");
        assert_eq!(r4.get("update_available").map(|v| v.is_null()), Some(true));
        // Drafts only: nothing published yet (unchanged meaning, no error).
        let drafts = rel_list(&[rel_json("v9.9.9", "draft", true, false, "2026-12-31T11:00:00Z", true)]);
        let r5 = app_report_from_releases(&drafts, "o/r", "3.0.3");
        assert_eq!(r5.get("latest").map(|v| v.is_null()), Some(true));
        assert_eq!(r5.get("update_available").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r5.get("version_error").map(|v| v.is_null()), Some(true));
        assert_eq!(r5.get("message").and_then(|v| v.as_str()), Some("No published releases yet"));
        assert_eq!(r5.get("ignored_tags"), Some(&json!([])));
        assert_eq!(r5.get("candidates").and_then(|v| v.as_u64()), Some(0));
    }

    #[test]
    fn prerelease_flag_or_tag_suffix_both_classify_a_candidate_as_prerelease() {
        // GitHub's prerelease flag is false, but the tag carries a pre-release suffix: the
        // candidate is still a pre-release (a release whose tag carries a pre-release suffix
        // is treated as a pre-release too) and is never offered to a stable installation.
        let unflagged_rc = rel_list(&[rel_json("v4.0.0-rc1", "rc1 unflagged", false, false, "2026-12-31T10:00:00Z", true)]);
        let r = app_report_from_releases(&unflagged_rc, "o/r", "3.0.3");
        assert_eq!(r.get("latest").and_then(|v| v.as_str()), Some("4.0.0-rc1"));
        assert_eq!(r.get("update_available").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r.get("prerelease_only").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.pointer("/release/prerelease").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("version_error").map(|v| v.is_null()), Some(true));
        assert!(r.get("message").and_then(|v| v.as_str()).unwrap_or("").contains("Only pre-release versions are newer (v4.0.0-rc1)"));
        // Mixed list: the unflagged rc must not beat the stable release for a stable install.
        let mixed = rel_list(&[
            rel_json("v4.0.0-rc1", "rc1 unflagged", false, false, "2026-12-31T10:00:00Z", true),
            rel_json("v3.0.3", "stable", false, false, "2026-12-30T10:00:00Z", true),
        ]);
        let r2 = app_report_from_releases(&mixed, "o/r", "3.0.2");
        assert_eq!(r2.get("latest").and_then(|v| v.as_str()), Some("3.0.3"));
        assert_eq!(r2.get("tag").and_then(|v| v.as_str()), Some("v3.0.3"));
        assert_eq!(r2.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r2.get("prerelease_only").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r2.pointer("/release/prerelease").and_then(|v| v.as_bool()), Some(false));
        // An installed pre-release still considers the unflagged rc candidate.
        let r3 = app_report_from_releases(&mixed, "o/r", "4.0.0-rc0");
        assert_eq!(r3.get("latest").and_then(|v| v.as_str()), Some("4.0.0-rc1"));
        assert_eq!(r3.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r3.pointer("/release/prerelease").and_then(|v| v.as_bool()), Some(true));
        // GitHub's prerelease flag is true, but the tag is a plain stable version: it is treated
        // as a pre-release too (withheld from a stable installation).
        let flagged_stable = rel_list(&[rel_json("v3.1.0", "flagged", false, true, "2026-12-31T10:00:00Z", true)]);
        let r4 = app_report_from_releases(&flagged_stable, "o/r", "3.0.3");
        assert_eq!(r4.get("latest").and_then(|v| v.as_str()), Some("3.1.0"));
        assert_eq!(r4.get("tag").and_then(|v| v.as_str()), Some("v3.1.0"));
        assert_eq!(r4.get("update_available").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r4.get("prerelease_only").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r4.pointer("/release/prerelease").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r4.get("version_error").map(|v| v.is_null()), Some(true));
        assert!(r4.get("message").and_then(|v| v.as_str()).unwrap_or("").contains("Only pre-release versions are newer (v3.1.0)"));
        // A flagged stable tag alongside a real stable release: the stable release is chosen.
        let flagged_mixed = rel_list(&[
            rel_json("v3.1.0", "flagged", false, true, "2026-12-31T10:00:00Z", true),
            rel_json("v3.0.4", "stable", false, false, "2026-12-30T10:00:00Z", true),
        ]);
        let r5 = app_report_from_releases(&flagged_mixed, "o/r", "3.0.3");
        assert_eq!(r5.get("latest").and_then(|v| v.as_str()), Some("3.0.4"));
        assert_eq!(r5.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r5.get("prerelease_only").and_then(|v| v.as_bool()), Some(false));
    }

    #[test]
    fn date_like_tags_are_not_release_versions() {
        // Date / CalVer tags must not parse as release versions and must not beat semver tags.
        for bad in ["2026-12-31", "2026.12.31", "android-2026-12-31", "android-2026.12.31", "v2026-12-31", "v2026.12.31", "2026.12.31-rc1"] {
            assert!(parse_tag_ver(bad).is_none(), "tag {bad:?} must not parse as a release version");
        }
        // A release version needs at least a major.minor core.
        assert_eq!(parse_tag_ver("3"), None);
        assert_eq!(parse_tag_ver("v3"), None);
        assert_eq!(parse_tag_ver("android-v3"), None);
        // The permissive parse_ver (upstream Atom mode) is unchanged, and normal majors still parse.
        assert_eq!(parse_ver("2026.12.31").map(|v| v.nums), Some(vec![2026, 12, 31]));
        assert_eq!(parse_tag_ver("v3.1").map(|v| v.nums), Some(vec![3, 1]));
        assert_eq!(parse_tag_ver("android-v3.1.0").map(|v| v.nums), Some(vec![3, 1, 0]));
        assert_eq!(parse_tag_ver("v4.0.0-rc1").map(|v| v.pre.len()), Some(2));
        // A date tag alongside a valid release is ignored (listed) and does not win the max.
        let releases = rel_list(&[
            rel_json("2026-12-31", "date tag", false, false, "2026-12-31T12:00:00Z", true),
            rel_json("v3.0.3", "Gabara Z0 Android v3.0.3", false, false, "2026-12-30T21:40:20Z", true),
        ]);
        let r = app_report_from_releases(&releases, "o/r", "3.0.3");
        assert_eq!(r.get("latest").and_then(|v| v.as_str()), Some("3.0.3"));
        assert_eq!(r.get("tag").and_then(|v| v.as_str()), Some("v3.0.3"));
        assert_eq!(r.get("update_available").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r.get("ignored_tags"), Some(&json!(["2026-12-31"])));
        assert_eq!(r.get("candidates").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(r.get("version_error").map(|v| v.is_null()), Some(true));
        // The same holds for a dotted date and the android- date tag, in any list order, and a
        // lower installed version is offered the valid semver release (never the date tag).
        let mixed = rel_list(&[
            rel_json("2026.12.31", "dotted date", false, false, "2026-12-31T13:00:00Z", true),
            rel_json("android-2026-12-31", "android date", false, false, "2026-12-31T12:00:00Z", true),
            rel_json("v3.1.0", "Gabara Z0 Android v3.1.0", false, false, "2026-12-31T09:00:00Z", true),
        ]);
        let r2 = app_report_from_releases(&mixed, "o/r", "3.0.3");
        assert_eq!(r2.get("latest").and_then(|v| v.as_str()), Some("3.1.0"));
        assert_eq!(r2.get("tag").and_then(|v| v.as_str()), Some("v3.1.0"));
        assert_eq!(r2.get("update_available").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r2.get("ignored_tags"), Some(&json!(["2026.12.31", "android-2026-12-31"])));
        assert_eq!(r2.get("candidates").and_then(|v| v.as_u64()), Some(1));
        // Only a date tag published: no comparison, update_available null (never offered as 2026).
        let only_date = rel_list(&[
            rel_json("2026-12-31", "date tag", false, false, "2026-12-31T12:00:00Z", true),
            rel_json("android-2026.12.31", "android dotted date", false, false, "2026-12-31T11:00:00Z", true),
        ]);
        let r3 = app_report_from_releases(&only_date, "o/r", "3.0.3");
        assert_eq!(r3.get("latest").map(|v| v.is_null()), Some(true));
        assert_eq!(r3.get("tag").map(|v| v.is_null()), Some(true));
        assert_eq!(r3.get("update_available").map(|v| v.is_null()), Some(true));
        assert_eq!(r3.get("ignored_tags"), Some(&json!(["2026-12-31", "android-2026.12.31"])));
        assert_eq!(r3.get("candidates").and_then(|v| v.as_u64()), Some(0));
        let ve = r3.get("version_error").and_then(|v| v.as_str()).unwrap_or("");
        assert!(ve.contains("2026-12-31") && ve.contains("android-2026.12.31"), "version_error names the tags: {ve}");
    }

    #[test]
    fn report_keeps_v220_fields_and_adds_diagnostic_fields() {
        let releases = rel_list(&[rel_json("v3.1.0", "Gabara Z0 Android v3.1.0", false, false, "2026-12-31T09:00:00Z", true)]);
        let r = app_report_from_releases(&releases, "o/r", "3.0.3");
        // every v2.2.0 report key and type is still present
        assert_eq!(r.get("configured").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("ok").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(r.get("error").map(|v| v.is_null()), Some(true));
        assert_eq!(r.get("source").and_then(|v| v.as_str()), Some("o/r"));
        assert_eq!(r.get("current").and_then(|v| v.as_str()), Some("3.0.3"));
        assert_eq!(r.get("latest").and_then(|v| v.as_str()), Some("3.1.0"));
        assert_eq!(r.get("tag").and_then(|v| v.as_str()), Some("v3.1.0"));
        assert_eq!(r.get("update_available").and_then(|v| v.as_bool()), Some(true));
        for k in ["name", "tag", "published_at", "html_url", "prerelease", "notes"] {
            assert!(r.pointer(&format!("/release/{k}")).is_some(), "release.{k} missing");
        }
        assert_eq!(r.pointer("/release/tag").and_then(|v| v.as_str()), Some("v3.1.0"));
        assert_eq!(r.pointer("/release/published_at").and_then(|v| v.as_str()), Some("2026-12-31T09:00:00Z"));
        assert_eq!(r.pointer("/release/html_url").and_then(|v| v.as_str()), Some("https://github.com/o/r/releases/tag/v3.1.0"));
        assert_eq!(r.pointer("/release/notes").and_then(|v| v.as_str()), Some("Notes for Gabara Z0 Android v3.1.0"));
        assert_eq!(r.get("assets").and_then(|v| v.as_array()).map(|a| a.len()), Some(2));
        assert_eq!(r.pointer("/apk/name").and_then(|v| v.as_str()), Some("GabaraZ0Node-v3.1.0-release.apk"));
        assert_eq!(r.pointer("/checksum/name").and_then(|v| v.as_str()), Some("GabaraZ0Node-v3.1.0-release.apk.sha256"));
        // additive diagnostic keys
        assert_eq!(r.get("version_error").map(|v| v.is_null()), Some(true));
        assert_eq!(r.get("ignored_tags"), Some(&json!([])));
        assert_eq!(r.get("candidates").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(r.get("prerelease_only").and_then(|v| v.as_bool()), Some(false));
        assert_eq!(r.get("message").map(|v| v.is_null()), Some(true));
        let keys: Vec<&str> = r.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        for k in [
            "configured", "ok", "error", "source", "current", "latest", "tag", "update_available", "release", "assets", "apk",
            "checksum", "version_error", "ignored_tags", "candidates", "prerelease_only", "message",
        ] {
            assert!(keys.contains(&k), "report key {k} missing");
        }
    }

    /// WP4 F145: concurrent write_report calls to the same path use unique per-process,
    /// per-write temp names; a reader always sees complete, parseable JSON (or no file during
    /// the instant of a rename) and no temp file is left behind.
    #[test]
    fn concurrent_report_writes_never_corrupt_the_json() {
        let dir = std::env::temp_dir().join(format!("z0-updater-race-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app-updates.json");
        let ps = path.to_string_lossy().to_string();
        let ps2 = ps.clone();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop_r = stop.clone();
        let reader = std::thread::spawn(move || {
            let mut reads = 0usize;
            while !stop_r.load(std::sync::atomic::Ordering::Relaxed) || reads == 0 {
                if let Ok(s) = fs::read_to_string(&ps2) {
                    assert!(serde_json::from_str::<Value>(&s).is_ok(), "report JSON was corrupted during concurrent writes: {s:?}");
                    reads += 1;
                }
            }
            reads
        });
        let mut hs = Vec::new();
        for t in 0..6 {
            let p = ps.clone();
            hs.push(std::thread::spawn(move || {
                for i in 0..40 {
                    let v = json!({"ok": true, "source": "o/r", "thread": t, "i": i, "pad": "x".repeat(2048)});
                    write_report(&p, &v);
                }
            }));
        }
        for h in hs {
            h.join().unwrap();
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let reads = reader.join().unwrap();
        assert!(reads > 0, "the reader observed at least one complete report");
        let final_v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(final_v.get("ok").and_then(|v| v.as_bool()), Some(true));
        let leftovers: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp"))
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(leftovers.is_empty(), "temp files left behind: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}
