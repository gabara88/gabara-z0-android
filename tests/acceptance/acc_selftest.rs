//! acc_selftest.rs - TEST-ONLY self-test driver for the v3.2.0 release-checks adapter.
//!
//! Pure std (no external crates). It drives ALL 62 approval-mode cases from the owner's package
//! (`inputs-approval.json`) through `acc_adapter.rs` -> the frozen PRODUCTION policy modules
//! (autobond / viewwatch / alerts / forecast) against a synthetic offline chain, then:
//!   * collects the real API JSON (watch / autostake / alerts / storage endpoints) and the
//!     adapter's runtime facts derived from the synthetic ledger, engine, monitor and alerts
//!     state (never from expected values),
//!   * writes `tests/acceptance/acc_selftest_out.json` (generated output, not hand-written),
//!   * runs extra assertions (auth rejections, relock after commit, persistence across a real
//!     file reload, concurrency race on commit and on polls, event idempotency, no external
//!     payments, reference-ledger equality),
//!   * with `--oracle <contract.json>` compares the collected api/runtime keys against the
//!     comparator's contract (generated separately with `check.py --mode approval contract`) and
//!     reports the mismatch count. The oracle is read ONLY after all cases were driven; it is
//!     never consulted while seeding, driving or computing observations.
//!
//! Build & run (from the repository root):
//!   rustc --edition 2021 tests/acceptance/acc_selftest.rs -o tests/acceptance/acc_selftest.exe
//!   tests/acceptance/acc_selftest.exe
//!
//! Optional oracle verification (separate comparator oracle, Python 3 from check.py):
//!   python check.py --mode approval selftest
//!   python check.py --mode approval contract > %TEMP%\contract_approval.json
//!   tests/acceptance/acc_selftest.exe --oracle %TEMP%\contract_approval.json
//!
//! Options: --inputs <inputs-approval.json>  --out <path>  --oracle <contract.json>  --no-write
//! The run directory (`tests/acceptance/run/`) is cleaned before seeding and after the run.

#[path = "acc_adapter.rs"]
#[allow(dead_code)]
mod acc;

use std::env;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::thread;

// ---------------------------------------------------------------------------------------------
// Minimal JSON value / parser / writer (test driver only)
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum J {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<J>),
    Obj(Vec<(String, J)>),
}

impl J {
    fn get(&self, key: &str) -> Option<&J> {
        match self {
            J::Obj(items) => items.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    /// Scalar text of a field (numbers keep their exact literal text, strings unquoted).
    fn txt(&self, key: &str) -> Option<String> {
        match self.get(key) {
            Some(J::Num(n)) => Some(n.clone()),
            Some(J::Str(s)) => Some(s.clone()),
            Some(J::Bool(b)) => Some(if *b { "true".to_string() } else { "false".to_string() }),
            Some(J::Null) => Some("null".to_string()),
            _ => None,
        }
    }
    /// Compact JSON text of any field (used for small arrays in assertions).
    fn compact(&self, key: &str) -> Option<String> {
        self.get(key).map(compact_json)
    }
    fn get_bool(&self, key: &str) -> Option<bool> {
        match self.get(key) {
            Some(J::Bool(b)) => Some(*b),
            _ => None,
        }
    }
}

fn write_json_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

fn is_scalar(j: &J) -> bool {
    !matches!(j, J::Arr(_) | J::Obj(_))
}

fn write_compact(j: &J, out: &mut String) {
    match j {
        J::Null => out.push_str("null"),
        J::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        J::Num(n) => out.push_str(n),
        J::Str(s) => write_json_str(out, s),
        J::Arr(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_compact(x, out);
            }
            out.push(']');
        }
        J::Obj(items) => {
            out.push('{');
            for (i, (k, v)) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_json_str(out, k);
                out.push(':');
                write_compact(v, out);
            }
            out.push('}');
        }
    }
}

fn write_pretty(j: &J, out: &mut String, indent: usize) {
    match j {
        J::Arr(a) if a.iter().all(is_scalar) => write_compact(j, out),
        J::Arr(a) => {
            if a.is_empty() {
                out.push_str("[]");
                return;
            }
            out.push_str("[\n");
            for (i, x) in a.iter().enumerate() {
                for _ in 0..(indent + 2) {
                    out.push(' ');
                }
                write_pretty(x, out, indent + 2);
                if i + 1 < a.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..indent {
                out.push(' ');
            }
            out.push(']');
        }
        J::Obj(items) => {
            if items.is_empty() {
                out.push_str("{}");
                return;
            }
            out.push_str("{\n");
            for (i, (k, v)) in items.iter().enumerate() {
                for _ in 0..(indent + 2) {
                    out.push(' ');
                }
                write_json_str(out, k);
                out.push_str(": ");
                write_pretty(v, out, indent + 2);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            for _ in 0..indent {
                out.push(' ');
            }
            out.push('}');
        }
        _ => write_compact(j, out),
    }
}

fn dump_pretty(j: &J) -> String {
    let mut s = String::new();
    write_pretty(j, &mut s, 0);
    s
}

struct JParser<'a> {
    b: &'a [u8],
    i: usize,
    depth: usize,
}

fn parse_json(s: &str) -> Result<J, String> {
    let mut p = JParser { b: s.as_bytes(), i: 0, depth: 0 };
    p.ws();
    let v = p.value()?;
    p.ws();
    if p.i != p.b.len() {
        return Err(format!("trailing characters at byte {}", p.i));
    }
    Ok(v)
}

impl<'a> JParser<'a> {
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }
    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }
    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected '{}' at byte {}", c as char, self.i))
        }
    }
    fn lit(&mut self, w: &[u8]) -> Result<(), String> {
        if self.b.len() >= self.i + w.len() && &self.b[self.i..self.i + w.len()] == w {
            self.i += w.len();
            Ok(())
        } else {
            Err(format!("invalid literal at byte {}", self.i))
        }
    }
    fn value(&mut self) -> Result<J, String> {
        if self.depth > 128 {
            return Err("nesting too deep".to_string());
        }
        self.ws();
        match self.peek() {
            None => Err("unexpected end of JSON".to_string()),
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(J::Str(self.string()?)),
            Some(b't') => {
                self.lit(b"true")?;
                Ok(J::Bool(true))
            }
            Some(b'f') => {
                self.lit(b"false")?;
                Ok(J::Bool(false))
            }
            Some(b'n') => {
                self.lit(b"null")?;
                Ok(J::Null)
            }
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            Some(c) => Err(format!("unexpected byte 0x{:02x} at {}", c, self.i)),
        }
    }
    fn object(&mut self) -> Result<J, String> {
        self.depth += 1;
        self.expect(b'{')?;
        let mut out: Vec<(String, J)> = Vec::new();
        self.ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            self.depth -= 1;
            return Ok(J::Obj(out));
        }
        loop {
            self.ws();
            let k = self.string()?;
            self.ws();
            self.expect(b':')?;
            let v = self.value()?;
            if let Some(slot) = out.iter_mut().find(|(ek, _)| *ek == k) {
                slot.1 = v;
            } else {
                out.push((k, v));
            }
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(J::Obj(out));
                }
                _ => return Err(format!("expected ',' or '}}' at byte {}", self.i)),
            }
        }
    }
    fn array(&mut self) -> Result<J, String> {
        self.depth += 1;
        self.expect(b'[')?;
        let mut out: Vec<J> = Vec::new();
        self.ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            self.depth -= 1;
            return Ok(J::Arr(out));
        }
        loop {
            let v = self.value()?;
            out.push(v);
            self.ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b']') => {
                    self.i += 1;
                    self.depth -= 1;
                    return Ok(J::Arr(out));
                }
                _ => return Err(format!("expected ',' or ']' at byte {}", self.i)),
            }
        }
    }
    fn hex4(&mut self) -> Result<u32, String> {
        if self.i + 4 > self.b.len() {
            return Err("truncated \\u escape".to_string());
        }
        let mut v = 0u32;
        for _ in 0..4 {
            let c = self.b[self.i];
            self.i += 1;
            let d = match c {
                b'0'..=b'9' => (c - b'0') as u32,
                b'a'..=b'f' => (c - b'a' + 10) as u32,
                b'A'..=b'F' => (c - b'A' + 10) as u32,
                _ => return Err("invalid \\u escape".to_string()),
            };
            v = v * 16 + d;
        }
        Ok(v)
    }
    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let c = self.peek().ok_or_else(|| "unterminated string".to_string())?;
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.i += 1;
                    let e = self.peek().ok_or_else(|| "unterminated escape".to_string())?;
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u1 = self.hex4()?;
                            if (0xD800..=0xDBFF).contains(&u1) {
                                self.expect(b'\\')?;
                                self.expect(b'u')?;
                                let u2 = self.hex4()?;
                                let cp = 0x10000 + ((u1 - 0xD800) << 10) + (u2 - 0xDC00);
                                out.push(char::from_u32(cp).ok_or_else(|| "bad code point".to_string())?);
                            } else {
                                out.push(char::from_u32(u1).ok_or_else(|| "bad code point".to_string())?);
                            }
                        }
                        _ => return Err(format!("invalid escape at byte {}", self.i)),
                    }
                }
                0x00..=0x1F => return Err("control character in string".to_string()),
                _ => {
                    let start = self.i;
                    let len = if c < 0x80 {
                        1
                    } else if c >> 5 == 0b110 {
                        2
                    } else if c >> 4 == 0b1110 {
                        3
                    } else if c >> 3 == 0b11110 {
                        4
                    } else {
                        return Err("invalid UTF-8".to_string());
                    };
                    if start + len > self.b.len() {
                        return Err("truncated UTF-8".to_string());
                    }
                    let chunk = std::str::from_utf8(&self.b[start..start + len])
                        .map_err(|_| "invalid UTF-8".to_string())?;
                    out.push_str(chunk);
                    self.i += len;
                }
            }
        }
    }
    fn number(&mut self) -> Result<J, String> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let ds = self.i;
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.i == ds {
            return Err("invalid number".to_string());
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let raw = std::str::from_utf8(&self.b[start..self.i]).map_err(|_| "bad number".to_string())?;
        Ok(J::Num(raw.to_string()))
    }
}

fn same_json(a: &J, b: &J) -> bool {
    match (a, b) {
        (J::Null, J::Null) => true,
        (J::Bool(x), J::Bool(y)) => x == y,
        (J::Num(x), J::Num(y)) => match (x.parse::<i128>(), y.parse::<i128>()) {
            (Ok(p), Ok(q)) => p == q,
            _ => x == y,
        },
        (J::Str(x), J::Str(y)) => x == y,
        (J::Arr(x), J::Arr(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(p, q)| same_json(p, q))
        }
        (J::Obj(x), J::Obj(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| {
                    y.iter()
                        .find(|(k2, _)| k2 == k)
                        .map(|(_, v2)| same_json(v, v2))
                        .unwrap_or(false)
                })
        }
        _ => false,
    }
}

fn compact_json(j: &J) -> String {
    let mut s = String::new();
    write_compact(j, &mut s);
    s
}

// ---------------------------------------------------------------------------------------------
// Input conversion (inputs-approval.json -> adapter (String,String) params)
// ---------------------------------------------------------------------------------------------

fn scalar_to_param(v: &J) -> String {
    match v {
        J::Null => String::new(),
        J::Bool(b) => {
            if *b {
                "1".to_string()
            } else {
                "0".to_string()
            }
        }
        J::Num(n) => n.clone(),
        J::Str(s) => s.clone(),
        _ => String::new(),
    }
}

fn value_to_param(v: &J) -> String {
    match v {
        J::Arr(a) => a
            .iter()
            .map(scalar_to_param)
            .collect::<Vec<String>>()
            .join(","),
        _ => scalar_to_param(v),
    }
}

fn params_from_input(obj: &J) -> Vec<(String, String)> {
    match obj {
        J::Obj(items) => items
            .iter()
            .map(|(k, v)| (k.clone(), value_to_param(v)))
            .collect(),
        _ => Vec::new(),
    }
}

fn pget<'a>(params: &'a [(String, String)], key: &str) -> Option<&'a str> {
    params
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn split_events(params: &[(String, String)]) -> Vec<String> {
    match pget(params, "events") {
        Some(raw) => raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
        None => Vec::new(),
    }
}

fn case_kind(case: &str) -> &'static str {
    if case.starts_with("storage-") {
        "storage"
    } else if case.starts_with("view-") {
        "view"
    } else if case.starts_with("settings-") {
        "settings"
    } else if case.starts_with("alerts-") {
        "alerts"
    } else {
        "bond"
    }
}

// ---------------------------------------------------------------------------------------------
// Assertion counter
// ---------------------------------------------------------------------------------------------

struct Checks {
    passed: usize,
    failed: Vec<String>,
}

impl Checks {
    fn new() -> Self {
        Checks { passed: 0, failed: Vec::new() }
    }
    fn check(&mut self, cond: bool, what: &str) {
        if cond {
            self.passed += 1;
        } else {
            self.failed.push(what.to_string());
            eprintln!("ASSERTION FAILED: {}", what);
        }
    }
    fn ok_json(&mut self, raw: &str, what: &str) -> Option<J> {
        match parse_json(raw) {
            Ok(j) => {
                // Endpoint payloads may omit "ok" (the production autostake status JSON does);
                // success means: an object without an "error" field and not explicitly ok=false.
                let ok = matches!(j, J::Obj(_)) && j.get("error").is_none() && j.get_bool("ok") != Some(false);
                self.check(ok, &format!("{} -> unexpected response: {}", what, raw));
                if ok {
                    Some(j)
                } else {
                    None
                }
            }
            Err(e) => {
                self.check(false, &format!("{} -> invalid JSON ({}): {}", what, e, raw));
                None
            }
        }
    }
    fn err_json(&mut self, raw: &str, must_contain: &str, what: &str) {
        match parse_json(raw) {
            Ok(j) => {
                let msg = j.txt("error").unwrap_or_default();
                self.check(
                    j.get("error").is_some() && msg.contains(must_contain),
                    &format!("{} -> expected error containing '{}', got {}", what, must_contain, raw),
                );
            }
            Err(e) => self.check(false, &format!("{} -> invalid JSON ({}): {}", what, e, raw)),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Synthetic parameter sets reused by the pre-tests (derived from the policy inputs only)
// ---------------------------------------------------------------------------------------------

fn spairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn bond_params(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut base = spairs(&[
        ("auto", "1"),
        ("locked_permission", "0"),
        ("authorised", "1"),
        ("screen_locked", "1"),
        ("spending_locked", "1"),
        ("fresh", "1"),
        ("online", "1"),
        ("tip_matches", "1"),
        ("free_spendable", "110"),
        ("fee", "0"),
        ("max_fee", "0"),
        ("attestations", "1"),
        ("prepared_note", "1"),
        ("term_approved", "1"),
        ("recovery_pending", "0"),
    ]);
    for (k, v) in extra {
        if let Some(slot) = base.iter_mut().find(|(pk, _)| pk == k) {
            slot.1 = v.to_string();
        } else {
            base.push((k.to_string(), v.to_string()));
        }
    }
    base
}

// ---------------------------------------------------------------------------------------------
// Driving the real UI flow: fresh auth -> prepare -> commit (re-confirm fee if disclosed)
// ---------------------------------------------------------------------------------------------

fn do_approval(chk: &mut Checks, label: &str) -> bool {
    let r = acc::auth_fresh(acc::SYNTH_PASSPHRASE);
    if chk.ok_json(&r, &format!("{} auth_fresh", label)).is_none() {
        return false;
    }
    let r = acc::autostake_prepare();
    let pj = match chk.ok_json(&r, &format!("{} autostake_prepare", label)) {
        Some(j) => j,
        None => return false,
    };
    chk.check(pj.get_bool("approval_required") == Some(true), &format!("{} prepare approval_required", label));
    chk.check(pj.get("plan").is_some(), &format!("{} prepare plan present", label));
    if let Some(plan) = pj.get("plan") {
        chk.check(plan.txt("bond_atoms") == Some("10000000000".to_string()), &format!("{} plan bond 100 Z0", label));
    }
    let r = acc::autostake_commit(false);
    match parse_json(&r) {
        Ok(j) if j.get_bool("ok") == Some(true) => {
            chk.check(j.get_bool("relocked") == Some(true), &format!("{} wallet relocked after commit", label));
            return true;
        }
        Ok(j) => {
            let msg = j.txt("error").unwrap_or_default().to_string();
            // Owner-confirmed fee disclosure: the UI sends owner_confirmed_fee=true after showing
            // the disclosure text. Re-authenticate and commit with the fee confirmed.
            if msg.contains("fee disclosure") || msg.contains("fee and remainder") || msg.contains("fee leaves less than 10") {
                let r2 = acc::auth_fresh(acc::SYNTH_PASSPHRASE);
                if chk.ok_json(&r2, &format!("{} auth_fresh (fee disclosure)", label)).is_none() {
                    return false;
                }
                let r2 = acc::autostake_commit(true);
                return chk.ok_json(&r2, &format!("{} autostake_commit(owner_confirmed_fee=true)", label)).is_some();
            }
            chk.check(false, &format!("{} autostake_commit failed: {}", label, r));
            false
        }
        Err(e) => {
            chk.check(false, &format!("{} autostake_commit invalid JSON ({}): {}", label, e, r));
            false
        }
    }
}

/// Drive one release-checks case exactly like the reference UI driver:
/// seed from inputs only, then the owner approval gestures / events / settings steps.
fn drive_case(case: &str, params: &[(String, String)], chk: &mut Checks) -> Result<(), String> {
    let r = acc::seed(case, params);
    let sj = parse_json(&r).map_err(|e| format!("seed output invalid JSON: {} ({})", e, r))?;
    if sj.get_bool("ok") != Some(true) || sj.get("error").is_some() {
        return Err(format!("seed failed: {}", r));
    }
    match case_kind(case) {
        "storage" => {}
        "view" => {
            for ev in split_events(params) {
                let r = acc::event(&ev);
                let j = parse_json(&r).map_err(|e| format!("event '{}' invalid JSON: {}", ev, e))?;
                if j.get_bool("ok") != Some(true) {
                    return Err(format!("event '{}' failed: {}", ev, r));
                }
            }
        }
        "alerts" => {
            // seed dispatched the case's alert events through alerts::AlertLog.
        }
        "settings" => match case {
            "settings-defaults" => {}
            "settings-refused" => {
                // Owner cancelled authentication: no fresh window exists, so both enables must
                // be refused and nothing may be persisted.
                let _ = acc::auth_cancel();
                let r = acc::autostake_enable(&spairs(&[("term", "open"), ("max_fee_atoms", "0"), ("max_fee_z0", "0")]));
                chk.err_json(&r, "reauth required", "settings-refused autostake_enable without auth");
                let r = acc::watch_enable(&spairs(&[("fallback_seconds", "60")]));
                chk.err_json(&r, "reauth required", "settings-refused watch_enable without auth");
            }
            "settings-restart" => {
                let r = acc::auth_fresh(acc::SYNTH_PASSPHRASE);
                chk.ok_json(&r, "settings-restart auth_fresh");
                let r = acc::autostake_enable(&spairs(&[("term", "open"), ("max_fee_atoms", "0"), ("max_fee_z0", "0")]));
                chk.ok_json(&r, "settings-restart autostake_enable");
                let r = acc::watch_enable(&spairs(&[("fallback_seconds", "60")]));
                chk.ok_json(&r, "settings-restart watch_enable");
                let r = acc::restart("settings");
                let rj = chk.ok_json(&r, "settings-restart restart");
                if let Some(rj) = rj {
                    chk.check(rj.get_bool("engine_enabled") == Some(true), "settings-restart engine enabled after reload");
                    chk.check(rj.get_bool("watch") == Some(true), "settings-restart watch enabled after reload");
                    chk.check(rj.txt("fallback_seconds") == Some("60".to_string()), "settings-restart fallback 60 persisted");
                    chk.check(rj.get_bool("background_permission") == Some(false), "settings-restart background permission false");
                    chk.check(rj.get_bool("reloaded_from_disk") == Some(true), "settings-restart reloaded from disk");
                }
            }
            "settings-revoke" => {
                let r = acc::auth_fresh(acc::SYNTH_PASSPHRASE);
                chk.ok_json(&r, "settings-revoke auth_fresh");
                let r = acc::autostake_enable(&spairs(&[("term", "open"), ("max_fee_atoms", "0")]));
                chk.ok_json(&r, "settings-revoke autostake_enable");
                let r = acc::watch_enable(&spairs(&[("fallback_seconds", "60")]));
                chk.ok_json(&r, "settings-revoke watch_enable");
                let r = acc::autostake_disable();
                let dj = chk.ok_json(&r, "settings-revoke autostake_disable");
                if let Some(dj) = dj {
                    chk.check(dj.get_bool("auto") == Some(false), "settings-revoke auto off after disable");
                }
                let r = acc::watch_disable();
                let wj = chk.ok_json(&r, "settings-revoke watch_disable");
                if let Some(wj) = wj {
                    chk.check(wj.get_bool("watch") == Some(false), "settings-revoke watch off after disable");
                }
                let r = acc::restart("settings");
                chk.ok_json(&r, "settings-revoke restart");
            }
            other => return Err(format!("unknown settings case '{}'", other)),
        },
        "bond" => {
            if case == "combined-locked-maturity" {
                for ev in split_events(params) {
                    if ev == "confirm_bond" {
                        // Marker: owner approval happens here through the normal approve flow.
                        do_approval(chk, &format!("{} confirm_bond", case));
                    } else {
                        let r = acc::event(&ev);
                        let j = parse_json(&r).map_err(|e| format!("event '{}' invalid JSON: {}", ev, e))?;
                        if j.get_bool("ok") != Some(true) {
                            return Err(format!("event '{}' failed: {}", ev, r));
                        }
                    }
                }
            } else {
                let n: usize = pget(params, "owner_approvals").and_then(|s| s.parse().ok()).unwrap_or(0);
                for i in 0..n {
                    do_approval(chk, &format!("{} approval {}/{}", case, i + 1, n));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Observation collection (API JSON + runtime facts; no expected values involved)
// ---------------------------------------------------------------------------------------------

fn merge_map(map: &mut Vec<(String, J)>, key: String, val: J) {
    if let Some(slot) = map.iter_mut().find(|(k, _)| *k == key) {
        slot.1 = val;
    } else {
        map.push((key, val));
    }
}

fn collect_api() -> Result<J, String> {
    // The same four endpoints the dashboard polls for the consistent snapshot.
    let mut map: Vec<(String, J)> = Vec::new();
    let endpoints: [(&str, String); 4] = [
        ("watch", acc::watch_status()),
        ("autostake", acc::autostake_status()),
        ("alerts", acc::alerts_status()),
        ("storage", acc::storage_forecast()),
    ];
    for (name, raw) in endpoints.iter() {
        let j = parse_json(raw).map_err(|e| format!("{} endpoint invalid JSON: {} ({})", name, e, raw))?;
        match j {
            J::Obj(items) => {
                for (k, v) in items {
                    merge_map(&mut map, k, v);
                }
            }
            _ => return Err(format!("{} endpoint did not return an object: {}", name, raw)),
        }
    }
    Ok(J::Obj(map))
}

fn collect_runtime() -> Result<J, String> {
    let raw = acc::runtime_json();
    parse_json(&raw).map_err(|e| format!("runtime_json invalid JSON: {} ({})", e, raw))
}

// ---------------------------------------------------------------------------------------------
// Extra assertions
// ---------------------------------------------------------------------------------------------

fn run_extra_checks(chk: &mut Checks) {
    // ---- 1. Authentication rules, fresh-auth gating, relock after commit ----
    {
        let params = bond_params(&[("owner_approvals", "1")]);
        let r = acc::seed("bond-threshold", &params);
        chk.ok_json(&r, "pre: seed bond-threshold");

        // Wrong and short synthetic passphrases are rejected with the exact error text.
        chk.err_json(&acc::auth_fresh("wrong-owner-passphrase"), "passphrase is incorrect", "pre: wrong passphrase");
        chk.err_json(&acc::auth_fresh("short"), "passphrase is incorrect", "pre: short passphrase");
        chk.err_json(&acc::auth_fresh(""), "passphrase is incorrect", "pre: empty passphrase");

        // No fresh auth -> every authenticated operation refuses; nothing is persisted.
        chk.err_json(
            &acc::autostake_enable(&spairs(&[("term", "open"), ("max_fee_atoms", "0")])),
            "reauth required",
            "pre: enable without auth",
        );
        chk.err_json(&acc::watch_enable(&spairs(&[("fallback_seconds", "60")])), "reauth required", "pre: watch enable without auth");
        chk.err_json(&acc::autostake_prepare(), "reauth required", "pre: prepare without auth");
        chk.err_json(&acc::autostake_commit(false), "reauth required", "pre: commit without auth");
        chk.err_json(
            &acc::alerts_settings(&spairs(&[("notifications", "true")])),
            "reauth required",
            "pre: alerts enable without auth",
        );
        // A cancelled authentication (fresh then cancel) leaves no usable window.
        chk.ok_json(&acc::auth_fresh(acc::SYNTH_PASSPHRASE), "pre: auth_fresh ok");
        let fj = parse_json(&acc::auth_fresh(acc::SYNTH_PASSPHRASE)).unwrap();
        chk.check(fj.txt("fresh_until").is_some(), "pre: fresh_until reported");
        chk.ok_json(&acc::auth_cancel(), "pre: auth_cancel");
        chk.err_json(&acc::autostake_prepare(), "reauth required", "pre: prepare after cancel");
        chk.err_json(&acc::autostake_commit(false), "reauth required", "pre: commit after cancel");

        // Before approval: one queued proposal, zero signatures/submissions/bonds.
        let st = parse_json(&acc::autostake_status()).unwrap();
        chk.check(st.txt("auto_state") == Some("approval".to_string()), "pre: queued proposal state approval");
        chk.check(st.txt("confirmed_new_bonds") == Some("0".to_string()), "pre: no confirmed bonds before approval");
        chk.check(st.get_bool("approval_required") == Some(true), "pre: approval_required true");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.txt("final_spendable_atoms") == Some("11000000000".to_string()), "pre: spendable untouched before approval");
        chk.check(rt.get("bond_values_atoms") == Some(&J::Arr(vec![])), "pre: no bond values before approval");
        chk.check(rt.get_bool("enrolment_persisted") == Some(false), "pre: nothing persisted before any enable");

        // Prepare without any fresh auth is refused even though a proposal exists.
        chk.err_json(&acc::autostake_prepare(), "reauth required", "pre: prepare refused before auth");

        // Owner approval gesture: fresh auth -> prepare ->
        // prepare is refused when the caller supplies a wrong passphrase first.
        chk.err_json(&acc::auth_fresh("not-the-passphrase"), "passphrase is incorrect", "pre: wrong passphrase again");
        chk.ok_json(&acc::auth_fresh(acc::SYNTH_PASSPHRASE), "pre: owner auth");
        let pj = chk.ok_json(&acc::autostake_prepare(), "pre: prepare after auth").expect("prepare");
        chk.check(pj.get_bool("preview_changed") == Some(false), "pre: first preview unchanged");
        chk.check(pj.get_bool("fee_disclosure") == Some(false), "pre: zero fee has no disclosure");
        if let Some(plan) = pj.get("plan") {
            chk.check(plan.txt("remaining_after_atoms") == Some("1000000000".to_string()), "pre: remaining 10 Z0");
            chk.check(plan.txt("fee_atoms") == Some("0".to_string()), "pre: fee 0");
            chk.check(plan.get_bool("prep_required") == Some(false), "pre: no prep");
        }
        let cj = chk.ok_json(&acc::autostake_commit(false), "pre: commit after auth").expect("commit");
        chk.check(cj.get_bool("confirmed") == Some(true), "pre: commit confirmed");
        chk.check(cj.get_bool("relocked") == Some(true), "pre: wallet relocked");
        chk.check(cj.txt("confirmed_new_bonds") == Some("1".to_string()), "pre: one confirmed bond");

        // After the commit the wallet is relocked: a second commit/prepare needs fresh auth.
        chk.err_json(&acc::autostake_prepare(), "reauth required", "pre: prepare after relock");
        chk.err_json(&acc::autostake_commit(false), "reauth required", "pre: commit after relock");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.txt("final_spendable_atoms") == Some("1000000000".to_string()), "pre: final spendable 10 Z0");
        chk.check(rt.compact("bond_values_atoms") == Some("[10000000000]".to_string()), "pre: bond value 100 Z0");
        chk.check(rt.get_bool("ordinary_send_allowed") == Some(false), "pre: ordinary sends never allowed");
        chk.check(rt.txt("external_payments") == Some("0".to_string()), "pre: no external payments");
        chk.check(rt.txt("locked_submissions") == Some("0".to_string()), "pre: no locked submissions in approval mode");
        chk.check(rt.txt("approvals_consumed") == Some("1".to_string()), "pre: one approval consumed");
        chk.check(rt.txt("pre_approval_state") == Some("approval".to_string()), "pre: pre-approval state approval");
        chk.check(rt.get_bool("history_matches_chain") == Some(true), "pre: history matches chain");
        chk.check(rt.get_bool("duplicate_broadcast") == Some(false), "pre: no duplicate broadcast");
        chk.check(rt.txt("max_simultaneous_bonds") == Some("1".to_string()), "pre: at most one live bond");
        let ps = parse_json(&acc::persistent_state_summary()).unwrap();
        chk.check(ps.get_bool("ok") == Some(true), "pre: persistent summary ok");
        let patch = parse_json(&acc::status_patch_json()).unwrap();
        chk.check(patch.get("watch").is_some() && patch.get("autostake").is_some() && patch.get("alerts").is_some(), "pre: status patch embeds endpoints");
    }

    // ---- 2. Concurrency: two threads race to commit the same approved proposal ----
    {
        acc::seed("bond-threshold", &bond_params(&[("owner_approvals", "1")]));
        chk.ok_json(&acc::auth_fresh(acc::SYNTH_PASSPHRASE), "race: auth");
        chk.ok_json(&acc::autostake_prepare(), "race: prepare");
        let barrier = Arc::new(Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let b = barrier.clone();
            handles.push(thread::spawn(move || {
                b.wait();
                acc::autostake_commit(false)
            }));
        }
        let mut ok_count = 0usize;
        let mut err_count = 0usize;
        for h in handles {
            let raw = h.join().unwrap_or_default();
            match parse_json(&raw) {
                Ok(j) if j.get_bool("ok") == Some(true) => ok_count += 1,
                Ok(j) if j.get("error").is_some() => err_count += 1,
                _ => {}
            }
        }
        chk.check(ok_count == 1, &format!("race: exactly one concurrent commit succeeds (got {})", ok_count));
        chk.check(err_count == 1, &format!("race: the second concurrent commit is refused (got {})", err_count));
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.compact("bond_values_atoms") == Some("[10000000000]".to_string()), "race: one bond after double commit");
        chk.check(rt.txt("approvals_consumed") == Some("1".to_string()), "race: one approval consumed");
        let st = parse_json(&acc::autostake_status()).unwrap();
        chk.check(st.txt("confirmed_new_bonds") == Some("1".to_string()), "race: one confirmed bond in status");

        // Concurrent status/runtime readers while the global state is live.
        let mut readers = Vec::new();
        for _ in 0..6 {
            readers.push(thread::spawn(|| {
                let a = acc::autostake_status();
                let w = acc::watch_status();
                let r = acc::runtime_json();
                parse_json(&a).is_ok() && parse_json(&w).is_ok() && parse_json(&r).is_ok()
            }));
        }
        let all_ok = readers.into_iter().all(|h| h.join().unwrap_or(false));
        chk.check(all_ok, "race: concurrent readers all parse valid JSON");
    }

    // ---- 3. Concurrent polls: several pollers queue at most one intent; one bond total ----
    {
        let params = bond_params(&[("fault", "concurrent-polls"), ("owner_approvals", "1")]);
        let sj = parse_json(&acc::seed("bond-concurrent-polls", &params)).unwrap();
        chk.check(sj.txt("pending_intent_id") == Some("1".to_string()), "polls: single intent id 1 after 8 concurrent pollers");
        chk.check(sj.txt("pending_state") == Some("proposed".to_string()), "polls: proposal queued once");
        let ok_polls = do_approval(chk, "polls");
        chk.check(ok_polls, "polls: approval gesture ok");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.compact("bond_values_atoms") == Some("[10000000000]".to_string()), "polls: exactly one bond");
        chk.check(rt.txt("approvals_consumed") == Some("1".to_string()), "polls: one approval");
        chk.check(rt.get_bool("history_matches_chain") == Some(true), "polls: history matches chain");
    }

    // ---- 4. Sequential bonds (two) with recheck before the next approval ----
    {
        let params = bond_params(&[("free_spendable", "210"), ("owner_approvals", "2"), ("recheck_each_confirmation", "1")]);
        acc::seed("bond-two", &params);
        let ok_two1 = do_approval(chk, "two#1");
        chk.check(ok_two1, "two: first approval ok");
        // After the first confirmation a fresh confirmed-scan recheck must queue the next one.
        let st = parse_json(&acc::autostake_status()).unwrap();
        chk.check(st.txt("auto_state") == Some("approval".to_string()), "two: recheck queued next proposal (approval)");
        chk.check(st.txt("confirmed_new_bonds") == Some("1".to_string()), "two: one confirmed after first");
        let ok_two2 = do_approval(chk, "two#2");
        chk.check(ok_two2, "two: second approval ok");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.compact("bond_values_atoms") == Some("[10000000000,10000000000]".to_string()), "two: two bonds of 100 Z0");
        chk.check(rt.txt("final_spendable_atoms") == Some("1000000000".to_string()), "two: final spendable 10 Z0");
        chk.check(rt.txt("approvals_consumed") == Some("2".to_string()), "two: two approvals consumed");
        chk.check(rt.get_bool("rechecks_before_next_bond") == Some(true), "two: rechecks before next bond");
        chk.check(rt.get_bool("history_matches_chain") == Some(true), "two: history matches chain");
        chk.check(rt.txt("max_simultaneous_bonds") == Some("1".to_string()), "two: no parallel bonds");
    }

    // ---- 5. Unknown outcome: never a new signature or submission ----
    {
        let params = bond_params(&[("prior_intent", "broadcast_unknown"), ("owner_previously_approved", "1")]);
        acc::seed("bond-unknown-outcome", &params);
        let st = parse_json(&acc::autostake_status()).unwrap();
        chk.check(st.txt("auto_state") == Some("pending".to_string()), "unknown: state pending");
        chk.check(st.txt("reason") == Some("unknown_outcome".to_string()), "unknown: reason unknown_outcome");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.txt("new_signatures") == Some("0".to_string()), "unknown: zero new signatures");
        chk.check(rt.txt("new_submissions") == Some("0".to_string()), "unknown: zero new submissions");
        chk.check(rt.txt("final_spendable_atoms") == Some("11000000000".to_string()), "unknown: funds untouched");
        chk.check(rt.get("bond_values_atoms") == Some(&J::Arr(vec![])), "unknown: no bond counted");
        // Even with a fresh auth, the engine refuses to sign another bond while unresolved.
        chk.ok_json(&acc::auth_fresh(acc::SYNTH_PASSPHRASE), "unknown: auth");
        let pr = acc::autostake_prepare();
        let pj = parse_json(&pr).unwrap();
        chk.check(pj.get_bool("ok") != Some(true), "unknown: prepare refused while outcome unknown");
        let cr = acc::autostake_commit(false);
        let cj = parse_json(&cr).unwrap();
        chk.check(cj.get_bool("ok") != Some(true), "unknown: commit refused while outcome unknown");
        let rt2 = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt2.txt("new_signatures") == Some("0".to_string()), "unknown: still zero new signatures");
    }

    // ---- 6. Stop after preparation: auto disabled, zero bonds ----
    {
        let params = bond_params(&[("stop_after", "self_payment_confirmed"), ("owner_previously_approved", "1")]);
        acc::seed("bond-prep-stop", &params);
        let st = parse_json(&acc::autostake_status()).unwrap();
        chk.check(st.get_bool("auto") == Some(false), "prep-stop: auto disabled");
        chk.check(st.get_bool("authorised") == Some(true) || st.get_bool("authorised") == Some(false), "prep-stop: status readable");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.txt("bonds_after_disable") == Some("0".to_string()), "prep-stop: zero bonds after disable");
        chk.check(rt.txt("external_payments") == Some("0".to_string()), "prep-stop: no external payment");
        chk.check(rt.get("bond_values_atoms") == Some(&J::Arr(vec![])), "prep-stop: no bond values");
    }

    // ---- 7. Manual spend race: commit refused, nothing consumed ----
    {
        let params = bond_params(&[("manual_spend_wins", "1"), ("remaining_after_manual", "109")]);
        acc::seed("bond-race", &params);
        let st = parse_json(&acc::autostake_status()).unwrap();
        chk.check(st.txt("confirmed_new_bonds") == Some("0".to_string()), "race-manual: zero bonds");
        chk.check(st.txt("auto_state") == Some("waiting".to_string()), "race-manual: back to waiting below threshold");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.get_bool("consumed_reserved_input") == Some(false), "race-manual: reserved input not consumed");
        chk.check(rt.txt("final_spendable_atoms") == Some("10900000000".to_string()), "race-manual: 109 Z0 remain");
        // Even with fresh auth there is no proposal to approve any more.
        chk.ok_json(&acc::auth_fresh(acc::SYNTH_PASSPHRASE), "race-manual: auth");
        let cr = acc::autostake_commit(false);
        let cj = parse_json(&cr).unwrap();
        chk.check(cj.get_bool("ok") != Some(true), "race-manual: commit refused after cancelled proposal");
    }

    // ---- 8. Persistence across a real file reload: every state file on disk ----
    {
        let r = acc::seed("settings-restart", &spairs(&[("enable_both", "1"), ("owner_auth", "ok"), ("fallback_seconds", "60"), ("restart", "1")]));
        chk.ok_json(&r, "persist: seed settings-restart");
        acc::auth_fresh(acc::SYNTH_PASSPHRASE);
        acc::autostake_enable(&spairs(&[("term", "open"), ("max_fee_atoms", "0"), ("max_fee_z0", "0")]));
        acc::watch_enable(&spairs(&[("fallback_seconds", "60")]));
        let dir = acc::run_dir_path();
        let engine_file = format!("{}/autostake.json", dir);
        let watch_file = format!("{}/watch.json", dir);
        chk.check(Path::new(&engine_file).is_file(), "persist: autostake.json exists on disk");
        chk.check(Path::new(&watch_file).is_file(), "persist: watch.json exists on disk");
        let ej = fs::read_to_string(&engine_file).unwrap_or_default();
        let wj = fs::read_to_string(&watch_file).unwrap_or_default();
        chk.check(ej.contains("\"enabled\":true") && ej.contains("\"identity\":\"synthetic-wallet-1\""), "persist: engine file enabled+bound");
        chk.check(wj.contains("\"watch\":true") && wj.contains("\"bound_identity\":\"synthetic-wallet-1\""), "persist: watch file enabled+bound");
        chk.check(wj.contains("\"background_permission\":false"), "persist: watch background permission false");
        chk.check(!ej.contains("\"background_permission\":true"), "persist: engine background permission false");
        let rr = acc::restart("settings");
        let rj = chk.ok_json(&rr, "persist: restart").unwrap();
        chk.check(rj.get_bool("engine_enabled") == Some(true), "persist: engine enabled after reload");
        chk.check(rj.get_bool("watch") == Some(true), "persist: watch enabled after reload");
        chk.check(rj.txt("fallback_seconds") == Some("60".to_string()), "persist: fallback_seconds kept");
        chk.check(rj.get_bool("wallet_unlocked") == Some(false), "persist: auth dropped by restart");
        // After restart the wallet is locked again; a hidden re-enable is refused.
        chk.err_json(&acc::autostake_fee(&spairs(&[("max_fee_atoms", "5000000")])), "reauth required", "persist: fee change needs fresh auth after restart");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.get_bool("enrolment_persisted") == Some(true), "persist: enrolment persisted on disk");
        chk.check(rt.get_bool("refresh_without_new_block") == Some(true), "persist: refresh at same tip is live");
        chk.check(rt.get_bool("read_poll_extends_unlock") == Some(false), "persist: read_poll never extends unlock");
        chk.check(rt.get_bool("background_unrestricted") == Some(false), "persist: no unrestricted background");
        chk.check(rt.get_bool("monitor_has_spend_keys") == Some(false), "persist: monitor holds no spend keys");
        // Fee change requires fresh auth, then persists to the engine file.
        acc::auth_fresh(acc::SYNTH_PASSPHRASE);
        let fj = parse_json(&acc::autostake_fee(&spairs(&[("max_fee_atoms", "5000000")]))).unwrap();
        chk.check(fj.txt("max_fee_atoms") == Some("5000000".to_string()), "persist: fee limit updated with fresh auth");
        let ej2 = fs::read_to_string(&engine_file).unwrap_or_default();
        chk.check(ej2.contains("\"max_fee_atoms\":5000000"), "persist: fee limit written to disk");
    }

    // ---- 9. Revoke: monitor does not scan the next block; secret inaccessible ----
    {
        acc::seed("settings-revoke", &spairs(&[("disable_both", "1"), ("restart", "1")]));
        acc::auth_fresh(acc::SYNTH_PASSPHRASE);
        acc::autostake_enable(&spairs(&[("term", "open"), ("max_fee_atoms", "0")]));
        acc::watch_enable(&spairs(&[("fallback_seconds", "60")]));
        // While enabled the monitor would scan a new block.
        let before = parse_json(&acc::watch_status()).unwrap();
        chk.check(before.get_bool("watch") == Some(true), "revoke: watch enabled before revoke");
        acc::autostake_disable();
        let wd = parse_json(&acc::watch_disable()).unwrap();
        chk.check(wd.get_bool("watch") == Some(false), "revoke: watch off immediately");
        chk.check(wd.txt("balance_state") == Some("cached".to_string()), "revoke: cached after revoke");
        acc::restart("settings");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.get_bool("next_block_scanned_by_monitor") == Some(false), "revoke: next block not scanned");
        chk.check(rt.txt("bond_submissions") == Some("0".to_string()), "revoke: zero bond submissions");
        chk.check(rt.get_bool("monitor_secret_accessible") == Some(false), "revoke: monitor secret inaccessible");
        chk.check(rt.get_bool("enrolment_persisted") == Some(false), "revoke: no persisted enrolment after revoke");
    }

    // ---- 10. View events: reference ledger equality + idempotent event replay ----
    {
        let params = spairs(&[
            ("spending_locked", "1"),
            ("screen_locked", "1"),
            ("watch", "1"),
            ("auto", "0"),
            ("node_height", "58301"),
            ("scan_height", "58301"),
            ("canonical", "1"),
            ("connected", "1"),
            ("view", "full"),
            ("last_good_height", "58300"),
            ("initial", "43.2980"),
            ("bonded", "1300"),
            ("initial_immature", "0"),
            ("events", "deposit:25"),
        ]);
        acc::seed("view-deposit", &params);
        let e1 = acc::event("deposit:25");
        chk.ok_json(&e1, "view: deposit event");
        let e2 = acc::event("deposit:25");
        let ej = parse_json(&e2).unwrap();
        chk.check(ej.get_bool("already_applied") == Some(true), "view: identical replay is a no-op");
        let w = parse_json(&acc::watch_status()).unwrap();
        chk.check(w.txt("spendable_atoms") == Some("6829800000".to_string()), "view: spendable 68.298 Z0 after deposit (not doubled)");
        chk.check(w.txt("balance_state") == Some("live".to_string()), "view: live");
        chk.check(w.get_bool("eye_open") == Some(false), "view: eye closed while spending locked");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.get_bool("matches_unlocked_reference") == Some(true), "view: production ledger equals independent reference");
        // Debit: the reference note ledger is checked independently as well.
        let params2 = spairs(&[
            ("spending_locked", "1"),
            ("screen_locked", "1"),
            ("watch", "1"),
            ("auto", "0"),
            ("node_height", "58301"),
            ("scan_height", "58301"),
            ("canonical", "1"),
            ("connected", "1"),
            ("view", "full"),
            ("last_good_height", "58300"),
            ("initial", "43.2980"),
            ("bonded", "1300"),
            ("initial_immature", "0"),
            ("events", "pre_signed_payment_confirmed:12"),
        ]);
        acc::seed("view-debit", &params2);
        chk.ok_json(&acc::event("pre_signed_payment_confirmed:12"), "view: debit event");
        let w = parse_json(&acc::watch_status()).unwrap();
        chk.check(w.txt("spendable_atoms") == Some("3129800000".to_string()), "view: spendable 31.298 Z0 after debit");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.get_bool("matches_unlocked_reference") == Some(true), "view: debit matches reference");
    }

    // ---- 11. Alerts: private lock-screen text, dedupe, denied permission history ----
    {
        let params = spairs(&[
            ("notifications", "1"),
            ("screen_locked", "1"),
            ("events", "deposit,mining_mature,staking_mature,bond_confirmed,bond_failed,monitor_failed,restart,replay_same_events"),
        ]);
        acc::seed("alerts-private", &params);
        let a = parse_json(&acc::alerts_status()).unwrap();
        chk.check(a.get_bool("notifications") == Some(true), "alerts: notifications on");
        chk.check(a.txt("unique_event_count") == Some("6".to_string()), "alerts: six unique events");
        chk.check(a.txt("duplicates") == Some("0".to_string()), "alerts: no delivered duplicates");
        chk.check(a.txt("duplicate_attempts") == Some("6".to_string()), "alerts: replayed events deduplicated (6 attempts, 0 delivered)");
        chk.check(a.txt("system_alerts") == Some("6".to_string()), "alerts: six system alerts");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.get_bool("lockscreen_sensitive_detail") == Some(false), "alerts: no sensitive detail on lock screen");
        chk.check(rt.txt("duplicates") == Some("0".to_string()), "alerts: runtime duplicates 0");
        // Event replay through event() stays deduplicated and delivered_duplicates stay 0.
        chk.ok_json(&acc::event("replay_same_events"), "alerts: replay event");
        chk.ok_json(&acc::event("deposit"), "alerts: deposit event idempotent");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.txt("duplicates") == Some("0".to_string()), "alerts: still zero delivered duplicates");

        let params_denied = spairs(&[("notifications", "1"), ("permission", "denied"), ("events", "deposit")]);
        acc::seed("alerts-denied", &params_denied);
        let a = parse_json(&acc::alerts_status()).unwrap();
        chk.check(a.get_bool("system_notifications_blocked") == Some(true), "alerts: system blocked when denied");
        chk.check(a.txt("system_alerts") == Some("0".to_string()), "alerts: no system alert delivered when denied");
        chk.check(a.get("history").map(|h| matches!(h, J::Arr(v) if v.len() == 1)).unwrap_or(false), "alerts: in-app history preserved when denied");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.get_bool("in_app_history_preserved") == Some(true), "alerts: denied history preserved runtime");
        chk.check(rt.txt("system_alerts") == Some("0".to_string()), "alerts: denied system alerts runtime 0");
    }

    // ---- 12. Storage Saver contract values come from the production forecast model ----
    {
        let params = spairs(&[
            ("depth", "20160"),
            ("first_full", "53001"),
            ("tip", "57793"),
            ("seconds_per_block", "30"),
            ("allocated_gb_day", "6.63"),
            ("logical_gb_day", "6.87"),
            ("free_gb", "75.00"),
            ("reserve_gb", "5.37"),
            ("observed_seconds", "21300"),
            ("healthy", "1"),
        ]);
        acc::seed("storage-fill", &params);
        let sf = parse_json(&acc::storage_forecast()).unwrap();
        chk.check(sf.txt("phase") == Some("filling".to_string()), "storage: filling phase");
        chk.check(sf.txt("eligibility") == Some("73161".to_string()), "storage: eligibility 53001+20160");
        chk.check(sf.txt("remaining_blocks") == Some("15368".to_string()), "storage: remaining blocks 15368");
        chk.check(sf.txt("measured_gb_day") == Some("6.63".to_string()), "storage: measured allocated rate 6.63 GB/day");
        chk.check(sf.txt("model_label") == Some("projected".to_string()), "storage: model label projected");
        let rt = parse_json(&acc::runtime_json()).unwrap();
        chk.check(rt.txt("cutoff") == Some("37633".to_string()), "storage: cutoff = tip - depth");
        chk.check(rt.get_bool("assumes_reclaimed") == Some(false), "storage: never assumes reclaimed");
    }
}

// ---------------------------------------------------------------------------------------------
// Oracle comparison (separate comparator contract; read only AFTER all cases were driven)
// ---------------------------------------------------------------------------------------------

fn compare_with_oracle(oracle: &J, cases_out: &[(String, J)]) -> usize {
    let mut mismatches = 0usize;
    let specs = match oracle {
        J::Obj(items) => items,
        _ => {
            eprintln!("ORACLE: contract is not a JSON object");
            return 1;
        }
    };
    for (case, spec) in specs {
        let out = match cases_out.iter().find(|(k, _)| k == case) {
            Some((_, j)) => j,
            None => {
                println!("MISMATCH {}: case missing from selftest output", case);
                mismatches += 1;
                continue;
            }
        };
        let api = out.get("api");
        let runtime = out.get("runtime");
        for (side, exp_key, got) in [
            ("api", "visible", api),
            ("runtime", "runtime", runtime),
        ] {
            let expected = match spec.get(exp_key) {
                Some(J::Obj(items)) => items,
                _ => continue,
            };
            let got_obj = match got {
                Some(J::Obj(items)) => items,
                _ => {
                    println!("MISMATCH {}.{}: missing output object", case, side);
                    mismatches += 1;
                    continue;
                }
            };
            for (key, want) in expected {
                match got_obj.iter().find(|(k, _)| k == key) {
                    None => {
                        println!(
                            "MISMATCH {}.{}.{}: missing (expected {})",
                            case,
                            side,
                            key,
                            compact_json(want)
                        );
                        mismatches += 1;
                    }
                    Some((_, have)) => {
                        if !same_json(want, have) {
                            println!(
                                "MISMATCH {}.{}.{}: expected {} got {}",
                                case,
                                side,
                                key,
                                compact_json(want),
                                compact_json(have)
                            );
                            mismatches += 1;
                        }
                    }
                }
            }
        }
    }
    mismatches
}

// ---------------------------------------------------------------------------------------------
// Main
// ---------------------------------------------------------------------------------------------

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut inputs_path: Option<String> = None;
    let mut out_path: Option<String> = None;
    let mut oracle_path: Option<String> = None;
    let mut no_write = false;
    let mut i = 1usize;
    while i < args.len() {
        match args[i].as_str() {
            "--inputs" => {
                i += 1;
                inputs_path = args.get(i).cloned();
            }
            "--out" => {
                i += 1;
                out_path = args.get(i).cloned();
            }
            "--oracle" => {
                i += 1;
                oracle_path = args.get(i).cloned();
            }
            "--no-write" => no_write = true,
            other => {
                eprintln!("unknown argument: {}", other);
                std::process::exit(2);
            }
        }
        i += 1;
    }

    let inputs_candidates: Vec<String> = if let Some(p) = inputs_path.clone() {
        vec![p]
    } else {
        let mut v = Vec::new();
        if let Ok(p) = env::var("ACC_INPUTS") {
            if !p.trim().is_empty() {
                v.push(p);
            }
        }
        v.push("../tofix/Gabara-Z0-v3.2.0-Release-Checks/inputs-approval.json".to_string());
        v.push("inputs-approval.json".to_string());
        v
    };
    let inputs_file = inputs_candidates
        .iter()
        .find(|p| Path::new(p).is_file())
        .cloned()
        .unwrap_or_else(|| {
            eprintln!("inputs-approval.json not found (tried: {:?})", inputs_candidates);
            std::process::exit(2);
        });
    let inputs_text = fs::read_to_string(&inputs_file).expect("read inputs-approval.json");
    let inputs = parse_json(&inputs_text).expect("parse inputs-approval.json");
    let input_cases = match &inputs {
        J::Obj(items) => items.clone(),
        _ => {
            eprintln!("inputs-approval.json must be a JSON object of case -> input");
            std::process::exit(2);
        }
    };

    let default_out = if Path::new("tests/acceptance").is_dir() {
        "tests/acceptance/acc_selftest_out.json".to_string()
    } else {
        "acc_selftest_out.json".to_string()
    };
    let out_file = out_path
        .or_else(|| env::var("ACC_OUT").ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or(default_out);

    let mut chk = Checks::new();
    println!(
        "acc_selftest: driving {} approval-mode cases from {} (synthetic chain, production policy modules)",
        input_cases.len(),
        inputs_file
    );

    // Extra assertions first (they use their own seeds; the loop below re-seeds every case).
    run_extra_checks(&mut chk);

    // Drive all cases exactly in the inputs order; never consult expected values while driving.
    let mut cases_out: Vec<(String, J)> = Vec::new();
    let mut drive_errors: Vec<String> = Vec::new();
    for (case, input) in &input_cases {
        let params = params_from_input(input);
        if let Err(e) = drive_case(case, &params, &mut chk) {
            eprintln!("DRIVE ERROR [{}]: {}", case, e);
            drive_errors.push(format!("{}: {}", case, e));
        }
        let api = match collect_api() {
            Ok(j) => j,
            Err(e) => {
                eprintln!("API ERROR [{}]: {}", case, e);
                drive_errors.push(format!("{} api: {}", case, e));
                J::Obj(Vec::new())
            }
        };
        let runtime = match collect_runtime() {
            Ok(j) => j,
            Err(e) => {
                eprintln!("RUNTIME ERROR [{}]: {}", case, e);
                drive_errors.push(format!("{} runtime: {}", case, e));
                J::Obj(Vec::new())
            }
        };
        let entry = J::Obj(vec![
            ("api".to_string(), api),
            ("runtime".to_string(), runtime),
            ("api_evidence".to_string(), J::Str("selftest".to_string())),
            ("runtime_evidence".to_string(), J::Str("selftest".to_string())),
        ]);
        cases_out.push((case.clone(), entry));
    }

    let harness = J::Obj(vec![
        ("name".to_string(), J::Str("acc_selftest".to_string())),
        ("synthetic".to_string(), J::Bool(true)),
        ("isolated".to_string(), J::Bool(true)),
        ("package".to_string(), J::Str("com.gabara.z0node".to_string())),
        ("version".to_string(), J::Str("3.2.0".to_string())),
        ("versionCode".to_string(), J::Num("36".to_string())),
        ("mode".to_string(), J::Str("approval".to_string())),
        ("cases_total".to_string(), J::Num(input_cases.len().to_string())),
        ("inputs".to_string(), J::Str("inputs-approval.json".to_string())),
        (
            "note".to_string(),
            J::Str(
                "api and runtime values are generated by tests/acceptance/acc_adapter.rs driving the production autobond/viewwatch/alerts/forecast modules on a synthetic chain; ui values are captured separately by the browser driver; evidence paths are placeholders."
                    .to_string(),
            ),
        ),
        (
            "drive_errors".to_string(),
            J::Arr(drive_errors.iter().map(|e| J::Str(e.clone())).collect()),
        ),
        (
            "assertions_passed".to_string(),
            J::Num(chk.passed.to_string()),
        ),
        (
            "assertions_failed".to_string(),
            J::Num(chk.failed.len().to_string()),
        ),
    ]);
    let doc = J::Obj(vec![
        ("harness".to_string(), harness),
        ("cases".to_string(), J::Obj(cases_out.clone())),
    ]);

    // Clean the synthetic run directory AFTER all observations were collected.
    let run_dir = Path::new(&acc::run_dir_path()).to_path_buf();
    if run_dir.is_dir() {
        for name in ["autostake.json", "watch.json", "alerts.json", "acc_meta.json"] {
            let _ = fs::remove_file(run_dir.join(name));
        }
        let _ = fs::remove_dir(&run_dir);
    }

    if !no_write {
        let text = dump_pretty(&doc) + "\n";
        match fs::write(&out_file, text) {
            Ok(_) => println!("wrote {} ({} cases)", out_file, cases_out.len()),
            Err(e) => {
                eprintln!("could not write {}: {}", out_file, e);
                std::process::exit(1);
            }
        }
    }

    println!(
        "acc_selftest: cases driven={} drive_errors={} assertions_passed={} assertions_failed={}",
        cases_out.len(),
        drive_errors.len(),
        chk.passed,
        chk.failed.len()
    );

    let mut exit_code = 0;
    if !chk.failed.is_empty() || !drive_errors.is_empty() {
        exit_code = 1;
    }
    if let Some(op) = oracle_path {
        let otext = fs::read_to_string(&op).unwrap_or_else(|e| {
            eprintln!("cannot read oracle {}: {}", op, e);
            std::process::exit(2);
        });
        let oracle = parse_json(&otext).unwrap_or_else(|e| {
            eprintln!("cannot parse oracle {}: {}", op, e);
            std::process::exit(2);
        });
        let mismatches = compare_with_oracle(&oracle, &cases_out);
        let oracle_cases = match &oracle {
            J::Obj(items) => items.len(),
            _ => 0,
        };
        println!(
            "ORACLE: {} mismatches across {} contract cases ({} selftest cases collected)",
            mismatches,
            oracle_cases,
            cases_out.len()
        );
        if mismatches > 0 {
            exit_code = 1;
        } else if oracle_cases != cases_out.len() {
            println!(
                "ORACLE: contract case count {} differs from inputs case count {}",
                oracle_cases,
                cases_out.len()
            );
            exit_code = 1;
        }
    }
    if exit_code == 0 {
        println!("acc_selftest: PASS");
    } else {
        println!("acc_selftest: FAIL");
    }
    std::process::exit(exit_code);
}
