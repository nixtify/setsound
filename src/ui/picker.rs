//! A list of devices to choose from. Names can be as long as they like, the list decides how much of them fits.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{pango, prelude::*};

/// Stands on the button instead of a name that is already next to the main slider.
const USUAL: &str = "Default";

pub struct Picker {
    pub list: gtk::DropDown,
    names: RefCell<Vec<String>>,
    /// How many letters the button asks for.
    letters: i32,
    /// The device whose name is not worth repeating.
    usual: Cell<Option<usize>>,
    /// Set while the program itself changes the choice.
    is_showing: Rc<Cell<bool>>,
}

impl Picker {
    pub fn new(name: &str, classes: &[&str], letters: i32, chosen: impl Fn(usize) + 'static) -> Self {
        let list = gtk::DropDown::builder().css_classes(classes).build();
        list.set_factory(Some(&names(letters, true, None)));
        // The names in the list have some more room than on the button.
        list.set_list_factory(Some(&names(44, false, None)));
        list.update_property(&[gtk::accessible::Property::Label(name)]);
        let is_showing = Rc::new(Cell::new(false));
        let showing = Rc::clone(&is_showing);
        list.connect_selected_notify(move |list| {
            if !showing.get() && list.selected() != gtk::INVALID_LIST_POSITION {
                chosen(list.selected() as usize);
            }
        });
        Self { list, letters, names: RefCell::default(), usual: Cell::default(), is_showing }
    }

    pub fn show(&self, names: Vec<String>, chosen: Option<usize>, usual: Option<usize>) {
        self.is_showing.set(true);
        if self.usual.replace(usual) != usual {
            self.list.set_factory(Some(&self::names(self.letters, true, usual)));
        }
        if *self.names.borrow() != names {
            let strings: Vec<&str> = names.iter().map(String::as_str).collect();
            self.list.set_model(Some(&gtk::StringList::new(&strings)));
            self.names.replace(names);
        }
        let chosen = chosen.map_or(gtk::INVALID_LIST_POSITION, |chosen| chosen as u32);
        if self.list.selected() != chosen {
            self.list.set_selected(chosen);
        }
        self.is_showing.set(false);
        let names = self.names.borrow();
        self.list.set_tooltip_text(names.get(chosen as usize).map(String::as_str));
    }
}

/// Draws the names, except for the usual one. They may ask for some letters of room, and on a button they also make do with less.
fn names(letters: i32, shrinks: bool, usual: Option<usize>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(move |_, item| {
        let text = gtk::Label::builder()
            .xalign(0.0)
            .hexpand(true)
            .ellipsize(pango::EllipsizeMode::End)
            .max_width_chars(letters)
            .width_chars(1)
            .build();
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            item.set_child(Some(&text));
        }
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let name = item.item().and_downcast::<gtk::StringObject>().map(|name| name.string());
        if let (Some(label), Some(name)) = (item.child().and_downcast::<gtk::Label>(), name) {
            let is_usual = usual.is_some_and(|usual| usual == item.position() as usize);
            label.set_label(if is_usual { USUAL } else { &name });
            if !shrinks {
                // The list would otherwise be as narrow as the button.
                label.set_width_chars((name.chars().count() as i32 + 1).min(letters));
            }
        }
    });
    factory
}
