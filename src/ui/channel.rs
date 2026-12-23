//! Everything to set one device or one app: slider, mute button, percentage and the device it uses.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

use gtk::{Align, gdk, gio, glib, prelude::*};

use super::{
    App,
    fader::Fader,
    mute::Mute,
    picker::Picker,
    widgets::{clear, column, icon_button, icon_sized, label, line, px},
};
use crate::{
    config::Layout,
    groups::{Group, together},
    sound::{Device, Kind, Knob, Snapshot, Stream},
};

/// How long the slider does not listen to the server after the person moved it. Its answers come a little late and
/// would pull the slider back.
const HANDS_OFF: Duration = Duration::from_millis(400);

/// What the channel sets.
#[derive(Default)]
struct Target {
    knobs: Vec<Knob>,
    /// The sounds to move when another device is chosen. Empty if the channel is a device itself.
    streams: Vec<Stream>,
    devices: Vec<Device>,
}

struct Parts {
    kind: Kind,
    target: RefCell<Target>,
    fader: Fader,
    mute: Mute,
    percent: gtk::Label,
    touched: Cell<Option<Instant>>,
}

pub struct Channel {
    pub root: gtk::Box,
    /// The name of the app, or empty for a device.
    pub name: String,
    pub head: gtk::Box,
    pub foot: gtk::Box,
    logo: gtk::Box,
    has_logo: Cell<bool>,
    picker: Picker,
    parts: Rc<Parts>,
}

impl Channel {
    pub fn device(app: &Rc<App>, kind: Kind, layout: Layout) -> Self {
        Self::new(app, kind, "", layout)
    }

    pub fn app(app: &Rc<App>, kind: Kind, name: &str, layout: Layout) -> Self {
        Self::new(app, kind, name, layout)
    }

    /// Nothing but the volume of an app that is already named elsewhere.
    pub fn volume(app: &Rc<App>, name: &str) -> Self {
        let channel = Self::new(app, Kind::Playing, name, Layout::Columns);
        channel.root.remove(&channel.head);
        channel
    }

    fn new(app: &Rc<App>, kind: Kind, name: &str, layout: Layout) -> Self {
        let is_main = name.is_empty();
        let is_upright = layout == Layout::Mixer;
        let called = match kind {
            _ if !is_main => name,
            Kind::Input => "Microphone",
            _ => "Output",
        };
        let parts = Rc::new_cyclic(|parts: &std::rc::Weak<Parts>| {
            let pressed = glib::clone!(
                #[strong]
                app,
                #[strong]
                parts,
                move || {
                    if let Some(parts) = parts.upgrade() {
                        parts.toggle_mute(&app);
                        if !parts.mute.button.has_focus() {
                            // The keys go on with what was clicked last.
                            parts.fader.grab_focus();
                        }
                    }
                }
            );
            let percent = gtk::Label::builder().css_classes(["percent"]).width_chars(5).build();
            percent.set_xalign(if is_upright { 0.5 } else { 1.0 });
            Parts {
                kind,
                target: RefCell::default(),
                fader: Fader::new(&format!("{called} volume"), is_main, is_upright),
                mute: Mute::new(called, kind.listens(), is_main, pressed),
                percent,
                touched: Cell::default(),
            }
        });
        parts.fader.connect_changed(glib::clone!(
            #[strong]
            app,
            #[weak]
            parts,
            move |volume| parts.set_volume(&app, volume)
        ));
        let classes: &[&str] = if is_main { &["device"] } else { &["device", "quiet"] };
        let chosen = glib::clone!(
            #[strong]
            app,
            #[weak]
            parts,
            move |index| parts.choose_device(&app, index)
        );
        let picker =
            Picker::new(&format!("Device for {called}"), classes, if is_upright { 12 } else { 24 }, chosen);

        let logo =
            gtk::Box::builder().css_classes(["logo"]).halign(Align::Center).valign(Align::Center).build();
        if is_main {
            logo.append(&icon_sized(if kind.listens() { "microphone" } else { "speaker" }, 26.0));
        }
        let root = gtk::Box::builder().css_classes(["channel"]).build();
        let (head, foot) = if is_upright { (column(8.0), column(0.0)) } else { (line(12.0), line(16.0)) };
        let channel =
            Self { root, name: name.into(), head, foot, logo, has_logo: Cell::default(), picker, parts };
        if is_upright {
            channel.stand()
        } else {
            channel.lie(app)
        }
        channel.root.add_controller(channel.keys(app));
        channel
    }

    /// Slider on its side, for the columns.
    fn lie(&self, app: &Rc<App>) {
        self.root.set_orientation(gtk::Orientation::Vertical);
        self.root.set_spacing(px(if self.name.is_empty() { 14.0 } else { 6.0 }));
        if self.name.is_empty() {
            self.picker.list.set_hexpand(true);
            self.head.append(&self.picker.list);
        } else {
            self.head.append(&self.logo);
            self.head.append(&self.title());
            let hide = icon_button("hide", &format!("Never show {}", self.name), {
                let (app, name) = (Rc::clone(app), self.name.clone());
                move || app.hide(&name)
            });
            hide.add_css_class("small");
            hide.add_css_class("shy");
            self.head.append(&hide);
            self.picker.list.set_halign(Align::End);
            self.head.append(&self.picker.list);
        }
        self.foot.append(&self.parts.mute.button);
        self.foot.append(&self.parts.fader);
        self.foot.append(&self.parts.percent);
        self.root.append(&self.head);
        self.root.append(&self.foot);
    }

    /// Slider upright, for the mixer.
    fn stand(&self) {
        self.root.set_orientation(gtk::Orientation::Vertical);
        self.root.set_spacing(px(10.0));
        self.root.add_css_class("strip");
        // The head is as high as all others, and what is in it stands in its middle.
        self.logo.set_vexpand(true);
        self.head.set_vexpand(false);
        self.head.append(&self.logo);
        if !self.name.is_empty() {
            let title = self.title();
            title.set_xalign(0.5);
            title.set_max_width_chars(10);
            self.head.append(&title);
        }
        self.picker.list.set_vexpand(true);
        self.picker.list.set_valign(Align::Center);
        self.foot.set_vexpand(false);
        self.foot.append(&self.picker.list);
        self.root.append(&self.head);
        self.root.append(&self.parts.percent);
        self.root.append(&self.parts.fader);
        self.root.append(&self.parts.mute.button);
        self.root.append(&self.foot);
    }

    fn title(&self) -> gtk::Label {
        let title = label(&self.name, &["name"]);
        title.set_hexpand(true);
        title.set_tooltip_text(Some(&self.name));
        title
    }

    fn keys(&self, app: &Rc<App>) -> gtk::EventControllerKey {
        let keys = gtk::EventControllerKey::new();
        let app = Rc::clone(app);
        let parts = Rc::downgrade(&self.parts);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let is_plain =
                !modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK);
            match parts.upgrade() {
                Some(parts) if is_plain && matches!(key, gdk::Key::m | gdk::Key::M) => {
                    parts.toggle_mute(&app);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
        keys
    }

    pub fn focus(&self) {
        self.parts.fader.grab_focus();
    }

    /// The slider draws itself and does not notice when the theme changes.
    pub fn redraw(&self) {
        self.parts.fader.queue_draw();
    }

    pub fn show_device(&self, app: &App, snapshot: &Snapshot) {
        let devices = snapshot.devices(self.parts.kind);
        let chosen = snapshot.default_device(self.parts.kind);
        self.root.set_sensitive(chosen.is_some());
        let index = chosen.and_then(|chosen| devices.iter().position(|device| device.name == chosen.name));
        self.picker.show(devices.iter().map(|device| device.title.clone()).collect(), index, None);
        let knobs = chosen.map(|chosen| chosen.knob.clone()).into_iter().collect();
        self.parts.aim(app, Target { knobs, streams: Vec::new(), devices: devices.to_vec() });
    }

    pub fn show_app(&self, app: &App, group: &Group, snapshot: &Snapshot) {
        let devices = snapshot.devices(self.parts.kind);
        let used = group.streams.first().map(|stream| stream.device);
        let index = devices.iter().position(|device| Some(device.knob.id) == used);
        // One device is no choice.
        self.picker.list.set_visible(devices.len() > 1);
        let usual = snapshot.default_device(self.parts.kind).map(|device| &device.name);
        let usual = devices.iter().position(|device| Some(&device.name) == usual);
        self.picker.show(devices.iter().map(|device| device.title.clone()).collect(), index, usual);
        if !self.has_logo.get() {
            let logo = app.names.logo(&self.name);
            self.has_logo.set(logo.is_some());
            fill_logo(&self.logo, &self.name, logo.as_ref());
        }
        let knobs = group.streams.iter().map(|stream| stream.knob.clone()).collect();
        self.parts.aim(app, Target { knobs, streams: group.streams.clone(), devices: devices.to_vec() });
    }
}

/// Puts the logo of an app into a box, or its first letter if it has none.
pub fn fill_logo(space: &gtk::Box, name: &str, logo: Option<&gio::Icon>) {
    clear(space);
    match logo {
        Some(logo) => {
            let picture = gtk::Image::from_gicon(logo);
            picture.set_pixel_size(px(26.0));
            space.append(&picture);
        }
        None => {
            let letter = name.chars().next().unwrap_or('?').to_uppercase().to_string();
            let letter =
                gtk::Label::builder().label(letter).css_classes(["letter"]).valign(Align::Center).build();
            space.append(&letter);
        }
    }
}

impl Parts {
    /// Points the channel at something, usually the same thing with other numbers.
    fn aim(&self, app: &App, target: Target) {
        let (volume, is_muted) = together(&target.knobs);
        self.target.replace(target);
        let is_touched = self.touched.get().is_some_and(|touched| touched.elapsed() < HANDS_OFF);
        if !is_touched && !self.fader.is_held() {
            self.show(app, volume, is_muted);
        }
    }

    fn show(&self, app: &App, volume: f64, is_muted: bool) {
        self.fader.show(volume, is_muted, app.settings.borrow().sound.loud);
        self.mute.show(volume, is_muted);
        self.write(volume, is_muted);
    }

    fn write(&self, volume: f64, is_muted: bool) {
        let words = format!("{:.0}%", volume * 100.0);
        if self.percent.text() != words {
            self.percent.set_label(&words);
        }
        for (class, applies) in [("off", is_muted), ("loud", !is_muted && volume > 1.005)] {
            if applies {
                self.percent.add_css_class(class);
            } else {
                self.percent.remove_css_class(class);
            }
        }
    }

    /// Moving the slider never ends the silence. Only the button does that.
    fn set_volume(self: &Rc<Self>, app: &Rc<App>, volume: f64) {
        let is_muted = together(&self.target.borrow().knobs).1;
        app.with_server(|server| {
            for knob in &self.target.borrow().knobs {
                server.set_volume(knob, volume);
            }
        });
        self.show(app, volume, is_muted);
        if self.touched.replace(Some(Instant::now())).is_none() {
            self.listen_again_later(app);
        }
    }

    /// Shows what the server says, once the person is done.
    fn listen_again_later(self: &Rc<Self>, app: &Rc<App>) {
        let (app, parts) = (Rc::clone(app), Rc::downgrade(self));
        glib::timeout_add_local(HANDS_OFF / 2, move || {
            let Some(parts) = parts.upgrade() else { return glib::ControlFlow::Break };
            let is_touched = parts.touched.get().is_some_and(|touched| touched.elapsed() < HANDS_OFF);
            if is_touched || parts.fader.is_held() {
                return glib::ControlFlow::Continue;
            }
            parts.touched.set(None);
            app.show_all();
            glib::ControlFlow::Break
        });
    }

    fn toggle_mute(&self, app: &App) {
        let (volume, is_muted) = together(&self.target.borrow().knobs);
        app.with_server(|server| {
            for knob in &self.target.borrow().knobs {
                server.set_muted(knob, !is_muted);
            }
        });
        self.note_muted(!is_muted);
        self.show(app, volume, !is_muted);
    }

    /// Does not wait for the server to say the same.
    fn note_muted(&self, is_muted: bool) {
        self.target.borrow_mut().knobs.iter_mut().for_each(|knob| knob.muted = is_muted);
    }

    fn choose_device(&self, app: &App, index: usize) {
        let target = self.target.borrow();
        let Some(device) = target.devices.get(index) else { return };
        app.with_server(|server| {
            if target.streams.is_empty() {
                server.set_default(device);
            }
            for stream in &target.streams {
                server.move_to(stream, device);
            }
        });
        self.fader.grab_focus();
    }
}
