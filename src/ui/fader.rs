//! The slider. Up to 100% it is a plain bar. Beyond that it leaves the bar behind and climbs a flight of steps that
//! light up one by one, get taller and turn from the accent color to the warning color, so that nobody ends up there
//! without noticing.

use std::cell::{Cell, RefCell};

use gtk::{Align, Orientation, gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

use super::{
    look, motion,
    motion::Spring,
    widgets::{px, pxf},
};
use crate::theme::Color;

const LOUDEST: f64 = 1.5;
const STEPS: usize = 9;
/// Close to 100% the slider stops there, because that is what people aim for.
const MAGNET: f64 = 0.015;

/// Called with the new volume.
type Changed = Box<dyn Fn(f64)>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Fader {
        pub value: Cell<f64>,
        /// Where the slider is drawn. It follows the value.
        pub shown: Spring,
        pub steps: [Spring; STEPS],
        /// How far the grip has grown under the mouse.
        pub grip: Spring,
        /// How far the bar has swollen in somebody's hand.
        pub swell: Spring,
        pub is_loud: Cell<bool>,
        pub is_muted: Cell<bool>,
        pub is_main: Cell<bool>,
        pub is_upright: Cell<bool>,
        pub is_hovered: Cell<bool>,
        pub is_held: Cell<bool>,
        pub is_moving: Cell<bool>,
        pub changed: RefCell<Option<Changed>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Fader {
        const NAME: &'static str = "SetsoundFader";
        type Type = super::Fader;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("fader");
            class.set_accessible_role(gtk::AccessibleRole::Slider);
        }
    }

    impl ObjectImpl for Fader {
        fn constructed(&self) {
            self.parent_constructed();
            self.obj().set_up();
        }
    }

    impl WidgetImpl for Fader {
        fn measure(&self, orientation: Orientation, _: i32) -> (i32, i32, i32, i32) {
            let along = (orientation == Orientation::Vertical) == self.is_upright.get();
            let (least, wanted) = if along { (px(90.0), px(200.0)) } else { (px(34.0), px(34.0)) };
            (least, wanted, -1, -1)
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
    pub struct Fader(ObjectSubclass<imp::Fader>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Fader {
    pub fn new(name: &str, is_main: bool, is_upright: bool) -> Self {
        let fader: Self = glib::Object::builder().property("focusable", true).build();
        fader.imp().is_main.set(is_main);
        fader.imp().is_upright.set(is_upright);
        let orientation = if is_upright { Orientation::Vertical } else { Orientation::Horizontal };
        fader.update_property(&[
            gtk::accessible::Property::Label(name),
            gtk::accessible::Property::Orientation(orientation),
            gtk::accessible::Property::ValueMin(0.0),
        ]);
        if is_upright {
            fader.set_vexpand(true);
            fader.set_halign(Align::Center);
        } else {
            fader.set_hexpand(true);
            fader.set_valign(Align::Center);
        }
        fader
    }

    /// Called when the person moves the slider, and not when `show` does.
    pub fn connect_changed(&self, changed: impl Fn(f64) + 'static) {
        self.imp().changed.replace(Some(Box::new(changed)));
    }

    pub fn is_held(&self) -> bool {
        self.imp().is_held.get()
    }

    /// Shows a volume. Without `loud` the slider ends at 100%, unless the volume is already beyond that. While somebody
    /// holds it, its end stays where it is.
    pub fn show(&self, value: f64, is_muted: bool, loud: bool) {
        let own = self.imp();
        own.is_loud.set(loud || value > 1.005 || (own.is_held.get() && own.is_loud.get()));
        own.is_muted.set(is_muted);
        self.set_value(value);
    }

    fn set_value(&self, value: f64) {
        let own = self.imp();
        own.value.set(value);
        self.update_property(&[
            gtk::accessible::Property::ValueNow(value * 100.0),
            gtk::accessible::Property::ValueMax(self.most() * 100.0),
            gtk::accessible::Property::ValueText(&format!("{:.0}%", value * 100.0)),
        ]);
        self.move_on();
    }

    fn most(&self) -> f64 {
        if self.imp().is_loud.get() { LOUDEST } else { 1.0 }
    }

    /// The person asks for this volume.
    fn choose(&self, value: f64) {
        let value = value.clamp(0.0, self.most());
        self.set_value(value);
        if let Some(changed) = &*self.imp().changed.borrow() {
            changed(value);
        }
    }

    fn set_up(&self) {
        let drag = gtk::GestureDrag::new();
        // Where on the grip it was taken, so that it does not jump to the pointer.
        let offset = Cell::new(0.0);
        let offset = std::rc::Rc::new(offset);
        drag.connect_drag_begin(glib::clone!(
            #[weak(rename_to = fader)]
            self,
            #[strong]
            offset,
            move |drag, x, y| {
                drag.set_state(gtk::EventSequenceState::Claimed);
                fader.grab_focus();
                fader.imp().is_held.set(true);
                let away = fader.place(fader.imp().value.get()) - fader.along(x, y);
                let on_grip = away.abs() <= f64::from(pxf(GRIP));
                offset.set(if on_grip { away } else { 0.0 });
                if !on_grip {
                    fader.choose(fader.value_at(fader.along(x, y)));
                }
                fader.move_on();
            }
        ));
        drag.connect_drag_update(glib::clone!(
            #[weak(rename_to = fader)]
            self,
            move |drag, x, y| {
                if let Some((start_x, start_y)) = drag.start_point()
                    && (x, y) != (0.0, 0.0)
                {
                    fader.choose(fader.value_at(fader.along(start_x + x, start_y + y) + offset.get()));
                }
            }
        ));
        let release = glib::clone!(
            #[weak(rename_to = fader)]
            self,
            move || {
                fader.imp().is_held.set(false);
                fader.move_on();
            }
        );
        let released = release.clone();
        drag.connect_drag_end(move |_, _, _| released());
        drag.connect_cancel(move |_, _| release());
        self.add_controller(drag);

        let pointer = gtk::EventControllerMotion::new();
        for is_over in [true, false] {
            let hover = glib::clone!(
                #[weak(rename_to = fader)]
                self,
                move || {
                    fader.imp().is_hovered.set(is_over);
                    fader.move_on();
                }
            );
            if is_over {
                pointer.connect_enter(move |_, _, _| hover());
            } else {
                pointer.connect_leave(move |_| hover());
            }
        }
        self.add_controller(pointer);

        let wheel = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        wheel.connect_scroll(glib::clone!(
            #[weak(rename_to = fader)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, _, by| {
                // In a list that is longer than its room, the wheel scrolls. It would otherwise change volumes on
                // its way.
                if fader.is_in_long_list() {
                    return glib::Propagation::Proceed;
                }
                fader.choose(fader.imp().value.get() - by * 0.02);
                glib::Propagation::Stop
            }
        ));
        self.add_controller(wheel);

        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = fader)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                if modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK) {
                    return glib::Propagation::Proceed;
                }
                let value = fader.imp().value.get();
                // From one multiple of 5% to the next, wherever it was before.
                let up = |step: f64| ((value + 0.001) / step).floor() * step + step;
                let down = |step: f64| ((value - 0.001) / step).ceil() * step - step;
                fader.choose(match key {
                    gdk::Key::Right | gdk::Key::Up => up(0.05),
                    gdk::Key::Left | gdk::Key::Down => down(0.05),
                    gdk::Key::Page_Up => up(0.1),
                    gdk::Key::Page_Down => down(0.1),
                    gdk::Key::Home => 0.0,
                    gdk::Key::End => 1.0,
                    _ => return glib::Propagation::Proceed,
                });
                glib::Propagation::Stop
            }
        ));
        self.add_controller(keys);
        self.connect_map(|fader| fader.settle());
    }

    fn is_in_long_list(&self) -> bool {
        let list = self.ancestor(gtk::ScrolledWindow::static_type()).and_downcast::<gtk::ScrolledWindow>();
        list.is_some_and(|list| {
            [list.vadjustment(), list.hadjustment()].iter().any(|side| side.upper() > side.page_size() + 1.0)
        })
    }

    // Movement

    /// Goes to where everything belongs without any movement, for a window that just opened.
    fn settle(&self) {
        let own = self.imp();
        own.shown.jump(own.value.get());
        for (index, step) in own.steps.iter().enumerate() {
            step.jump(self.step_goal(index));
        }
        own.grip.jump(self.grip_goal());
        own.swell.jump(self.swell_goal());
        self.queue_draw();
    }

    fn move_on(&self) {
        if !self.is_mapped() || !look().animations {
            self.settle();
        } else if !self.imp().is_moving.replace(true) {
            motion::run(self, |fader, seconds| {
                let own = fader.imp();
                if own.is_held.get() {
                    // Stays under the finger.
                    own.shown.jump(own.value.get());
                }
                let mut moves = own.shown.step(own.value.get(), seconds, 0.0);
                moves |= own.grip.step(fader.grip_goal(), seconds, 0.0);
                moves |= own.swell.step(fader.swell_goal(), seconds, 0.6);
                for (index, step) in own.steps.iter().enumerate() {
                    moves |= step.step(fader.step_goal(index), seconds, 0.55);
                }
                own.is_moving.set(moves);
                moves
            });
        }
    }

    fn grip_goal(&self) -> f64 {
        f64::from(u8::from(self.imp().is_hovered.get() || self.imp().is_held.get()))
    }

    fn swell_goal(&self) -> f64 {
        f64::from(u8::from(self.imp().is_held.get()))
    }

    /// How brightly a step is lit.
    fn step_goal(&self, index: usize) -> f64 {
        let steps = (self.imp().value.get() - 1.0) / (LOUDEST - 1.0) * STEPS as f64;
        (steps - index as f64).clamp(0.0, 1.0)
    }

    // Places

    fn length(&self) -> f64 {
        f64::from(if self.imp().is_upright.get() { self.height() } else { self.width() })
    }

    /// Distance from the quiet end.
    fn along(&self, x: f64, y: f64) -> f64 {
        if self.imp().is_upright.get() { self.length() - y } else { x }
    }

    /// Room at both ends for the grip.
    fn edge() -> f64 {
        f64::from(pxf(GRIP))
    }

    fn place(&self, value: f64) -> f64 {
        Self::edge() + (value / self.most()).clamp(0.0, 1.0) * (self.length() - 2.0 * Self::edge())
    }

    fn value_at(&self, place: f64) -> f64 {
        let room = (self.length() - 2.0 * Self::edge()).max(1.0);
        let value = (place - Self::edge()) / room * self.most();
        if (value - 1.0).abs() < MAGNET { 1.0 } else { value }
    }

    // Drawing

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let own = self.imp();
        let look = look();
        let accent = if own.is_main.get() { look.primary } else { look.secondary };
        let (accent, hot, grip) = if own.is_muted.get() {
            (look.faint, look.faint, look.dim)
        } else {
            (accent, look.error, look.text)
        };
        let value = own.shown.at().clamp(0.0, self.most());
        let boost = ((value - 1.0) / (LOUDEST - 1.0)).clamp(0.0, 1.0);
        let thick = pxf(if own.is_main.get() { 8.0 } else { 6.0 } + 4.0 * own.swell.at() as f32);
        let place = self.place(value) as f32;
        let bar_end = self.place(1.0) as f32;
        let length = self.length() as f32;
        // The bar begins and ends where the grip can be, plus a bit, so that the grip never hangs in the air.
        let end = if own.is_loud.get() { bar_end } else { length };

        self.bar(snapshot, 0.0, end, thick, look.track, None);
        if place > thick {
            // A little of the heat reaches down into the bar.
            let glow = (boost > 0.0).then(|| accent.mix(hot, 0.25 + 0.5 * boost as f32));
            self.bar(snapshot, 0.0, place.min(end), thick, accent, glow);
        }
        if own.is_loud.get() {
            let room = length - bar_end;
            let pitch = room / STEPS as f32;
            for (index, step) in own.steps.iter().enumerate() {
                let far = (index as f32 + 1.0) / STEPS as f32;
                let lit = step.at() as f32;
                let tall = thick + (pxf(32.0) - thick) * far;
                // Steps wait at a part of their height and jump up when it is their turn.
                let tall = tall * (0.4 + 0.6 * lit.max(0.0));
                let color = look.track.mix(accent.mix(hot, 0.2 + 0.8 * far), lit.clamp(0.0, 1.0));
                let middle = bar_end + pitch * (index as f32 + 0.5) + pxf(1.0);
                let half = (pitch * 0.28).min(pxf(4.0));
                self.bar(snapshot, middle - half, middle + half, tall, color, None);
            }
        }
        self.draw_grip(snapshot, place, grip.mix(hot, boost as f32 * 0.6), hot, boost as f32);
    }

    /// A rounded bar between two places. With a second color it blends into that one at its end.
    fn bar(
        &self,
        snapshot: &gtk::Snapshot,
        from: f32,
        to: f32,
        thick: f32,
        color: Color,
        end: Option<Color>,
    ) {
        let area = self.area(from, to, thick);
        let radius = area.width().min(area.height()) / 2.0 * look().corners.min(1.0);
        snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(area, radius));
        match end {
            None => snapshot.append_color(&color.rgba(1.0), &area),
            Some(end) => {
                let middle = |place: f32| {
                    let place = self.area(place, place, 0.0);
                    graphene::Point::new(place.x(), place.y())
                };
                let stops =
                    [gsk::ColorStop::new(0.4, color.rgba(1.0)), gsk::ColorStop::new(1.0, end.rgba(1.0))];
                snapshot.append_linear_gradient(&area, &middle(from), &middle(to), &stops);
            }
        }
        snapshot.pop();
    }

    fn area(&self, from: f32, to: f32, thick: f32) -> graphene::Rect {
        let (width, height) = (self.width() as f32, self.height() as f32);
        let is_upright = self.imp().is_upright.get();
        // Whole pixels on both sides, or a bar that stands still has blurred edges that change with every redraw.
        let thick = if self.imp().is_moving.get() {
            thick
        } else {
            whole(thick, if is_upright { width } else { height })
        };
        if is_upright {
            graphene::Rect::new((width - thick) / 2.0, height - to, thick, to - from)
        } else {
            graphene::Rect::new(from, (height - thick) / 2.0, to - from, thick)
        }
    }

    fn draw_grip(&self, snapshot: &gtk::Snapshot, place: f32, color: Color, hot: Color, boost: f32) {
        let own = self.imp();
        let look = look();
        let grown = 1.0 + 0.14 * own.grip.at() as f32;
        // Upright sliders have a wide grip like those on a mixing desk.
        let (long, wide) = if own.is_upright.get() {
            (7.0, 28.0)
        } else if own.is_main.get() {
            (9.0, 18.0)
        } else {
            (8.0, 16.0)
        };
        // Among the steps it becomes the tallest of them.
        let steep = (boost * 8.0).min(1.0);
        let (long, wide) = (long + (3.5 - long) * steep, wide + (32.0 - wide) * steep);
        let half = pxf(long) * grown;
        let area = self.area(place - half, place + half, pxf(wide) * grown);
        let radius = area.width().min(area.height()) / 2.0 * look.corners.min(1.0);
        let shape = gsk::RoundedRect::from_rect(area, radius);
        if boost > 0.0 && !own.is_muted.get() {
            snapshot.append_outset_shadow(
                &shape,
                &hot.rgba(0.55 * boost),
                0.0,
                0.0,
                pxf(1.0),
                pxf(12.0) * boost,
            );
        }
        // Cuts the grip out of the bar, which makes it stand in front of it.
        let gap = pxf(3.0);
        let outline =
            gsk::RoundedRect::from_rect(area.inset_r(-gap, -gap), radius + gap * look.corners.min(1.0));
        if self.state_flags().contains(gtk::StateFlags::FOCUS_VISIBLE) {
            let ring = look.secondary.rgba(1.0);
            snapshot.append_border(&outline, &[pxf(2.0); 4], &[ring; 4]);
        }
        snapshot.push_rounded_clip(&shape);
        snapshot.append_color(&color.rgba(1.0), &area);
        snapshot.pop();
    }
}

/// The closest whole size that leaves as many whole pixels on one side as on the other.
pub fn whole(size: f32, room: f32) -> f32 {
    room - 2.0 * ((room - size) / 2.0).round()
}

/// Half the size of the grip.
const GRIP: f32 = 9.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_lie_on_whole_pixels() {
        assert_eq!([whole(9.7, 41.0), whole(9.7, 42.0), whole(7.3, 41.0)], [9.0, 10.0, 7.0]);
    }

    #[test]
    fn steps_cover_everything_above_100_percent() {
        // Without a window there is nothing to draw on, but the numbers have to add up.
        let lit = |value: f64| {
            let steps = (value - 1.0) / (LOUDEST - 1.0) * STEPS as f64;
            (0..STEPS).filter(|index| steps - *index as f64 >= 1.0).count()
        };
        assert_eq!((lit(1.0), lit(LOUDEST)), (0, STEPS));
    }
}
