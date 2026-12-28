//! How much of an AI plan is used up, read from what the tools leave on this PC.
use crate::color::{rgb, Color};
use crate::config::{Ai, Number, Seat};
use crate::date::{Date, DAY};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    /// What is limited, when it is not simply everything: a model, a feature.
    pub label: String,
    /// Per cent.
    pub used: f32,
    /// Unix seconds; 0 when nobody said.
    pub resets_at: i64,
    pub length: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brand {
    pub dark: Color,
    pub light: Color,
}
const fn both(dark: u32, light: u32) -> Brand {
    Brand { dark: rgb(dark), light: rgb(light) }
}
const BRANDS: [(&str, Brand); 3] = [("Claude", both(0xd97757, 0xcf6240)), ("Codex", both(0x2ba4e6, 0x1787c9)), ("Antigravity", both(0x7c6cf6, 0x5c4be0))];
const OTHERS: [Brand; 3] = [both(0x9b7bf0, 0x7c5ce0), both(0x28a86a, 0x15924f), both(0xe0609f, 0xd23f8c)];

pub fn brand(maker: &str) -> Brand {
    let known = BRANDS.iter().find(|b| b.0.eq_ignore_ascii_case(maker)).map(|b| b.1);
    known.unwrap_or_else(|| OTHERS[maker.bytes().fold(0, |n: usize, b| n.wrapping_mul(31).wrapping_add(b.to_ascii_lowercase() as usize)) % OTHERS.len()])
}

/// One account somewhere.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Stays the same from one reading to the next, whoever did the reading.
    pub id: String,
    pub name: String,
    /// Whose service it is; may be the same as the name.
    pub maker: String,
    pub windows: Vec<Window>,
    /// When the numbers were written, Unix seconds.
    pub seen: i64,
    /// How often a limit can still be reset by hand.
    pub spare: u32,
}

/// Something worth telling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    NearlyOut,
    Fresh,
}
const NEARLY: f32 = 90.0;

/// What happened between two readings of the same limit, in per cent.
pub fn turn(was: f32, is: f32) -> Option<Turn> {
    match (was >= NEARLY, is >= NEARLY) {
        (false, true) => Some(Turn::NearlyOut),
        (true, false) if is < was / 2.0 => Some(Turn::Fresh),
        _ => None,
    }
}

impl Window {
    /// The window as of `now`: after its reset nothing is used.
    pub fn current(&self, now: i64) -> Window {
        let over = self.resets_at > 0 && now >= self.resets_at;
        Window { used: if over { 0.0 } else { self.used }, ..self.clone() }
    }
    /// How much of its time has gone by, 0–1.
    pub fn gone(&self, now: i64) -> Option<f32> {
        let left = self.resets_at - now;
        (self.length > 0 && left > 0 && left <= self.length).then_some(1.0 - left as f32 / self.length as f32)
    }
    /// In how many seconds it will be used up, if things go on like this and that is before the reset.
    pub fn runs_out(&self, now: i64) -> Option<i64> {
        let left = self.resets_at - now;
        let gone = self.length - left;
        // The first moments of a window say little about the rest.
        if left <= 0 || gone <= self.length / 20 || self.used <= 1.0 {
            return None;
        }
        let empty = ((100.0 - self.used) * gone as f32 / self.used) as i64;
        (empty < left).then_some(empty.max(0))
    }
}

impl Plan {
    /// The one number that stands for the whole plan.
    pub fn main(&self, which: Number, now: i64) -> Option<Window> {
        // A limit on everything says more than one on a single model.
        let whole: Vec<_> = self.windows.iter().filter(|w| w.label.is_empty()).collect();
        let from = if whole.is_empty() { self.windows.iter().collect() } else { whole };
        let from = from.into_iter().map(|w| w.current(now));
        match which {
            Number::Fullest => from.max_by(|a, b| a.used.total_cmp(&b.used)),
            Number::Session => from.min_by_key(|w| w.length),
            Number::Week => from.min_by_key(|w| (w.length - 7 * DAY).abs()),
        }
    }
}

/// Where each account is shown. Unless told otherwise, the first account of each of the first three
/// services is on the bar.
pub fn seats(cfg: &Ai, plans: &[Plan]) -> Vec<Seat> {
    let mut makers: Vec<&str> = vec![];
    plans
        .iter()
        .map(|p| {
            let first = !makers.contains(&p.maker.as_str());
            if first {
                makers.push(&p.maker);
            }
            cfg.accounts.get(&p.id).copied().unwrap_or(if first && makers.len() <= 3 { Seat::Bar } else { Seat::Panel })
        })
        .collect()
}

/// The same account can be read in more than one way: keep the newest numbers, in the order of first sight. When a limit starts over is
/// as true as before if only an older reading says it.
pub fn merge(all: Vec<Plan>) -> Vec<Plan> {
    let mut out: Vec<Plan> = vec![];
    for p in all {
        match out.iter_mut().find(|o| o.id == p.id) {
            Some(o) => {
                let old = if p.seen > o.seen { std::mem::replace(o, p) } else { p };
                for w in o.windows.iter_mut().filter(|w| w.resets_at == 0) {
                    let same = old.windows.iter().find(|x| x.label == w.label && x.length == w.length && x.resets_at > o.seen);
                    w.resets_at = same.map_or(0, |x| x.resets_at);
                }
            }
            None => out.push(p),
        }
    }
    out
}

fn num(v: &Value, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|k| v.get(k)).and_then(|x| x.as_f64().or_else(|| x.as_str()?.parse().ok()))
}
/// Whole seconds, within reason: what is read may be anything.
fn secs(n: f64) -> i64 {
    n.clamp(0.0, 1e11) as i64
}
fn length(minutes: Option<f64>) -> i64 {
    secs(minutes.unwrap_or(0.0) * 60.0)
}
/// A moment as Unix seconds, or written out: `2026-12-26T17:50:51.000Z`.
fn moment(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_f64() {
        // Some count in thousandths.
        return Some(secs(if n > 1e11 { n / 1000.0 } else { n }));
    }
    let s = v.as_str()?;
    let day = Date::parse(s.get(..10)?)?;
    let part = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<i64>().ok());
    let mut t = day.days() * DAY;
    if s.len() > 10 {
        t += part(11..13)? * 3600 + part(14..16)? * 60 + part(17..19).unwrap_or(0);
    }
    // `+02:00` at the end.
    let zone = s.len().checked_sub(6).and_then(|i| s.get(i..)).filter(|z| s.len() > 19 && z.starts_with(['+', '-']) && z.as_bytes()[3] == b':');
    if let Some(z) = zone {
        let away = z.get(1..3)?.parse::<i64>().ok()? * 3600 + z.get(4..6)?.parse::<i64>().ok()? * 60;
        t -= if z.starts_with('-') { -away } else { away };
    }
    Some(t)
}

/// What Claude Code passes to a status line command on stdin.
pub fn claude(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let limits = v.get("rate_limits")?;
    let win = |k: &str, length: i64| {
        let w = limits.get(k)?;
        Some(Window { label: String::new(), used: num(w, &["used_percentage"])? as f32, resets_at: secs(num(w, &["resets_at"])?), length })
    };
    let windows: Vec<_> = [win("five_hour", 5 * 3600), win("seven_day", 7 * DAY)].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, spare: 0 })
}

/// Session files arrive in descending modification order. On Windows NTFS, an open
/// session file can keep an older modification timestamp while receiving newer events,
/// so check all candidate files rather than stopping early on `mtime`.
pub fn newest_codex<T>(files: &[(i64, T)], signed_in: Option<i64>, read: impl Fn(&T) -> Option<Vec<u8>>) -> Option<Plan> {
    let mut best: Option<Plan> = None;
    for (at, file) in files {
        let Some(bytes) = read(file) else { continue };
        // File timestamps alone cannot establish which side of a sign-in a reading belongs to.
        let fallback = if signed_in.is_some() { 0 } else { *at };
        let Some(plan) = codex(&String::from_utf8_lossy(&bytes), fallback) else { continue };
        if signed_in.is_some_and(|t| plan.seen <= t) {
            continue;
        }
        if best.as_ref().is_none_or(|p| p.seen < plan.seen) {
            best = Some(plan);
        }
    }
    best
}

/// Checks a JSON-RPC response line and returns `(id, ok)` where `ok` means `result` is present without `error`.
pub fn rpc_response(json: &str) -> Option<(u64, bool)> {
    let v: Value = serde_json::from_str(json).ok()?;
    let id = v.get("id")?.as_u64()?;
    let ok = v.get("result").is_some() && v.get("error").is_none_or(Value::is_null);
    Some((id, ok))
}

/// Live limits returned by `codex app-server` for `account/rateLimits/read`.
pub fn codex_rpc(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let result = v.get("result").unwrap_or(&v);
    let limits = result.pointer("/rateLimitsByLimitId/codex").or_else(|| result.get("rateLimits"))?;
    let mut windows = vec![];
    for (k, default_length) in [("primary", 5 * 3600), ("secondary", 7 * DAY)] {
        let Some(w) = limits.get(k).filter(|w| w.is_object()) else { continue };
        let Some(used) = num(w, &["usedPercent", "used_percent"]) else { continue };
        let used = used.clamp(0.0, 100.0) as f32;
        let long = num(w, &["windowDurationMins", "window_minutes"]).map(|m| length(Some(m))).filter(|l| *l > 0).unwrap_or(default_length);
        let resets_at = num(w, &["resetsAt", "resets_at", "reset_at"]).map(secs).unwrap_or(0);
        windows.push(Window { label: String::new(), used, resets_at, length: long });
    }
    let spare = result.pointer("/rateLimitResetCredits/availableCount").and_then(Value::as_u64).unwrap_or(0) as u32;
    (!windows.is_empty()).then(|| Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows, seen, spare })
}

/// Live limits returned by `agy usage --json`.
pub fn antigravity(json: &str, seen: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    if v.get("status").and_then(Value::as_str) != Some("SUCCESS") {
        return None;
    }
    let groups = v.pointer("/command/data/groups")?.as_array()?;
    let mut windows = vec![];
    for g in groups {
        let group_name = g.get("name").and_then(Value::as_str).unwrap_or_default();
        let short = match group_name {
            "Gemini Models" => "Gemini",
            "Claude and GPT models" => "Claude / GPT",
            other if !other.is_empty() => other,
            _ => "Model",
        };
        let mut buckets: Vec<&Value> = g.get("buckets").and_then(Value::as_array).into_iter().flatten().collect();
        buckets.sort_by_key(|b| match b.get("window").and_then(Value::as_str).unwrap_or_default() {
            "5h" => 1,
            "weekly" => 2,
            "monthly" => 3,
            _ => 4,
        });
        for b in buckets {
            let Some(rem) = num(b, &["remaining_fraction"]) else { continue };
            let used = ((1.0 - rem) * 100.0).clamp(0.0, 100.0) as f32;
            let (win_label, win_len) = match b.get("window").and_then(Value::as_str).unwrap_or_default() {
                "5h" => ("5h", 5 * 3600),
                "weekly" => (crate::i18n::tr("Week"), 7 * DAY),
                "monthly" => (crate::i18n::tr("Month"), 30 * DAY),
                _ => (b.get("name").and_then(Value::as_str).unwrap_or("Limit"), 0),
            };
            let resets_at = b.get("reset_time").and_then(moment).unwrap_or(0);
            windows.push(Window { label: format!("{short} · {win_label}"), used, resets_at, length: win_len });
        }
    }
    (!windows.is_empty()).then(|| Plan { id: "antigravity".into(), name: "Antigravity".into(), maker: "Antigravity".into(), windows, seen, spare: 0 })
}
/// `Dec 28, 5:20am`, `Jan 2, 2027, 10am` or `5:20am`, in local time.
fn written(s: &str, now: i64, to_local: &dyn Fn(i64) -> i64) -> Option<i64> {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let parts: Vec<&str> = s.split([' ', ',']).filter(|p| !p.is_empty()).collect();
    let (clock, day) = parts.split_last()?;
    let digits = clock.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let (h, m) = digits.split_once(':').unwrap_or((digits, "0"));
    let (h, m) = (h.parse::<i64>().ok().filter(|h| *h < 24)?, m.parse::<i64>().ok().filter(|m| *m < 60)?);
    let h = match &clock[digits.len()..] {
        "am" => h % 12,
        "pm" => h % 12 + 12,
        _ => h,
    };
    let here = to_local(now);
    let today = here.div_euclid(DAY);
    let on = |y: i32, m: &str, d: &str| Some(Date::new(y, MONTHS.iter().position(|x| *x == m)? as u8 + 1, d.parse().ok()?).days());
    let y = Date::from_days(today).y;
    let time = h * 3600 + m * 60;
    let days = match day {
        [] => today + (today * DAY + time < here) as i64,
        [m, d] => on(y, m, d).filter(|x| *x >= today - 1).or_else(|| on(y + 1, m, d))?,
        [m, d, y] => on(y.parse().ok()?, m, d)?,
        _ => return None,
    };
    let at = days * DAY + time;
    let guess = at - (here - now);
    Some(guess - (to_local(guess) - at))
}
/// What Claude Code answers to `/usage`, as it would hand it to its status line.
pub fn told(text: &str, now: i64, to_local: &dyn Fn(i64) -> i64) -> Option<String> {
    let win = |name: &str| {
        let l = text.lines().find_map(|l| l.trim().strip_prefix(name))?;
        let used = l.split_once('%')?.0.trim().parse::<f64>().ok()?;
        let at = l.split_once("resets ").and_then(|r| written(r.1.split('(').next()?, now, to_local));
        Some(serde_json::json!({ "used_percentage": used, "resets_at": at.unwrap_or(0) }))
    };
    let limits: serde_json::Map<_, _> =
        [("five_hour", "Current session:"), ("seven_day", "Current week (all models):")].into_iter().filter_map(|(k, name)| Some((k.to_string(), win(name)?))).collect();
    (!limits.is_empty()).then(|| serde_json::json!({ "rate_limits": limits }).to_string())
}
/// The history the Claude app keeps of the limits of the plan. It does not say when they start over, so nothing is known of a limit once
/// all of its time has gone by since.
pub fn claude_app(json: &str, now: i64) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let (seen, last) = v.get("samples")?.as_array()?.iter().filter_map(|s| Some((secs(num(s, &["t"])? / 1000.0), s.get("u")?))).max_by_key(|s| s.0)?;
    let win = |k: &str, length: i64| {
        let used = num(last, &[k])?.clamp(0.0, 100.0) as f32;
        (now - seen < length).then(|| Window { label: String::new(), used, resets_at: 0, length })
    };
    let windows: Vec<_> = [win("fh", 5 * 3600), win("sd", 7 * DAY)].into_iter().flatten().collect();
    (!windows.is_empty()).then(|| Plan { id: "claude".into(), name: "Claude".into(), maker: "Claude".into(), windows, seen, spare: 0 })
}

/// The last limits recorded in a Codex session file (one JSON object per line).
pub fn codex(jsonl: &str, seen: i64) -> Option<Plan> {
    jsonl.lines().rev().filter(|l| l.contains("rate_limits")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        if v.get("type").is_some_and(|t| t != "event_msg") || v.pointer("/payload/type").is_some_and(|t| t != "token_count") {
            return None;
        }
        let limits = v.pointer("/payload/rate_limits").or_else(|| v.get("rate_limits"))?;
        // Extra limits (for example, a single model) can follow the plan in the same session.
        if limits.get("limit_id").and_then(Value::as_str).is_some_and(|id| !id.is_empty() && id != "codex") {
            return None;
        }
        // Later writes to the session do not make this reading newer.
        let seen = v.get("timestamp").and_then(moment).unwrap_or(seen);
        let mut windows = vec![];
        for k in ["primary", "secondary"] {
            let Some(w) = limits.get(k).filter(|w| w.is_object()) else { continue };
            let long = num(w, &["window_minutes"]).map(|m| length(Some(m))).unwrap_or(if k == "primary" { 5 * 3600 } else { 7 * DAY });
            let resets_at = num(w, &["resets_at", "resetsAt", "reset_at"]).map(secs).or_else(|| num(w, &["resets_in_seconds"]).map(|t| seen + secs(t))).unwrap_or(0);
            windows.push(Window { label: String::new(), used: num(w, &["used_percent", "usedPercent"])? as f32, resets_at, length: long });
        }
        (!windows.is_empty()).then(|| Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows, seen, spare: 0 })
    })
}

fn beijing_mmdd_hhmm(unix_secs: i64) -> String {
    let bj = unix_secs + 8 * 3600;
    let d = Date::from_days(bj.div_euclid(DAY));
    let rem = bj.rem_euclid(DAY);
    format!("{:02}/{:02} {:02}:{:02}", d.m, d.d, rem / 3600, (rem % 3600) / 60)
}

/// Accepts a fresh `whenreset` cloud forecast snapshot if its `checkedAt` is within 30 minutes and not older than the cached copy.
pub fn whenreset_fresh(json: &str, existing: Option<&str>, now_secs: i64) -> Option<String> {
    let v: Value = serde_json::from_str(json).ok()?;
    let checked = v.get("checkedAt")?.as_i64()?;
    if checked <= 0 || !v.get("forecasts").is_some_and(Value::is_object) {
        return None;
    }
    let now_ms = now_secs * 1000;
    if now_ms - checked > 30 * 60_000 {
        return None;
    }
    let prev = existing.and_then(|e| serde_json::from_str::<Value>(e).ok()).and_then(|e| e.get("checkedAt")?.as_i64()).unwrap_or(0);
    (checked >= prev).then(|| json.to_string())
}

/// Applies `whenreset` extra-reset forecast and Beijing-time check labels onto Codex and Antigravity plans.
pub fn apply_whenreset(plan: &mut Plan, forecast_json: Option<&str>, now_secs: i64) {
    let product = match plan.id.as_str() {
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        _ => return,
    };
    let forecast = forecast_json
        .and_then(|j| serde_json::from_str::<Value>(j).ok())
        .and_then(|v| {
            let f = v.pointer(&format!("/forecasts/{product}")).filter(|f| f.is_object())?;
            let due_ms = f.get("due")?.as_i64().filter(|d| *d > now_secs * 1000)?;
            let before = f.get("before").and_then(Value::as_bool).unwrap_or(false);
            Some((due_ms, before))
        });
    if let Some((due_ms, before)) = forecast {
        let weekly = plan.windows.iter().position(|w| w.length == 7 * DAY && (product == "Codex" || w.label.to_ascii_lowercase().starts_with("gemini")));
        if let Some(idx) = weekly {
            let all_unlabeled = plan.windows.iter().all(|w| w.label.is_empty());
            if !plan.windows[idx].label.is_empty() || all_unlabeled {
                let orig = if plan.windows[idx].label.is_empty() { "每周" } else { plan.windows[idx].label.as_str() };
                let prefix = if product == "Antigravity" && matches!(orig, "Gemini · 每周" | "Gemini · Week") { "Gemini周" } else { orig };
                let label = format!("{prefix} 额外{}{}(北京)", beijing_mmdd_hhmm(due_ms / 1000), if before { "前" } else { "" });
                for (i, w) in plan.windows.iter_mut().enumerate() {
                    if i == idx {
                        w.label = label.clone();
                    } else if all_unlabeled {
                        w.label = "会话".into();
                    }
                }
            }
        }
    }
    let session = (product == "Codex" && plan.seen > 0).then(|| plan.windows.iter().position(|w| w.length == 5 * 3600)).flatten();
    if let Some(idx) = session {
        let all_unlabeled = plan.windows.iter().all(|w| w.label.is_empty());
        if !plan.windows[idx].label.is_empty() || all_unlabeled {
            let time = beijing_mmdd_hhmm(plan.seen);
            for (i, w) in plan.windows.iter_mut().enumerate() {
                if i == idx {
                    let orig = if w.label.is_empty() { "会话" } else { w.label.as_str() };
                    w.label = format!("{orig} 查看{time}(北京)");
                } else if all_unlabeled {
                    w.label = if w.length == 7 * DAY { "每周" } else { "会话" }.into();
                }
            }
        }
    }
}

/// One of the files in which T3 Code keeps what it knows about a provider.
pub fn t3(json: &str) -> Option<Plan> {
    let v: Value = serde_json::from_str(json).ok()?;
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default();
    if v.get("enabled").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let limits = v.get("usageLimits")?;
    let windows: Vec<_> = limits
        .get("windows")?
        .as_array()?
        .iter()
        .filter_map(|w| {
            let label = w.get("label").and_then(Value::as_str).unwrap_or_default();
            Some(Window {
                label: if ["", "Session", "Weekly", "Monthly", "Overall"].contains(&label) { String::new() } else { label.into() },
                used: num(w, &["usedPercent"])? as f32,
                resets_at: w.get("resetsAt").and_then(moment).unwrap_or(0),
                length: length(num(w, &["windowDurationMins"])),
            })
        })
        .collect();
    let (driver, instance) = (text("driver"), text("instanceId"));
    let maker = match driver {
        "claudeAgent" => "Claude".into(),
        "opencode" => "OpenCode".into(),
        d => crate::i18n::capital(d),
    };
    let id = match instance {
        "claudeAgent" => "claude",
        "" => driver,
        i => i,
    };
    if windows.is_empty() || id.is_empty() {
        return None;
    }
    Some(Plan {
        id: id.into(),
        name: if text("displayName").is_empty() { maker.clone() } else { text("displayName").into() },
        maker,
        windows,
        seen: limits.get("checkedAt").and_then(moment).unwrap_or(0),
        spare: limits.pointer("/resetCredits/availableCount").and_then(Value::as_u64).unwrap_or(0) as u32,
    })
}

/// Numbers somebody writes down for us: one account, a list of them, or `{"accounts": […]}`.
/// `{"name": "…", "windows": [{"label": "…", "used": 42, "of": 100, "resets_at": …, "minutes": 10080}]}`
pub fn own(json: &str, from: &str, seen: i64) -> Vec<Plan> {
    if let Some(p) = t3(json) {
        return vec![p];
    }
    let Ok(v) = serde_json::from_str::<Value>(json) else { return vec![] };
    let list = match v.get("accounts").unwrap_or(&v) {
        Value::Array(a) => a.clone(),
        one => vec![one.clone()],
    };
    let plan = |v: &Value| {
        let name = v.get("name")?.as_str()?.to_string();
        let one = |w: &Value| {
            let of = num(w, &["of"]).filter(|o| *o > 0.0).unwrap_or(100.0);
            Some(Window {
                label: w.get("label").and_then(Value::as_str).unwrap_or_default().into(),
                used: (num(w, &["used"])? / of * 100.0).clamp(0.0, 100.0) as f32,
                resets_at: w.get("resets_at").and_then(moment).unwrap_or(0),
                length: length(num(w, &["minutes"])),
            })
        };
        let windows: Vec<_> = v.get("windows")?.as_array()?.iter().filter_map(one).collect();
        let seen = v.get("seen").and_then(moment).unwrap_or(seen);
        (!windows.is_empty()).then(|| Plan { id: format!("{from}#{name}"), maker: name.clone(), name, windows, seen, spare: 0 })
    };
    list.iter().filter_map(plan).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(used: f32, resets_at: i64, length: i64) -> Window {
        Window { label: String::new(), used, resets_at, length }
    }
    #[test]
    fn reads_claude() {
        let p = claude(r#"{"model":{},"rate_limits":{"five_hour":{"used_percentage":34,"resets_at":1000},"seven_day":{"used_percentage":58.5,"resets_at":2000}}}"#, 5).unwrap();
        assert_eq!(p.windows, [win(34.0, 1000, 18000), win(58.5, 2000, 7 * DAY)]);
        assert_eq!(claude(r#"{"rate_limits":{}}"#, 0), None);
        assert_eq!(claude("nope", 0), None);
    }
    #[test]
    fn reads_the_answer_of_claude_code() {
        let now = 1_798_421_103;
        let ask = |text: &str| claude(&told(text, now, &|t| t + 3 * 3600)?, now).map(|p| p.windows);
        let text = "Your plan\n\nCurrent session: 10% used · resets Dec 28, 5:20am (Europe/Istanbul)\nCurrent week (all models): 38% used · resets Jan 2, 2027, 10am (Europe/Istanbul)\nCurrent week (Fable): 0% used";
        let both = vec![win(10.0, 1_798_424_400, 18000), win(38.0, 1_798_873_200, 7 * DAY)];
        assert_eq!(ask(text), Some(both.clone()));
        assert_eq!(ask(&text.replace("Dec 28, ", "").replace("2, 2027,", "2,")), Some(both));
        assert_eq!(ask("Current session: 0% used\nCurrent week (all models): x"), Some(vec![win(0.0, 0, 18000)]));
        assert_eq!((ask(""), ask("Please log in"), ask("Current session: soon")), (None, None, None));
    }
    const APP: &str = r#"{"version":2,"samples":[{"t":100000000,"org":"a","u":{"fh":9,"sd":28}},{"t":101000000,"org":"a","u":{"fh":12,"sd":28}},{"t":99000000,"u":{}}]}"#;
    #[test]
    fn reads_the_claude_app() {
        let used = |now| claude_app(APP, now).into_iter().flat_map(|p| p.windows).map(|w| w.used).collect::<Vec<_>>();
        let p = claude_app(APP, 101_000).unwrap();
        assert_eq!((p.id.as_str(), p.seen), ("claude", 101_000));
        assert_eq!(p.windows, [win(12.0, 0, 18000), win(28.0, 0, 7 * DAY)]);
        assert_eq!((used(101_000 + 17_999), used(101_000 + 18_000), used(101_000 + 7 * DAY)), (vec![12.0, 28.0], vec![28.0], vec![]));
        for bad in ["", "[]", "{}", r#"{"samples":[]}"#, r#"{"samples":[{"t":1,"u":{}}]}"#, r#"{"samples":[{"t":"x","u":{"fh":1}}]}"#] {
            assert_eq!(claude_app(bad, 0), None, "{bad}");
        }
    }
    #[test]
    fn an_older_reading_can_know_when_it_starts_over() {
        let line = |resets: i64, seen| claude(&format!(r#"{{"rate_limits":{{"five_hour":{{"used_percentage":5,"resets_at":{resets}}}}}}}"#), seen).unwrap();
        let app = || claude_app(APP, 101_000).unwrap();
        for all in [vec![line(110_000, 95_000), app()], vec![app(), line(110_000, 95_000)]] {
            let m = merge(all);
            assert_eq!((m.len(), &m[0].windows[..]), (1, &[win(12.0, 110_000, 18000), win(28.0, 0, 7 * DAY)][..]));
        }
        assert_eq!(merge(vec![line(100_500, 95_000), app()])[0].windows[0].resets_at, 0, "that one was over before");
        assert_eq!(merge(vec![app(), line(120_000, 102_000)])[0].windows, [win(5.0, 120_000, 18000)], "a newer one counts whole");
    }
    #[test]
    fn reads_the_last_codex_line() {
        let f = "{\"payload\":{\"type\":\"token_count\",\"rate_limits\":{\"primary\":{\"used_percent\":10.0,\"window_minutes\":300,\"resets_at\":50}}}}\n{\"x\":1}\n{\"payload\":{\"rate_limits\":{\"primary\":{\"used_percent\":46.0,\"window_minutes\":300,\"resets_at\":99},\"secondary\":{\"used_percent\":61.0,\"window_minutes\":10080,\"resets_in_seconds\":10}}}}\nbroken rate_limits";
        assert_eq!(codex(f, 100).unwrap().windows, [win(46.0, 99, 18000), win(61.0, 110, 7 * DAY)]);
    }
    #[test]
    fn switching_accounts_waits_for_a_new_reading() {
        let line = r#"{"timestamp":90,"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":99,"resets_at":700}}}}"#;
        let files = [(130, line), (119, line)];
        let read = |s: &&str| Some(s.as_bytes().to_vec());
        assert_eq!(newest_codex(&files, None, read).unwrap().seen, 90);
        assert_eq!(newest_codex(&files, Some(100), read), None);
        assert_eq!(newest_codex(&files, Some(90), read), None);
        let missing = line.replace(r#""timestamp":90,"#, "");
        assert_eq!(newest_codex(&[(130, missing.as_str())], Some(100), read), None);
        let fresh =
            r#"{"timestamp":115,"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":53,"resets_at":700},"secondary":{"used_percent":8,"resets_at":800}}}}"#;
        let plan = newest_codex(&[(130, line), (119, fresh)], Some(100), read).unwrap();
        assert_eq!(plan.seen, 115);
        let ai = Ai::default();
        let left = |which| (ai.shown(plan.main(which, 120).unwrap().used / 100.0) * 100.0).round() as i32;
        assert_eq!((left(Number::Session), left(Number::Week)), (47, 92));
    }
    #[test]
    fn unrelated_session_events_are_not_usage_readings() {
        let quoted = r#"{"type":"response_item","payload":{"rate_limits":{"primary":{"used_percent":1,"resets_at":900}}}}"#;
        assert_eq!(codex(quoted, 135), None);
    }
    #[test]
    fn a_separate_limit_is_not_the_codex_plan() {
        let plan = r#"{"payload":{"rate_limits":{"limit_id":"codex","primary":{"used_percent":46,"resets_at":600}}}}"#;
        let other = r#"{"payload":{"rate_limits":{"limit_id":"codex_other","primary":{"used_percent":98,"resets_at":700}}}}"#;
        assert_eq!(codex(&format!("{plan}\n{other}"), 100).unwrap().windows, [win(46.0, 600, 18000)]);
        assert_eq!(codex(other, 100), None);
    }
    #[test]
    fn writing_to_a_session_does_not_refresh_its_limits() {
        let line = r#"{"timestamp":"1970-01-01T00:01:00.500Z","payload":{"rate_limits":{"primary":{"used_percent":80,"resets_in_seconds":30}}}}"#;
        let p = codex(line, 120).unwrap();
        assert_eq!(p.seen, 60);
        assert_eq!(p.windows, [win(80.0, 90, 18000)]);
        let files = [(120, Some(line.to_string())), (100, None), (80, Some(line.replace("01:00", "01:15"))), (70, None)];
        let newest = newest_codex(&files, None, |file| Some(file.as_ref()?.as_bytes().to_vec())).unwrap();
        assert_eq!((newest.seen, newest.windows[0].resets_at), (75, 105));
    }
    const T3: &str = r#"{"displayName":"Work","driver":"cursor","instanceId":"cursor_work","enabled":true,"auth":{"x":1},"usageLimits":{"checkedAt":"1970-01-02T00:00:10.500Z","windows":[
        {"id":"a","kind":"monthly","label":"Other Models","usedPercent":100,"resetsAt":"1970-01-03T01:00:00.000Z","windowDurationMins":44640},
        {"id":"t","kind":"monthly","label":"Overall","usedPercent":66.6,"resetsAt":"1970-01-03T01:00:00.000Z","windowDurationMins":44640}],"resetCredits":{"availableCount":2}}}"#;
    #[test]
    fn reads_t3_code() {
        let p = t3(T3).unwrap();
        assert_eq!((p.id.as_str(), p.name.as_str(), p.maker.as_str(), p.seen, p.spare), ("cursor_work", "Work", "Cursor", DAY + 10, 2));
        assert_eq!(p.windows[1], win(66.6, 2 * DAY + 3600, 44640 * 60));
        assert_eq!(p.main(Number::Fullest, 0).unwrap().used, 66.6, "one model being used up is not the whole plan");
        assert_eq!(t3(r#"{"driver":"claudeAgent","instanceId":"claudeAgent","usageLimits":{"windows":[{"label":"Weekly","usedPercent":3}]}}"#).unwrap().id, "claude");
        for bad in ["", "[]", "{}", r#"{"driver":"x","usageLimits":{"windows":[],"unavailable":{}}}"#, &T3.replace("true", "false")] {
            assert_eq!(t3(bad), None, "{bad}");
        }
    }
    #[test]
    fn reads_what_people_write() {
        let p = own(r#"[{"name":"Budget","windows":[{"label":"Tokens","used":5,"of":20,"resets_at":"1970-01-02","minutes":60}]},{"name":"empty","windows":[]},7]"#, "f", 9);
        assert_eq!((p.len(), p[0].id.as_str(), p[0].windows[0].used, p[0].windows[0].resets_at, p[0].seen), (1, "f#Budget", 25.0, DAY, 9));
        assert_eq!(own(r#"{"accounts":[{"name":"A","windows":[{"used":300}]}]}"#, "f", 0)[0].windows[0].used, 100.0);
        assert_eq!(own(T3, "f", 0)[0].id, "cursor_work");
        assert!(own("{", "f", 0).is_empty() && own("{}", "f", 0).is_empty());
    }
    #[test]
    fn knows_moments() {
        let m = |s: &str| moment(&Value::String(s.into()));
        assert_eq!(m("1970-01-01T02:00:00+02:00"), Some(0));
        assert_eq!(m("1970-01-01T00:00:05.250Z"), Some(5));
        assert_eq!(moment(&serde_json::json!(1_700_000_000_000i64)), Some(1_700_000_000));
        assert_eq!((m("soon"), m("1970-01-01T"), m("ąęśćżźółnń")), (None, None, None));
    }
    #[test]
    fn the_newest_reading_counts() {
        let p = |id: &str, seen| Plan { id: id.into(), seen, ..Default::default() };
        let m = merge(vec![p("a", 1), p("b", 5), p("a", 3), p("b", 2)]);
        assert_eq!(m.iter().map(|p| (p.id.as_str(), p.seen)).collect::<Vec<_>>(), [("a", 3), ("b", 5)]);
    }
    #[test]
    fn every_maker_keeps_its_colour() {
        assert_ne!(brand("Claude"), brand("Codex"));
        assert_eq!((brand("codex"), brand("Someone")), (brand("Codex"), brand("someone")));
        assert!(!BRANDS.iter().any(|b| b.1 == brand("Someone")));
    }
    #[test]
    fn one_account_of_each_service_is_on_the_bar() {
        let p = |id: &str, maker: &str| Plan { id: id.into(), maker: maker.into(), ..Default::default() };
        let all = [p("a", "A"), p("a2", "A"), p("b", "B"), p("c", "C"), p("d", "D")];
        let mut cfg = Ai::default();
        assert_eq!(seats(&cfg, &all), [Seat::Bar, Seat::Panel, Seat::Bar, Seat::Bar, Seat::Panel]);
        cfg.accounts = [("a".to_string(), Seat::Hidden), ("a2".to_string(), Seat::Bar)].into();
        assert_eq!(seats(&cfg, &all)[..2], [Seat::Hidden, Seat::Bar]);
    }
    #[test]
    fn predicts() {
        let w = win(80.0, 18000, 18000);
        assert!(w.runs_out(9000).is_some_and(|s| (s - 2250).abs() < 3));
        assert_eq!((w.current(18000).used, win(80.0, 0, 0).current(5).used), (0.0, 80.0));
        assert_eq!((w.gone(9000), w.gone(-1), w.gone(18000)), (Some(0.5), None, None));
        assert_eq!((win(30.0, 7 * DAY, 7 * DAY).runs_out(5 * DAY), win(9.0, 18000, 18000).runs_out(10), win(50.0, 0, 0).runs_out(5)), (None, None, None));
    }
    #[test]
    fn codex_keeps_usage_without_reset_time() {
        let older = r#"{"payload":{"rate_limits":{"primary":{"used_percent":12,"resets_at":400},"secondary":{"used_percent":22,"resets_at":800}}}}"#;
        let latest = r#"{"payload":{"rate_limits":{"primary":{"used_percent":91,"window_minutes":300,"resets_at":null},"secondary":{"used_percent":53,"window_minutes":10080,"resets_at":900}}}}"#;
        let plan = codex(&format!("{older}\n{latest}"), 100).unwrap();
        assert_eq!(plan.windows, [win(91.0, 0, 18000), win(53.0, 900, 7 * DAY)]);
        assert_eq!(plan.windows[0].current(1000).used, 91.0);
        assert_eq!(plan.windows[0].runs_out(100), None);
    }
    #[test]
    fn says_it_once() {
        assert_eq!([turn(89.0, 91.0), turn(91.0, 95.0), turn(95.0, 89.0), turn(95.0, 0.0), turn(0.0, 10.0)], [Some(Turn::NearlyOut), None, None, Some(Turn::Fresh), None]);
    }
    #[test]
    fn reads_codex_rpc_and_open_ntfs_sessions() {
        let rpc = r#"{"id":2,"result":{"rateLimitsByLimitId":{"codex":{"primary":{"usedPercent":57,"windowDurationMins":300,"resetsAt":1798464939},"secondary":{"usedPercent":25,"windowDurationMins":10080,"resetsAt":1799031125}}},"rateLimitResetCredits":{"availableCount":1}}}"#;
        assert_eq!(rpc_response(rpc), Some((2, true)));
        assert_eq!(rpc_response(r#"{"method":"x","params":{"id":20}}"#), None);
        assert_eq!(rpc_response(r#"{"id":1,"error":{"code":-1}}"#), Some((1, false)));
        let p = codex_rpc(rpc, 1000).unwrap();
        assert_eq!((p.id.as_str(), p.name.as_str(), p.seen, p.spare), ("codex", "Codex", 1000, 1));
        assert_eq!(p.windows, [win(57.0, 1798464939, 18000), win(25.0, 1799031125, 7 * DAY)]);
        let partial = r#"{"result":{"rateLimits":{"primary":{},"secondary":{"usedPercent":25}}}}"#;
        assert_eq!(codex_rpc(partial, 1000).unwrap().windows, [win(25.0, 0, 7 * DAY)]);
        let older_closed = r#"{"timestamp":200,"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":99,"resets_at":300}}}}"#;
        let open_newer = r#"{"timestamp":500,"payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":38,"resets_at":900}}}}"#;
        let newest = newest_codex(&[(180, older_closed), (120, open_newer)], None, |s| Some(s.as_bytes().to_vec())).unwrap();
        assert_eq!((newest.seen, newest.windows[0].used), (500, 38.0));
    }
    #[test]
    fn reads_antigravity_usage() {
        let json = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"name":"Gemini Models","buckets":[{"window":"weekly","remaining_fraction":0.9,"reset_time":"2027-01-04T02:59:45Z"},{"window":"5h","remaining_fraction":0.75,"reset_time":"2026-12-28T08:22:40Z"}]},{"name":"Claude and GPT models","buckets":[{"window":"5h","remaining_fraction":1}]}]}}}"#;
        let p = antigravity(json, 1234).unwrap();
        assert_eq!((p.id.as_str(), p.name.as_str(), p.maker.as_str(), p.seen), ("antigravity", "Antigravity", "Antigravity", 1234));
        assert_eq!(p.windows.len(), 3);
        assert_eq!((p.windows[0].label.as_str(), p.windows[0].used.round() as i32, p.windows[0].length), ("Gemini · 5h", 25, 18000));
        assert_eq!((p.windows[1].used.round() as i32, p.windows[1].length), (10, 7 * DAY));
        assert_eq!((p.windows[2].label.as_str(), p.windows[2].used.round() as i32), ("Claude / GPT · 5h", 0));
        assert_eq!(antigravity(r#"{"status":"ERROR"}"#, 0), None);
    }
    #[test]
    fn applies_whenreset_forecasts_and_beijing_time() {
        let snap = r#"{"checkedAt":1798473008556,"forecasts":{"Codex":{"due":1798502400000,"before":true},"Antigravity":{"due":1798502400000,"before":false}}}"#;
        assert!(whenreset_fresh(snap, None, 1_798_473_500).is_some());
        assert!(whenreset_fresh(snap, None, 1_798_480_000).is_none());
        let mut codex_plan = Plan { id: "codex".into(), name: "Codex".into(), maker: "Codex".into(), windows: vec![win(50.0, 0, 5 * 3600), win(20.0, 0, 7 * DAY)], seen: 1_798_473_475, spare: 0 };
        apply_whenreset(&mut codex_plan, Some(snap), 1_798_473_500);
        assert_eq!(codex_plan.windows[0].label, "会话 查看12/28 23:57(北京)");
        assert_eq!(codex_plan.windows[1].label, "每周 额外12/29 08:00前(北京)");
        let mut agy_plan = Plan {
            id: "antigravity".into(),
            name: "Antigravity".into(),
            maker: "Antigravity".into(),
            windows: vec![Window { label: "Gemini · 5h".into(), used: 10.0, resets_at: 0, length: 5 * 3600 }, Window { label: "Gemini · Week".into(), used: 20.0, resets_at: 0, length: 7 * DAY }],
            seen: 1_798_473_475,
            spare: 0,
        };
        apply_whenreset(&mut agy_plan, Some(snap), 1_798_473_500);
        assert_eq!(agy_plan.windows[1].label, "Gemini周 额外12/29 08:00(北京)");
    }
}
