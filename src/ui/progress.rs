//! How far a song is, as a wave, as a bar or as dots. Whoever can jump in a song does it here.

use std::{
    cell::{Cell, RefCell},
    f64::consts::TAU,
    rc::Rc,
    time::Duration,
};

use gtk::{Align, gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

use super::{
    fader::whole,
    look, motion,
    motion::Spring,
    widgets::{px, pxf},
};
use crate::{
    config::Progress as Style,
    media::{Player, Status},
};

/// Length of one wave, and how far it runs in a second.
const WAVE: f64 = 28.0;
const RUNS: f64 = 22.0;
const TALL: f64 = 3.2;
/// Room between two dots.
const PITCH: f64 = 11.0;
/// Without a wave, this is often enough.
const BEAT: Duration = Duration::from_millis(250);
/// How long a player gets to answer after a jump, before its word counts again.
const LANDING: Duration = Duration::from_millis(300);
/// What an arrow key jumps, in seconds.
const STEP: f64 = 5.0;

type Jump = Box<dyn Fn(f64)>;
/// Seconds, and the part of the song if its length is known.
type Moved = Box<dyn Fn(f64, Option<f64>)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Progress {
        pub style: Cell<Style>,
        pub player: RefCell<Option<Player>>,
        /// Where somebody holds it, or has just let it go, in seconds.
        pub held: Cell<Option<f64>>,
        pub is_held: Cell<bool>,
        pub is_hovered: Cell<bool>,
        pub phase: Cell<f64>,
        /// How high the waves are. A pause calms them down.
        pub height: Spring,
        pub grip: Spring,
        pub is_moving: Cell<bool>,
        pub is_beating: Cell<bool>,
        pub jump: RefCell<Option<Jump>>,
        pub moved: RefCell<Option<Moved>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Progress {
        const NAME: &'static str = "SetsoundProgress";
        type Type = super::Progress;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("progress");
            class.set_accessible_role(gtk::AccessibleRole::Slider);
        }
    }

    impl ObjectImpl for Progress {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for Progress {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Vertical => (px(30.0), px(30.0), -1, -1),
                _ => (px(90.0), px(200.0), -1, -1),
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }

        fn state_flags_changed(&self, before: &gtk::StateFlags) {
            self.parent_state_flags_changed(before);
            self.obj().queue_draw();
        }
    }
}

glib::wrapper! {
    pub struct Progress(ObjectSubclass<imp::Progress>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Progress {
    pub fn new() -> Self {
        let progress: Self = glib::Object::builder().property("focusable", true).build();
        progress.set_hexpand(true);
        progress.set_valign(Align::Center);
        progress.update_property(&[
            gtk::accessible::Property::Label("Position"),
            gtk::accessible::Property::ValueMin(0.0),
        ]);
        progress
    }

    /// Called with the second that the person wants to jump to.
    pub fn connect_jump(&self, jump: impl Fn(f64) + 'static) {
        self.imp().jump.replace(Some(Box::new(jump)));
    }

    /// Called whenever something else is shown.
    pub fn connect_moved(&self, moved: impl Fn(f64, Option<f64>) + 'static) {
        self.imp().moved.replace(Some(Box::new(moved)));
    }

    pub fn show(&self, player: &Player, style: Style) {
        let own = self.imp();
        own.style.set(style);
        let is_other = own.player.borrow().as_ref().is_none_or(|before| {
            (&before.bus, &before.track, &before.title) != (&player.bus, &player.track, &player.title)
        });
        own.player.replace(Some(player.clone()));
        if is_other {
            // Whoever still holds it meant the song before.
            own.held.set(None);
            own.is_held.set(false);
        }
        self.set_can_target(self.can_jump());
        self.set_focusable(self.can_jump());
        if let Some(length) = player.length {
            self.update_property(&[
                gtk::accessible::Property::ValueMax(length),
                gtk::accessible::Property::ValueNow(player.position()),
                gtk::accessible::Property::ValueText(&time(player.position())),
            ]);
        }
        self.tell();
        self.move_on();
    }

    /// The theme has changed, and with it perhaps whether things move.
    pub fn redraw(&self) {
        self.queue_draw();
        self.move_on();
    }

    fn is_playing(&self) -> bool {
        self.imp().player.borrow().as_ref().is_some_and(|player| player.status == Status::Playing)
    }

    pub fn length(&self) -> Option<f64> {
        self.imp().player.borrow().as_ref().and_then(|player| player.length)
    }

    fn can_jump(&self) -> bool {
        self.imp().player.borrow().as_ref().is_some_and(|player| player.can_seek && player.length.is_some())
    }

    /// What it shows, in seconds.
    pub fn seconds(&self) -> f64 {
        let own = self.imp();
        own.held.get().unwrap_or_else(|| own.player.borrow().as_ref().map_or(0.0, Player::position))
    }

    fn part(&self) -> Option<f64> {
        self.length().map(|length| (self.seconds() / length).clamp(0.0, 1.0))
    }

    fn tell(&self) {
        if let Some(moved) = &*self.imp().moved.borrow() {
            moved(self.seconds(), self.part());
        }
    }

    pub fn jump_to(&self, seconds: f64) {
        let seconds = seconds.clamp(0.0, self.length().unwrap_or(f64::MAX));
        self.imp().held.set(Some(seconds));
        if let Some(jump) = &*self.imp().jump.borrow() {
            jump(seconds);
        }
        self.tell();
        self.move_on();
        glib::timeout_add_local_once(
            LANDING,
            glib::clone!(
                #[weak(rename_to = progress)]
                self,
                move || {
                    // Somebody may have jumped again since.
                    if !progress.imp().is_held.get() && progress.imp().held.get() == Some(seconds) {
                        progress.imp().held.set(None);
                        progress.tell();
                        progress.queue_draw();
                    }
                }
            ),
        );
    }

    fn set_up(&self) {
        let drag = gtk::GestureDrag::new();
        let hold = Rc::new(glib::clone!(
            #[weak(rename_to = progress)]
            self,
            move |x: f64| {
                let own = progress.imp();
                let Some(length) = progress.length().filter(|_| own.is_held.get()) else { return };
                own.held.set(Some(progress.part_at(x) * length));
                progress.tell();
                progress.move_on();
            }
        ));
        let held = Rc::clone(&hold);
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = progress)]
            self,
            move |drag, x, _| {
                drag.set_state(gtk::EventSequenceState::Claimed);
                progress.grab_focus();
                progress.imp().is_held.set(true);
                held(x);
            }
        ));
        drag.connect_drag_update(move |drag, x, _| {
            if let Some((start, _)) = drag.start_point() {
                hold(start + x);
            }
        });
        // It only jumps in the end, because many players stutter for every step on the way.
        drag.connect_drag_end(glib::clone!(
            #[weak(rename_to = progress)]
            self,
            move |_, _, _| progress.let_go()
        ));
        drag.connect_cancel(glib::clone!(
            #[weak(rename_to = progress)]
            self,
            move |_, _| progress.let_go()
        ));
        self.add_controller(drag);

        let pointer = gtk::EventControllerMotion::new();
        let hover = Rc::new(glib::clone!(
            #[weak(rename_to = progress)]
            self,
            move |is_over: bool| {
                progress.imp().is_hovered.set(is_over);
                progress.move_on();
            }
        ));
        let enter = Rc::clone(&hover);
        pointer.connect_enter(move |_, _, _| enter(true));
        pointer.connect_leave(move |_| hover(false));
        self.add_controller(pointer);

        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = progress)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                let is_plain =
                    !modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK);
                if !is_plain || !progress.can_jump() {
                    return glib::Propagation::Proceed;
                }
                progress.jump_to(match key {
                    gdk::Key::Right => progress.seconds() + STEP,
                    gdk::Key::Left => progress.seconds() - STEP,
                    gdk::Key::Home => 0.0,
                    _ => return glib::Propagation::Proceed,
                });
                glib::Propagation::Stop
            }
        ));
        self.add_controller(keys);
        self.connect_map(|progress| {
            progress.settle();
            progress.move_on();
        });
    }

    fn let_go(&self) {
        let own = self.imp();
        if own.is_held.replace(false)
            && let Some(seconds) = own.held.get()
        {
            self.jump_to(seconds);
        }
    }

    // Movement

    fn goals(&self) -> (f64, f64) {
        let own = self.imp();
        let is_calm = !self.is_playing() || own.is_held.get();
        let is_near = own.is_hovered.get() || own.is_held.get();
        (f64::from(u8::from(!is_calm)), f64::from(u8::from(is_near)))
    }

    fn settle(&self) {
        let (height, grip) = self.goals();
        self.imp().height.jump(height);
        self.imp().grip.jump(grip);
        self.queue_draw();
    }

    /// Waves are drawn anew for every picture of the monitor, everything else only now and then.
    fn move_on(&self) {
        let own = self.imp();
        if !self.is_mapped() {
            return;
        }
        if !look().animations {
            self.settle();
        } else if !own.is_moving.replace(true) {
            motion::run(self, |progress, seconds| {
                let own = progress.imp();
                if !look().animations {
                    own.is_moving.set(false);
                    progress.move_on();
                    return false;
                }
                let (height, grip) = progress.goals();
                own.phase.set((own.phase.get() + seconds.min(0.1) * RUNS / WAVE) % 1.0);
                let mut moves =
                    own.height.step(height, seconds * 0.5, 0.0) | own.grip.step(grip, seconds, 0.3);
                moves |= own.style.get() == Style::Wave && progress.is_playing();
                moves &= progress.is_mapped();
                if moves {
                    progress.tell();
                }
                own.is_moving.set(moves);
                moves
            });
        }
        let has_wave = own.style.get() == Style::Wave && look().animations;
        if self.is_playing() && !has_wave && !own.is_beating.replace(true) {
            glib::timeout_add_local(
                BEAT,
                glib::clone!(
                    #[weak(rename_to = progress)]
                    self,
                    #[upgrade_or]
                    glib::ControlFlow::Break,
                    move || {
                        if !progress.is_mapped() || !progress.is_playing() {
                            progress.imp().is_beating.set(false);
                            return glib::ControlFlow::Break;
                        }
                        progress.tell();
                        progress.queue_draw();
                        glib::ControlFlow::Continue
                    }
                ),
            );
        }
    }

    // Places

    /// Room at both ends for the grip.
    fn edge() -> f64 {
        f64::from(pxf(3.0))
    }

    fn room(&self) -> f64 {
        (f64::from(self.width()) - 2.0 * Self::edge()).max(1.0)
    }

    fn part_at(&self, x: f64) -> f64 {
        ((x - Self::edge()) / self.room()).clamp(0.0, 1.0)
    }

    // Drawing

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let part = self.part();
        match self.imp().style.get() {
            Style::Wave => self.draw_wave(snapshot, part),
            Style::Bar => self.draw_bar(snapshot, part),
            Style::Dots => self.draw_dots(snapshot, part),
        }
        if self.state_flags().contains(gtk::StateFlags::FOCUS_VISIBLE) {
            let area = graphene::Rect::new(0.0, 0.0, self.width() as f32, self.height() as f32);
            let ring = gsk::RoundedRect::from_rect(area, pxf(8.0) * look().corners);
            snapshot.append_border(&ring, &[pxf(2.0); 4], &[look().secondary.rgba(1.0); 4]);
        }
    }

    /// Without a known length, there is nothing but the wave.
    fn draw_wave(&self, snapshot: &gtk::Snapshot, part: Option<f64>) {
        let own = self.imp();
        let look = look();
        let (start, end) = (Self::edge(), Self::edge() + self.room());
        let place = start + part.unwrap_or(1.0) * self.room();
        let middle = f64::from(self.height()) / 2.0;
        let thick = f64::from(pxf(4.0));
        let gap = if part.is_some() { f64::from(pxf(7.0)) } else { 0.0 };
        if end > place + gap {
            self.bar(snapshot, place + gap, end, thick, look.track.rgba(1.0));
        }
        let (from, to) = (start, place - gap);
        if to > from {
            let wave = f64::from(pxf(WAVE as f32));
            let tall = f64::from(pxf(TALL as f32)) * own.height.at();
            let path = gsk::PathBuilder::new();
            let steps = ((to - from) / f64::from(pxf(2.0))).ceil().max(1.0) as u32;
            for step in 0..=steps {
                let x = from + (to - from) * f64::from(step) / f64::from(steps);
                // It rises out of the line at one end and lies down again at the other.
                let near = ((x - from).min(to - x) / (wave * 0.6)).clamp(0.0, 1.0);
                let y = middle + tall * near * ((x / wave - own.phase.get()) * TAU).sin();
                if step == 0 {
                    path.move_to(x as f32, y as f32);
                } else {
                    path.line_to(x as f32, y as f32);
                }
            }
            let stroke = gsk::Stroke::new(thick as f32);
            let is_round = look.corners > 0.0;
            stroke.set_line_cap(if is_round { gsk::LineCap::Round } else { gsk::LineCap::Butt });
            stroke.set_line_join(gsk::LineJoin::Round);
            snapshot.append_stroke(&path.to_path(), &stroke, &look.primary.rgba(1.0));
        }
        if part.is_some() {
            self.draw_grip(snapshot, place, 18.0);
        }
    }

    fn draw_bar(&self, snapshot: &gtk::Snapshot, part: Option<f64>) {
        let look = look();
        let (start, end) = (Self::edge(), Self::edge() + self.room());
        let place = start + part.unwrap_or(0.0) * self.room();
        let thick = f64::from(pxf(12.0));
        let gap = if part.is_some() { f64::from(pxf(6.0)) } else { 0.0 };
        self.bar(snapshot, (place + gap).min(end), end, thick, look.track.rgba(1.0));
        self.bar(snapshot, start, place - gap, thick, look.primary.rgba(1.0));
        if part.is_some() {
            self.draw_grip(snapshot, place, 24.0);
        }
    }

    /// One dot after the other lights up, and the one whose turn it is stands out.
    fn draw_dots(&self, snapshot: &gtk::Snapshot, part: Option<f64>) {
        let look = look();
        let pitch = f64::from(pxf(PITCH as f32));
        let count = (self.room() / pitch).floor().max(2.0);
        let pitch = self.room() / count;
        let reached = part.map_or(0.0, |part| part * count);
        for index in 0..count as u32 {
            let lit = (reached - f64::from(index)).clamp(0.0, 1.0);
            let is_turn = part.is_some() && reached >= f64::from(index) && reached < f64::from(index) + 1.0;
            let grown = if is_turn { 1.0 + 0.3 * self.imp().grip.at() } else { 0.0 };
            let size = f64::from(pxf(4.5)) + f64::from(pxf(4.5)) * grown;
            let x = Self::edge() + pitch * (f64::from(index) + 0.5);
            let color = if is_turn { look.primary } else { look.track.mix(look.primary, lit as f32) };
            self.bar(snapshot, x - size / 2.0, x + size / 2.0, size, color.rgba(1.0));
        }
    }

    /// An upright line that says where it is, and grows when somebody comes close.
    fn draw_grip(&self, snapshot: &gtk::Snapshot, place: f64, tall: f32) {
        if self.can_jump() {
            let near = self.imp().grip.at() as f32;
            let half = f64::from(pxf(2.0 + 0.5 * near));
            let tall = f64::from(pxf(tall + 3.0 * near));
            self.bar(snapshot, place - half, place + half, tall, look().text.rgba(1.0));
        }
    }

    fn bar(&self, snapshot: &gtk::Snapshot, from: f64, to: f64, tall: f64, color: gdk::RGBA) {
        if to <= from {
            return;
        }
        let height = self.height() as f32;
        let tall = if self.imp().grip.at() == 0.0 { whole(tall as f32, height) } else { tall as f32 };
        let area = graphene::Rect::new(from as f32, (height - tall) / 2.0, (to - from) as f32, tall);
        let radius = area.width().min(tall) / 2.0 * look().corners;
        snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(area, radius));
        snapshot.append_color(&color, &area);
        snapshot.pop();
    }
}

/// "3:07", or "1:02:09" if it is longer than an hour.
pub fn time(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_as_short_as_possible() {
        assert_eq!([time(7.9), time(187.0), time(3729.0), time(-1.0)], ["0:07", "3:07", "1:02:09", "0:00"]);
    }
}
