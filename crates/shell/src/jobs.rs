//! Work done away from the interface: files, network, pictures. Each job sends its result back.
use smooth_core::agents::Agent;
use smooth_core::color::Color;
use smooth_core::date::{self, Date};
use smooth_core::feeds::{self, Town, Weather};
use smooth_core::i18n::tr;
use smooth_core::ics::{self, Event};
use smooth_core::removal::Remove;
use smooth_core::stash::{is_shot, Picture, StashKind};
use smooth_core::store::write_atomic;
use smooth_core::usage::{self, Plan};
use smooth_platform as os;
use smooth_platform::image::Pixels;
use smooth_platform::util::{data_dir, hwnd, thread, to_local};
use smooth_platform::Post;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Everything that arrives from other threads.
pub enum Msg {
    Key(os::keys::Key),
    Track(Option<os::media::Track>),
    Players(Vec<os::media::Player>),
    Lyrics(smooth_core::lyrics::Song, Option<Vec<smooth_core::lyrics::Line>>),
    Levels([f32; os::audio::BANDS]),
    Sound(os::audio::Sound),
    AppVolume((String, f32)),
    Net(os::net::Net),
    Hotspot(Option<bool>),
    Desktop(os::desktop::Click),
    DesktopDone(bool),
    Screens(Vec<os::power::Screen>),
    Charges(Vec<smooth_core::charge::Charge>),
    Schemes((Option<os::power::Mode>, Vec<os::power::Plan>)),
    InUse(os::privacy::InUse),
    Notes(os::notify::Event),
    Phone(os::phone::Event),
    Mail(u64, String, os::mail::Event),
    ForPhone(String, String),
    Tray(os::tray::Event),
    Windows(os::wins::Change),
    Stats(os::stats::Stats, Option<Vec<os::stats::Process>>),
    Copied(Copied),
    /// The pointer moves with something dragged out of the stash.
    Dragged,
    /// It has been let go; `true` when somebody took it.
    Taken(bool),
    Icon(String, Option<Pixels>),
    /// The id and the name of an app that is gone, or what went wrong.
    Uninstalled(String, String, Result<(), String>),
    Apps(Vec<os::apps::App>),
    /// Installed apps changed on this computer.
    AppsChanged,
    /// What is pinned to the Windows taskbar.
    Pins(Vec<smooth_core::tasks::Shortcut>),
    Name(String, String),
    Recent(Vec<(String, String)>),
    Files(String, Vec<os::files::Hit>),
    Index(os::index::Event),
    Recycled(String, Result<bool, String>),
    Weather(Town, Option<Weather>),
    Towns(String, Option<Vec<Town>>),
    Place(os::place::Fix),
    Events(Vec<Event>),
    Github(Vec<(Date, u8, u32)>),
    Limits(Vec<Plan>, Found),
    Release(crate::update::Answer),
    /// How much of the new version is here, 0–1.
    Fetched(f32),
    Brought(smooth_core::release::Version, Result<(), crate::update::Trouble>),
    /// It is in place, or what went wrong.
    Updated(Result<(), String>),
    /// The threads of T3 Code, if they could be read.
    Agents(Option<Vec<Agent>>),
    /// A small picture of the desktop, its colour, and blurred ones for glass, by screen.
    Wallpaper(Pixels, Option<Color>, Vec<(isize, Pixels)>),
    Wallpapers(Vec<String>),
    ChosenIcon(String, String),
    /// Colour under the pointer while picking; `true` when it was clicked.
    Picked(Option<(Color, i32, i32, bool)>),
}

/// A way back to the interface's thread, which it wakes up.
#[derive(Clone)]
pub struct Link {
    tx: Sender<Msg>,
    host: isize,
    woken: Arc<AtomicBool>,
}
impl Link {
    pub fn new(host: isize) -> (Link, Receiver<Msg>) {
        let (tx, rx) = channel();
        (Link { tx, host, woken: Default::default() }, rx)
    }
    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
        // One wake-up is enough for any number of messages.
        if !self.woken.swap(true, SeqCst) {
            unsafe {
                let _ = PostMessageW(Some(hwnd(self.host)), crate::win::WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }
    /// Call before reading the messages.
    pub fn awake(&self) {
        self.woken.store(false, SeqCst);
    }
    pub fn post<T: 'static>(&self, wrap: fn(T) -> Msg) -> Post<T> {
        let me = Mutex::new(self.clone());
        Arc::new(move |v| me.lock().unwrap().send(wrap(v)))
    }
}

pub fn hotspot(link: &Link, to: Option<bool>) {
    let link = link.clone();
    thread("hotspot", move || {
        if to.is_some_and(|on| !os::hotspot::switch(on)) {
            os::util::open(HOTSPOT);
        }
        link.send(Msg::Hotspot(os::hotspot::on()));
    });
}
pub const HOTSPOT: &str = "ms-settings:network-mobilehotspot";

/// Loads pictures. Windows takes some 35 ms for one icon of a store app, hence several threads.
pub struct Loader(Sender<(String, Option<isize>)>);
impl Loader {
    pub fn new(link: &Link) -> Loader {
        let (tx, rx) = channel::<(String, Option<isize>)>();
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, link) = (rx.clone(), link.clone());
            thread("pictures", move || loop {
                let Ok((key, window)) = rx.lock().unwrap().recv() else { return };
                let p = crate::icons::load(&key, window);
                link.send(Msg::Icon(key, p));
            });
        }
        Loader(tx)
    }
    pub fn load(&self, key: String, window: Option<isize>) {
        let _ = self.0.send((key, window));
    }
}

pub struct Copied {
    pub kind: StashKind,
    pub picture: Option<Picture>,
    /// A small version of a screenshot, to show at once.
    pub small: Option<Pixels>,
}

/// Reads what was copied, when told that something was. Programs may take their time to hand it over,
/// and a big picture takes a while to save.
pub fn clips(link: &Link) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    let link = link.clone();
    thread("clipboard", move || {
        let mut sequence = 0;
        while rx.recv().is_ok() {
            // Of several in a row only the last is still there.
            while rx.try_recv().is_ok() {}
            // What we copied ourselves is already where it belongs.
            if os::clipboard::owner() == link.host {
                continue;
            }
            // Asked first: the program may be gone once its picture has been read.
            let from = os::clipboard::owner_program().unwrap_or_default();
            let plain = |kind| Some(Copied { kind, picture: None, small: None });
            let c = os::clipboard::read_changed(0, &mut sequence).and_then(|c| match c {
                os::clipboard::Clip::Text(t) => plain(StashKind::Text(t)),
                os::clipboard::Clip::Files(f) => plain(StashKind::Files(f)),
                os::clipboard::Clip::Image(p) => keep_picture(&p, None, &from),
                os::clipboard::Clip::Png(b) => keep_picture(&os::image::decode(&b, 0).ok()?, Some(&b), &from),
            });
            if let Some(c) = c {
                link.send(Msg::Copied(c));
            }
        }
    });
    tx
}
/// The longer side of a picture that is looked at closely.
pub const BIG: u32 = 720;
/// Save a picture that was copied. It gets a name that says something wherever it is dragged to, in a
/// folder of its own.
fn keep_picture(p: &Pixels, png: Option<&[u8]>, from: &str) -> Option<Copied> {
    let shot = is_shot(from, os::keys::since_snip());
    let dir = data_dir().join("stash");
    // The same picture gets the same name, so copying it twice keeps it once.
    let sum = p.bgra.as_chunks::<8>().0.iter().fold(p.w as u64 * 31 + p.h as u64, |h, c| (h.rotate_left(5) ^ u64::from_le_bytes(*c)).wrapping_mul(0x517c_c1b7_2722_0a95));
    let own = dir.join(format!("{sum:016x}"));
    // Versions before 0.4 had no folders.
    let old = own.with_extension("png");
    let there = || std::fs::read_dir(&own).ok()?.flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "png"));
    let path = match Some(old).filter(|o| o.exists()).or_else(there) {
        Some(p) => p,
        None => {
            std::fs::create_dir_all(&own).ok()?;
            let what = if shot { tr("Screenshot") } else { tr("Picture") };
            let path = own.join(format!("{what} {}.png", date::stamp(os::util::local_now())));
            match png {
                Some(b) => smooth_core::store::write_atomic(&path, b).ok()?,
                None => os::image::save_png(&path, p).ok()?,
            }
            path
        }
    };
    let k = (BIG as f32 / p.w.max(p.h) as f32).min(1.0);
    Some(Copied {
        picture: Some(Picture { w: p.w, h: p.h, bytes: path.metadata().map_or(0, |m| m.len()), shot }),
        small: shot.then(|| p.shrink((p.w as f32 * k) as u32, (p.h as f32 * k) as u32)),
        kind: StashKind::Image(path.to_string_lossy().into_owned()),
    })
}

#[derive(Clone, Copy)]
pub struct StatsAsk {
    pub disks: bool,
    pub disk_activity: bool,
    pub top: Option<bool>,
}

/// Measures the computer when asked: `Some(true)` also lists what takes the most memory, `Some(false)` processor.
pub fn stats(link: &Link) -> Sender<StatsAsk> {
    let (tx, rx) = channel::<StatsAsk>();
    let link = link.clone();
    thread("stats", move || {
        let mut s = os::stats::Sampler::default();
        while let Ok(mut ask) = rx.recv() {
            while let Ok(next) = rx.try_recv() {
                ask = next;
            }
            let now = s.sample(ask.disks, ask.disk_activity);
            let list = match ask.top {
                Some(m) => Some(s.top(6, m)),
                None => {
                    s.clear_top();
                    None
                }
            };
            link.send(Msg::Stats(now, list));
        }
    });
    tx
}

static APPS: AtomicU64 = AtomicU64::new(0);
pub fn apps(link: &Link) {
    let link = link.clone();
    let turn = APPS.fetch_add(1, SeqCst) + 1;
    thread("apps", move || {
        // Quick to read, so the bar does not wait for the list of apps to have its pins.
        link.send(Msg::Pins(os::apps::taskbar_pins()));
        let mut v = os::apps::installed();
        for g in os::apps::steam() {
            // Keep the Start shortcut and let the manifest supply the game folder.
            if let Some(a) = v.iter_mut().find(|a| smooth_core::tasks::same_steam_game(&a.id, &a.name, &g.id, &g.name)) {
                if a.id == g.id && a.place.is_empty() {
                    a.place = g.place;
                }
            } else {
                v.push(g);
            }
        }
        v.sort_by_key(|a| a.name.chars().flat_map(|c| smooth_core::search::fold(c).to_lowercase()).collect::<String>());
        // A newer scan has started in the meantime.
        if APPS.load(SeqCst) == turn {
            link.send(Msg::Apps(v));
        }
    });
}
/// Remove an app, and tell when it is gone. An uninstaller asks questions and starts others to do the
/// work, so what counts is the list of Windows. After ten minutes nobody waits any more.
pub fn uninstall(link: &Link, a: os::apps::App) {
    let link = link.clone();
    thread("uninstall", move || {
        let there = || match &a.remove {
            Remove::Entry(e) => os::apps::listed(e),
            Remove::Steam(_) => os::apps::steam().iter().any(|g| g.id == a.id),
            _ => false,
        };
        let done = match os::apps::uninstall(&a.remove) {
            Ok(false) => return,
            Ok(true) => {
                let mut turns = 0;
                while there() {
                    turns += 1;
                    if turns > 300 {
                        return;
                    }
                    std::thread::sleep(Duration::from_secs(2));
                }
                Ok(())
            }
            Err(e) => Err(e),
        };
        link.send(Msg::Uninstalled(a.id, a.name, done));
    });
}
pub fn describe(link: &Link, exe: String) {
    let link = link.clone();
    thread("name", move || {
        let name = os::wins::describe(&exe);
        link.send(Msg::Name(exe, name));
    });
}
pub fn recent(link: &Link) {
    let link = link.clone();
    thread("recent", move || link.send(Msg::Recent(os::apps::recent(6))));
}
pub fn wallpapers(link: &Link) {
    let link = link.clone();
    thread("wallpapers", move || link.send(Msg::Wallpapers(os::wallpaper::choices(60))));
}

static QUERY: AtomicU64 = AtomicU64::new(0);
pub fn files(link: &Link, query: String) {
    let link = link.clone();
    let turn = QUERY.fetch_add(1, SeqCst) + 1;
    thread("files", move || {
        const MAX: usize = 8;
        // Something else may be typed in the meantime.
        let current = || QUERY.load(SeqCst) == turn;
        let mut hits = os::files::search(&query, MAX).unwrap_or_default();
        if !hits.is_empty() && current() {
            link.send(Msg::Files(query.clone(), hits.clone()));
        }
        if hits.len() < MAX && current() {
            hits.extend(os::files::elsewhere(&query, MAX - hits.len()));
            if current() {
                link.send(Msg::Files(query, hits));
            }
        }
    });
}

pub fn recycle(link: &Link, path: String) {
    let link = link.clone();
    std::thread::spawn(move || {
        let done = os::files::recycle(&path).map_err(|e| e.message());
        link.send(Msg::Recycled(path, done));
    });
}

pub fn weather(link: &Link, t: &Town) {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code,is_day&hourly=temperature_2m,weather_code,precipitation_probability&daily=weather_code,temperature_2m_max,temperature_2m_min&timezone=auto&forecast_days=7",
        t.lat, t.lon
    );
    let (link, t) = (link.clone(), t.clone());
    thread("weather", move || link.send(Msg::Weather(t, os::web::get(&url).ok().and_then(|j| feeds::weather(&j)))));
}
const WHOLE: usize = 3;
pub fn towns(link: &Link, name: &str) {
    let code = smooth_core::i18n::language_code().split('-').next().unwrap_or("en");
    let (link, name) = (link.clone(), name.to_string());
    thread("towns", move || {
        let q = smooth_core::search::encode(&name);
        let known = os::web::get(&format!("https://geocoding-api.open-meteo.com/v1/search?count=30&language={code}&name={q}")).ok().map(|j| feeds::towns(&j, &name));
        let more = if known.as_deref().is_some_and(feeds::sure) || name.chars().count() < WHOLE {
            None
        } else {
            let lang = if ["en", "de", "fr"].contains(&code) { code } else { "default" };
            os::web::get(&format!("https://photon.komoot.io/api/?limit=15&lang={lang}&layer=city&layer=district&layer=county&q={q}")).ok().map(|j| feeds::places(&j))
        };
        let answered = known.is_some() || more.is_some();
        let all = known.into_iter().chain(more).flatten().collect();
        link.send(Msg::Towns(name, answered.then(|| feeds::best(all))));
    });
}
pub fn place(link: &Link, ask: bool) {
    let link = link.clone();
    thread("place", move || link.send(Msg::Place(os::place::find(ask))));
}
/// Calendars from last year to next year; a calendar that cannot be fetched keeps its last copy.
pub fn calendars(link: &Link, urls: Vec<String>) {
    let link = link.clone();
    thread("calendars", move || {
        let today = Date::of(os::util::local_now());
        let dir = data_dir().join("calendars");
        let _ = std::fs::create_dir_all(&dir);
        let mut all = vec![];
        for u in &urls {
            let copy = dir.join(format!("{:016x}.ics", hash(u)));
            let text = match os::web::get(u) {
                Ok(t) if t.contains("BEGIN:VCALENDAR") => {
                    let _ = smooth_core::store::write_atomic(&copy, t.as_bytes());
                    t
                }
                _ => std::fs::read_to_string(&copy).unwrap_or_default(),
            };
            all.extend(ics::events(&text, today.add(-60), today.add(370), &to_local));
        }
        all.sort_by_key(|e| e.start);
        link.send(Msg::Events(all));
    });
}
fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}
pub fn github(link: &Link, user: &str) {
    if user.is_empty() || !user.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let url = format!("https://github.com/users/{user}/contributions");
    let link = link.clone();
    thread("github", move || {
        if let Ok(t) = os::web::get(&url) {
            link.send(Msg::Github(feeds::contributions(&t)));
        }
    });
}

/// Where the status line command leaves what Claude Code told it.
pub fn claude_file() -> PathBuf {
    data_dir().join("claude.json")
}
/// Cached live limits from `codex app-server`.
pub fn codex_live_file() -> PathBuf {
    data_dir().join("codex-live.json")
}
/// Cached live limits from `agy usage --json`.
pub fn antigravity_file() -> PathBuf {
    data_dir().join("antigravity-cache.json")
}
/// Cached `whenreset` cloud forecast snapshot.
pub fn whenreset_file() -> PathBuf {
    data_dir().join("whenreset-forecast-cache.json")
}
const WHENRESET_URL: &str = "https://whenreset.imase0527.workers.dev/smooth/forecasts";
fn age(p: &std::path::Path) -> Option<i64> {
    Some(p.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64)
}
/// What the search for limits came upon.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// A change to local sign-in state can mean a different account.
    pub codex_since: Option<i64>,
    /// Accounts T3 Code knows; `None` when it is not on this PC.
    pub t3: Option<usize>,
    /// The Claude app writes its limits down here.
    pub claude: bool,
    /// Accounts in each source of one's own.
    pub own: Vec<usize>,
}

/// Where T3 Code keeps the state of its providers, one file for each.
fn t3_files() -> Option<Vec<PathBuf>> {
    let dir = std::fs::read_dir(os::agents::root()?.join("caches")).ok()?;
    let mut v: Vec<_> = dir.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json")).collect();
    v.sort();
    Some(v)
}
pub fn agents(link: &Link) {
    let link = link.clone();
    thread("agents", move || {
        let rows = os::agents::root().and_then(|r| os::agents::read(&r));
        link.send(Msg::Agents(rows.map(|r| smooth_core::agents::agents(&r))));
    });
}
/// Claude Code only tells its status line in a terminal. Asked like this it answers from the account it is signed in with, without
/// using anything up. `patience`: how old the numbers may be, in seconds.
pub fn ask_claude(link: &Link, cfg: &smooth_core::config::Ai, patience: i64) {
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    let young = age(&claude_file()).is_some_and(|t| os::util::now() - t < patience);
    let mut asked = ASKED.lock().unwrap();
    if young || asked.is_some_and(|t| (t.elapsed().as_secs() as i64) < patience) {
        return;
    }
    *asked = Some(Instant::now());
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("claude", move || {
        let mut c = std::process::Command::new("cmd.exe");
        c.args(["/c", "claude", "-p", "/usage", "--safe-mode", "--no-session-persistence"]).current_dir(data_dir());
        let out = c.stdin(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).output();
        let told = out.ok().and_then(|o| usage::told(&String::from_utf8_lossy(&o.stdout), os::util::now(), &to_local));
        if told.is_some_and(|t| write_atomic(&claude_file(), t.as_bytes()).is_ok()) {
            limits(&link, &cfg);
        }
    });
}
fn find_codex_exe() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA").map(PathBuf::from) {
        let vendor = appdata.join(r"npm\node_modules\@openai\codex\node_modules\@openai\codex-win32-x64\vendor\x86_64-pc-windows-msvc");
        if let Some(found) = [vendor.join(r"bin\codex.exe"), vendor.join(r"codex\codex.exe")].into_iter().find(|p| p.is_file()) {
            return found;
        }
    }
    PathBuf::from("codex.exe")
}
fn find_agy_exe() -> PathBuf {
    let candidates = [std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join(r"agy\bin\agy.exe")), std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join(r".local\bin\agy.exe"))];
    candidates.into_iter().flatten().find(|p| p.is_file()).unwrap_or_else(|| PathBuf::from("agy.exe"))
}
/// Reads live Codex limits via `codex app-server --stdio` JSON-RPC (`account/rateLimits/read`).
pub fn ask_codex(link: &Link, cfg: &smooth_core::config::Ai, patience: i64) {
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    let young = age(&codex_live_file()).is_some_and(|t| os::util::now() - t < patience);
    let mut asked = ASKED.lock().unwrap();
    if young || asked.is_some_and(|t| (t.elapsed().as_secs() as i64) < patience) {
        return;
    }
    let exe = find_codex_exe();
    let since_before = codex_home().and_then(|p| age(&p.join("auth.json")));
    *asked = Some(Instant::now());
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("codex-live", move || {
        use std::io::{BufRead, BufReader, Write};
        let Ok(mut child) = std::process::Command::new(&exe)
            .args(["app-server", "--stdio"])
            .current_dir(data_dir())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
        else {
            return;
        };
        let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return;
        };
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let init = "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"clientInfo\":{\"name\":\"smooth\",\"version\":\"1.0.0\"}}}\n";
        let inited = "{\"jsonrpc\":\"2.0\",\"method\":\"initialized\"}\n";
        let read_req = "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"account/rateLimits/read\",\"params\":{}}\n";
        let mut init_done = false;
        let mut answer = None;
        if stdin.write_all(init.as_bytes()).is_ok() && stdin.flush().is_ok() {
            let deadline = Instant::now() + Duration::from_secs(20);
            while let Some(rem) = deadline.checked_duration_since(Instant::now()) {
                let Ok(line) = rx.recv_timeout(rem) else { break };
                match usage::rpc_response(&line) {
                    Some((1, true)) if !init_done => {
                        init_done = true;
                        if stdin.write_all(inited.as_bytes()).is_err() || stdin.write_all(read_req.as_bytes()).is_err() || stdin.flush().is_err() {
                            break;
                        }
                    }
                    Some((1, false)) if !init_done => break,
                    Some((2, true)) => {
                        answer = Some(line);
                        break;
                    }
                    Some((2, false)) => break,
                    _ => {}
                }
            }
        }
        drop(stdin);
        let _ = child.kill();
        let _ = child.wait();
        let same_account = codex_home().and_then(|p| age(&p.join("auth.json"))) == since_before;
        if same_account && answer.filter(|j| usage::codex_rpc(j, os::util::now()).is_some()).is_some_and(|j| write_atomic(&codex_live_file(), j.as_bytes()).is_ok()) {
            limits(&link, &cfg);
        }
    });
}
/// Reads live Antigravity limits via `agy usage --json`.
pub fn ask_antigravity(link: &Link, cfg: &smooth_core::config::Ai, patience: i64) {
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    let young = age(&antigravity_file()).is_some_and(|t| os::util::now() - t < patience);
    let mut asked = ASKED.lock().unwrap();
    if young || asked.is_some_and(|t| (t.elapsed().as_secs() as i64) < patience) {
        return;
    }
    *asked = Some(Instant::now());
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("antigravity", move || {
        use std::io::Read;
        let Ok(mut child) = std::process::Command::new(find_agy_exe())
            .args(["usage", "--json"])
            .current_dir(data_dir())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
        else {
            return;
        };
        let Some(mut stdout) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return;
        };
        let (tx, rx) = channel::<String>();
        std::thread::spawn(move || {
            let mut s = String::new();
            if stdout.read_to_string(&mut s).is_ok() {
                let _ = tx.send(s);
            }
        });
        let got = rx.recv_timeout(Duration::from_secs(30)).ok();
        let wait_deadline = Instant::now() + Duration::from_secs(3);
        let mut status = None;
        if got.is_some() {
            while Instant::now() < wait_deadline {
                if let Ok(Some(s)) = child.try_wait() {
                    status = Some(s);
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        if status.is_none() {
            let _ = child.kill();
            status = child.wait().ok();
        }
        let ok = status.is_some_and(|s| s.success());
        if ok && got.filter(|j| usage::antigravity(j, os::util::now()).is_some()).is_some_and(|j| write_atomic(&antigravity_file(), j.as_bytes()).is_ok()) {
            limits(&link, &cfg);
        }
    });
}
/// Fetches extra-reset forecasts from `whenreset` and caches them locally.
pub fn ask_whenreset(link: &Link, cfg: &smooth_core::config::Ai, patience: i64) {
    static ASKED: Mutex<Option<Instant>> = Mutex::new(None);
    let young = age(&whenreset_file()).is_some_and(|t| os::util::now() - t < patience);
    let mut asked = ASKED.lock().unwrap();
    if young || asked.is_some_and(|t| (t.elapsed().as_secs() as i64) < patience) {
        return;
    }
    *asked = Some(Instant::now());
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("whenreset", move || {
        let existing = std::fs::read_to_string(whenreset_file()).ok();
        let Ok(body) = os::web::get(WHENRESET_URL) else { return };
        if usage::whenreset_fresh(&body, existing.as_deref(), os::util::now()).is_some_and(|j| write_atomic(&whenreset_file(), j.as_bytes()).is_ok()) {
            limits(&link, &cfg);
        }
    });
}
/// Reads the limits the tools left on this computer, and whatever else the settings name.
pub fn limits(link: &Link, cfg: &smooth_core::config::Ai) {
    let (link, cfg) = (link.clone(), cfg.clone());
    thread("limits", move || {
        let f = claude_file();
        let app = claude_app_file();
        let claude = app.is_some();
        let mut all = vec![];
        if cfg.claude {
            all.extend(std::fs::read_to_string(&f).ok().and_then(|t| usage::claude(&t, age(&f)?)));
            all.extend(app.and_then(claude_app));
        }
        let home = cfg.codex.then(codex_home).flatten();
        let codex_since = home.as_ref().and_then(|p| age(&p.join("auth.json")));
        if cfg.codex {
            let live = codex_live_file();
            if let Some(seen) = age(&live).filter(|t| codex_since.is_none_or(|s| *t >= s)) {
                all.extend(std::fs::read_to_string(&live).ok().and_then(|t| usage::codex_rpc(&t, seen)));
            }
            if let Some(home) = &home {
                all.extend(codex(home.join("sessions"), codex_since));
            }
        }
        if cfg.antigravity {
            let agy = antigravity_file();
            all.extend(std::fs::read_to_string(&agy).ok().and_then(|t| usage::antigravity(&t, age(&agy)?)));
        }
        let files = t3_files();
        let mut t3: Vec<Plan> = files.iter().flatten().filter_map(|f| usage::t3(&std::fs::read_to_string(f).ok()?)).collect();
        // It reads all accounts together, so one that stayed behind was removed there.
        let newest = t3.iter().map(|p| p.seen).max().unwrap_or(0);
        t3.retain(|p| p.seen > newest - 86400);
        let mut found = Found { codex_since, t3: files.map(|_| t3.len()), claude, own: vec![] };
        if cfg.t3 {
            all.extend(t3);
        }
        for s in &cfg.sources {
            let own = match s.starts_with("https://") {
                true => usage::own(&fetched(s), s, os::util::now()),
                false => std::fs::read_to_string(s).map(|t| usage::own(&t, s, age(s.as_ref()).unwrap_or(0))).unwrap_or_default(),
            };
            found.own.push(own.len());
            all.extend(own);
        }
        all = usage::merge(all);
        let forecast = std::fs::read_to_string(whenreset_file()).ok();
        let now = os::util::now();
        for p in &mut all {
            usage::apply_whenreset(p, forecast.as_deref(), now);
        }
        // Claude, Codex and Antigravity first, accounts of one service together.
        let maker: Vec<String> = all.iter().map(|p| p.maker.clone()).collect();
        all.sort_by_key(|p| match p.id.as_str() {
            "claude" => 0,
            "codex" => 1,
            "antigravity" => 2,
            _ => 3 + maker.iter().position(|m| *m == p.maker).unwrap_or(0),
        });
        // A slow custom source may have kept this worker alive across an account switch.
        if home.as_ref().and_then(|p| age(&p.join("auth.json"))) == codex_since {
            link.send(Msg::Limits(all, found));
        }
    });
}
/// A page, asked for at most every five minutes.
fn fetched(url: &str) -> String {
    static KEPT: Mutex<Vec<(String, Instant, String)>> = Mutex::new(vec![]);
    let mut kept = KEPT.lock().unwrap();
    if let Some(k) = kept.iter().find(|k| k.0 == url && k.1.elapsed().as_secs() < 290) {
        return k.2.clone();
    }
    let text = os::web::get(url).unwrap_or_default();
    kept.retain(|k| k.0 != url);
    kept.push((url.into(), Instant::now(), text.clone()));
    text
}
type Dated = (std::time::SystemTime, PathBuf);
/// In the folder of the Claude app: there is one for each edition of it.
fn claude_app_file() -> Option<Dated> {
    const NAME: &str = "plan-usage-history.json";
    let dir = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let editions = std::fs::read_dir(dir("LOCALAPPDATA")?.join("Claude-Data")).into_iter().flatten().flatten().map(|e| e.path());
    let files = editions.chain(dir("APPDATA").map(|d| d.join("Claude"))).map(|d| d.join(NAME));
    files.filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f))).max_by_key(|f| f.0)
}
fn claude_app(f: Dated) -> Option<Plan> {
    // It is written a few times an hour and looked at more often.
    static KEPT: Mutex<Option<(Dated, String)>> = Mutex::new(None);
    let mut kept = KEPT.lock().unwrap();
    if kept.as_ref().is_none_or(|k| k.0 != f) {
        let text = std::fs::read_to_string(&f.1).ok()?;
        *kept = Some((f, text));
    }
    usage::claude_app(&kept.as_ref()?.1, os::util::now())
}
fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME").filter(|p| !p.is_empty()).map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".codex")))
}
fn codex(root: PathBuf, since: Option<i64>) -> Option<Plan> {
    use std::io::{Read, Seek, SeekFrom};
    // Year, month, day: the newest folders are the last ones by name.
    let newest = |p: &PathBuf| {
        let mut v: Vec<PathBuf> = std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect();
        v.sort();
        v.reverse();
        v
    };
    let days = newest(&root).into_iter().take(2).flat_map(|y| newest(&y).into_iter().take(2)).flat_map(|m| newest(&m).into_iter().take(4));
    let mut files: Vec<_> = days.take(6).flat_map(|d| newest(&d)).filter_map(|f| Some((age(&f)?, f))).collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.truncate(15);
    usage::newest_codex(&files, since, |f| {
        // The limits are repeated all the time, so the end of the file is enough.
        let mut f = std::fs::File::open(f).ok()?;
        let len = f.metadata().ok()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(512 << 10))).ok()?;
        let mut b = vec![];
        f.read_to_end(&mut b).ok()?;
        Some(b)
    })
}

pub fn transparency(on: bool) {
    thread("transparency", move || {
        let _ = os::util::set_transparency(on);
    });
}

/// `screens`: the ones that need a blurred picture, as id, x, y, width, height.
pub fn wallpaper(link: &Link, main: (i32, i32), screens: Vec<(isize, i32, i32, i32, i32)>, clear: bool) {
    let (part, blur) = if clear { (3, 1) } else { (8, 9) };
    let link = link.clone();
    thread("wallpaper", move || {
        let small = os::wallpaper::pixels(&os::wallpaper::current(main.0, main.1), 320, 180);
        let accent = smooth_core::color::accent(&small.rgba());
        let blurred = screens
            .into_iter()
            .map(|(id, x, y, w, h)| {
                let mut p = os::wallpaper::pixels(&os::wallpaper::current(x + w / 2, y + h / 2), (w / part).max(1) as u32, (h / part).max(1) as u32);
                p.blur(blur);
                (id, p)
            })
            .collect();
        link.send(Msg::Wallpaper(small, accent, blurred));
    });
}

/// Let the user choose a picture for an app.
pub fn choose_icon(link: &Link, id: String) {
    let link = link.clone();
    thread("icon", move || {
        if let Some(p) = crate::pick::file() {
            link.send(Msg::ChosenIcon(id, p));
        }
    });
}
