//! The interface. One process that can wait in the background with its window ready to show.

mod art;
mod board;
mod channel;
mod fader;
mod motion;
mod mute;
mod names;
mod picker;
mod player;
mod progress;
mod record;
mod settings;
mod style;
mod widgets;
mod window;

use std::{
    cell::{Cell, RefCell},
    process::ExitCode,
    rc::Rc,
    time::Duration,
};

use gtk::{gdk, gio, glib, prelude::*};
use signal_hook::{
    consts::{SIGINT, SIGTERM},
    iterator::Signals,
};

use crate::{
    ID,
    autostart::{self, Autostart},
    config::Settings,
    listener,
    media::{Media, Player},
    server::{Event, Server},
    signal,
    sound::Snapshot,
    theme::{self, Color, Theme},
    who::Clues,
};
use art::Covers;
use names::Names;
use widgets::background;

/// How long the first window waits for the server. It usually answers sooner, and then nothing has to jump into place.
const PATIENCE: Duration = Duration::from_millis(250);
const NO_SERVER: &str = "There is no connection to the sound server. Trying again";

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static NARROW: Cell<bool> = const { Cell::new(false) };
    static WIDE: Cell<bool> = const { Cell::new(false) };
    static LOOK: Cell<Option<Look>> = const { Cell::new(None) };
}

/// The interface size that widgets are being built for.
pub fn scale() -> f32 {
    SCALE.get()
}

/// Whether pages have too little room for a setting and its control side by side.
pub fn narrow() -> bool {
    NARROW.get()
}

/// Whether there is room for two columns of settings.
pub fn wide() -> bool {
    WIDE.get()
}

/// The part of the theme that widgets need which draw themselves. All others get it from the style sheet.
#[derive(Clone, Copy)]
pub struct Look {
    pub primary: Color,
    pub secondary: Color,
    pub error: Color,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub track: Color,
    /// A record and the light on it. They look the same in every theme, or nearly so.
    pub vinyl: Color,
    pub gloss: Color,
    /// 0 is square, 1 is round.
    pub corners: f32,
    pub animations: bool,
}

impl Look {
    fn new(theme: &Theme) -> Self {
        let palette = &theme.palette;
        let (dark, light) = if palette.is_dark() {
            (palette.surface.mix(Color::BLACK, 0.55), palette.on_surface)
        } else {
            (palette.on_surface.mix(Color::BLACK, 0.55), palette.surface)
        };
        Self {
            primary: palette.primary,
            secondary: palette.secondary,
            error: palette.error,
            text: palette.on_surface,
            dim: palette.on_surface_variant,
            faint: palette.surface_container.mix(palette.on_surface_variant, 0.45),
            track: palette.surface_container.mix(palette.on_surface, 0.16),
            vinyl: dark.mix(palette.primary, 0.06),
            gloss: light,
            corners: theme.corners.min(1.0),
            animations: theme.animations,
        }
    }
}

fn look() -> Look {
    LOOK.get().expect("the style is applied before the first window")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Sound,
    Settings,
}

impl Page {
    const ALL: [Self; 2] = [Self::Sound, Self::Settings];

    fn title(self) -> &'static str {
        match self {
            Self::Sound => "Sound",
            Self::Settings => "Settings",
        }
    }
}

/// Something that the person should know.
struct Notice {
    text: String,
    bad: bool,
}

pub struct App {
    gtk: gtk::Application,
    provider: gtk::CssProvider,
    settings: RefCell<Settings>,
    theme: RefCell<Theme>,
    notice: RefCell<Option<Notice>>,
    view: RefCell<Option<window::View>>,
    page: Cell<Page>,
    server: RefCell<Option<Server>>,
    /// What the server said last, or nothing without a connection.
    snapshot: RefCell<Option<Snapshot>>,
    /// Only there while the player is switched on.
    media: RefCell<Option<Media>>,
    players: RefCell<Vec<Player>>,
    covers: Covers,
    /// The size of the monitor where the window was last.
    monitor: Cell<Option<(i32, i32)>>,
    names: Names,
    /// Keeps the program alive without a window.
    hold: RefCell<Option<gio::ApplicationHoldGuard>>,
    monitors: RefCell<Vec<gio::FileMonitor>>,
    apps_monitor: gio::AppInfoMonitor,
    reload_pending: Cell<bool>,
    /// The window should open as soon as there is something to show in it.
    is_opening: Cell<bool>,
    /// Whether the program starts with the desktop, once that is known.
    autostart: Cell<Option<Autostart>>,
}

/// With `background`, the window gets ready and waits for the shortcut.
pub fn run(background: bool) -> ExitCode {
    let application = gtk::Application::builder().application_id(ID).build();
    let app: Rc<RefCell<Option<Rc<App>>>> = Rc::default();
    application.connect_startup(glib::clone!(
        #[strong]
        app,
        move |application| {
            app.replace(Some(App::new(application)));
        }
    ));
    // The first time this is the start. After that, somebody started the program once more.
    let quietly = Cell::new(background);
    application.connect_activate(move |_| {
        if let Some(app) = &*app.borrow() {
            if quietly.take() { app.get_ready() } else { app.toggle_with_sound() }
        }
    });
    if background && application.register(gio::Cancellable::NONE).is_ok() && application.is_remote() {
        // Somebody else was faster and is ready already. Going on would open the window there. This does not return,
        // because GTK complains about applications that are dropped before they ran.
        std::process::exit(0);
    }
    application.run_with_args::<&str>(&[]).into()
}

/// GTK reserves room for letters as they are without hinting, but draws them hinted, which can make them a pixel
/// taller. That pixel is cut off, or stays behind when the text changes. Without hinting both are the same.
fn whole_letters(settings: &gtk::Settings) {
    settings.set_gtk_xft_antialias(1);
    settings.set_gtk_xft_hinting(0);
    settings.set_gtk_xft_hintstyle(Some("hintnone"));
    settings.set_gtk_hint_font_metrics(false);
    // GTK 4.16 and later ignore the settings above unless told otherwise.
    choose(settings, "gtk-font-rendering", "manual");
}

/// Sets a setting that only newer versions of GTK have. Says whether this one has it.
fn choose(settings: &gtk::Settings, name: &str, choice: &str) -> bool {
    let value = settings
        .find_property(name)
        .and_then(|property| glib::EnumClass::with_type(property.value_type())?.to_value_by_nick(choice));
    if let Some(value) = &value {
        settings.set_property_from_value(name, value);
    }
    value.is_some()
}

impl App {
    fn new(application: &gtk::Application) -> Rc<Self> {
        let (settings, problem) = match Settings::load() {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(format!("{error:#}. Using the defaults for now"))),
        };
        let theme = Theme::load(&settings.ui, desktop_is_light());
        let app = Rc::new(Self {
            gtk: application.clone(),
            provider: gtk::CssProvider::new(),
            settings: RefCell::new(settings),
            theme: RefCell::new(theme),
            notice: RefCell::new(problem.map(|text| Notice { text, bad: true })),
            view: RefCell::default(),
            page: Cell::new(Page::Sound),
            server: RefCell::default(),
            snapshot: RefCell::default(),
            media: RefCell::default(),
            players: RefCell::default(),
            covers: Covers::default(),
            monitor: Cell::default(),
            names: Names::default(),
            hold: RefCell::default(),
            monitors: RefCell::default(),
            apps_monitor: gio::AppInfoMonitor::get(),
            reload_pending: Cell::new(false),
            is_opening: Cell::new(false),
            autostart: Cell::default(),
        });
        if let Some(settings) = gtk::Settings::default() {
            // A fixed base, so that desktop themes cannot fight with the style sheet.
            settings.set_gtk_theme_name(Some("Default"));
            whole_letters(&settings);
        }
        if let Some(display) = gdk::Display::default() {
            // Above the user's gtk.css, which Noctalia fills with rules for other programs.
            let priority = gtk::STYLE_PROVIDER_PRIORITY_USER + 1;
            gtk::style_context_add_provider_for_display(&display, &app.provider, priority);
        }
        app.apply_style();
        app.watch_theme();
        app.quit_on_signals();
        app.wait_for_shortcut();
        app.stay_or_leave();
        app.start_with_desktop();
        app.connect_server();
        app.connect_media();
        app
    }

    // Life of the program

    /// Whether the program goes on without a window.
    fn is_resident(&self) -> bool {
        self.hold.borrow().is_some()
    }

    fn stay_or_leave(&self) {
        let ready = self.settings.borrow().ui.ready;
        self.hold.replace(ready.then(|| self.gtk.hold()));
    }

    /// The first press of the shortcut should be as fast as all others.
    fn start_with_desktop(self: &Rc<Self>) {
        autostart::want(self.settings.borrow().ui.ready);
        let app = Rc::clone(self);
        background(autostart::settle, move |result| {
            match result {
                Some(Ok(result)) => app.autostart.set(result),
                Some(Err(error)) => app.tell(format!("{error:#}"), true),
                None => {}
            }
            app.show_settings();
        });
    }

    /// Listens to the command behind the shortcut.
    fn wait_for_shortcut(self: &Rc<Self>) {
        let (sender, receiver) = async_channel::unbounded();
        if listener::listen(move |word| drop(sender.send_blocking(word))).is_err() {
            // The command then starts this program again, which arrives here through D-Bus. That is only slower.
            return;
        }
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            while let Ok(word) = receiver.recv().await {
                match word.as_str() {
                    signal::TOGGLE => app.toggle_with_sound(),
                    signal::QUIT => app.quit(),
                    _ => {}
                }
            }
        });
    }

    fn quit_on_signals(self: &Rc<Self>) {
        let Ok(mut signals) = Signals::new([SIGINT, SIGTERM]) else { return };
        let (sender, receiver) = async_channel::unbounded();
        std::thread::spawn(move || signals.forever().all(|signal| sender.send_blocking(signal).is_ok()));
        let app = Rc::clone(self);
        glib::spawn_future_local(async move {
            while receiver.recv().await.is_ok() {
                app.quit();
            }
        });
    }

    fn quit(&self) {
        listener::hang_up();
        self.gtk.quit();
    }

    /// Like `toggle`, but does not open an empty window right after the start.
    fn toggle_with_sound(self: &Rc<Self>) {
        if self.is_open() || self.snapshot.borrow().is_some() {
            self.toggle();
            return;
        }
        self.is_opening.set(true);
        self.get_ready();
        let app = Rc::clone(self);
        glib::timeout_add_local_once(PATIENCE, move || app.open_if_wanted());
    }

    fn open_if_wanted(self: &Rc<Self>) {
        if self.is_opening.take() {
            self.open();
        }
    }

    // Sound

    fn connect_server(self: &Rc<Self>) {
        let app = Rc::clone(self);
        let server = Server::connect(move |event| match event {
            Event::Changed(snapshot) => app.sound_changed(snapshot),
            Event::Lost => {
                app.snapshot.replace(None);
                if app.notice.borrow().is_none() {
                    app.tell(NO_SERVER, true);
                }
                app.show_all();
            }
            Event::Refused => app.tell("The sound server did not accept that", true),
        });
        self.server.replace(server);
    }

    fn sound_changed(self: &Rc<Self>, snapshot: Snapshot) {
        if self.notice.borrow().as_ref().is_some_and(|notice| notice.text == NO_SERVER) {
            self.hush();
        }
        self.snapshot.replace(Some(snapshot));
        self.learn();
        self.show_all();
    }

    /// Finds out who is behind everything that is new.
    fn learn(self: &Rc<Self>) {
        let mut origins: Vec<Clues> = self.players.borrow().iter().map(player::clues).collect();
        if let Some(snapshot) = &*self.snapshot.borrow() {
            let streams = snapshot.playing.iter().chain(&snapshot.recording);
            origins.extend(streams.map(|stream| stream.clues.origin()));
        }
        Names::learn(self, origins, |app, is_listed| {
            // Others may have started to play in the meantime.
            app.learn();
            app.show_all();
            if is_listed {
                app.show_settings();
            }
        });
    }

    fn show_all(self: &Rc<Self>) {
        if self.is_open() {
            self.show_sound();
            self.show_player();
        }
        if self.snapshot.borrow().as_ref().is_some_and(|snapshot| self.names.know_all(snapshot)) {
            self.open_if_wanted();
        }
    }

    /// Brings the main page in line with what the server said last.
    fn show_sound(self: &Rc<Self>) {
        let view = self.view.borrow();
        let Some(view) = &*view else { return };
        let board = view.board.borrow();
        board.root.set_sensitive(self.snapshot.borrow().is_some());
        if let Some(snapshot) = &*self.snapshot.borrow() {
            board.show(self, snapshot);
        }
    }

    fn with_server(&self, order: impl FnOnce(&Server)) {
        if let Some(server) = &*self.server.borrow() {
            order(server);
        }
    }

    /// Takes an app off the main page for good.
    fn hide(self: &Rc<Self>, name: &str) {
        self.set_hidden(name, true);
        self.tell(format!("{name} stays hidden from now on. The settings bring it back"), false);
    }

    fn set_hidden(self: &Rc<Self>, name: &str, hide: bool) {
        self.change(|settings| {
            settings.sound.hidden.retain(|hidden| hidden != name);
            if hide {
                settings.sound.hidden.push(name.into());
            }
        });
    }

    // Look

    fn set_scale(&self, scale: f32) {
        SCALE.set(scale);
        self.apply_style();
    }

    fn apply_style(&self) {
        let theme = self.theme.borrow();
        LOOK.set(Some(Look::new(&theme)));
        self.provider.load_from_string(&style::sheet(&theme, scale()));
        if let Some(view) = &*self.view.borrow() {
            view.board.borrow().redraw();
            view.deck.redraw();
        }
        if let Some(settings) = gtk::Settings::default() {
            // What the style sheet leaves alone comes from GTK, which has a light and a dark version. New versions have
            // a better name for it.
            let scheme = if theme.palette.is_dark() { "dark" } else { "light" };
            if !choose(&settings, "gtk-interface-color-scheme", scheme) {
                settings.set_gtk_application_prefer_dark_theme(theme.palette.is_dark());
            }
        }
    }

    fn watch_theme(self: &Rc<Self>) {
        self.apps_monitor.connect_changed(glib::clone!(
            #[weak(rename_to = app)]
            self,
            move |_| app.names.forget_installed()
        ));
        let mut monitors = self.monitors.borrow_mut();
        for directory in theme::watched() {
            let file = gio::File::for_path(directory);
            let Ok(monitor) = file.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
            else {
                continue;
            };
            let app = Rc::clone(self);
            monitor.connect_changed(move |_, _, _, _| {
                // Several files change at once, and each of them more than once.
                if !app.reload_pending.replace(true) {
                    let app = Rc::clone(&app);
                    glib::timeout_add_local_once(Duration::from_millis(150), move || {
                        app.reload_pending.set(false);
                        app.reload_theme();
                    });
                }
            });
            monitors.push(monitor);
        }
    }

    fn reload_theme(self: &Rc<Self>) {
        let theme = Theme::load(&self.settings.borrow().ui, desktop_is_light());
        if *self.theme.borrow() == theme {
            return;
        }
        let resized = self.theme.replace(theme).scale != self.theme.borrow().scale;
        self.apply_style();
        if resized {
            self.rebuild();
        } else {
            self.show_settings();
        }
    }

    // Settings

    /// Changes a setting and saves it at once. There is no "Apply" button.
    fn change(self: &Rc<Self>, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.borrow().clone();
        change(&mut self.settings.borrow_mut());
        let after = self.settings.borrow().clone();
        if before == after {
            return;
        }
        if let Err(error) = after.save() {
            self.tell(format!("{error:#}"), true);
        }
        if before.sound.layout != after.sound.layout {
            self.replace_board();
        } else if before.sound != after.sound {
            self.show_sound();
        }
        if before.player != after.player || before.sound != after.sound {
            self.connect_media();
            self.show_player();
        }
        if before.ui.ready != after.ui.ready {
            self.stay_or_leave();
            self.start_with_desktop();
        }
        if before.ui.animation != after.ui.animation {
            self.change_movement(before.ui.animation, after.ui.animation);
        }
        if before.ui != after.ui {
            *self.theme.borrow_mut() = Theme::load(&after.ui, desktop_is_light());
            self.apply_style();
        }
        if before.ui.window != after.ui.window || before.ui.scale != after.ui.scale {
            self.rebuild();
        } else if before.ui.size != after.ui.size {
            self.resize();
        }
    }

    /// Says something in the line at the bottom. It stays until something new happens or somebody hides it.
    fn tell(&self, text: impl Into<String>, bad: bool) {
        self.notice.replace(Some(Notice { text: text.into(), bad }));
        self.update_status();
    }

    /// Takes the last message away.
    fn hush(&self) {
        self.notice.replace(None);
        self.update_status();
    }
}

/// Only GNOME-like desktops have a meaningful light setting. Elsewhere it is just the default.
fn desktop_is_light() -> bool {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_lowercase();
    let known = ["gnome", "unity", "ubuntu", "pantheon", "budgie"].iter().any(|name| desktop.contains(name));
    let schema = "org.gnome.desktop.interface";
    known
        && gio::SettingsSchemaSource::default()
            .and_then(|source| source.lookup(schema, true))
            .is_some_and(|found| found.has_key("color-scheme"))
        && gio::Settings::new(schema).string("color-scheme") != "prefer-dark"
}
