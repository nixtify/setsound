//! The main page: devices and apps, in two columns or as a mixer.
//!
//! It is made once and then only updated, so that a slider in somebody's hand and an open list survive whatever
//! happens on the server.

use std::{cell::RefCell, rc::Rc};

use gtk::{Orientation, glib, prelude::*};

use super::{
    App,
    channel::Channel,
    widgets::{column, label, px},
};
use crate::{
    config::Layout,
    groups::{Group, groups},
    sound::{Kind, Snapshot},
};

pub struct Board {
    pub root: gtk::Box,
    layout: Layout,
    output: Channel,
    input: Channel,
    playing: List,
    recording: List,
}

/// The apps that do the same.
struct List {
    kind: Kind,
    layout: Layout,
    section: gtk::Box,
    content: gtk::Widget,
    empty: gtk::Label,
    rows: gtk::Box,
    channels: RefCell<Vec<Channel>>,
    /// Keep what belongs together at the same height in the mixer.
    heads: gtk::SizeGroup,
    feet: gtk::SizeGroup,
}

/// Height of a list at 100% that is always there, however little room the window has.
const LEAST_LIST: f32 = 96.0;

/// Lets an ordinary mouse wheel scroll to the side.
fn sideways(scroller: &gtk::ScrolledWindow) -> gtk::EventControllerScroll {
    let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    let place = scroller.hadjustment();
    wheel.connect_scroll(move |_, _, by| {
        place.set_value(place.value() + by * f64::from(px(48.0)));
        glib::Propagation::Stop
    });
    wheel
}

/// A title with a card below it.
fn section(title: &str, content: &impl IsA<gtk::Widget>) -> gtk::Box {
    let section = column(10.0);
    section.append(&label(title, &["section"]));
    content.add_css_class("card");
    section.append(content);
    section
}

impl Board {
    pub fn new(app: &Rc<App>) -> Self {
        let layout = app.settings.borrow().sound.layout;
        let [output, input] = [Kind::Output, Kind::Input].map(|kind| Channel::device(app, kind, layout));
        let heads = gtk::SizeGroup::new(gtk::SizeGroupMode::Vertical);
        let feet = gtk::SizeGroup::new(gtk::SizeGroupMode::Vertical);
        let list = |kind, title, empty| List::new(kind, layout, title, empty, &heads, &feet);
        let playing = list(Kind::Playing, "Playing", "No app plays anything right now");
        let recording = list(Kind::Recording, "Recording", "");
        let root = gtk::Box::new(Orientation::Horizontal, px(24.0));
        let sections = [section("Output", &output.root), section("Microphone", &input.root)];
        match layout {
            Layout::Columns => {
                root.set_homogeneous(true);
                for (device, apps) in sections.iter().zip([&playing, &recording]) {
                    let side = column(24.0);
                    side.set_valign(gtk::Align::Start);
                    side.append(device);
                    side.append(&apps.section);
                    root.append(&side);
                }
            }
            Layout::Mixer => {
                [output.root.upcast_ref(), input.root.upcast_ref(), &playing.content, &recording.content]
                    .into_iter()
                    .for_each(|content: &gtk::Widget| content.set_vexpand(true));
                for (device, channel) in sections.iter().zip([&output, &input]) {
                    channel.root.add_css_class("main");
                    heads.add_widget(&channel.head);
                    feet.add_widget(&channel.foot);
                    root.append(device);
                }
                playing.section.set_hexpand(true);
                recording.section.set_hexpand(false);
                root.append(&playing.section);
                root.append(&recording.section);
            }
        }
        Self { root, layout, output, input, playing, recording }
    }

    pub fn show(&self, app: &Rc<App>, snapshot: &Snapshot) {
        self.output.show_device(app, snapshot);
        self.input.show_device(app, snapshot);
        self.playing.show(app, snapshot);
        self.recording.show(app, snapshot);
    }

    /// Two columns become one where there is no room for them.
    pub fn set_narrow(&self, narrow: bool) {
        if self.layout == Layout::Columns {
            self.root.set_orientation(if narrow { Orientation::Vertical } else { Orientation::Horizontal });
            self.root.set_homogeneous(!narrow);
        }
    }

    pub fn focus(&self) {
        self.output.focus();
    }

    /// Uses the colors of a new theme.
    pub fn redraw(&self) {
        let (playing, recording) = (self.playing.channels.borrow(), self.recording.channels.borrow());
        [&self.output, &self.input].into_iter().chain(&*playing).chain(&*recording).for_each(Channel::redraw);
    }
}

impl List {
    fn new(
        kind: Kind,
        layout: Layout,
        title: &str,
        empty: &str,
        heads: &gtk::SizeGroup,
        feet: &gtk::SizeGroup,
    ) -> Self {
        let is_mixer = layout == Layout::Mixer;
        let rows = gtk::Box::new(if is_mixer { Orientation::Horizontal } else { Orientation::Vertical }, 0);
        rows.add_css_class("rows");
        rows.set_homogeneous(is_mixer);
        let empty = label(empty, &["dim", "empty"]);
        let content = column(0.0);
        content.add_css_class("list");
        // The fading at its ends must not reach over round corners.
        content.set_overflow(gtk::Overflow::Hidden);
        content.append(&empty);
        // Only the list scrolls when there are many apps. The devices always stay in sight.
        let scroller = gtk::ScrolledWindow::builder().child(&rows).build();
        rows.bind_property("visible", &scroller, "visible").sync_create().build();
        content.append(&scroller);
        if is_mixer {
            content.add_css_class("strips");
            empty.set_vexpand(true);
            empty.set_xalign(0.5);
            scroller.set_vscrollbar_policy(gtk::PolicyType::Never);
            scroller.set_propagate_natural_width(true);
            scroller.set_vexpand(true);
            scroller.add_controller(sideways(&scroller));
        } else {
            scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
            scroller.set_propagate_natural_height(true);
            scroller.set_min_content_height(px(LEAST_LIST));
        }
        Self {
            kind,
            layout,
            section: section(title, &content),
            content: content.upcast(),
            empty,
            rows,
            channels: RefCell::default(),
            heads: heads.clone(),
            feet: feet.clone(),
        }
    }

    fn show(&self, app: &Rc<App>, snapshot: &Snapshot) {
        let hidden = &app.settings.borrow().sound.hidden;
        let groups = groups(snapshot.streams(self.kind), |clues| app.names.name(clues), hidden);
        self.empty.set_visible(groups.is_empty());
        self.rows.set_visible(!groups.is_empty());
        // Nobody listening is the normal case and needs no words.
        self.section.set_visible(self.kind == Kind::Playing || !groups.is_empty());

        let mut before = self.channels.take();
        let mut now: Vec<Channel> = Vec::with_capacity(groups.len());
        for group in &groups {
            let channel = match before.iter().position(|channel| channel.name == group.name) {
                Some(index) => before.swap_remove(index),
                None => self.add(app, group),
            };
            self.rows.reorder_child_after(&channel.root, now.last().map(|channel| &channel.root));
            channel.show_app(app, group, snapshot);
            now.push(channel);
        }
        for gone in before {
            self.remove(&gone);
        }
        self.channels.replace(now);
    }

    fn add(&self, app: &Rc<App>, group: &Group) -> Channel {
        let channel = Channel::app(app, self.kind, &group.name, self.layout);
        if self.layout == Layout::Mixer {
            self.heads.add_widget(&channel.head);
            self.feet.add_widget(&channel.foot);
        }
        self.rows.append(&channel.root);
        channel
    }

    fn remove(&self, channel: &Channel) {
        // The keyboard goes on with what is still there.
        if let Some(root) = channel.root.root()
            && root.focus().is_some_and(|focus| focus.is_ancestor(&channel.root))
        {
            root.set_focus(gtk::Widget::NONE);
        }
        if self.layout == Layout::Mixer {
            self.heads.remove_widget(&channel.head);
            self.feet.remove_widget(&channel.foot);
        }
        self.rows.remove(&channel.root);
    }
}
