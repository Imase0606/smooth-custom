//! Settings. One TOML file; anything missing or wrong falls back to its default.
use crate::color::Color;
use crate::feeds::Town;
use crate::mail::Account;
use crate::spaces::Stand;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

macro_rules! choice {
    ($(#[$m:meta])* $n:ident { $($v:ident),+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $n { #[default] $($v),+ }
        impl $n { pub const ALL: &'static [$n] = &[$($n::$v),+]; }
    };
}

choice!(Edge { Bottom, Top });
choice!(
    /// Which open apps the bar of a screen shows, when there is one on every screen. `MainAndOwn`: all of them on the
    /// main one, elsewhere those with a window there. `Own`: on each those with a window there; pins stay on the main one.
    AppsOn { Everywhere, MainAndOwn, Own }
);
choice!(
    /// When the bar leaves by itself.
    Hide { Never, Covered, Always }
);
choice!(
    /// Which limit of an account stands for all of them.
    Number { Fullest, Session, Week }
);
choice!(
    /// What the numbers and rings of the AI limits stand for.
    Count { Left, Used }
);
choice!(
    /// How much of the AI limits the bar shows: only rings, one inside the other, or also words.
    Detail { Rings, Numbers, Names }
);
choice!(
    /// Which news of the agents in T3 Code the pill tells: none, only when one cannot go on alone, or also when one is done.
    Agents { Off, Needed, All }
);
choice!(
    /// Where an AI account is shown.
    Seat { Bar, Panel, Hidden }
);
choice!(Position { Bar, TopLeft, Top, TopRight, BottomLeft, Bottom, BottomRight });
choice!(
    /// What the disk island tells: the space that is left, or how busy the drive is.
    DiskShows { Free, Activity }
);
choice!(Player { Classic, Waves, Picture, Compact });
choice!(Glass { Live, Wallpaper, Solid, Liquid });
choice!(Theme { Dark, Light, Auto });
choice!(MotionStyle { Springy, Calm });
choice!(Switching { Grid, Cards });
choice!(Area { AltTab, Panels, Menus, Bar, Notices, Previews, Minimise });
choice!(Minimise { Windows, Genie });
choice!(Pointer { Windows, Round, Blade, Ring });
choice!(Clock { Auto, H24, H12 });
choice!(DateStyle { Weekday, DayMonth, MonthDay });
choice!(Reach { Listed, Others });
choice!(Units { Celsius, Fahrenheit });
choice!(Tile { Quiet, Focus, Theme, Screenshot, Picker, NightLight, Cast, Accessibility, Hotspot, Vpn, Airplane, Recording });
choice!(Size { Normal, Small, Large, Larger });
choice!(Layout { Saved, Halves, Thirds, MainAndTwo, Quarters });
choice!(Again { Off, Ask, Always });
choice!(Badge { Apps, Work, Code, Web, Write, Music, Play, Home });
choice!(Engine { Google, DuckDuckGo, Bing, Brave });

impl Position {
    pub fn place(self) -> Option<(Edge, f32)> {
        Some(match self {
            Position::Bar => return None,
            Position::TopLeft => (Edge::Top, 0.0),
            Position::Top => (Edge::Top, 0.5),
            Position::TopRight => (Edge::Top, 1.0),
            Position::BottomLeft => (Edge::Bottom, 0.0),
            Position::Bottom => (Edge::Bottom, 0.5),
            Position::BottomRight => (Edge::Bottom, 1.0),
        })
    }
}

impl Size {
    pub fn factor(self) -> f32 {
        match self {
            Size::Small => 0.88,
            Size::Normal => 1.0,
            Size::Large => 1.14,
            Size::Larger => 1.3,
        }
    }
}

impl Engine {
    pub fn url(self, q: &str) -> String {
        let base = match self {
            Engine::Google => "https://www.google.com/search?q=",
            Engine::DuckDuckGo => "https://duckduckgo.com/?q=",
            Engine::Bing => "https://www.bing.com/search?q=",
            Engine::Brave => "https://search.brave.com/search?q=",
        };
        format!("{base}{}", crate::search::encode(q))
    }
    pub fn name(self) -> &'static str {
        match self {
            Engine::Google => "Google",
            Engine::DuckDuckGo => "DuckDuckGo",
            Engine::Bing => "Bing",
            Engine::Brave => "Brave",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Island {
    Status,
    Pill,
    Apps,
    Memory,
    Cpu,
    Disk,
    Network,
    Ai,
    Github,
    ScreenTime,
    Wallpaper,
    Alarms,
    Shutdown,
    Tray,
    Charge,
    ShowDesktop,
    Spaces,
    Stopwatch,
    Calculator,
    Notes,
    Habits,
    Subscriptions,
    Mail,
    Settings,
}

impl Island {
    pub const ALL: &'static [Island] = &[
        Island::Status,
        Island::Pill,
        Island::Apps,
        Island::Memory,
        Island::Cpu,
        Island::Disk,
        Island::Network,
        Island::Ai,
        Island::Github,
        Island::ScreenTime,
        Island::Wallpaper,
        Island::Alarms,
        Island::Shutdown,
        Island::Tray,
        Island::Charge,
        Island::ShowDesktop,
        Island::Spaces,
        Island::Stopwatch,
        Island::Calculator,
        Island::Notes,
        Island::Habits,
        Island::Subscriptions,
        Island::Mail,
        Island::Settings,
    ];
    pub const TOOLS: [Island; 6] = [Island::Stopwatch, Island::Calculator, Island::Notes, Island::Habits, Island::Subscriptions, Island::Mail];
    /// The pill and the apps are the bar itself; the rest can be switched off.
    pub fn fixed(self) -> bool {
        matches!(self, Island::Pill | Island::Apps | Island::Status)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub look: Look,
    pub bar: Bar,
    pub home: Home,
    pub weather: WeatherCfg,
    pub search: SearchCfg,
    pub alerts: Alerts,
    pub games: Games,
    pub feeds: Feeds,
    pub ai: Ai,
    pub scroll: Scroll,
    pub phone: Phone,
    pub mail: Mail,
    pub quick: QuickCfg,
    pub spaces: Spaces,
    pub reopen: Reopen,
    pub tiling: Tiling,
}

fn each<'de, D: serde::Deserializer<'de>, T: serde::de::DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Vec::<toml::Value>::deserialize(d)?.into_iter().filter_map(|v| v.try_into().ok()).collect())
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spaces {
    #[serde(deserialize_with = "each")]
    pub list: Vec<Space>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Space {
    pub name: String,
    pub icon: Badge,
    pub layout: Layout,
    pub key: u8,
    pub apps: Vec<Stand>,
}
impl Spaces {
    pub const KEYS: u8 = 9;
    pub fn give_key(&mut self, space: usize, key: u8) {
        for (i, s) in self.list.iter_mut().enumerate() {
            if i == space {
                s.key = key;
            } else if s.key == key {
                s.key = 0;
            }
        }
    }
    pub fn free_key(&self) -> u8 {
        (1..=Self::KEYS).find(|k| self.list.iter().all(|s| s.key != *k)).unwrap_or(0)
    }
    pub fn keys(&self) -> u32 {
        self.list.iter().filter(|s| s.key > 0).fold(0, |all, s| all | 1 << (s.key - 1))
    }
    fn repair(&mut self) {
        let mut used = std::collections::HashSet::new();
        for s in &mut self.list {
            if s.key > Self::KEYS || !used.insert(s.key) {
                s.key = 0;
            }
            s.apps.iter_mut().for_each(Stand::repair);
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reopen {
    pub mode: Again,
    pub except: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tiling {
    pub key: bool,
    pub auto: bool,
    pub layout: Layout,
    pub gap: u32,
    pub not_on: Vec<String>,
    pub except: Vec<String>,
}
impl Tiling {
    pub const GAPS: [u32; 4] = [0, 8, 16, 24];
}
impl Default for Tiling {
    fn default() -> Self {
        Self { key: false, auto: false, layout: Layout::MainAndTwo, gap: Self::GAPS[1], not_on: vec![], except: vec![] }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    /// `auto`, or the code of one of the languages in `i18n`.
    pub language: String,
    pub name: String,
    pub size: Size,
    pub replace_taskbar: bool,
    pub win_key: bool,
    pub alt_tab: bool,
    pub media_keys: bool,
    /// Win+V opens our list of copied things.
    pub clips_key: bool,
    pub clock: Clock,
    pub date: DateStyle,
    pub week_starts_monday: bool,
    pub welcomed: bool,
    /// Ask GitHub for new versions and install them.
    pub updates: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub theme: Theme,
    pub glass: Glass,
    /// 0 (nothing) – 0.95 (nearly solid).
    pub tint: f32,
    pub blur: f32,
    pub bend: f32,
    pub fringe: f32,
    pub flex: f32,
    /// `#rrggbb`; empty follows the wallpaper.
    pub accent: String,
    pub font: String,
    pub switcher: Switching,
    pub minimise: Minimise,
    pub pull: f32,
    pub style: MotionStyle,
    #[serde(deserialize_with = "crate::pace::read")]
    pub speed: f32,
    pub speeds: BTreeMap<Area, f32>,
    pub waits: BTreeMap<Area, u32>,
    pub marquee: bool,
    pub album_colour: bool,
    pub desktop_menu: bool,
    pub pointer: Pointer,
    pub pointer_size: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub edge: Edge,
    pub order: Vec<Island>,
    pub all_screens: bool,
    /// Only with a bar on every screen.
    pub apps_on: AppsOn,
    /// Open panels beside the bar without moving its islands.
    pub floating_panels: bool,
    pub hide: Hide,
    /// Only while the bar never hides.
    pub reserve_space: bool,
    /// App icon size in device-independent pixels.
    pub icon_size: f32,
    pub magnify: bool,
    pub middle_click_closes: bool,
    pub labels: bool,
    pub disk: DiskShows,
    /// App ids. `None` until the first change: then the taskbar's own pins are used.
    pub pins: Option<Vec<String>>,
    pub hidden_apps: Vec<String>,
    /// Devices left out of the charge, with their names.
    pub hidden_devices: BTreeMap<String, String>,
    pub icons: BTreeMap<String, String>,
    pub start_pins: Option<Vec<String>>,
    /// Persistent notification icon identities, in the order they were pinned.
    pub tray_pins: Vec<String>,
}

impl Bar {
    pub fn toggle_tray_pin(&mut self, key: &str) {
        if self.tray_pins.iter().any(|k| k == key) {
            self.tray_pins.retain(|k| k != key);
        } else {
            self.tray_pins.push(key.to_owned());
            if !self.order.contains(&Island::Tray) {
                let at = self.order.iter().position(|i| *i == Island::Status).unwrap_or(0);
                self.order.insert(at, Island::Tray);
            }
        }
    }
}

impl Bar {
    pub const ICON_SIZE_MIN: f32 = 16.0;
    pub const ICON_SIZE_MAX: f32 = 32.0;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Home {
    pub media: bool,
    pub media_paused_in_pill: bool,
    pub media_ignore: Vec<String>,
    pub timer: bool,
    pub stash: bool,
    pub todo: bool,
    pub notifications: bool,
    pub calendar: bool,
    pub focus_minutes: i64,
    pub agents: bool,
    pub tools: Vec<Island>,
    pub player: Player,
    pub lyrics: bool,
}
impl Home {
    pub fn toggle(&mut self, t: Island) {
        if self.tools.contains(&t) {
            self.tools.retain(|x| *x != t);
        } else {
            self.tools.push(t);
            self.tools.sort();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickCfg {
    pub tiles: Vec<Tile>,
}
impl QuickCfg {
    pub fn toggle(&mut self, t: Tile) {
        if self.tiles.contains(&t) {
            self.tiles.retain(|x| *x != t);
        } else {
            self.tiles.push(t);
            self.tiles.sort();
        }
    }
}
impl Default for QuickCfg {
    fn default() -> Self {
        use Tile::*;
        Self { tiles: vec![Quiet, Focus, Theme, Screenshot, Picker, NightLight, Cast, Accessibility] }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WeatherCfg {
    pub town: Option<Town>,
    pub here: bool,
    pub found: Option<Town>,
    pub units: Units,
}
impl WeatherCfg {
    pub fn spot(&self) -> Option<&Town> {
        self.found.as_ref().filter(|_| self.here).or(self.town.as_ref())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchCfg {
    pub web: bool,
    pub engine: Engine,
    pub files: bool,
    pub recent: bool,
    /// Every app below the pins in Start; without it the search still finds them.
    pub all_apps: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Alerts {
    pub do_not_disturb: bool,
    pub in_pill: bool,
    pub position: Position,
    pub codes: bool,
    pub seconds: u32,
    pub agents: Agents,
    /// Screenshots wait in the pill for a moment, to be dragged somewhere.
    pub shots: bool,
    pub remind: i64,
    pub low_charge: bool,
    pub muted: Vec<String>,
    pub calls: bool,
    pub call_apps: Vec<String>,
}

impl Alerts {
    pub const ENDLESS: u32 = 0;
    pub const LONGEST: u32 = 3600;
    pub const TIMES: [u32; 4] = [4, 6, 10, 20];
    pub fn time(&self) -> Option<Duration> {
        (self.seconds != Self::ENDLESS).then(|| Duration::from_secs(self.seconds as u64))
    }
    pub fn brief(&self) -> Duration {
        self.time().unwrap_or(Duration::from_secs(Self::default().seconds as u64))
    }
    pub fn own_time(&self) -> bool {
        self.time().is_some() && !Self::TIMES.contains(&self.seconds)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Games {
    pub step_aside: bool,
    pub exes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feeds {
    pub github: String,
    pub calendars: Vec<String>,
    pub clipboard: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ai {
    /// Read what T3 Code knows.
    pub t3: bool,
    /// Read what the Claude app and Claude Code tell.
    pub claude: bool,
    pub codex: bool,
    pub antigravity: bool,
    /// Files and https addresses with numbers of one's own.
    pub sources: Vec<String>,
    pub number: Number,
    pub count: Count,
    pub detail: Detail,
    pub colours: bool,
    pub warn: bool,
    /// By account. For the others see `usage::seats`.
    pub accounts: BTreeMap<String, Seat>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Phone {
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mail {
    pub tell: bool,
    #[serde(deserialize_with = "each")]
    pub accounts: Vec<Account>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feel {
    pub step: f64,
    pub step_sideways: f64,
    pub friction: f64,
    pub boost: f64,
    pub soften_ms: f64,
    pub shift_sideways: bool,
    pub reverse: bool,
    pub reverse_sideways: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scroll {
    pub on: bool,
    pub reach: Reach,
    pub apps: Vec<String>,
    pub except: Vec<String>,
    pub boost_window_ms: f64,
    pub boost_curve: f64,
    pub max_speed: f64,
    pub stop_speed: f64,
    pub at_once: f64,
    pub feel: Feel,
    pub own: BTreeMap<String, Feel>,
}

impl Default for General {
    fn default() -> Self {
        Self {
            language: crate::i18n::AUTO.into(),
            name: String::new(),
            size: Size::Normal,
            replace_taskbar: true,
            win_key: true,
            alt_tab: true,
            media_keys: true,
            clips_key: true,
            clock: Clock::Auto,
            date: DateStyle::Weekday,
            week_starts_monday: true,
            welcomed: false,
            updates: true,
        }
    }
}
impl Look {
    pub const THICKEST: f32 = 0.95;
    pub const POINTER_MOST: f32 = 3.0;
}
impl Default for Look {
    fn default() -> Self {
        Self {
            theme: Theme::Auto,
            glass: Glass::Live,
            tint: 0.62,
            blur: 1.0,
            bend: 1.0,
            fringe: 1.0,
            flex: 1.0,
            accent: "#0091ff".into(),
            font: String::new(),
            switcher: Switching::Grid,
            minimise: Minimise::Windows,
            pull: 1.0,
            style: MotionStyle::Springy,
            speed: crate::pace::NORMAL,
            speeds: BTreeMap::new(),
            waits: BTreeMap::new(),
            marquee: true,
            album_colour: true,
            desktop_menu: false,
            pointer: Pointer::Windows,
            pointer_size: 1.0,
        }
    }
}
impl Bar {
    pub fn show(&mut self, i: Island, on: bool) {
        self.order.retain(|x| *x != i);
        if on {
            let end = self.order.len() - usize::from(self.order.last() == Some(&Island::Status));
            self.order.insert(end, i);
        }
    }
}
impl Default for Bar {
    fn default() -> Self {
        use Island::*;
        Self {
            edge: Edge::Bottom,
            order: vec![Apps, Pill, Status],
            all_screens: true,
            apps_on: AppsOn::Everywhere,
            floating_panels: false,
            hide: Hide::Always,
            reserve_space: false,
            icon_size: 26.0,
            magnify: true,
            middle_click_closes: false,
            labels: true,
            disk: DiskShows::Free,
            pins: None,
            hidden_apps: vec![],
            hidden_devices: BTreeMap::new(),
            icons: BTreeMap::new(),
            start_pins: None,
            tray_pins: vec![],
        }
    }
}
impl Default for Home {
    fn default() -> Self {
        Self {
            media: true,
            media_paused_in_pill: false,
            media_ignore: vec![],
            timer: true,
            stash: true,
            todo: true,
            notifications: true,
            calendar: true,
            focus_minutes: 25,
            agents: false,
            tools: vec![],
            player: Player::Classic,
            lyrics: false,
        }
    }
}
impl Default for WeatherCfg {
    fn default() -> Self {
        Self { town: None, here: false, found: None, units: Units::Celsius }
    }
}
impl Default for SearchCfg {
    fn default() -> Self {
        Self { web: false, engine: Engine::Google, files: true, recent: true, all_apps: true }
    }
}
impl Default for Alerts {
    fn default() -> Self {
        Self {
            do_not_disturb: false,
            in_pill: true,
            position: Position::Bar,
            codes: true,
            seconds: 6,
            agents: Agents::Off,
            shots: true,
            remind: 10,
            low_charge: true,
            muted: vec![],
            calls: false,
            call_apps: crate::calls::APPS.map(String::from).into(),
        }
    }
}
impl Default for Games {
    fn default() -> Self {
        Self { step_aside: true, exes: vec![] }
    }
}
impl Default for Feeds {
    fn default() -> Self {
        Self { github: String::new(), calendars: vec![], clipboard: true }
    }
}

impl Default for Ai {
    fn default() -> Self {
        Self {
            t3: true,
            claude: true,
            codex: true,
            antigravity: true,
            sources: vec![],
            number: Number::Fullest,
            count: Count::Left,
            detail: Detail::Rings,
            colours: true,
            warn: true,
            accounts: BTreeMap::new(),
        }
    }
}
impl Default for Feel {
    fn default() -> Self {
        Self { step: 1.25, step_sideways: 1.15, friction: 7.2, boost: 2.0, soften_ms: 20.0, shift_sideways: true, reverse: false, reverse_sideways: false }
    }
}
impl Default for Scroll {
    fn default() -> Self {
        Self {
            on: false,
            reach: Reach::Listed,
            apps: ["chrome.exe", "msedge.exe", "brave.exe", "firefox.exe"].map(String::from).to_vec(),
            except: vec![],
            boost_window_ms: 115.0,
            boost_curve: 1.6,
            max_speed: 4000.0,
            stop_speed: 23.0,
            at_once: 0.35,
            feel: Feel::default(),
            own: BTreeMap::new(),
        }
    }
}
impl Ai {
    /// What to show for a limit of which this share, 0–1, is used.
    pub fn shown(&self, used: f32) -> f32 {
        match self.count {
            Count::Left => 1.0 - used,
            Count::Used => used,
        }
    }
}
impl Config {
    /// One bad value must not throw away the whole file, so each section is read on its own.
    pub fn parse(text: &str) -> Config {
        let Ok(t) = text.parse::<toml::Table>() else { return Config::default() };
        fn section<T: for<'a> Deserialize<'a> + Default + Serialize>(t: &toml::Table, k: &str) -> T {
            let Some(v) = t.get(k) else { return T::default() };
            if let Ok(x) = v.clone().try_into() {
                return x;
            }
            // Drop the keys that do not parse, keep the rest.
            let mut good = toml::Table::new();
            for (key, val) in v.as_table().into_iter().flatten() {
                let mut one = toml::Table::new();
                one.insert(key.clone(), val.clone());
                if toml::Value::Table(one).try_into::<T>().is_ok() {
                    good.insert(key.clone(), val.clone());
                }
            }
            toml::Value::Table(good).try_into().unwrap_or_default()
        }
        let mut c = Config {
            general: section(&t, "general"),
            look: section(&t, "look"),
            bar: section(&t, "bar"),
            home: section(&t, "home"),
            weather: section(&t, "weather"),
            search: section(&t, "search"),
            alerts: section(&t, "alerts"),
            games: section(&t, "games"),
            feeds: section(&t, "feeds"),
            ai: section(&t, "ai"),
            scroll: section(&t, "scroll"),
            spaces: section(&t, "spaces"),
            reopen: section(&t, "reopen"),
            tiling: section(&t, "tiling"),
            quick: section(&t, "quick"),
            phone: section(&t, "phone"),
            mail: section(&t, "mail"),
        };
        c.repair();
        c
    }
    /// Does anything need the notifications of other programs? If not, nobody reads them.
    pub fn reads_notifications(&self) -> bool {
        self.home.notifications || self.alerts.in_pill || self.alerts.codes
    }
    pub fn repair(&mut self) {
        // A language this version does not have, from a newer one or a typo, follows the system.
        if crate::i18n::find(&self.general.language).is_none() {
            self.general.language = crate::i18n::AUTO.into();
        }
        let mut seen = std::collections::HashSet::new();
        self.bar.order.retain(|i| seen.insert(*i));
        for (must, at) in [(Island::Apps, 0), (Island::Pill, 1), (Island::Status, usize::MAX)] {
            if !self.bar.order.contains(&must) {
                self.bar.order.insert(at.min(self.bar.order.len()), must);
            }
        }
        self.look.tint = if self.look.tint.is_finite() { self.look.tint.clamp(0.0, Look::THICKEST) } else { 0.62 };
        self.look.pointer_size = if self.look.pointer_size.is_finite() { self.look.pointer_size.clamp(1.0, Look::POINTER_MOST) } else { 1.0 };
        self.bar.icon_size = if self.bar.icon_size.is_finite() { self.bar.icon_size.clamp(Bar::ICON_SIZE_MIN, Bar::ICON_SIZE_MAX).round() } else { 26.0 };
        self.look.repair_pace();
        crate::knob::Knob::ALL.iter().for_each(|k| k.repair(&mut self.look));
        if !matches!(self.look.accent.as_str(), "" | "windows") && Color::parse(&self.look.accent).is_none() {
            self.look.accent.clear();
        }
        self.alerts.seconds = self.alerts.seconds.min(Alerts::LONGEST);
        self.alerts.remind = self.alerts.remind.clamp(-1, 1440);
        self.home.focus_minutes = self.home.focus_minutes.clamp(1, 240);
        self.scroll.repair();
        self.spaces.repair();
        Account::repair(&mut self.mail.accounts);
        self.tiling.gap = self.tiling.gap.min(Tiling::GAPS[Tiling::GAPS.len() - 1]);
        if self.tiling.layout == Layout::Saved {
            self.tiling.layout = Tiling::default().layout;
        }
    }
    pub fn load(path: &Path) -> Config {
        let Some(t) = crate::store::read(path) else { return Config::default() };
        if t.parse::<toml::Table>().is_err() {
            // A slip made by hand would otherwise be lost for good with the next change.
            let _ = std::fs::copy(path, path.with_extension("broken.toml"));
        }
        Config::parse(&t)
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let text = toml::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::store::write_atomic(path, text.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_chosen_town_stands_in_until_a_position_is_known() {
        let at = |lat| Some(Town::around(lat, 1.0));
        let w = |here, found| WeatherCfg { town: at(1.0), here, found, ..Default::default() };
        assert_eq!(w(false, None).spot(), at(1.0).as_ref());
        assert_eq!(w(true, None).spot(), at(1.0).as_ref());
        assert_eq!(w(true, at(2.0)).spot(), at(2.0).as_ref());
        assert_eq!(w(false, at(2.0)).spot(), at(1.0).as_ref());
        assert_eq!(WeatherCfg::default().spot(), None);
    }
    #[test]
    fn middle_click_keeps_the_old_default_and_remembers_the_choice() {
        let mut c = Config::parse("[bar]\nmagnify = false");
        assert!(!c.bar.middle_click_closes);
        c.bar.middle_click_closes = true;
        let saved = Config::parse(&toml::to_string_pretty(&c).unwrap());
        assert!(saved.bar.middle_click_closes);
        assert!(!saved.bar.magnify);
    }

    #[test]
    fn spaces_survive_the_file_and_a_bad_neighbour() {
        let stand = Stand { app: "a".into(), part: [0.5, 0.0, 0.5, 1.0], ..Default::default() };
        let mut c = Config::default();
        c.spaces.list = vec![Space { name: "Work".into(), key: 3, layout: Layout::Halves, apps: vec![stand], ..Default::default() }, Space::default()];
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(Config::parse(&text), c);
        let bad = text + "\n[[spaces.list]]\nname = \"New\"\nlayout = \"spiral\"\n\n[[spaces.list]]\nname = \"Twin\"\nkey = 3\n";
        let read = Config::parse(&bad).spaces;
        assert_eq!(read.list.iter().map(|s| (s.name.as_str(), s.key)).collect::<Vec<_>>(), [("Work", 3), ("", 0), ("Twin", 0)]);
        assert_eq!(read.keys(), 0b100);
        assert_eq!(Config::parse("[bar]\nmagnify = false").tiling, Tiling::default());
    }
    #[test]
    fn a_broken_mailbox_leaves_the_others_alone() {
        let c = Config::parse("[mail]\ntell = 3\n[[mail.accounts]]\naddress = \"Ada@example.com\"\nserver = \"mail.example.com\"\n[[mail.accounts]]\naddress = 5\n[[mail.accounts]]\naddress = \"bo@example.com\"\nserver = \"a b\"\n[[mail.accounts]]\naddress = \"ada@example.com\"\nserver = \"other.example.com\"\n");
        assert_eq!(c.mail, Mail { tell: false, accounts: vec![Account::new("ada@example.com", "mail.example.com").unwrap()] });
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }
    #[test]
    fn a_key_belongs_to_one_space() {
        let mut s = Spaces { list: vec![Space { key: 1, ..Default::default() }, Space::default(), Space::default()] };
        s.give_key(1, 1);
        assert_eq!(s.list.iter().map(|s| s.key).collect::<Vec<_>>(), [0, 1, 0]);
        assert_eq!(s.free_key(), 2);
        s.give_key(1, 0);
        assert_eq!((s.keys(), s.free_key()), (0, 1));
        s.list = (1..=Spaces::KEYS).map(|key| Space { key, ..Default::default() }).collect();
        assert_eq!(s.free_key(), 0);
    }

    #[test]
    fn round_trip() {
        let mut c = Config::default();
        c.bar.icons.insert("app".into(), "C:\\x.png".into());
        c.weather.town = Some(Town { name: "Łódź".into(), region: "PL".into(), lat: 51.7, lon: 19.4 });
        c.bar.pins = Some(vec!["a".into()]);
        c.scroll.change(Some("C:\\a b\\x.exe"), |f| f.reverse = true);
        assert!(!Config::parse("[bar]\nall_screens = false").bar.floating_panels);
        c.bar.floating_panels = true;
        assert!(!c.bar.order.contains(&Island::ShowDesktop));
        c.bar.order.push(Island::ShowDesktop);
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
    }

    #[test]
    fn tray_pins_keep_their_order_and_their_place_on_the_bar() {
        let mut c = Config::parse("[bar]\norder = [\"status\", \"pill\", \"apps\"]");
        assert!(c.bar.tray_pins.is_empty() && !c.bar.order.contains(&Island::Tray));
        c.bar.toggle_tray_pin("app:chat:1");
        c.bar.toggle_tray_pin("guid:2222");
        assert_eq!(c.bar.tray_pins, ["app:chat:1", "guid:2222"]);
        assert!(c.bar.order.windows(2).any(|pair| pair == [Island::Tray, Island::Status]));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.tray_pins, ["guid:2222"]);
        c.bar.order.rotate_left(1);
        c.bar.toggle_tray_pin("guid:2222");
        c.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(c.bar.order.last(), Some(&Island::Tray));
        assert_eq!(c.bar.order.iter().filter(|i| **i == Island::Tray).count(), 1);
    }
    #[test]
    fn languages_round_trip() {
        for lang in ["auto", "en", "pl", "ru"] {
            let c = Config::parse(&format!("[general]\nlanguage = \"{lang}\"\n"));
            assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()), c);
            assert_eq!(c.general.language, lang);
        }
        assert_eq!(Config::parse("[general]\nlanguage = \"unknown\"\n").general.language, "auto");
    }
    #[test]
    fn a_new_bar_has_the_apps_then_the_song_then_the_status() {
        let mut c = Config::default();
        assert_eq!(c.bar.order, [Island::Apps, Island::Pill, Island::Status]);
        c.repair();
        assert_eq!(c, Config::default());
        c.bar.order = vec![Island::Cpu];
        c.repair();
        assert_eq!(c.bar.order, [Island::Apps, Island::Pill, Island::Cpu, Island::Status]);
    }
    #[test]
    fn the_status_stays_last_when_an_island_is_added() {
        let mut b = Bar::default();
        b.show(Island::Ai, true);
        b.show(Island::Ai, true);
        assert_eq!(b.order, [Island::Apps, Island::Pill, Island::Ai, Island::Status]);
        b.show(Island::Ai, false);
        assert_eq!(b, Bar::default());
        b.order.reverse();
        b.show(Island::Cpu, true);
        assert_eq!(b.order.last(), Some(&Island::Cpu));
    }
    #[test]
    fn one_bad_value_costs_one_value() {
        let c = Config::parse("[look]\ntint = \"lots\"\nglass = \"solid\"\n[general]\nname = \"Ola\"\nsize = \"gigantic\"\n[bar]\norder = [\"cpu\", \"cpu\"]\n");
        assert_eq!((c.look.glass, c.look.tint, c.general.name.as_str(), c.general.size), (Glass::Solid, 0.62, "Ola", Size::Normal));
        for must in [Island::Pill, Island::Apps, Island::Status] {
            assert_eq!(c.bar.order.iter().filter(|i| **i == must).count(), 1);
        }
        assert_eq!(Config::parse("not toml ["), Config::default());
    }
    #[test]
    fn agents_stay_out_unless_let_in() {
        assert!(!Config::parse("[alerts]\nagents = true\n").home.agents);
        assert!(Config::parse("[home]\nagents = true\n").home.agents);
    }
    #[test]
    fn limits_count_down_unless_told_otherwise() {
        let ai = |s: &str| Config::parse(s).ai;
        assert_eq!((ai("").shown(0.25), ai("[ai]\ncount = \"used\"\n").shown(0.25)), (0.75, 0.25));
    }
    #[test]
    fn a_broken_file_is_kept() {
        let p = std::env::temp_dir().join(format!("smooth-{}.toml", std::process::id()));
        std::fs::write(&p, "[look\ntint = 0.5").unwrap();
        assert_eq!(Config::load(&p), Config::default());
        let copy = p.with_extension("broken.toml");
        assert_eq!(std::fs::read_to_string(&copy).unwrap(), "[look\ntint = 0.5");
        let _ = (std::fs::remove_file(p), std::fs::remove_file(copy));
    }
    #[test]
    fn values_are_clamped() {
        let c = Config::parse("[look]\ntint = 9.0\naccent = \"red\"\n[alerts]\nseconds = 90000\n");
        assert_eq!((c.look.tint, c.look.accent.as_str(), c.alerts.seconds), (0.95, "", Alerts::LONGEST));
        assert!(Config::parse("[alerts]\nseconds = 0\n").alerts.time().is_none());
        assert_eq!(Config::parse("[look]\naccent = \"windows\"\n").look.accent, "windows");
    }
}
