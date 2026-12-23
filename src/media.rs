//! The media players that run, over the interface that all of them share on Linux: MPRIS on the session bus.
//!
//! Everything runs in the main loop of the program and never waits for an answer, so it needs no threads. Players take
//! the rules of MPRIS lightly, so nothing here relies on a property being there or having the right type.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{
    gio::{self, DBusCallFlags, DBusConnection, DBusSignalFlags, SignalSubscription},
    glib::{self, Variant, variant::ObjectPath},
    prelude::*,
};

/// One action of a player causes several signals, and all of them are answered together.
const SETTLE: Duration = Duration::from_millis(30);
/// Some players take their name before they can answer.
const RETRY: Duration = Duration::from_millis(500);
const TRIES: u8 = 4;
/// Many players need a moment until they know where a jump has led.
const LANDING: Duration = Duration::from_millis(300);
/// In milliseconds. A player that hangs must not keep anything open for long.
const PATIENCE: i32 = 3000;
/// In seconds. A smaller difference between two clocks is only the time that messages take.
const NOTICEABLE: f64 = 0.25;
/// In seconds. Live streams claim to last for thousands of years.
const LONGEST: f64 = 1000.0 * 3600.0;

const PREFIX: &str = "org.mpris.MediaPlayer2";
const PATH: &str = "/org/mpris/MediaPlayer2";
const APP: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const BUS: &str = "org.freedesktop.DBus";
const BUS_PATH: &str = "/org/freedesktop/DBus";
/// Repeats what the other players say, so everything would be there twice.
const PROXY: &str = "org.mpris.MediaPlayer2.playerctld";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    Playing,
    Paused,
    #[default]
    Stopped,
}

/// A player as the interface sees it. Every text can be empty.
#[derive(Clone, Debug, PartialEq)]
pub struct Player {
    /// Its name on the bus, which no other player has.
    pub bus: String,
    pub process: Option<u32>,
    pub name: String,
    /// The name of its desktop file, without the ending.
    pub entry: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The address of the cover.
    pub art: String,
    pub track: String,
    /// In seconds.
    pub length: Option<f64>,
    pub status: Status,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_toggle: bool,
    pub can_seek: bool,
    clock: Clock,
}

impl Player {
    /// Where it is now, in seconds. While it plays, this runs on by itself.
    pub fn position(&self) -> f64 {
        self.position_at(Instant::now())
    }

    fn position_at(&self, now: Instant) -> f64 {
        self.clock.at(now).clamp(0.0, self.length.unwrap_or(f64::MAX))
    }
}

/// Knows the position between two messages.
#[derive(Clone, Copy, Debug)]
struct Clock {
    position: f64,
    /// Seconds of the track in one second. Zero while it stands still.
    rate: f64,
    measured: Instant,
}

impl Clock {
    fn at(&self, now: Instant) -> f64 {
        self.position + self.rate * now.saturating_duration_since(self.measured).as_secs_f64()
    }
}

/// Two clocks are the same if they show the same, no matter when they were set.
impl PartialEq for Clock {
    fn eq(&self, other: &Self) -> bool {
        let now = self.measured.max(other.measured);
        self.rate == other.rate && (self.at(now) - other.at(now)).abs() < NOTICEABLE
    }
}

pub struct Media(Rc<Inner>);

struct Inner {
    connection: RefCell<Option<DBusConnection>>,
    signals: RefCell<Vec<SignalSubscription>>,
    /// In the order in which they are shown.
    seats: RefCell<Vec<Seat>>,
    changed: Box<dyn Fn(Vec<Player>)>,
    told: RefCell<Vec<Player>>,
    is_telling: Cell<bool>,
}

impl Media {
    /// Calls `changed` with all players whenever something about them is new. The one that started last comes first.
    pub fn connect(changed: impl Fn(Vec<Player>) + 'static) -> Self {
        let media = Self(Rc::new(Inner {
            connection: RefCell::default(),
            signals: RefCell::default(),
            seats: RefCell::default(),
            changed: Box::new(changed),
            told: RefCell::default(),
            is_telling: Cell::default(),
        }));
        let inner = Rc::downgrade(&media.0);
        glib::spawn_future_local(async move {
            // Without a bus there are no players.
            let Ok(connection) = gio::bus_get_future(gio::BusType::Session).await else { return };
            if let Some(inner) = inner.upgrade() {
                inner.start(connection);
            }
        });
        media
    }

    pub fn toggle(&self, bus: &str) {
        self.order(bus, "PlayPause");
    }

    pub fn previous(&self, bus: &str) {
        self.order(bus, "Previous");
    }

    pub fn next(&self, bus: &str) {
        self.order(bus, "Next");
    }

    fn order(&self, bus: &str, method: &str) {
        let owner = self.0.seats.borrow().iter().find(|seat| seat.has(bus)).map(|seat| seat.owner.clone());
        if let Some(owner) = owner {
            self.0.send(&owner, method, None);
        }
    }

    pub fn seek_to(&self, bus: &str, seconds: f64) {
        self.0.seek_to(bus, seconds);
    }

    /// Asks where all players are. They say so when somebody jumps, but not when they were wrong before.
    pub fn refresh(&self) {
        let owners: Vec<String> = self.0.seats.borrow().iter().map(|seat| seat.owner.clone()).collect();
        for owner in owners {
            self.0.ask_position(&owner);
        }
    }
}

impl Inner {
    fn start(self: &Rc<Self>, connection: DBusConnection) {
        let subscribe =
            |sender, interface, member, path, topic, flags, react: fn(&Rc<Self>, &str, &Variant)| {
                let inner = Rc::downgrade(self);
                connection.subscribe_to_signal(
                    sender,
                    Some(interface),
                    Some(member),
                    Some(path),
                    topic,
                    flags,
                    move |signal| {
                        if let Some(inner) = inner.upgrade() {
                            react(&inner, signal.sender_name, signal.parameters);
                        }
                    },
                )
            };
        let all = DBusSignalFlags::NONE;
        let ours = DBusSignalFlags::MATCH_ARG0_NAMESPACE;
        self.signals.replace(vec![
            subscribe(Some(BUS), BUS, "NameOwnerChanged", BUS_PATH, Some(PREFIX), ours, Self::owner_changed),
            subscribe(None, PROPERTIES, "PropertiesChanged", PATH, None, all, Self::properties_changed),
            subscribe(None, PLAYER, "Seeked", PATH, None, all, Self::seeked),
        ]);
        self.connection.replace(Some(connection.clone()));
        let inner = Rc::downgrade(self);
        // The signals are on by now, so that nobody can slip in between.
        glib::spawn_future_local(async move {
            let Some(names) = ask_bus(&connection, "ListNames", None).await else { return };
            let mut names: Vec<String> = texts(&names.child_value(0));
            names.retain(|name| is_player(name));
            names.sort();
            for name in names {
                let owner = ask_bus(&connection, "GetNameOwner", Some(&(&name,).to_variant())).await;
                let Some(owner) = owner.and_then(|owner| text(&owner.child_value(0))) else { continue };
                let Some(inner) = inner.upgrade() else { return };
                // The signal knows better if it was faster.
                if !inner.seats.borrow().iter().any(|seat| seat.has(&name)) {
                    inner.arrive(&name, &owner);
                }
            }
        });
    }

    fn owner_changed(self: &Rc<Self>, _: &str, parameters: &Variant) {
        let names = texts(parameters);
        let [name, _, owner] = names.as_slice() else { return };
        if !is_player(name) {
            return;
        }
        self.leave(name);
        if !owner.is_empty() {
            self.arrive(name, owner);
        }
    }

    fn arrive(self: &Rc<Self>, name: &str, owner: &str) {
        let mut seats = self.seats.borrow_mut();
        // Some players have a second name with a number. It is still only one player.
        if let Some(seat) = seats.iter_mut().find(|seat| seat.owner == owner) {
            seat.names.push(name.into());
            return;
        }
        seats.push(Seat::new(name, owner));
        drop(seats);
        self.read(owner);
    }

    fn leave(self: &Rc<Self>, name: &str) {
        self.seats.borrow_mut().retain_mut(|seat| {
            seat.names.retain(|own| own != name);
            !seat.names.is_empty()
        });
        self.tell_soon();
    }

    /// Asks for everything about a player.
    fn read(self: &Rc<Self>, owner: &str) {
        let Some(connection) = self.connection.borrow().clone() else { return };
        let Some(()) = self.with(owner, |seat| {
            seat.read_again = seat.newer.is_some();
            seat.newer.get_or_insert_default();
            (!seat.read_again).then_some(())
        }) else {
            return;
        };
        let (inner, owner) = (Rc::downgrade(self), owner.to_string());
        glib::spawn_future_local(async move {
            let process =
                ask_bus(&connection, "GetConnectionUnixProcessID", Some(&(&owner,).to_variant())).await;
            let app = ask_all(&connection, &owner, APP).await;
            let own = ask_all(&connection, &owner, PLAYER).await;
            if let Some(inner) = inner.upgrade() {
                let process = process.and_then(|process| process.child_value(0).get());
                inner.read_done(&owner, process, app, own);
            }
        });
    }

    fn read_done(
        self: &Rc<Self>,
        owner: &str,
        process: Option<u32>,
        app: Option<Properties>,
        own: Option<Properties>,
    ) {
        let Some(next) = self.with(owner, |seat| Some(seat.take(process, app, own))) else { return };
        match next {
            Next::Nothing => {}
            Next::Position => self.ask_position(owner),
            Next::Read => self.read(owner),
            Next::Retry => {
                let (inner, owner) = (Rc::downgrade(self), owner.to_string());
                glib::timeout_add_local_once(RETRY, move || {
                    if let Some(inner) = inner.upgrade() {
                        inner.read(&owner);
                    }
                });
            }
        }
        self.tell_soon();
    }

    fn properties_changed(self: &Rc<Self>, owner: &str, parameters: &Variant) {
        if parameters.n_children() != 3 {
            return;
        }
        let changed = table(&parameters.child_value(1));
        let invalid = !texts(&parameters.child_value(2)).is_empty();
        match text(&parameters.child_value(0)).as_deref() {
            Some(PLAYER) => self.apply(owner, changed, invalid),
            Some(APP) => {
                self.with(owner, |seat| {
                    seat.app.extend(changed);
                    Some(())
                });
                if invalid {
                    self.read(owner);
                }
                self.tell_soon();
            }
            _ => {}
        }
    }

    fn seeked(self: &Rc<Self>, owner: &str, parameters: &Variant) {
        if parameters.n_children() > 0 {
            let position = plain(parameters.child_value(0));
            self.apply(owner, Properties::from([("Position".into(), position)]), false);
        }
    }

    fn apply(self: &Rc<Self>, owner: &str, changed: Properties, invalid: bool) {
        let news = self.with(owner, |seat| {
            // Whoever could not answer before may be able to by now.
            let is_unknown = !seat.is_ready && seat.newer.is_none();
            Some((is_unknown, seat.apply(changed)))
        });
        let Some((is_unknown, asks)) = news else { return };
        if invalid || is_unknown {
            self.read(owner);
        } else if asks {
            self.ask_position(owner);
        }
        self.tell_soon();
    }

    fn ask_position(self: &Rc<Self>, owner: &str) {
        let Some(connection) = self.connection.borrow().clone() else { return };
        let Some(turn) = self.with(owner, |seat| Some(seat.next_turn())) else { return };
        let (inner, owner) = (Rc::downgrade(self), owner.to_string());
        glib::spawn_future_local(async move {
            let question = (PLAYER, "Position").to_variant();
            let answer = ask(&connection, &owner, PATH, PROPERTIES, "Get", Some(&question)).await;
            let position = answer.filter(|answer| answer.n_children() > 0);
            let Some(position) = position.and_then(|answer| seconds(&plain(answer.child_value(0)))) else {
                return;
            };
            let Some(inner) = inner.upgrade() else { return };
            // Somebody may have jumped or asked again since.
            let is_news = inner.with(&owner, |seat| (seat.turn == turn).then(|| seat.set_position(position)));
            if is_news.is_some() {
                inner.tell_soon();
            }
        });
    }

    fn seek_to(self: &Rc<Self>, bus: &str, seconds: f64) {
        if !seconds.is_finite() {
            return;
        }
        let jump =
            self.seats.borrow_mut().iter_mut().find(|seat| seat.has(bus) && seat.is_ready).map(|seat| {
                let (method, place) = seat.jump_to(seconds);
                (seat.owner.clone(), seat.turn, method, place)
            });
        let Some((owner, turn, method, place)) = jump else { return };
        self.send(&owner, method, Some(&place));
        self.tell_soon();
        // Few players say where they landed, and some refuse without a word.
        let inner = Rc::downgrade(self);
        glib::timeout_add_local_once(LANDING, move || {
            let Some(inner) = inner.upgrade() else { return };
            if inner.with(&owner, |seat| (seat.turn == turn).then_some(())).is_some() {
                inner.ask_position(&owner);
            }
        });
    }

    fn send(&self, owner: &str, method: &str, parameters: Option<&Variant>) {
        if let Some(connection) = &*self.connection.borrow() {
            // What comes of it is told by signals.
            connection.call(
                Some(owner),
                PATH,
                PLAYER,
                method,
                parameters,
                None,
                DBusCallFlags::NO_AUTO_START,
                PATIENCE,
                gio::Cancellable::NONE,
                |_| {},
            );
        }
    }

    /// Does something with a player, unless it has gone.
    fn with<T>(&self, owner: &str, act: impl FnOnce(&mut Seat) -> Option<T>) -> Option<T> {
        self.seats.borrow_mut().iter_mut().find(|seat| seat.owner == owner).and_then(act)
    }

    fn tell_soon(self: &Rc<Self>) {
        if self.is_telling.replace(true) {
            return;
        }
        let inner = Rc::downgrade(self);
        glib::timeout_add_local_once(SETTLE, move || {
            if let Some(inner) = inner.upgrade() {
                inner.is_telling.set(false);
                inner.tell();
            }
        });
    }

    fn tell(&self) {
        let players = in_order(&mut self.seats.borrow_mut());
        if *self.told.borrow() != players {
            self.told.replace(players.clone());
            (self.changed)(players);
        }
    }
}

/// The players that are worth showing, with the one that started last in front.
fn in_order(seats: &mut [Seat]) -> Vec<Player> {
    // All others stay behind each other as they were, so whoever pauses only makes room for those that still play.
    seats.sort_by_key(|seat| match (seat.is_ready && seat.status() == Status::Playing, seat.was_playing) {
        (true, false) => 0,
        (true, true) => 1,
        (false, _) => 2,
    });
    let mut players = Vec::new();
    for seat in seats.iter_mut().filter(|seat| seat.is_ready) {
        let player = seat.player();
        // This is the only place that looks, so a player that stops for a blink between two tracks keeps its place.
        seat.was_playing = player.status == Status::Playing;
        if player.status != Status::Stopped || !player.title.is_empty() {
            players.push(player);
        }
    }
    players
}

type Properties = HashMap<String, Variant>;

/// What to do after a player has said everything about itself.
#[derive(Debug, PartialEq)]
enum Next {
    Nothing,
    Position,
    Read,
    Retry,
}

/// A player with what it said last, word for word.
struct Seat {
    /// Its names on the bus. There is always at least one.
    names: Vec<String>,
    /// The connection behind the names. The bus never gives the same one to somebody else.
    owner: String,
    process: Option<u32>,
    app: Properties,
    own: Properties,
    clock: Clock,
    /// It has answered at least once.
    is_ready: bool,
    tries: u8,
    /// What it said while a question about everything is on its way. That is newer than the answer.
    newer: Option<Properties>,
    read_again: bool,
    /// Grows with every question about the position, so that late answers are ignored.
    turn: u32,
    was_playing: bool,
}

impl Seat {
    fn new(name: &str, owner: &str) -> Self {
        Self {
            names: vec![name.into()],
            owner: owner.into(),
            process: None,
            app: Properties::new(),
            own: Properties::new(),
            clock: Clock { position: 0.0, rate: 0.0, measured: Instant::now() },
            is_ready: false,
            tries: 0,
            newer: None,
            read_again: false,
            turn: 0,
            was_playing: false,
        }
    }

    fn has(&self, name: &str) -> bool {
        self.names.iter().any(|own| own == name)
    }

    fn next_turn(&mut self) -> u32 {
        self.turn = self.turn.wrapping_add(1);
        self.turn
    }

    fn set_position(&mut self, position: f64) {
        self.clock = Clock { position, rate: self.rate(), measured: Instant::now() };
    }

    /// Takes the answer to a question about everything.
    fn take(&mut self, process: Option<u32>, app: Option<Properties>, own: Option<Properties>) -> Next {
        let newer = self.newer.take().unwrap_or_default();
        let read_again = std::mem::take(&mut self.read_again);
        self.process = process.or(self.process);
        if let Some(app) = app {
            self.app = app;
        }
        let Some(own) = own else {
            self.tries += 1;
            return match self.is_ready || self.tries >= TRIES {
                true => Next::Nothing,
                false => Next::Retry,
            };
        };
        self.is_ready = true;
        // The position in the answer belongs to what was playing then.
        let is_old = !newer.is_empty() && !newer.contains_key("Position");
        self.own = own;
        self.own.extend(newer);
        let position = self.own.remove("Position").as_ref().and_then(seconds);
        self.set_position(position.unwrap_or_else(|| self.clock.at(Instant::now())));
        self.next_turn();
        match (read_again, is_old) {
            (true, _) => Next::Read,
            (_, true) => Next::Position,
            _ => Next::Nothing,
        }
    }

    /// Takes news from the player. Says whether they make its position uncertain.
    fn apply(&mut self, mut changed: Properties) -> bool {
        if let Some(newer) = &mut self.newer {
            newer.extend(changed.clone());
        }
        let before = (self.track(), self.title());
        let status = self.status();
        // Up to now, everything went on as before.
        let mut position = self.clock.at(Instant::now());
        let said = changed.remove("Position").as_ref().and_then(seconds);
        self.own.extend(changed);
        let is_other = before != (self.track(), self.title());
        if is_other {
            position = 0.0;
        }
        self.set_position(said.unwrap_or(position));
        if said.is_some() {
            self.next_turn();
        }
        said.is_none() && (is_other || status != self.status())
    }

    /// The order that brings the player to a position. The clock is there at once.
    fn jump_to(&mut self, seconds: f64) -> (&'static str, Variant) {
        let player = self.player();
        let target = seconds.clamp(0.0, player.length.unwrap_or(LONGEST));
        let way = target - player.position();
        self.set_position(target);
        self.next_turn();
        let micros = |seconds: f64| (seconds * 1e6).round() as i64;
        // This one says that there is no track.
        let track = Some(player.track).filter(|track| !track.ends_with("/NoTrack"));
        match track.and_then(|track| ObjectPath::try_from(track).ok()) {
            Some(track) => ("SetPosition", (track, micros(target)).to_variant()),
            None => ("Seek", (micros(way),).to_variant()),
        }
    }

    fn player(&self) -> Player {
        let metadata = self.metadata();
        let words = |key: &str| metadata.get(key).map(words).unwrap_or_default();
        let is_set = |key: &str, otherwise: bool| {
            self.own.get(key).and_then(Variant::get::<bool>).unwrap_or(otherwise)
        };
        let status = self.status();
        let can_control = is_set("CanControl", true);
        let artist = Some(words("xesam:artist")).filter(|artist| !artist.is_empty());
        let length = metadata.get("mpris:length").and_then(seconds);
        let entry = self.app.get("DesktopEntry").map(self::words).unwrap_or_default();
        let entry = entry.rsplit('/').next().unwrap_or_default().trim_end_matches(".desktop");
        let name = self.app.get("Identity").map(self::words).filter(|name| !name.is_empty());
        let bus = self.names.first().cloned().unwrap_or_default();
        Player {
            process: self.process,
            name: name.unwrap_or_else(|| if entry.is_empty() { short_name(&bus) } else { entry.into() }),
            entry: entry.into(),
            title: self.title(),
            artist: artist.unwrap_or_else(|| words("xesam:albumArtist")),
            album: words("xesam:album"),
            art: metadata.get("mpris:artUrl").and_then(text).unwrap_or_default().trim().into(),
            track: self.track(),
            length: length.filter(|length| *length > 0.0 && *length < LONGEST),
            status,
            can_previous: can_control && is_set("CanGoPrevious", false),
            can_next: can_control && is_set("CanGoNext", false),
            // Only one of the two matters. Players that forget them can usually do both.
            can_toggle: can_control
                && is_set(if status == Status::Playing { "CanPause" } else { "CanPlay" }, true),
            can_seek: can_control && is_set("CanSeek", false),
            clock: self.clock,
            bus,
        }
    }

    fn metadata(&self) -> Properties {
        self.own.get("Metadata").map(table).unwrap_or_default()
    }

    fn title(&self) -> String {
        self.metadata().get("xesam:title").map(words).unwrap_or_default()
    }

    fn track(&self) -> String {
        self.metadata().get("mpris:trackid").and_then(text).unwrap_or_default()
    }

    fn status(&self) -> Status {
        match self.own.get("PlaybackStatus").and_then(text).as_deref() {
            Some("Playing") => Status::Playing,
            Some("Paused") => Status::Paused,
            _ => Status::Stopped,
        }
    }

    fn rate(&self) -> f64 {
        if self.status() != Status::Playing {
            return 0.0;
        }
        // Something that plays moves, no matter what it says.
        self.own.get("Rate").and_then(number).filter(|rate| *rate > 0.0 && *rate <= 100.0).unwrap_or(1.0)
    }
}

fn is_player(name: &str) -> bool {
    name != PROXY && name.strip_prefix(PREFIX).is_some_and(|rest| rest.len() > 1 && rest.starts_with('.'))
}

/// "org.mpris.MediaPlayer2.vlc.instance42" becomes "vlc".
fn short_name(bus: &str) -> String {
    let name = bus.strip_prefix(PREFIX).unwrap_or(bus).trim_start_matches('.');
    name.split('.').next().unwrap_or_default().into()
}

/// Takes a value out of its wrapping. Some players wrap it twice.
fn plain(mut value: Variant) -> Variant {
    while value.type_() == glib::VariantTy::VARIANT {
        value = value.child_value(0);
    }
    value
}

fn table(value: &Variant) -> Properties {
    if !value.type_().as_str().starts_with("a{s") {
        return Properties::new();
    }
    value.iter().filter_map(|pair| Some((text(&pair.child_value(0))?, plain(pair.child_value(1))))).collect()
}

/// A text, an address on the bus or anything else that is written like one.
fn text(value: &Variant) -> Option<String> {
    value.str().map(String::from)
}

/// All texts in a list, or a single one that should have been a list.
fn texts(value: &Variant) -> Vec<String> {
    if let Some(text) = text(value) {
        return vec![text];
    }
    if !value.is_container() {
        return Vec::new();
    }
    value.iter().filter_map(|part| text(&plain(part))).collect()
}

/// Texts for people, in one line.
fn words(value: &Variant) -> String {
    let texts: Vec<String> =
        texts(value).iter().map(|text| text.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    texts.into_iter().filter(|text| !text.is_empty()).collect::<Vec<_>>().join(", ")
}

/// Players do not agree on what kind of number it is.
fn number(value: &Variant) -> Option<f64> {
    let number = match value.type_().as_str() {
        "d" => value.get::<f64>(),
        "x" => value.get::<i64>().map(|number| number as f64),
        "t" => value.get::<u64>().map(|number| number as f64),
        "i" => value.get::<i32>().map(f64::from),
        "u" => value.get::<u32>().map(f64::from),
        "n" => value.get::<i16>().map(f64::from),
        "q" => value.get::<u16>().map(f64::from),
        _ => None,
    };
    number.filter(|number| number.is_finite())
}

/// Makes seconds out of what players count in millionths of one. There is nothing before the beginning.
fn seconds(value: &Variant) -> Option<f64> {
    number(value).map(|micros| (micros / 1e6).max(0.0))
}

async fn ask(
    connection: &DBusConnection,
    whom: &str,
    path: &str,
    interface: &str,
    method: &str,
    question: Option<&Variant>,
) -> Option<Variant> {
    let flags = DBusCallFlags::NO_AUTO_START;
    connection.call_future(Some(whom), path, interface, method, question, None, flags, PATIENCE).await.ok()
}

async fn ask_bus(connection: &DBusConnection, method: &str, question: Option<&Variant>) -> Option<Variant> {
    let answer = ask(connection, BUS, BUS_PATH, BUS, method, question).await;
    answer.filter(|answer| answer.n_children() > 0)
}

async fn ask_all(connection: &DBusConnection, owner: &str, interface: &str) -> Option<Properties> {
    let answer = ask(connection, owner, PATH, PROPERTIES, "GetAll", Some(&(interface,).to_variant())).await;
    answer.filter(|answer| answer.n_children() > 0).map(|answer| table(&answer.child_value(0)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn properties<const N: usize>(pairs: [(&str, Variant); N]) -> Properties {
        pairs.into_iter().map(|(key, value)| (key.to_string(), value)).collect()
    }

    fn metadata<const N: usize>(pairs: [(&str, Variant); N]) -> Variant {
        properties(pairs).to_variant()
    }

    fn song(title: &str) -> (&'static str, Variant) {
        (
            "Metadata",
            metadata([("xesam:title", title.to_variant()), ("mpris:length", 200_000_000_i64.to_variant())]),
        )
    }

    fn status(status: &str) -> (&'static str, Variant) {
        ("PlaybackStatus", status.to_variant())
    }

    fn seat(name: &str, own: Properties) -> Seat {
        let mut seat = Seat::new(&format!("{PREFIX}.{name}"), &format!(":1.{name}"));
        seat.take(Some(7), Some(Properties::new()), Some(own));
        seat
    }

    fn order(seats: &mut [Seat]) -> String {
        in_order(seats).iter().map(|player| player.name.as_str()).collect::<Vec<_>>().join(" ")
    }

    fn close(is: f64, should: f64) -> bool {
        (is - should).abs() < 0.05
    }

    #[test]
    fn a_player_that_follows_the_rules() {
        let mut seat = seat("a", properties([status("Playing"), ("CanGoNext", true.to_variant())]));
        seat.app = properties([
            ("Identity", "Music".to_variant()),
            ("DesktopEntry", "/usr/share/applications/org.gnome.Music.desktop".to_variant()),
        ]);
        seat.apply(properties([(
            "Metadata",
            metadata([
                ("mpris:trackid", ObjectPath::try_from("/track/1").unwrap().to_variant()),
                ("mpris:length", 61_500_000_i64.to_variant()),
                ("mpris:artUrl", "file:///cover.png".to_variant()),
                ("xesam:title", " A\nsong ".to_variant()),
                ("xesam:artist", ["One", "", "Two"].to_variant()),
                ("xesam:album", "Album".to_variant()),
            ]),
        )]));
        let player = seat.player();
        assert_eq!((player.name.as_str(), player.entry.as_str()), ("Music", "org.gnome.Music"));
        assert_eq!((player.title.as_str(), player.artist.as_str()), ("A song", "One, Two"));
        assert_eq!((player.album.as_str(), player.art.as_str()), ("Album", "file:///cover.png"));
        assert_eq!((player.track.as_str(), player.length), ("/track/1", Some(61.5)));
        assert_eq!((player.status, player.process), (Status::Playing, Some(7)));
        assert_eq!(
            (player.can_previous, player.can_next, player.can_toggle, player.can_seek),
            (false, true, true, false)
        );
    }

    #[test]
    fn wrong_types_are_no_problem() {
        let lengths = [
            (90_000_000_u64.to_variant(), Some(90.0)),
            (90_000_000_i32.to_variant(), Some(90.0)),
            (90_000_000.0.to_variant(), Some(90.0)),
            (90_000_000_i64.to_variant().to_variant(), Some(90.0)),
            (0_i64.to_variant(), None),
            ((-5_i64).to_variant(), None),
            (i64::MAX.to_variant(), None),
            (u64::MAX.to_variant(), None),
            (f64::NAN.to_variant(), None),
            ("90".to_variant(), None),
        ];
        for (length, expected) in lengths {
            let text = length.to_string();
            let mut seat = seat("a", properties([status("Paused")]));
            seat.apply(properties([(
                "Metadata",
                metadata([
                    ("mpris:length", length),
                    ("mpris:trackid", "spotify:track:1".to_variant()),
                    ("xesam:artist", "Only one".to_variant()),
                    ("xesam:title", 5_i32.to_variant()),
                ]),
            )]));
            let player = seat.player();
            assert_eq!(player.length, expected, "{text}");
            assert_eq!((player.track.as_str(), player.artist.as_str()), ("spotify:track:1", "Only one"));
            assert_eq!(player.title, "");
        }
        let nonsense = properties([
            ("Metadata", "none".to_variant()),
            ("PlaybackStatus", 3_i32.to_variant()),
            ("CanControl", "yes".to_variant()),
            ("Rate", f64::INFINITY.to_variant()),
            ("Position", (-9_i64).to_variant()),
        ]);
        let player = seat("a", nonsense).player();
        assert_eq!((player.status, player.position()), (Status::Stopped, 0.0));
        assert!(player.can_toggle);
        // Every value of this one is a text, so it is no table of anything.
        let texts = HashMap::from([("xesam:title", "Song")]).to_variant();
        assert_eq!(seat("a", properties([("Metadata", texts)])).player().title, "Song");
    }

    #[test]
    fn names_have_something_to_fall_back_on() {
        let mut seat = seat("vlc.instance42", properties([status("Playing")]));
        assert_eq!(seat.player().name, "vlc");
        seat.app = properties([("DesktopEntry", "vlc-app".to_variant()), ("Identity", "".to_variant())]);
        assert_eq!(seat.player().name, "vlc-app");
        assert!(is_player("org.mpris.MediaPlayer2.vlc"));
        for name in ["org.mpris.MediaPlayer2", "org.mpris.MediaPlayer2.", "org.mpris.MediaPlayer2x.a", PROXY]
        {
            assert!(!is_player(name), "{name}");
        }
    }

    #[test]
    fn who_cannot_be_controlled_can_do_nothing() {
        let all = ["CanPlay", "CanPause", "CanGoNext", "CanGoPrevious", "CanSeek"];
        let mut own: Properties = all.into_iter().map(|key| (key.into(), true.to_variant())).collect();
        own.insert("CanControl".into(), false.to_variant());
        let player = seat("a", own).player();
        assert!(!(player.can_toggle || player.can_next || player.can_previous || player.can_seek));
        let mut seat = seat("a", properties([status("Playing"), ("CanPause", false.to_variant())]));
        assert!(!seat.player().can_toggle);
        seat.apply(properties([status("Paused")]));
        assert!(seat.player().can_toggle);
    }

    #[test]
    fn the_latest_one_to_start_comes_first() {
        let mut seats = ["a", "b", "c"].map(|name| seat(name, properties([status("Paused"), song(name)])));
        let mut after = |changes: &[(&str, &str)]| {
            for (name, now) in changes {
                let seat = seats.iter_mut().find(|seat| seat.title() == *name).unwrap();
                seat.apply(properties([status(now)]));
            }
            order(&mut seats)
        };
        assert_eq!(after(&[]), "a b c");
        assert_eq!(after(&[("c", "Playing")]), "c a b");
        assert_eq!(after(&[("b", "Playing")]), "b c a");
        // Somebody else is still playing.
        assert_eq!(after(&[("b", "Paused")]), "c b a");
        // Nobody is, so nothing moves.
        assert_eq!(after(&[("c", "Paused")]), "c b a");
        assert_eq!(after(&[("c", "Stopped")]), "c b a");
        assert_eq!(after(&[("a", "Playing"), ("b", "Playing")]), "b a c");
    }

    #[test]
    fn a_blink_between_two_tracks_changes_nothing() {
        let mut seats = ["a", "b"].map(|name| seat(name, properties([status("Playing"), song(name)])));
        assert_eq!(order(&mut seats), "a b");
        seats[0].apply(properties([status("Stopped")]));
        seats[0].apply(properties([status("Playing"), song("next")]));
        assert_eq!(order(&mut seats), "a b");
    }

    #[test]
    fn who_has_nothing_to_show_is_left_out() {
        let mut seats = [
            seat("idle", properties([status("Stopped")])),
            seat("done", properties([status("Stopped"), song("x")])),
            seat("untitled", properties([status("Playing")])),
            Seat::new("org.mpris.MediaPlayer2.silent", ":1.9"),
        ];
        assert_eq!(order(&mut seats), "untitled done");
    }

    #[test]
    fn the_position_runs_on_by_itself() {
        let own = properties([status("Playing"), song("x"), ("Position", 10_000_000_i64.to_variant())]);
        let mut seat = seat("a", own);
        seat.own.insert("Rate".into(), 2.0.to_variant());
        seat.set_position(10.0);
        let player = seat.player();
        let later = |seconds| player.clock.measured + Duration::from_secs(seconds);
        assert_eq!(player.position_at(later(0)), 10.0);
        assert_eq!(player.position_at(later(5)), 20.0);
        assert_eq!(player.position_at(later(5000)), 200.0);
        seat.apply(properties([status("Paused")]));
        let player = seat.player();
        assert!(close(player.position_at(player.clock.measured + Duration::from_secs(60)), 10.0));
    }

    #[test]
    fn clocks_are_compared_by_what_they_show() {
        let start = Instant::now();
        let clock =
            |position, rate, after| Clock { position, rate, measured: start + Duration::from_secs(after) };
        assert_eq!(clock(10.0, 1.0, 0), clock(15.1, 1.0, 5));
        assert_ne!(clock(10.0, 1.0, 0), clock(10.0, 1.0, 5));
        assert_eq!(clock(10.0, 0.0, 0), clock(10.0, 0.0, 5));
        assert_ne!(clock(10.0, 0.0, 0), clock(10.0, 1.0, 0));
    }

    #[test]
    fn a_new_track_starts_at_the_beginning() {
        let own = properties([status("Playing"), song("x"), ("Position", 50_000_000_i64.to_variant())]);
        let mut seat = seat("a", own);
        assert!(close(seat.player().position(), 50.0));
        // The cover came later. That is no new track.
        let (key, _) = song("x");
        let with_art = metadata([("xesam:title", "x".to_variant()), ("mpris:artUrl", "a".to_variant())]);
        assert!(!seat.apply(properties([(key, with_art)])));
        assert!(close(seat.player().position(), 50.0));
        assert!(seat.apply(properties([song("y")])));
        assert!(close(seat.player().position(), 0.0));
        assert!(seat.apply(properties([status("Paused")])));
        // It said it itself, so nobody has to ask.
        assert!(!seat.apply(properties([song("z"), ("Position", 3e6.to_variant())])));
        assert!(close(seat.player().position(), 3.0));
    }

    #[test]
    fn news_win_over_an_older_answer() {
        let mut seat = Seat::new("org.mpris.MediaPlayer2.a", ":1.1");
        seat.newer = Some(Properties::new());
        seat.apply(properties([status("Paused")]));
        let answer = || Some(properties([status("Playing"), song("x"), ("Position", 5e6.to_variant())]));
        assert_eq!(seat.take(None, None, answer()), Next::Position);
        assert_eq!((seat.status(), seat.title().as_str()), (Status::Paused, "x"));
        assert_eq!(seat.take(None, None, answer()), Next::Nothing);
        assert_eq!(seat.status(), Status::Playing);
    }

    #[test]
    fn silence_is_asked_again_but_not_forever() {
        let mut seat = Seat::new("org.mpris.MediaPlayer2.a", ":1.1");
        let answers: Vec<Next> = (0..4).map(|_| seat.take(None, None, None)).collect();
        assert_eq!(answers, [Next::Retry, Next::Retry, Next::Retry, Next::Nothing]);
        assert!(!seat.is_ready);
    }

    #[test]
    fn a_jump_needs_a_track_or_goes_from_here() {
        let with_track = |track: Variant| {
            let length = 100_000_000_i64.to_variant();
            let own = properties([
                ("Metadata", metadata([("mpris:trackid", track), ("mpris:length", length)])),
                ("Position", 40_000_000_i64.to_variant()),
            ]);
            seat("a", own)
        };
        let path = |path: &str| ObjectPath::try_from(path).unwrap().to_variant();
        let mut seat = with_track(path("/track/1"));
        let (method, place) = seat.jump_to(70.0);
        assert_eq!(
            (method, place.to_string().as_str()),
            ("SetPosition", "(objectpath '/track/1', int64 70000000)")
        );
        assert_eq!(seat.player().position(), 70.0);
        assert_eq!(seat.jump_to(1000.0).1.child_value(1).get(), Some(100_000_000_i64));
        assert_eq!(seat.jump_to(-3.0).1.child_value(1).get(), Some(0_i64));
        // A path is a path, even if it came as a text.
        assert_eq!(with_track("/track/1".to_variant()).jump_to(0.0).0, "SetPosition");
        for track in
            ["spotify:track:1".to_variant(), "".to_variant(), 1.to_variant(), path("/a/TrackList/NoTrack")]
        {
            let mut seat = with_track(track);
            assert_eq!(seat.jump_to(30.0), ("Seek", (-10_000_000_i64,).to_variant()));
            assert_eq!(seat.jump_to(35.0), ("Seek", (5_000_000_i64,).to_variant()));
        }
    }
}
