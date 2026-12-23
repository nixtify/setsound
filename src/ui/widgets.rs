//! Building blocks that the pages share.

use gtk::{Align, Orientation, glib, gsk, pango, prelude::*};

/// Line drawings on a 24 by 24 grid. They take the color of the text around them.
pub fn icon_path(name: &str) -> &'static str {
    match name {
        "settings" => {
            "M12 9a3 3 0 1 0 0 6a3 3 0 1 0 0 -6 M10.4 3.5h3.2l0.5 2.4l1.9 1.1l2.3 -0.8l1.6 2.8l-1.8 1.6v2.8l1.8 1.6 \
             l-1.6 2.8l-2.3 -0.8l-1.9 1.1l-0.5 2.4h-3.2l-0.5 -2.4l-1.9 -1.1l-2.3 0.8l-1.6 -2.8l1.8 -1.6v-2.8l-1.8 -1.6 \
             l1.6 -2.8l2.3 0.8l1.9 -1.1z"
        }
        "back" => "M14.5 6l-6 6l6 6",
        "close" => "M6 6l12 12 M18 6l-12 12",
        "hide" => {
            "M4 12c2 -3.6 4.8 -5.5 8 -5.5s6 1.9 8 5.5c-2 3.6 -4.8 5.5 -8 5.5s-6 -1.9 -8 -5.5 \
             M9.8 12a2.2 2.2 0 1 0 4.4 0a2.2 2.2 0 1 0 -4.4 0 M5 19l14 -14"
        }
        "speaker" => "M4 9.5v5h3.5l4.5 4v-13l-4.5 4z M15.5 9a4 4 0 0 1 0 6 M18 6.5a7.5 7.5 0 0 1 0 11",
        "microphone" => {
            "M12 3.5a3 3 0 0 0 -3 3v5a3 3 0 0 0 6 0v-5a3 3 0 0 0 -3 -3z M5.5 11a6.5 6.5 0 0 0 13 0 M12 17.5v3"
        }
        "play" => "M8.5 6v12l10 -6z",
        "pause" => "M8 6.5h1.6v11h-1.6z M14.4 6.5h1.6v11h-1.6z",
        "previous" => "M18 6.5v11l-8.5 -5.5z M6 6.5v11",
        "next" => "M6 6.5v11l8.5 -5.5z M18 6.5v11",
        "rewind" => "M11 7.5v9l-6.5 -4.5z M19 7.5v9l-6.5 -4.5z",
        "forward" => "M13 7.5v9l6.5 -4.5z M5 7.5v9l6.5 -4.5z",
        "music" => {
            "M9.5 17.5v-11l9 -2v11 M9.5 17.5a2.5 2.5 0 1 1 -5 0a2.5 2.5 0 1 1 5 0 \
             M18.5 15.5a2.5 2.5 0 1 1 -5 0a2.5 2.5 0 1 1 5 0"
        }
        _ => "M12 11v5 M12 8h0.1",
    }
}

pub fn icon(name: &str) -> gtk::DrawingArea {
    icon_sized(name, 18.0)
}

pub fn icon_sized(name: &str, size: f32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::builder().valign(Align::Center).halign(Align::Center).build();
    let path = gsk::Path::parse(icon_path(name)).expect("icon paths are valid");
    // The signs on the buttons of players are the only ones that are not made of lines.
    let is_solid = ["play", "pause", "previous", "next", "rewind", "forward"].contains(&name);
    area.set_content_width(px(size));
    area.set_content_height(px(size));
    area.set_draw_func(move |area, context, width, height| {
        let side = f64::from(width.min(height));
        context.translate((f64::from(width) - side) / 2.0, (f64::from(height) - side) / 2.0);
        context.scale(side / 24.0, side / 24.0);
        let color = area.color();
        context.set_source_rgba(
            color.red().into(),
            color.green().into(),
            color.blue().into(),
            color.alpha().into(),
        );
        context.set_line_width(1.8);
        context.set_line_cap(gtk::cairo::LineCap::Round);
        context.set_line_join(gtk::cairo::LineJoin::Round);
        path.to_cairo(context);
        if is_solid {
            let _ = context.fill_preserve();
        }
        let _ = context.stroke();
    });
    area
}

/// Spacing in the current interface size.
pub fn px(value: f32) -> i32 {
    (value * crate::ui::scale()).round() as i32
}

/// The same for things that are drawn by hand.
pub fn pxf(value: f32) -> f32 {
    value * crate::ui::scale()
}

pub fn column(spacing: f32) -> gtk::Box {
    gtk::Box::new(Orientation::Vertical, px(spacing))
}

pub fn line(spacing: f32) -> gtk::Box {
    gtk::Box::new(Orientation::Horizontal, px(spacing))
}

pub fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(classes)
        .ellipsize(pango::EllipsizeMode::End)
        .build()
}

pub fn paragraph(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes(classes)
        .wrap(true)
        .wrap_mode(pango::WrapMode::WordChar)
        .natural_wrap_mode(gtk::NaturalWrapMode::None)
        .build()
}

pub fn icon_button(symbol: &str, tooltip: &str, action: impl Fn() + 'static) -> gtk::Button {
    let button = gtk::Button::builder()
        .child(&icon(symbol))
        .tooltip_text(tooltip)
        .css_classes(["ghost", "icon"])
        .valign(Align::Center)
        // After a click, the space bar still belongs to the player.
        .focus_on_click(false)
        .build();
    button.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    button.connect_clicked(move |_| action());
    button
}

pub fn card(spacing: f32) -> gtk::Box {
    let card = column(spacing);
    card.add_css_class("card");
    card
}

/// A setting: what it is on the left, the control on the right. Without enough room the control goes below.
pub fn setting(title: &str, description: &str, control: &impl IsA<gtk::Widget>) -> gtk::Box {
    let row = line(20.0);
    row.add_css_class("setting");
    let words = column(3.0);
    words.set_hexpand(true);
    words.set_valign(Align::Center);
    words.append(&paragraph(title, &[]));
    if !description.is_empty() {
        words.append(&paragraph(description, &["caption"]));
    }
    row.append(&words);
    control.set_valign(Align::Center);
    row.append(control);
    set_narrow(row.upcast_ref(), crate::ui::narrow());
    row
}

/// Adapts everything inside a page to the room there is.
pub fn set_narrow(widget: &gtk::Widget, narrow: bool) {
    // A switch is small enough to stay where it is.
    if widget.has_css_class("setting")
        && let Some(row) = widget.downcast_ref::<gtk::Box>()
        && let Some(control) = row.last_child()
        && !control.is::<gtk::Switch>()
    {
        row.set_orientation(if narrow { Orientation::Vertical } else { Orientation::Horizontal });
        row.set_spacing(px(if narrow { 8.0 } else { 20.0 }));
        control.set_halign(if narrow { Align::Start } else { Align::Fill });
        return;
    }
    let mut child = widget.first_child();
    while let Some(current) = child {
        set_narrow(&current, narrow);
        child = current.next_sibling();
    }
}

/// A titled card whose rows are divided by lines.
pub struct Section(gtk::Box);

impl Section {
    pub fn new(page: &gtk::Box, title: &str) -> Self {
        let section = column(10.0);
        section.append(&label(title, &["section"]));
        let card = card(0.0);
        section.append(&card);
        page.append(&section);
        Self(card)
    }

    pub fn add(&self, row: &impl IsA<gtk::Widget>) {
        if self.0.first_child().is_some() {
            self.0.append(&separator());
        }
        self.0.append(row);
    }
}

pub fn toggle(active: bool, changed: impl Fn(bool) + 'static) -> gtk::Switch {
    let switch = gtk::Switch::builder().active(active).valign(Align::Center).build();
    switch.connect_active_notify(move |switch| changed(switch.is_active()));
    switch
}

/// A row of buttons of which exactly one is chosen.
pub fn segments(options: &[&str], chosen: usize, changed: impl Fn(usize) + Clone + 'static) -> gtk::Box {
    let group = gtk::Box::builder().css_classes(["segments"]).valign(Align::Center).build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (index, text) in options.iter().enumerate() {
        let button = gtk::ToggleButton::builder().label(*text).active(index == chosen).build();
        button.set_group(first.as_ref());
        let changed = changed.clone();
        button.connect_toggled(move |button| {
            if button.is_active() {
                changed(index);
            }
        });
        first.get_or_insert_with(|| button.clone());
        group.append(&button);
    }
    group
}

pub fn choice(options: &[&str], chosen: usize, changed: impl Fn(usize) + 'static) -> gtk::DropDown {
    let list = gtk::DropDown::from_strings(options);
    list.set_selected(chosen as u32);
    list.set_valign(Align::Center);
    list.connect_selected_notify(move |list| changed(list.selected() as usize));
    list
}

pub fn separator() -> gtk::Separator {
    gtk::Separator::new(Orientation::Horizontal)
}

pub fn scrolled(child: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(child)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .propagate_natural_height(true)
        .vexpand(true)
        .build()
}

pub fn clear(container: &gtk::Box) {
    // GTK would otherwise look for the next focus among widgets that are on their way out.
    if let Some(root) = container.root()
        && root.focus().is_some_and(|focus| focus.is_ancestor(container))
    {
        root.set_focus(gtk::Widget::NONE);
    }
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

/// Fills a container anew without taking the keyboard away from what was in it.
pub fn refill(container: &gtk::Box, fill: impl FnOnce()) {
    let mut path = Vec::new();
    let mut focus = container.root().and_then(|root| root.focus());
    while let Some(widget) = focus.take().filter(|widget| widget != container) {
        let Some(parent) = widget.parent() else {
            path.clear();
            break;
        };
        if widget.is::<gtk::Popover>() {
            // An open list closes, and its button is next.
            path.clear();
        } else {
            path.push(std::iter::successors(widget.prev_sibling(), WidgetExt::prev_sibling).count());
        }
        focus = Some(parent);
    }
    clear(container);
    fill();
    let mut place = container.clone().upcast::<gtk::Widget>();
    for index in path.iter().rev() {
        let Some(child) = std::iter::successors(place.first_child(), WidgetExt::next_sibling).nth(*index)
        else {
            break;
        };
        place = child;
    }
    if place != *container {
        place.grab_focus();
    }
}

/// Runs blocking work on another thread and continues here with its result, or with nothing if it broke off.
pub fn background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(Option<T>) + 'static,
) {
    glib::spawn_future_local(async move {
        then(gtk::gio::spawn_blocking(work).await.ok());
    });
}
