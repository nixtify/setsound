//! All settings on one page. Every change applies and is saved at once.

use std::rc::Rc;

use gtk::prelude::*;

use super::{
    App,
    channel::fill_logo,
    widgets::{Section, choice, column, label, line, paragraph, px, refill, segments, setting, toggle},
};
use crate::{
    NAME,
    autostart::Autostart,
    config::{
        self, Animation, Appearance, Center, Corners, Cover, Layout, Place, Progress, Settings, Size,
        WindowMode,
    },
    paths,
    theme::{self, Source},
};

pub fn fill(app: &Rc<App>, content: &gtk::Box) {
    refill(content, || build(app, content));
}

fn build(app: &Rc<App>, content: &gtk::Box) {
    let is_wide = super::wide();
    let orientation = if is_wide { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical };
    let sides = gtk::Box::new(orientation, px(24.0));
    sides.set_homogeneous(is_wide);
    let [left, right] = [(); 2].map(|()| column(24.0));
    sound_section(app, &left);
    player_section(app, &left);
    apps_section(app, &left);
    opening_section(app, &right);
    look_section(app, &right);
    sides.append(&left);
    sides.append(&right);
    content.append(&sides);
    let version = format!("{NAME} {}  ·  {}", env!("CARGO_PKG_VERSION"), paths::display(&Settings::path()));
    let about = label(&version, &["caption"]);
    about.set_selectable(true);
    // At the lower edge of the window, however short the page is.
    about.set_vexpand(true);
    about.set_valign(gtk::Align::End);
    content.append(&about);
}

fn sound_section(app: &Rc<App>, page: &gtk::Box) {
    let section = Section::new(page, "Sound");
    let sound = app.settings.borrow().sound.clone();
    let layouts = [Layout::Columns, Layout::Mixer];
    let chosen = layouts.iter().position(|layout| *layout == sound.layout).unwrap_or(0);
    let changing = Rc::clone(app);
    let layout = segments(&["Columns", "Mixer"], chosen, move |index| {
        changing.change(|settings| settings.sound.layout = layouts[index]);
    });
    section.add(&setting("Layout", "Two columns, or upright sliders side by side", &layout));
    let changing = Rc::clone(app);
    let loud = toggle(sound.loud, move |on| changing.change(|settings| settings.sound.loud = on));
    section.add(&setting(
        "Louder than 100%",
        "Lets every slider go up to 150%. Loud parts can sound distorted",
        &loud,
    ));
}

/// All apps that made a sound since the start, and those that are hidden.
fn apps_section(app: &Rc<App>, page: &gtk::Box) {
    let section = Section::new(page, "Apps");
    let hidden = app.settings.borrow().sound.hidden.clone();
    let mut names = app.names.seen();
    names.extend(hidden.iter().cloned());
    names.sort_by_cached_key(|name| name.to_lowercase());
    names.dedup();
    section.add(&paragraph(
        if names.is_empty() {
            "Apps appear here once they have made a sound"
        } else {
            "Switch off what you never want to see, such as the sounds of notifications"
        },
        &["caption", "setting"],
    ));
    for name in names {
        let row = line(10.0);
        row.add_css_class("setting");
        let logo = gtk::Box::builder().css_classes(["logo"]).valign(gtk::Align::Center).build();
        fill_logo(&logo, &name, app.names.logo(&name).as_ref());
        row.append(&logo);
        let title = label(&name, &["name"]);
        title.set_hexpand(true);
        row.append(&title);
        let changing = Rc::clone(app);
        let words = format!("Show {name}");
        let shown = toggle(!hidden.contains(&name), move |on| changing.set_hidden(&name, !on));
        shown.update_property(&[gtk::accessible::Property::Label(&words)]);
        row.append(&shown);
        section.add(&row);
    }
}

fn opening_section(app: &Rc<App>, page: &gtk::Box) {
    let section = Section::new(page, "Opening");
    let ui = app.settings.borrow().ui.clone();
    let changing = Rc::clone(app);
    let ready = toggle(ui.ready, move |on| changing.change(|settings| settings.ui.ready = on));
    let words = match app.autostart.get() {
        None | Some(Autostart::Works) => {
            "Starts with the desktop and waits, so that the shortcut always opens it at once"
        }
        Some(Autostart::NotInstalled) => {
            "Waits after the first start, so that the shortcut opens it at once. It will start with the desktop once it is \
             installed"
        }
        Some(Autostart::NoSession) => {
            "Waits after the first start, so that the shortcut opens it at once. Let this desktop start \
             \"setsound --background\" to have the first time just as fast"
        }
    };
    section.add(&setting("Keep ready", words, &ready));
    let animations = [Animation::Scale, Animation::Fade, Animation::Slide, Animation::Off];
    let chosen = animations.iter().position(|animation| *animation == ui.animation).unwrap_or(0);
    let changing = Rc::clone(app);
    let animation = segments(&["Scale", "Fade", "Slide", "Off"], chosen, move |index| {
        changing.change(|settings| settings.ui.animation = animations[index]);
    });
    let words = if app.theme.borrow().animations {
        "How the floating panel comes and goes"
    } else {
        "Animations are switched off in Noctalia"
    };
    section.add(&setting("Animation", words, &animation));
}

fn player_section(app: &Rc<App>, page: &gtk::Box) {
    let section = Section::new(page, "Player");
    let player = app.settings.borrow().player.clone();
    let is_on = player.place != Place::Off;
    let choose = |names: &[&str], chosen: usize, set: fn(&mut config::Player, usize)| {
        let changing = Rc::clone(app);
        segments(names, chosen, move |index| {
            changing.change(|settings| set(&mut settings.player, index));
            let app = Rc::clone(&changing);
            // The other choices depend on this one. The button that was pressed goes with the old ones.
            gtk::glib::idle_add_local_once(move || app.show_settings());
        })
    };

    const PLACES: [Place; 3] = [Place::Off, Place::Left, Place::Right];
    let chosen = PLACES.iter().position(|place| *place == player.place).unwrap_or(0);
    let place = choose(&["Off", "Left", "Right"], chosen, |player, index| player.place = PLACES[index]);
    section.add(&setting("Position", "Shows what is playing in a panel beside the sound", &place));
    if !is_on {
        return;
    }
    const CENTERS: [Center; 2] = [Center::Sound, Center::Both];
    let chosen = CENTERS.iter().position(|center| *center == player.center).unwrap_or(0);
    let center = choose(&["Sound", "Both"], chosen, |player, index| player.center = CENTERS[index]);
    section.add(&setting("Center", "What stands in the middle of the monitor", &center));

    const COVERS: [Cover; 4] = [Cover::Record, Cover::Disc, Cover::Rounded, Cover::Square];
    let chosen = COVERS.iter().position(|cover| *cover == player.cover).unwrap_or(0);
    let cover = choose(&["Record", "Disc", "Rounded", "Square"], chosen, |player, index| {
        player.cover = COVERS[index]
    });
    section.add(&setting("Cover", "What the picture of a song looks like", &cover));

    const BARS: [Progress; 3] = [Progress::Wave, Progress::Bar, Progress::Dots];
    let chosen = BARS.iter().position(|bar| *bar == player.progress).unwrap_or(0);
    let progress = choose(&["Wave", "Bar", "Dots"], chosen, |player, index| player.progress = BARS[index]);
    section.add(&setting("Progress", "How far a song is", &progress));
}

/// The usual choices, plus whatever the settings file says.
fn with_current<T: Copy + PartialEq>(usual: &[T], current: T) -> (Vec<T>, usize) {
    let mut options = usual.to_vec();
    if !options.contains(&current) {
        options.push(current);
    }
    let chosen = options.iter().position(|option| *option == current).unwrap_or(0);
    (options, chosen)
}

fn look_section(app: &Rc<App>, page: &gtk::Box) {
    let section = Section::new(page, "Look");
    let ui = app.settings.borrow().ui.clone();
    let changing = Rc::clone(app);
    let window =
        segments(&["Floating", "Window"], usize::from(ui.window == WindowMode::Window), move |index| {
            changing.change(|settings| settings.ui.window = [WindowMode::Overlay, WindowMode::Window][index]);
        });
    let floats = gtk4_layer_shell::is_supported();
    window.set_sensitive(floats);
    let words = if floats {
        "Floats above everything, or is a window like any other"
    } else {
        "This desktop has no way to float above everything, so it stays a window"
    };
    section.add(&setting("Window", words, &window));

    let (options, chosen) = with_current(&[0, 80, 90, 100, 110, 125, 150, 175, 200], ui.scale);
    let names: Vec<String> =
        options.iter().map(|size| if *size == 0 { "Automatic".into() } else { format!("{size}%") }).collect();
    let sizing = Rc::clone(app);
    let size = choice(&names.iter().map(String::as_str).collect::<Vec<_>>(), chosen, move |index| {
        sizing.change(|settings| settings.ui.scale = options[index]);
    });
    section.add(&setting("Scale", "How large text and controls are. Automatic follows the monitor", &size));

    let sizes = [Size::Small, Size::Medium, Size::Large];
    let chosen = sizes.iter().position(|size| *size == ui.size).unwrap_or(0);
    let resizing = Rc::clone(app);
    let room = segments(&["Small", "Medium", "Large"], chosen, move |index| {
        resizing.change(|settings| settings.ui.size = sizes[index]);
    });
    section.add(&setting("Window size", "How much of the monitor it takes", &room));

    let looks = [Appearance::Auto, Appearance::Dark, Appearance::Light];
    let chosen = looks.iter().position(|look| *look == ui.appearance).unwrap_or(0);
    let coloring = Rc::clone(app);
    let colors = segments(&["Automatic", "Dark", "Light"], chosen, move |index| {
        coloring.change(|settings| settings.ui.appearance = looks[index]);
    });
    let source = app.theme.borrow().source;
    let words = match source {
        Source::BuiltIn => "Automatic follows Noctalia or the desktop",
        Source::Shared | Source::Template => "Automatic follows Noctalia, which is in use right now",
    };
    section.add(&setting("Colors", words, &colors));

    let shapes = [Corners::Auto, Corners::Square, Corners::Rounded, Corners::Extra];
    let chosen = shapes.iter().position(|shape| *shape == ui.corners).unwrap_or(0);
    let shaping = Rc::clone(app);
    let corners = segments(&["Automatic", "Square", "Round", "Extra"], chosen, move |index| {
        shaping.change(|settings| settings.ui.corners = shapes[index]);
    });
    section.add(&setting("Corners", "Automatic follows Noctalia", &corners));

    if theme::has_noctalia() && source != Source::Template {
        let connect = gtk::Button::builder().label("Connect").css_classes(["primary"]).build();
        let connecting = Rc::clone(app);
        connect.connect_clicked(move |button| match theme::connect() {
            Ok(()) => {
                button.set_label("Connected");
                button.set_sensitive(false);
            }
            Err(error) => connecting.tell(format!("{error:#}"), true),
        });
        let words = format!(
            "Adds {NAME}.toml and a template to {}, so that all colors follow at once",
            paths::display(&theme::noctalia_dir())
        );
        section.add(&setting("Noctalia colors", &words, &connect));
    }
}
