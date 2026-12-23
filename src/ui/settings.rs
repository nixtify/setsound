//! All settings on one page. Every change applies and is saved at once.

use std::rc::Rc;

use gtk::prelude::*;

use super::{
    App,
    channel::fill_logo,
    widgets::{Section, choice, clear, column, label, line, paragraph, px, segments, setting, toggle},
};
use crate::{
    NAME,
    config::{Animation, Appearance, Corners, Layout, Settings, WindowMode},
    paths,
    theme::{self, Source},
};

pub fn fill(app: &Rc<App>, content: &gtk::Box) {
    clear(content);
    let is_wide = super::wide();
    let orientation = if is_wide { gtk::Orientation::Horizontal } else { gtk::Orientation::Vertical };
    let sides = gtk::Box::new(orientation, px(16.0));
    sides.set_homogeneous(is_wide);
    let [left, right] = [(); 2].map(|()| column(16.0));
    sound_section(app, &left);
    apps_section(app, &left);
    opening_section(app, &right);
    look_section(app, &right);
    sides.append(&left);
    sides.append(&right);
    content.append(&sides);
    let version = format!("{NAME} {}  ·  {}", env!("CARGO_PKG_VERSION"), paths::display(&Settings::path()));
    let about = label(&version, &["caption"]);
    about.set_selectable(true);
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
    section.add(&setting(
        "Keep ready",
        "Waits in the background, so that the shortcut opens it at once",
        &ready,
    ));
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
    section.add(&setting("Size", "Automatic follows the monitor", &size));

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
