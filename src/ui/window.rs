//! The window in both of its forms: floating above everything, or an ordinary one. It also comes and goes here.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use gtk::{Align, cairo, gdk, glib, prelude::*};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use super::{
    App, Page,
    board::Board,
    player::{self, Deck},
    settings,
    style::BODY,
    widgets::{column, icon_button, label, line, paragraph, px, pxf, scrolled, set_narrow},
};
use crate::{
    NAME,
    config::{Animation, Center, Place, Size, WindowMode},
    theme::Theme,
    util,
};

/// The least size at 100%, so that a small monitor gives it a larger part.
const SIZE: (f32, f32) = (880.0, 560.0);
/// On very wide monitors the window stops at this many times its height.
const WIDEST: f32 = 16.0 / 9.0;
/// Free space around the panel on a monitor that is too small for it.
const EDGE: i32 = 16;
/// Between the panels and the edge of the monitor, if there are two of them.
const BORDER: f32 = 32.0;
/// Between the two panels.
const GAP: f32 = 18.0;
/// The sound needs at least this width at 100% beside a player, first as a panel and then in an ordinary window.
const BESIDE: (f32, f32) = (760.0, 700.0);
/// Below this width at 100%, everything stands in one column.
const NARROW: f32 = 640.0;
/// From this width at 100% on, the settings stand in two columns.
const WIDE: f32 = 900.0;
/// The window can be made this small at 100%, so that it fits into half or a third of a monitor.
const LEAST: (f32, f32) = (380.0, 320.0);
/// How long the movements of the style sheet take, for coming and for going. Going is faster, as it is in the way.
pub const COMES: u64 = 140;
pub const GOES: u64 = 100;
/// How long the window has to be closed before the program tidies up. Somebody may only have a second look.
const REST: Duration = Duration::from_secs(2);

pub struct View {
    window: gtk::ApplicationWindow,
    /// What this window is. The setting may already say something else.
    is_overlay: bool,
    panel: gtk::ScrolledWindow,
    stack: gtk::Stack,
    home: gtk::Box,
    settings: gtk::Box,
    pub board: RefCell<Board>,
    pub deck: Deck,
    /// Holds both panels in an ordinary window.
    pair: gtk::Box,
    title: gtk::Label,
    back: gtk::Button,
    gear: gtk::Button,
    status: gtk::Box,
    status_text: gtk::Label,
    is_open: Cell<bool>,
    /// Grows with every opening and closing, so that the end of an old movement does not end a new one.
    turn: Cell<u32>,
}

/// Interface size for a monitor. Large ones get slightly larger text, because they are usually farther away. Most of
/// their room goes into the window and not into the text.
fn automatic_scale(monitor_height: i32) -> f32 {
    (monitor_height as f32 / 1080.0).powf(0.35).clamp(0.9, 1.6)
}

/// The closest scale at which text has whole pixels. In between, letters, lines and spaces would all be rounded
/// differently and no longer fit together.
fn whole_text(scale: f32) -> f32 {
    (scale * BODY).round() / BODY
}

fn wanted_scale(percent: u32, theme: &Theme, monitor_height: i32) -> f32 {
    let base = if percent == 0 { automatic_scale(monitor_height) } else { percent as f32 / 100.0 };
    whole_text((base * theme.scale).clamp(0.6, 3.0))
}

impl App {
    /// The shortcut was pressed.
    pub(super) fn toggle(self: &Rc<Self>) {
        // An ordinary window can be open somewhere behind others. Then it is wanted and not in the way.
        let is_in_front = self
            .view
            .borrow()
            .as_ref()
            .is_some_and(|view| view.is_open.get() && (view.is_overlay || view.window.is_active()));
        if is_in_front { self.close() } else { self.open() }
    }

    pub(super) fn is_open(&self) -> bool {
        self.view.borrow().as_ref().is_some_and(|view| view.is_open.get())
    }

    pub(super) fn open(self: &Rc<Self>) {
        self.get_ready();
        let was_open = self.view.borrow().as_ref().is_some_and(|view| view.is_open.replace(true));
        if !was_open && let Some(media) = &*self.media.borrow() {
            media.refresh();
        }
        self.want_covers();
        self.show_sound();
        self.show_player();
        let view = self.view.borrow();
        let Some(view) = &*view else { return };
        if was_open {
            view.window.present();
            return;
        }
        view.turn.set(view.turn.get() + 1);
        if view.is_overlay {
            view.window.set_keyboard_mode(KeyboardMode::Exclusive);
            // Always, because the surface can be the one that has just left, and it remembers.
            view.accept_clicks(true);
        }
        if view.window.is_visible() {
            // It was just leaving, and turns around.
            view.window.add_css_class("open");
            return;
        }
        view.board.borrow().focus();
        view.window.present();
        // The movement starts with the first picture, and not before there is one.
        let app = Rc::clone(self);
        let turn = view.turn.get();
        view.window.add_tick_callback(move |window, _| {
            if window.width() == 0 {
                return glib::ControlFlow::Continue;
            }
            if app.view.borrow().as_ref().is_some_and(|view| view.turn.get() == turn) {
                window.add_css_class("open");
            }
            glib::ControlFlow::Break
        });
    }

    pub(super) fn close(self: &Rc<Self>) {
        let (turn, wait) = {
            let view = self.view.borrow();
            let Some(view) = view.as_ref().filter(|view| view.is_open.replace(false)) else { return };
            view.turn.set(view.turn.get() + 1);
            view.window.remove_css_class("open");
            if view.is_overlay {
                // The window below can be used right away, while this one is still fading.
                view.window.set_keyboard_mode(KeyboardMode::None);
                view.accept_clicks(false);
            }
            (view.turn.get(), if view.is_overlay && self.moves() { GOES } else { 0 })
        };
        let app = Rc::clone(self);
        glib::timeout_add_local_once(Duration::from_millis(wait), move || app.closed(turn));
    }

    fn closed(self: &Rc<Self>, turn: u32) {
        if self.view.borrow().as_ref().is_none_or(|view| view.turn.get() != turn) {
            return;
        }
        if self.is_resident() {
            if let Some(view) = &*self.view.borrow() {
                view.window.set_visible(false);
                view.deck.forget_order();
            }
            self.go(Page::Sound);
            self.hush();
            let app = Rc::clone(self);
            glib::timeout_add_local_once(REST, move || app.rest(turn));
        } else if let Some(view) = self.view.take() {
            // Without a window the program ends.
            view.window.destroy();
        }
    }

    /// Gives back the memory that only an open window needs: pictures of the window in the graphics driver, and what
    /// the program itself has freed. The window is ready again right after that.
    fn rest(self: &Rc<Self>, turn: u32) {
        let view = self.view.borrow();
        let Some(view) = view.as_ref().filter(|view| view.turn.get() == turn) else { return };
        WidgetExt::unrealize(&view.window);
        WidgetExt::realize(&view.window);
        util::give_back_memory();
    }

    /// Whether opening and closing are animated.
    pub(super) fn moves(&self) -> bool {
        self.theme.borrow().animations && self.settings.borrow().ui.animation != Animation::Off
    }

    /// The monitor where the window was last. A new one starts out with that size, and learns the real one when it
    /// opens.
    fn likely_monitor(&self) -> (i32, i32) {
        self.monitor.get().unwrap_or_else(|| monitor_size(None))
    }

    /// Makes the window without showing it.
    pub(super) fn get_ready(self: &Rc<Self>) {
        if self.view.borrow().is_none() {
            self.build();
        }
    }

    /// Creates the window again, for everything that cannot change while it exists.
    pub(super) fn rebuild(self: &Rc<Self>) {
        let app = Rc::clone(self);
        // Later, because the widget that asked for this is still handling its click.
        glib::idle_add_local_once(move || {
            let Some(view) = app.view.take() else { return };
            // The program ends with its last window, and there is none for a moment.
            let hold = gtk::gio::prelude::ApplicationExtManual::hold(&app.gtk);
            let (was_open, position) = (view.is_open.get(), view.position().value());
            view.window.destroy();
            app.get_ready();
            if was_open {
                app.open();
                if let Some(view) = &*app.view.borrow() {
                    // It was there all the time, as far as the person is concerned.
                    view.window.add_css_class("open");
                }
                let shown = Rc::clone(&app);
                glib::timeout_add_local_once(Duration::from_millis(100), move || {
                    if let Some(view) = &*shown.view.borrow() {
                        view.position().set_value(position);
                    }
                });
            }
            drop(hold);
        });
    }

    fn build(self: &Rc<Self>) {
        let ui = self.settings.borrow().ui.clone();
        let is_overlay = ui.window == WindowMode::Overlay && gtk4_layer_shell::is_supported();
        let monitor = self.likely_monitor();
        self.set_scale(wanted_scale(ui.scale, &self.theme.borrow(), monitor.1));
        let size = window_size(ui.size, monitor);

        let window = gtk::ApplicationWindow::builder()
            .application(&self.gtk)
            .title(NAME)
            .css_classes(["tool", if is_overlay { "overlay" } else { "plain" }, movement(ui.animation)])
            .build();
        let stack = gtk::Stack::builder().hexpand(true).vexpand(true).vhomogeneous(false).build();
        if self.theme.borrow().animations {
            stack.set_transition_type(gtk::StackTransitionType::Crossfade);
            stack.set_transition_duration(120);
        }
        let [home, settings] = Page::ALL.map(|page| {
            let content = column(24.0);
            content.add_css_class("page");
            if page == Page::Settings {
                content.add_css_class("settings");
            }
            stack.add_named(&scrolled(&content), Some(page.title()));
            content
        });
        let board = Board::new(self);
        home.append(&board.root);

        let deck = Deck::new(self);

        let (bar, title, back, gear) = self.bar(is_overlay);
        let (status, status_text) = self.status();
        let frame = column(0.0);
        frame.append(&bar);
        frame.append(&stack);
        frame.append(&status);
        // GTK takes the smallest window size from the widgets as they are now, and would never let the window
        // become small enough for them to adapt. A scroller in between hides that size. It never scrolls.
        let panel = gtk::ScrolledWindow::builder()
            .css_classes(["panel"])
            .overflow(gtk::Overflow::Hidden)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::External)
            .child(&frame)
            .build();

        let overlay = gtk::Overlay::new();
        let pair = line(0.0);
        if is_overlay {
            window.init_layer_shell();
            window.set_namespace(Some(NAME));
            window.set_layer(Layer::Overlay);
            window.set_exclusive_zone(-1);
            for edge in [Edge::Left, Edge::Right, Edge::Top, Edge::Bottom] {
                window.set_anchor(edge, true);
            }
            let scrim = gtk::Box::builder().css_classes(["scrim"]).hexpand(true).vexpand(true).build();
            let click = gtk::GestureClick::new();
            click.connect_released(glib::clone!(
                #[strong(rename_to = app)]
                self,
                move |_, _, _, _| app.close()
            ));
            scrim.add_controller(click);
            overlay.set_child(Some(&scrim));
            panel.set_size_request(size.0, size.1);
            panel.set_halign(Align::Center);
            panel.set_valign(Align::Center);
            overlay.add_overlay(&panel);
            deck.root.set_halign(Align::Center);
            deck.root.set_valign(Align::Center);
            overlay.add_overlay(&deck.root);
        } else {
            panel.set_hexpand(true);
            pair.append(&panel);
            pair.append(&deck.root);
            // Once more, or the window could not become too narrow for the player.
            let hull = gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::External)
                .vscrollbar_policy(gtk::PolicyType::External)
                .child(&pair)
                .build();
            hull.set_size_request(px(LEAST.0), px(LEAST.1));
            window.set_default_size(size.0, size.1);
            // Keeps rounded corners and resize borders without a bar at the top.
            window.set_titlebar(Some(&gtk::Box::builder().visible(false).build()));
            overlay.set_child(Some(&hull));
        }
        window.set_child(Some(&overlay));

        window.connect_close_request(glib::clone!(
            #[strong(rename_to = app)]
            self,
            move |_| {
                app.close();
                glib::Propagation::Stop
            }
        ));
        window.add_controller(self.shortcuts());
        window.connect_scale_factor_notify(glib::clone!(
            #[strong(rename_to = app)]
            self,
            move |_| app.want_covers()
        ));
        window.connect_realize(glib::clone!(
            #[strong(rename_to = app)]
            self,
            move |window| {
                let Some(surface) = window.surface() else { return };
                let app = Rc::clone(&app);
                surface.connect_layout(move |_, _, _| {
                    let app = Rc::clone(&app);
                    // Sizes must not change in the middle of a layout.
                    glib::idle_add_local_once(move || app.fit());
                });
            }
        ));

        self.view.replace(Some(View {
            window: window.clone(),
            is_overlay,
            panel,
            stack,
            home,
            settings,
            board: RefCell::new(board),
            deck,
            pair,
            title,
            back,
            gear,
            status,
            status_text,
            is_open: Cell::default(),
            turn: Cell::default(),
        }));
        self.go(self.page.get());
        self.update_status();
        // Starts the graphics driver, which would otherwise take its time when the window opens.
        WidgetExt::realize(&window);
    }

    /// Adapts to the real size of the window, which for the overlay is the whole monitor.
    fn fit(self: &Rc<Self>) {
        let view = self.view.borrow();
        let Some(view) = view.as_ref().filter(|view| view.is_open.get()) else { return };
        // Not the size of the surface, because that includes the invisible border around the window.
        let (width, height) = (view.window.width(), view.window.height());
        if width == 0 || height == 0 {
            return;
        }
        let monitor = if view.is_overlay { (width, height) } else { monitor_size(Some(&view.window)) };
        self.monitor.set(Some(monitor));
        let wanted = wanted_scale(self.settings.borrow().ui.scale, &self.theme.borrow(), monitor.1);
        if (wanted - super::scale()).abs() > 0.02 {
            // Another monitor than expected. Spacing and icons are fixed when widgets are made.
            self.set_scale(wanted);
            self.rebuild();
            return;
        }
        let inner = self.place(view, (width, height));
        let narrow = (inner as f32) < NARROW * wanted;
        if super::NARROW.replace(narrow) != narrow {
            set_narrow(view.stack.upcast_ref(), narrow);
        }
        view.board.borrow().set_narrow(narrow);
        let wide = inner as f32 >= WIDE * wanted;
        if super::WIDE.replace(wide) != wide {
            self.show_settings();
        }
    }

    /// Puts the sound and the player where they belong. Says how wide the sound is.
    fn place(&self, view: &View, (width, height): (i32, i32)) -> i32 {
        let settings = self.settings.borrow();
        let is_left = settings.player.place == Place::Left;
        let is_wanted = settings.player.place != Place::Off && !view.deck.is_empty();
        let (deck, player) = (&view.deck.root, px(player::WIDTH));
        if !view.is_overlay {
            let is_beside = is_wanted && width - player >= px(BESIDE.1);
            deck.set_visible(is_beside);
            deck.set_size_request(player, -1);
            if is_left {
                view.pair.reorder_child_after(deck, gtk::Widget::NONE);
                deck.add_css_class("left");
            } else {
                view.pair.reorder_child_after(deck, Some(&view.panel));
                deck.remove_css_class("left");
            }
            return if is_beside { width - player } else { width };
        }
        let wanted = window_size(settings.ui.size, (width, height));
        let gap = px(GAP);
        // More free space than the least, because nothing is worse than two panels that touch the edge.
        let room = width - 2 * px(BORDER);
        let is_centered = settings.player.center == Center::Sound;
        let beside =
            is_wanted.then(|| beside(room, wanted.0, player + gap, px(BESIDE.0), is_centered)).flatten();
        let (inner, is_centered) = beside.unwrap_or((wanted.0, true));
        view.panel.set_size_request(inner, wanted.1);
        deck.set_size_request(player, wanted.1);
        deck.set_visible(beside.is_some());
        // Both stand in the middle, and free space on one side pushes them to the other.
        let aside = if is_centered { 0 } else { player + gap };
        let away = if is_centered { inner + 2 * gap + player } else { inner + gap };
        for (panel, start, end) in
            [(view.panel.upcast_ref::<gtk::Widget>(), aside, 0), (deck.upcast_ref(), 0, away)]
        {
            let (start, end) = if is_left { (start, end) } else { (end, start) };
            panel.set_margin_start(start);
            panel.set_margin_end(end);
        }
        inner
    }

    /// Makes room for the player or takes it back.
    pub(super) fn arrange(self: &Rc<Self>) {
        {
            let view = self.view.borrow();
            let Some(view) = &*view else { return };
            if view.window.width() == 0 {
                // The first time it opens. This is what it will most likely get.
                let size = if view.is_overlay { self.likely_monitor() } else { view.window.default_size() };
                self.place(view, size);
                return;
            }
        }
        self.fit();
    }

    /// Takes the size that the settings say.
    pub(super) fn resize(self: &Rc<Self>) {
        if let Some(view) = self.view.borrow().as_ref().filter(|view| !view.is_overlay) {
            let size = window_size(self.settings.borrow().ui.size, monitor_size(Some(&view.window)));
            view.window.set_default_size(size.0, size.1);
        }
        self.fit();
    }

    fn bar(self: &Rc<Self>, is_overlay: bool) -> (gtk::Box, gtk::Label, gtk::Button, gtk::Button) {
        let bar = line(6.0);
        bar.add_css_class("bar");
        let app = Rc::clone(self);
        let back = icon_button("back", "Back (Esc)", move || app.go(Page::Sound));
        bar.append(&back);
        let title = label("", &["brand"]);
        title.set_hexpand(true);
        if is_overlay {
            bar.append(&title);
        } else {
            // An ordinary window is moved by its empty parts, because it has no title bar.
            bar.append(&gtk::WindowHandle::builder().child(&title).hexpand(true).build());
        }
        let app = Rc::clone(self);
        let gear = icon_button("settings", "Settings (Ctrl+,)", move || app.go(Page::Settings));
        bar.append(&gear);
        if !is_overlay {
            let app = Rc::clone(self);
            let close = icon_button("close", "Close (Ctrl+W)", move || app.close());
            close.set_focusable(false);
            bar.append(&close);
        }
        (bar, title, back, gear)
    }

    /// The line at the bottom that says what went wrong. It is only there when there is something to say.
    fn status(self: &Rc<Self>) -> (gtk::Box, gtk::Label) {
        let row = line(12.0);
        row.add_css_class("status");
        let text = paragraph("", &[]);
        text.set_hexpand(true);
        row.append(&text);
        let app = Rc::clone(self);
        row.append(&icon_button("close", "Hide this message", move || app.hush()));
        (row, text)
    }

    pub(super) fn update_status(&self) {
        let view = self.view.borrow();
        let Some(view) = &*view else { return };
        let notice = self.notice.borrow();
        view.status.set_visible(notice.is_some());
        let Some(notice) = &*notice else { return };
        view.status_text.set_label(&notice.text);
        if notice.bad {
            view.status_text.add_css_class("bad");
        } else {
            view.status_text.remove_css_class("bad");
        }
    }

    fn shortcuts(self: &Rc<Self>) -> gtk::EventControllerKey {
        let keys = gtk::EventControllerKey::new();
        let app = Rc::clone(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let control = modifiers.contains(gdk::ModifierType::CONTROL_MASK);
            match key {
                gdk::Key::Escape if app.page.get() == Page::Settings => app.go(Page::Sound),
                gdk::Key::Escape => app.close(),
                gdk::Key::w if control => app.close(),
                gdk::Key::q if control => app.quit(),
                gdk::Key::comma if control => app.go(Page::Settings),
                gdk::Key::space if !control => app.toggle_player(),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        keys
    }

    pub(super) fn go(self: &Rc<Self>, page: Page) {
        self.page.set(page);
        self.show_settings();
        let view = self.view.borrow();
        let Some(view) = &*view else { return };
        view.title.set_label(page.title());
        view.back.set_visible(page == Page::Settings);
        view.gear.set_visible(page == Page::Sound);
        view.stack.set_visible_child_name(page.title());
        match page {
            Page::Sound => view.board.borrow().focus(),
            Page::Settings => {
                view.back.grab_focus();
            }
        }
    }

    /// Brings the settings in line with the data, if they are visible.
    pub(super) fn show_settings(self: &Rc<Self>) {
        if self.page.get() == Page::Settings
            && let Some(view) = &*self.view.borrow()
        {
            settings::fill(self, &view.settings);
        }
    }

    /// Makes the main page again, for another layout.
    pub(super) fn replace_board(self: &Rc<Self>) {
        if let Some(view) = &*self.view.borrow() {
            let board = Board::new(self);
            board.set_narrow(super::narrow());
            view.home.remove(&view.board.borrow().root);
            view.home.append(&board.root);
            view.board.replace(board);
        }
        self.show_sound();
    }

    /// Changes how the window comes and goes.
    pub(super) fn change_movement(&self, before: Animation, after: Animation) {
        if let Some(view) = &*self.view.borrow() {
            view.window.remove_css_class(movement(before));
            view.window.add_css_class(movement(after));
        }
    }
}

impl View {
    /// Pixels of the monitor for one of the interface.
    pub fn scale_factor(&self) -> i32 {
        self.window.scale_factor()
    }

    /// How far the visible page is scrolled.
    fn position(&self) -> gtk::Adjustment {
        let page = self.stack.visible_child().and_downcast::<gtk::ScrolledWindow>();
        page.map(|page| page.vadjustment()).unwrap_or_default()
    }

    /// While the window leaves, clicks go to what is below it.
    fn accept_clicks(&self, accept: bool) {
        if let Some(surface) = self.window.surface() {
            let nowhere = cairo::Region::create();
            surface.set_input_region(if accept { None } else { Some(&nowhere) });
        }
    }
}

/// The class of the style sheet.
fn movement(animation: Animation) -> &'static str {
    match animation {
        Animation::Scale => "scales",
        Animation::Fade => "fades",
        Animation::Slide => "slides",
        Animation::Off => "stands",
    }
}

/// A part of the monitor, but never too small to work with and never over the edge.
fn window_size(size: Size, (width, height): (i32, i32)) -> (i32, i32) {
    let share = match size {
        Size::Small => 0.55,
        Size::Medium => 0.67,
        Size::Large => 0.8,
    };
    let fit = |wanted: f32, room: i32| (wanted.round() as i32).min(room - 2 * EDGE).max(1);
    let tall = (height as f32 * share).max(pxf(SIZE.1));
    let wide = (width as f32 * share).min(tall * WIDEST).max(pxf(SIZE.0));
    (fit(wide, width), fit(tall, height))
}

/// How wide the sound can be beside a player, and whether it still stands in the middle. Without enough room for that,
/// both of them share the middle, and without room for both there is nothing.
fn beside(room: i32, wanted: i32, player: i32, least: i32, is_centered: bool) -> Option<(i32, bool)> {
    let least = least.min(wanted);
    let centered = wanted.min(room - 2 * player);
    if is_centered && centered >= least {
        return Some((centered, true));
    }
    let shared = wanted.min(room - player);
    (shared >= least).then_some((shared, false))
}

/// The size of the monitor that the window is on, or of the first one while nobody knows.
fn monitor_size(window: Option<&gtk::ApplicationWindow>) -> (i32, i32) {
    let display = gdk::Display::default();
    let here = window
        .and_then(gtk::ApplicationWindow::surface)
        .and_then(|surface| display.as_ref()?.monitor_at_surface(&surface));
    here.or_else(|| display.as_ref()?.monitors().item(0).and_downcast())
        .map_or((1920, 1080), |monitor: gdk::Monitor| {
            (monitor.geometry().width(), monitor.geometry().height())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_gets_room_where_there_is_some() {
        // 2560, 1920, 1366 and 1024 pixels wide.
        assert_eq!(beside(2528, 1715, 398, 760, true), Some((1715, true)));
        assert_eq!(beside(1888, 1286, 398, 760, true), Some((1092, true)));
        assert_eq!(beside(1888, 1286, 398, 760, false), Some((1286, false)));
        assert_eq!(beside(1334, 915, 398, 760, true), Some((915, false)));
        assert_eq!(beside(992, 880, 398, 760, false), None);
    }

    #[test]
    fn larger_monitors_get_moderately_larger_text() {
        assert_eq!(automatic_scale(1080), 1.0);
        assert_eq!(whole_text(automatic_scale(1440)) * BODY, 15.0);
        assert!(automatic_scale(2160) < 1.3);
    }

    #[test]
    fn text_has_whole_pixels_at_every_size() {
        for height in [768, 1080, 1200, 1440, 1600, 2160] {
            let text = whole_text(automatic_scale(height)) * BODY;
            assert!((text - text.round()).abs() < 0.001, "{text} at {height}");
        }
    }

    #[test]
    fn window_stays_on_the_monitor() {
        assert_eq!(window_size(Size::Medium, (2560, 1440)), (1715, 965));
        assert_eq!(window_size(Size::Medium, (5120, 1440)), (1715, 965));
        assert_eq!(window_size(Size::Large, (800, 500)), (768, 468));
        assert_eq!(window_size(Size::Small, (1080, 1920)), (880, 1056));
    }
}
