//! What is playing, in a panel of its own beside the sound. One player is large, all others wait below it as cards.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{Align, gdk, gio, glib, prelude::*};

use super::{
    App,
    art::{Art, Covers, Found},
    channel::{Channel, fill_logo},
    progress::{Progress, time},
    record::{LARGEST, Record},
    widgets::{clear, column, icon, icon_button, icon_sized, label, line, px},
};
use crate::{
    config::Place,
    groups::groups,
    media::{Media, Player, Status},
    who::Clues,
};

/// Width of the panel at 100%.
pub const WIDTH: f32 = 380.0;
/// What the buttons beside "play" jump, in seconds.
const JUMP: f64 = 10.0;
/// More cards than this scroll.
const CARDS: f32 = 2.5;
const CARD: f32 = 60.0;
/// The cover on a card.
pub const THUMB: f32 = 42.0;

/// What a player says about the app behind it.
pub fn clues(player: &Player) -> Clues {
    Clues { id: player.entry.clone(), name: player.name.clone(), process: player.process, ..Clues::default() }
}

pub struct Deck {
    pub root: gtk::ScrolledWindow,
    logo: gtk::Box,
    /// The app whose logo and volume are shown.
    named: RefCell<Option<String>>,
    has_logo: Cell<bool>,
    name: gtk::Label,
    glow: gtk::Stack,
    glowing: RefCell<Option<Rc<Art>>>,
    record: Record,
    title: gtk::Label,
    artist: gtk::Label,
    progress: Progress,
    buttons: Buttons,
    volume: gtk::Box,
    channel: RefCell<Option<Channel>>,
    cards: gtk::Box,
    list: gtk::ScrolledWindow,
    shown: RefCell<Vec<Card>>,
    /// The names of all players on the bus, with the large one in front. Only the person changes this order.
    order: RefCell<Vec<String>>,
}

struct Buttons {
    previous: gtk::Button,
    back: gtk::Button,
    play: gtk::Button,
    forward: gtk::Button,
    next: gtk::Button,
}

/// A player that waits below the large one. When they change places, the cards stay and only show another one.
struct Card {
    bus: Rc<RefCell<String>>,
    root: gtk::Box,
    open: gtk::Button,
    cover: gtk::Box,
    pictured: RefCell<Option<Rc<Art>>>,
    title: gtk::Label,
    about: gtk::Label,
    play: gtk::Button,
}

impl Deck {
    pub fn new(app: &Rc<App>) -> Self {
        let logo = gtk::Box::builder().css_classes(["logo"]).valign(Align::Center).build();
        let name = label("", &["name"]);
        name.set_hexpand(true);
        let bar = line(8.0);
        bar.add_css_class("bar");
        bar.append(&logo);
        bar.append(&name);

        let record = Record::new();
        let title = label("", &["title"]);
        let artist = label("", &["dim"]);
        let words = column(2.0);
        words.append(&title);
        words.append(&artist);

        let progress = Progress::new();
        let (at, all) = (label("", &["caption", "digits"]), label("", &["caption", "digits"]));
        at.set_hexpand(true);
        let times = line(8.0);
        times.append(&at);
        times.append(&all);
        progress.connect_moved(glib::clone!(
            #[weak]
            record,
            #[weak]
            progress,
            #[weak]
            at,
            #[weak]
            all,
            move |seconds, part| {
                record.set_progress(part.unwrap_or(0.0));
                write(&at, &time(seconds));
                write(&all, &progress.length().map(time).unwrap_or_default());
            }
        ));
        progress.connect_jump(glib::clone!(
            #[strong]
            app,
            move |seconds| app.with_player(|media, player| media.seek_to(&player.bus, seconds))
        ));
        let place = column(2.0);
        place.append(&progress);
        place.append(&times);

        let buttons = Buttons::new(app, &progress);
        let volume = line(0.0);
        volume.add_css_class("volume");

        let cards = column(8.0);
        let list = gtk::ScrolledWindow::builder()
            .css_classes(["cards"])
            .child(&cards)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .max_content_height(px(CARD * CARDS))
            .build();

        let page = column(18.0);
        page.add_css_class("page");
        page.set_vexpand(true);
        page.append(&record);
        page.append(&words);
        page.append(&place);
        page.append(&buttons.row());
        page.append(&volume);
        page.append(&list);
        let content = column(0.0);
        content.add_css_class("content");
        content.append(&bar);
        content.append(&page);

        // The light of the cover lies behind everything.
        let glow = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();
        let layers = gtk::Overlay::builder().child(&glow).build();
        layers.add_overlay(&content);
        layers.set_measure_overlay(&content, true);
        // As for the main panel, this keeps the smallest size of its content away from the window.
        let root = gtk::ScrolledWindow::builder()
            .css_classes(["panel", "player"])
            .overflow(gtk::Overflow::Hidden)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::External)
            .child(&layers)
            .visible(false)
            .build();
        root.update_property(&[gtk::accessible::Property::Label("Player")]);
        Self {
            root,
            logo,
            named: RefCell::default(),
            has_logo: Cell::default(),
            name,
            glow,
            glowing: RefCell::default(),
            record,
            title,
            artist,
            progress,
            buttons,
            volume,
            channel: RefCell::default(),
            cards,
            list,
            shown: RefCell::default(),
            order: RefCell::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.order.borrow().is_empty()
    }

    /// The one that is large.
    fn chosen(&self) -> Option<String> {
        self.order.borrow().first().cloned()
    }

    /// For the next time the window opens. Whoever started last is in front again then.
    pub fn forget_order(&self) {
        self.order.borrow_mut().clear();
    }

    /// Lets a card and the large player change places.
    fn swap(&self, bus: &str) {
        let mut order = self.order.borrow_mut();
        if let Some(index) = order.iter().position(|name| name == bus) {
            order.swap(0, index);
        }
    }

    pub fn redraw(&self) {
        self.record.redraw();
        self.progress.redraw();
        if let Some(channel) = &*self.channel.borrow() {
            channel.redraw();
        }
    }

    pub fn show(&self, app: &Rc<App>, players: &[Player]) {
        {
            let mut order = self.order.borrow_mut();
            order.retain(|bus| players.iter().any(|player| player.bus == *bus));
            for player in players {
                if !order.contains(&player.bus) {
                    order.push(player.bus.clone());
                }
            }
        }
        let order = self.order.borrow();
        let mut players = order.iter().filter_map(|bus| players.iter().find(|player| player.bus == *bus));
        let Some(first) = players.next() else { return };
        self.show_first(app, first);
        self.show_cards(app, &players.collect::<Vec<_>>());
    }

    fn show_first(&self, app: &Rc<App>, player: &Player) {
        let look = app.settings.borrow().player.clone();
        let is_playing = player.status == Status::Playing;
        let name = app.names.name(&clues(player)).unwrap_or_else(|| player.name.clone());
        self.show_app(app, &name);
        self.show_volume(app, &name);

        write(&self.title, if player.title.is_empty() { "Unknown title" } else { &player.title });
        write(&self.artist, &player.artist);
        self.artist.set_visible(!player.artist.is_empty());
        let about = [&player.title, &player.artist, &player.album];
        let about: Vec<&str> =
            about.into_iter().map(String::as_str).filter(|text| !text.is_empty()).collect();
        self.title.set_tooltip_text(Some(&about.join("\n")));

        self.record.set_style(look.cover);
        // The last cover stays until the next one is there.
        match app.covers.find(&player.art) {
            Found::Loading => {}
            Found::Nothing => self.show_art(app, None),
            Found::Art(art) => self.show_art(app, Some(art)),
        }
        self.record.set_playing(is_playing);
        self.progress.show(player, look.progress);
        self.buttons.show(player);
    }

    fn show_app(&self, app: &App, name: &str) {
        let is_other = self.named.borrow().as_deref() != Some(name);
        if is_other {
            self.named.replace(Some(name.into()));
            self.has_logo.set(false);
            write(&self.name, name);
        }
        if is_other || !self.has_logo.get() {
            let logo = app.names.logo(name);
            self.has_logo.set(logo.is_some());
            fill_logo(&self.logo, name, logo.as_ref());
        }
    }

    /// The same volume as in the list of apps. Without a sound of its own, the place stays empty.
    fn show_volume(&self, app: &Rc<App>, name: &str) {
        let mut channel = self.channel.borrow_mut();
        if channel.as_ref().is_none_or(|channel| channel.name != name) {
            clear(&self.volume);
            let new = Channel::volume(app, name);
            self.volume.append(&new.root);
            *channel = Some(new);
        }
        let snapshot = app.snapshot.borrow();
        let groups =
            snapshot.as_ref().map(|snapshot| groups(&snapshot.playing, |clues| app.names.name(clues), &[]));
        let group = groups.unwrap_or_default().into_iter().find(|group| group.name == name);
        self.volume.set_opacity(f64::from(u8::from(group.is_some())));
        self.volume.set_sensitive(group.is_some());
        if let (Some(channel), Some(group), Some(snapshot)) = (&*channel, group, &*snapshot) {
            channel.show_app(app, &group, snapshot);
        }
    }

    fn show_art(&self, app: &App, art: Option<Rc<Art>>) {
        self.record.set_art(art.clone());
        let is_same = match (&*self.glowing.borrow(), &art) {
            (Some(now), Some(art)) => Rc::ptr_eq(now, art),
            (None, None) => self.glow.visible_child().is_some(),
            _ => false,
        };
        if is_same {
            return;
        }
        let light = gtk::Picture::builder().content_fit(gtk::ContentFit::Fill).css_classes(["glow"]).build();
        light.set_paintable(art.as_ref().map(|art| &art.glow));
        light.set_can_target(false);
        let before = self.glow.visible_child();
        self.glow.add_child(&light);
        let is_animated = app.theme.borrow().animations && self.glow.is_mapped();
        self.glow.set_transition_duration(if is_animated { 350 } else { 0 });
        self.glow.set_visible_child(&light);
        // Everything but the picture that is fading away.
        let mut child = self.glow.first_child();
        while let Some(old) = child {
            child = old.next_sibling();
            if old != light && Some(&old) != before.as_ref() {
                self.glow.remove(&old);
            }
        }
        self.glowing.replace(art);
    }

    fn show_cards(&self, app: &Rc<App>, players: &[&Player]) {
        self.list.set_visible(!players.is_empty());
        let mut shown = self.shown.borrow_mut();
        while shown.len() > players.len() {
            if let Some(card) = shown.pop() {
                self.cards.remove(&card.root);
            }
        }
        while shown.len() < players.len() {
            let card = Card::new(app);
            self.cards.append(&card.root);
            shown.push(card);
        }
        for (card, player) in shown.iter().zip(players) {
            card.show(app, player);
        }
    }
}

impl Buttons {
    fn new(app: &Rc<App>, progress: &Progress) -> Self {
        let order = |symbol, words, order: fn(&Media, &str)| {
            let app = Rc::clone(app);
            icon_button(symbol, words, move || app.with_player(|media, player| order(media, &player.bus)))
        };
        let jump = |symbol, words, by: f64| {
            let button = icon_button(
                symbol,
                words,
                glib::clone!(
                    #[weak]
                    progress,
                    move || progress.jump_to(progress.seconds() + by)
                ),
            );
            button.add_css_class("minor");
            button
        };
        let play = order("play", "Play", Media::toggle);
        play.set_css_classes(&["play"]);
        Self {
            previous: order("previous", "Previous", Media::previous),
            back: jump("rewind", "Back 10 seconds", -JUMP),
            play,
            forward: jump("forward", "Forward 10 seconds", JUMP),
            next: order("next", "Next", Media::next),
        }
    }

    fn row(&self) -> gtk::Box {
        let row = line(8.0);
        row.set_halign(Align::Center);
        for button in [&self.previous, &self.back, &self.play, &self.forward, &self.next] {
            row.append(button);
        }
        row
    }

    fn show(&self, player: &Player) {
        self.previous.set_sensitive(player.can_previous);
        self.next.set_sensitive(player.can_next);
        let can_jump = player.can_seek && player.length.is_some();
        self.back.set_sensitive(can_jump);
        self.forward.set_sensitive(can_jump);
        show_play(&self.play, player, 26.0);
    }
}

/// Shows what a press would do.
fn show_play(button: &gtk::Button, player: &Player, size: f32) {
    button.set_sensitive(player.can_toggle);
    let is_playing = player.status == Status::Playing;
    let words = if is_playing { "Pause" } else { "Play" };
    if button.widget_name() != words {
        button.set_widget_name(words);
        button.set_child(Some(&icon_sized(if is_playing { "pause" } else { "play" }, size)));
        button.set_tooltip_text(Some(words));
        button.update_property(&[gtk::accessible::Property::Label(words)]);
        if is_playing {
            button.add_css_class("on");
        } else {
            button.remove_css_class("on");
        }
    }
}

impl Card {
    fn new(app: &Rc<App>) -> Self {
        let bus = Rc::<RefCell<String>>::default();
        let cover = gtk::Box::builder()
            .css_classes(["thumb"])
            .overflow(gtk::Overflow::Hidden)
            .valign(Align::Center)
            .build();
        // Its picture fills it, but must not make it wider.
        cover.set_hexpand(false);
        let (title, about) = (label("", &["name"]), label("", &["caption"]));
        let words = column(0.0);
        words.set_hexpand(true);
        words.set_valign(Align::Center);
        words.append(&title);
        words.append(&about);
        let inner = line(10.0);
        inner.append(&cover);
        inner.append(&words);
        let open = gtk::Button::builder().child(&inner).css_classes(["ghost", "open"]).hexpand(true).build();
        open.set_focus_on_click(false);
        open.connect_clicked(glib::clone!(
            #[strong]
            app,
            #[strong]
            bus,
            move |_| {
                let bus = bus.borrow().clone();
                app.choose_player(&bus);
            }
        ));
        let play = icon_button("play", "Play", {
            let (app, bus) = (Rc::clone(app), Rc::clone(&bus));
            move || {
                if let Some(media) = &*app.media.borrow() {
                    media.toggle(&bus.borrow());
                }
            }
        });
        let root = line(4.0);
        root.add_css_class("card");
        root.add_css_class("waiting");
        root.append(&open);
        root.append(&play);
        Self { bus, root, open, cover, pictured: RefCell::default(), title, about, play }
    }

    fn show(&self, app: &App, player: &Player) {
        if *self.bus.borrow() != player.bus {
            self.bus.replace(player.bus.clone());
            self.pictured.take();
            clear(&self.cover);
        }
        let name = app.names.name(&clues(player)).unwrap_or_else(|| player.name.clone());
        let title = if player.title.is_empty() { &name } else { &player.title };
        write(&self.title, title);
        let artist = Some(&player.artist).filter(|artist| !artist.is_empty());
        write(&self.about, &artist.map_or(name.clone(), |artist| format!("{artist}  ·  {name}")));
        let words = format!("Show {title}");
        self.open.set_tooltip_text(Some(&words));
        self.open.update_property(&[gtk::accessible::Property::Label(&words)]);
        show_play(&self.play, player, 18.0);

        let art = match app.covers.find(&player.art) {
            Found::Loading if self.cover.first_child().is_some() => return,
            Found::Art(art) => Some(art),
            _ => None,
        };
        let is_same = match (&*self.pictured.borrow(), &art) {
            (Some(now), Some(art)) => Rc::ptr_eq(now, art),
            _ => false,
        };
        if is_same {
            return;
        }
        clear(&self.cover);
        let picture = match &art {
            Some(art) => picture(&art.picture),
            // Better than nothing: the logo of the app.
            None => match app.names.logo(&name) {
                Some(logo) => logo_picture(&logo),
                None => icon("music").upcast(),
            },
        };
        picture.set_hexpand(true);
        self.cover.append(&picture);
        self.pictured.replace(art);
    }
}

fn picture(texture: &gdk::Texture) -> gtk::Widget {
    let image = gtk::Image::from_paintable(Some(texture));
    image.set_pixel_size(px(THUMB));
    image.upcast()
}

fn logo_picture(logo: &gio::Icon) -> gtk::Widget {
    let image = gtk::Image::from_gicon(logo);
    image.set_pixel_size(px(26.0));
    image.upcast()
}

/// Changes a text only if it is another one, because every change makes GTK measure everything again.
fn write(label: &gtk::Label, words: &str) {
    if label.text() != words {
        label.set_label(words);
    }
}

impl App {
    /// Listens to media players for as long as somebody wants to see them.
    pub(super) fn connect_media(self: &Rc<Self>) {
        let is_wanted = self.settings.borrow().player.place != Place::Off;
        if is_wanted == self.media.borrow().is_some() {
            return;
        }
        if !is_wanted {
            self.media.take();
            self.players_changed(Vec::new());
            return;
        }
        let app = Rc::downgrade(self);
        let media = Media::connect(move |players| {
            if let Some(app) = app.upgrade() {
                app.players_changed(players);
            }
        });
        self.media.replace(Some(media));
    }

    fn players_changed(self: &Rc<Self>, players: Vec<Player>) {
        self.players.replace(players);
        self.learn();
        // Also while the window is closed, so that it has its pictures as soon as it opens.
        self.want_covers();
        self.show_player();
    }

    /// Loads all covers that are not there yet, or not in the size that the monitor needs.
    pub(super) fn want_covers(self: &Rc<Self>) {
        let players = self.players.borrow();
        let addresses: Vec<&str> = players.iter().map(|player| player.art.as_str()).collect();
        let factor = self.view.borrow().as_ref().map_or(1, super::window::View::scale_factor);
        Covers::want(self, &addresses, px(LARGEST) * factor, |app| app.show_player());
    }

    /// Brings the player in line with what the players said last.
    pub(super) fn show_player(self: &Rc<Self>) {
        if !self.is_open() {
            return;
        }
        if let Some(view) = &*self.view.borrow() {
            let hidden = self.settings.borrow().sound.hidden.clone();
            let mut players = self.players.borrow().clone();
            players
                .retain(|player| self.names.name(&clues(player)).is_none_or(|name| !hidden.contains(&name)));
            view.deck.show(self, &players);
        }
        self.arrange();
    }

    /// Does something with the player that is large.
    fn with_player(&self, order: impl FnOnce(&Media, &Player)) {
        let chosen = self.view.borrow().as_ref().and_then(|view| view.deck.chosen());
        let players = self.players.borrow();
        let player = players.iter().find(|player| Some(&player.bus) == chosen.as_ref());
        if let (Some(media), Some(player)) = (&*self.media.borrow(), player) {
            order(media, player);
        }
    }

    pub(super) fn toggle_player(&self) {
        self.with_player(|media, player| {
            if player.can_toggle {
                media.toggle(&player.bus);
            }
        });
    }

    fn choose_player(self: &Rc<Self>, bus: &str) {
        if let Some(view) = &*self.view.borrow() {
            view.deck.swap(bus);
        }
        self.show_player();
    }
}
