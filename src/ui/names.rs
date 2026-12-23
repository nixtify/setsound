//! Remembers which app is behind which sound, so that every one is only looked up once.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::Arc,
};

use gtk::{
    gdk,
    gdk_pixbuf::{Colorspace, InterpType, Pixbuf},
    gio, glib,
    prelude::*,
};

use super::{App, widgets::background};
use crate::{
    sound::Snapshot,
    who::{self, Clues, Entry, Picture},
};

/// Icons from programs can be huge. This is enough for a logo on any monitor.
const LOGO: i32 = 96;

#[derive(Default)]
pub struct Names {
    known: RefCell<HashMap<Clues, String>>,
    /// The logos of all apps since the start, by name. Settings list them, even if they are quiet by now.
    logos: RefCell<BTreeMap<String, Option<gio::Icon>>>,
    installed: RefCell<Option<Arc<Vec<Entry>>>>,
    is_searching: Cell<bool>,
}

impl Names {
    pub fn name(&self, clues: &Clues) -> Option<String> {
        self.known.borrow().get(&clues.origin()).cloned()
    }

    pub fn know_all(&self, snapshot: &Snapshot) -> bool {
        snapshot.playing.iter().chain(&snapshot.recording).all(|stream| self.name(&stream.clues).is_some())
    }

    pub fn logo(&self, name: &str) -> Option<gio::Icon> {
        self.logos.borrow().get(name).cloned().flatten()
    }

    pub fn seen(&self) -> Vec<String> {
        self.logos.borrow().keys().cloned().collect()
    }

    /// Something was installed or removed.
    pub fn forget_installed(&self) {
        self.installed.replace(None);
    }

    /// Looks up who is new, and calls `done` once they have a name, with whether `seen` or a logo is new. Everybody else
    /// is forgotten.
    pub fn learn(app: &Rc<App>, origins: Vec<Clues>, done: impl Fn(&Rc<App>, bool) + 'static) {
        let names = &app.names;
        // The number of a process can belong to another program later.
        names.known.borrow_mut().retain(|clues, _| origins.contains(clues));
        let mut unknown = origins;
        unknown.retain(|clues| !names.known.borrow().contains_key(clues));
        if unknown.is_empty() || names.is_searching.replace(true) {
            return;
        }
        let installed = names.installed.borrow().clone();
        let app = Rc::clone(app);
        background(
            move || {
                let installed = installed.unwrap_or_else(|| Arc::new(who::installed()));
                let found: Vec<_> = unknown
                    .into_iter()
                    .map(|clues| {
                        // This reads files of all kinds. One that is broken must not take the others along.
                        let app = catch_unwind(AssertUnwindSafe(|| who::identify(&clues, &installed)))
                            .unwrap_or_else(|_| who::by_word(&clues));
                        (clues, app)
                    })
                    .collect();
                (installed, found)
            },
            move |result| {
                let names = &app.names;
                names.is_searching.set(false);
                let Some((installed, found)) = result else { return };
                names.installed.replace(Some(installed));
                let mut is_listed = false;
                for (clues, found) in found {
                    let logo = found.pictures.iter().find_map(icon);
                    let mut logos = names.logos.borrow_mut();
                    is_listed |= !logos.contains_key(&found.name);
                    let known = logos.entry(found.name.clone()).or_default();
                    if known.is_none() && logo.is_some() {
                        *known = logo;
                        is_listed = true;
                    }
                    names.known.borrow_mut().insert(clues, found.name);
                }
                done(&app, is_listed);
            },
        );
    }
}

fn icon(picture: &Picture) -> Option<gio::Icon> {
    match picture {
        Picture::Named(name) => {
            let theme = gtk::IconTheme::for_display(&gdk::Display::default()?);
            theme.has_icon(name).then(|| gio::ThemedIcon::new(name).upcast())
        }
        Picture::File(path) => {
            path.is_file().then(|| gio::FileIcon::new(&gio::File::for_path(path)).upcast())
        }
        Picture::Pixels { width, height, data } => {
            let (width, height) = (i32::try_from(*width).ok()?, i32::try_from(*height).ok()?);
            let picture = Pixbuf::from_bytes(
                &glib::Bytes::from(data),
                Colorspace::Rgb,
                true,
                8,
                width,
                height,
                width * 4,
            );
            if width <= LOGO {
                return Some(texture(&picture));
            }
            Some(texture(&picture.scale_simple(LOGO, height * LOGO / width, InterpType::Bilinear)?))
        }
    }
}

fn texture(picture: &Pixbuf) -> gio::Icon {
    let format = if picture.has_alpha() { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
    let (width, height, line) = (picture.width(), picture.height(), picture.rowstride() as usize);
    gdk::MemoryTexture::new(width, height, format, &picture.read_pixel_bytes(), line).upcast()
}
