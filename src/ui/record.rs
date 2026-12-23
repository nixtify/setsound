//! The cover of what is playing, as a record, as a disc or as a plain picture.
//!
//! The record and the disc turn while something plays. The arm of the record swings over it and follows the song from
//! the edge to the label.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};

use super::{
    art::{self, Art, HUB, LABEL, SPINDLE},
    look, motion,
    motion::Spring,
    widgets::{icon_path, px, pxf},
};
use crate::config::Cover;

/// In degrees per second. A real record is faster, but nobody could make out the cover then.
const TURNS: f64 = 40.0;
/// How quickly the motor gets going. After about three times one part of a second it runs at full speed.
const MOTOR: f64 = 2.6;
/// The springs of buttons are too quick for something heavy.
const HEAVY: f64 = 0.4;

/// Where the arm is fixed, as seen from the middle of the record and measured in its radius.
const PIVOT: (f64, f64) = (0.97, -0.85);
const ARM: f64 = 1.05;
/// How far its shadow reaches.
const SHADE: f64 = 1.08;
/// Half the width that record and arm need together, also in radii.
const BREADTH: f64 = 1.08;

mod imp {
    use super::*;

    /// Something that is drawn anew only when its description changes.
    pub type Drawn = RefCell<Option<((Cover, i32, String), gdk::Texture)>>;

    /// A cover, once more as it lies on the record.
    #[derive(Default)]
    pub struct Layer {
        pub art: RefCell<Option<Rc<Art>>>,
        pub round: Drawn,
    }

    #[derive(Default)]
    pub struct Record {
        pub style: Cell<Cover>,
        pub now: Layer,
        /// What was there before, for as long as it takes to fade.
        pub before: Layer,
        pub fade: Spring,
        pub base: Drawn,
        pub shade: Drawn,
        pub is_playing: Cell<bool>,
        /// How much of the song is over.
        pub progress: Cell<f64>,
        pub speed: Cell<f64>,
        pub angle: Cell<f64>,
        /// How far the arm is on the record.
        pub arm: Spring,
        pub is_moving: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Record {
        const NAME: &'static str = "SetsoundRecord";
        type Type = super::Record;
        type ParentType = gtk::Widget;

        fn class_init(class: &mut Self::Class) {
            class.set_css_name("record");
            class.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for Record {
        fn constructed(&self) {
            self.parent_constructed();
            self.fade.jump(1.0);
            self.obj().set_overflow(gtk::Overflow::Visible);
            self.obj().connect_map(|record| record.settle());
        }
    }

    impl WidgetImpl for Record {
        fn measure(&self, orientation: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            // On a low window it makes room for everything else.
            let least = if orientation == gtk::Orientation::Vertical { 72.0 } else { 120.0 };
            (px(least), px(super::LARGEST), -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            self.obj().draw(snapshot);
        }
    }
}

/// The size of a cover in the largest window, so that none has to be larger.
pub const LARGEST: f32 = 320.0;

glib::wrapper! {
    pub struct Record(ObjectSubclass<imp::Record>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Record {
    pub fn new() -> Self {
        glib::Object::builder().property("hexpand", true).property("vexpand", true).build()
    }

    pub fn set_style(&self, style: Cover) {
        if self.imp().style.replace(style) != style {
            self.settle();
        }
    }

    pub fn set_playing(&self, is_playing: bool) {
        if self.imp().is_playing.replace(is_playing) != is_playing {
            self.move_on();
        }
    }

    /// Moves the arm. Says nothing about whether something plays.
    pub fn set_progress(&self, progress: f64) {
        let own = self.imp();
        if own.progress.replace(progress) != progress
            && !own.is_moving.get()
            && own.style.get() == Cover::Record
        {
            self.queue_draw();
        }
    }

    pub fn set_art(&self, art: Option<Rc<Art>>) {
        let own = self.imp();
        let is_same = match (&*own.now.art.borrow(), &art) {
            (Some(now), Some(art)) => Rc::ptr_eq(now, art),
            (None, None) => true,
            _ => false,
        };
        if is_same {
            return;
        }
        own.before.art.replace(own.now.art.replace(art));
        own.before.round.replace(own.now.round.take());
        own.fade.jump(0.0);
        self.move_on();
    }

    /// The theme has changed, and with it perhaps whether things move.
    pub fn redraw(&self) {
        self.queue_draw();
        self.move_on();
    }

    fn turns(&self) -> bool {
        let own = self.imp();
        own.is_playing.get() && is_round(own.style.get())
    }

    /// Goes to where everything belongs without any movement.
    fn settle(&self) {
        let own = self.imp();
        let playing = f64::from(u8::from(own.is_playing.get()));
        own.fade.jump(1.0);
        own.arm.jump(playing);
        own.speed.set(playing);
        self.forget_before();
        self.queue_draw();
        if self.turns() {
            self.move_on();
        }
    }

    fn forget_before(&self) {
        self.imp().before.art.take();
        self.imp().before.round.take();
    }

    fn move_on(&self) {
        let own = self.imp();
        if !look().animations {
            let playing = f64::from(u8::from(own.is_playing.get()));
            own.fade.jump(1.0);
            own.arm.jump(playing);
            self.forget_before();
            self.queue_draw();
        } else if self.is_mapped() && !own.is_moving.replace(true) {
            motion::run(self, |record, seconds| {
                let own = record.imp();
                if !look().animations {
                    own.is_moving.set(false);
                    record.settle();
                    return false;
                }
                let playing = f64::from(u8::from(own.is_playing.get()));
                let speed = own.speed.get();
                let speed = speed + (playing - speed) * (1.0 - (-seconds * MOTOR).exp());
                own.speed.set(if (playing - speed).abs() < 0.004 { playing } else { speed });
                // After a pause there is no picture for a while, and nothing may jump.
                own.angle.set((own.angle.get() + own.speed.get() * TURNS * seconds.min(0.1)) % 360.0);
                let mut moves = own.arm.step(playing, seconds * HEAVY, 0.25);
                if own.fade.step(1.0, seconds * HEAVY, 0.0) {
                    moves = true;
                } else {
                    record.forget_before();
                }
                moves |= is_round(own.style.get()) && own.speed.get() > 0.0;
                moves &= record.is_mapped();
                own.is_moving.set(moves);
                moves
            });
        }
    }

    // Drawing

    fn draw(&self, snapshot: &gtk::Snapshot) {
        let (width, height) = (f64::from(self.width()), f64::from(self.height()));
        match self.imp().style.get() {
            Cover::Record => {
                let radius = (width / 2.0 / BREADTH).min(height / 2.0).floor();
                self.draw_record(
                    snapshot,
                    (width / 2.0 - radius * (BREADTH - 1.0)).round(),
                    (height / 2.0).round(),
                    radius,
                );
            }
            Cover::Disc => {
                let radius = (width.min(height) / 2.0).floor();
                self.draw_disc(snapshot, (width / 2.0).round(), (height / 2.0).round(), radius);
            }
            Cover::Rounded | Cover::Square => {
                let side = width.min(height).floor();
                self.draw_square(
                    snapshot,
                    ((width - side) / 2.0).round(),
                    ((height - side) / 2.0).round(),
                    side,
                );
            }
        }
    }

    fn draw_record(&self, snapshot: &gtk::Snapshot, x: f64, y: f64, radius: f64) {
        let own = self.imp();
        let look = look();
        self.draw_shade(snapshot, x, y, radius);
        let base = self.drawn(&own.base, radius, &format!("{}{}", look.vinyl, look.text), |size| {
            Some(art::vinyl(size, look.vinyl, look.gloss))
        });
        put(snapshot, base.as_ref(), x, y, radius);
        self.draw_turning(snapshot, x, y, radius * LABEL, SPINDLE / LABEL);
        self.draw_arm(snapshot, x, y, radius);
    }

    fn draw_disc(&self, snapshot: &gtk::Snapshot, x: f64, y: f64, radius: f64) {
        self.draw_shade(snapshot, x, y, radius);
        self.draw_turning(snapshot, x, y, radius, HUB);
        let look = look();
        let gloss = self.drawn(&self.imp().base, radius, &look.gloss.to_string(), |size| {
            Some(art::gloss(size, look.gloss))
        });
        put(snapshot, gloss.as_ref(), x, y, radius);
    }

    fn draw_shade(&self, snapshot: &gtk::Snapshot, x: f64, y: f64, radius: f64) {
        let shade =
            self.drawn(&self.imp().shade, radius * SHADE, "", |size| Some(art::shade(size, 1.0 / SHADE)));
        // Light comes from above.
        put(snapshot, shade.as_ref(), x, y + f64::from(pxf(2.0)), radius * SHADE);
    }

    fn draw_turning(&self, snapshot: &gtk::Snapshot, x: f64, y: f64, radius: f64, hole: f64) {
        let own = self.imp();
        let look = look();
        snapshot.save();
        snapshot.translate(&point(x, y));
        snapshot.rotate(own.angle.get() as f32);
        self.draw_layers(snapshot, |layer| {
            let art = layer.art.borrow();
            // The address of the picture is enough to tell it from others, as long as it is kept.
            let what = art.as_ref().map_or(look.primary.to_string(), |art| format!("{:p}", Rc::as_ptr(art)));
            let round = self.drawn(&layer.round, radius, &what, |size| match &*art {
                Some(art) => art.round(size, hole),
                None => Some(art::paper(size, look.primary, look.gloss, hole)),
            });
            put(snapshot, round.as_ref(), 0.0, 0.0, radius);
        });
        snapshot.restore();
    }

    fn draw_square(&self, snapshot: &gtk::Snapshot, x: f64, y: f64, side: f64) {
        let look = look();
        let area = graphene::Rect::new(x as f32, y as f32, side as f32, side as f32);
        let shape = gsk::RoundedRect::from_rect(
            area,
            if self.imp().style.get() == Cover::Rounded { pxf(18.0) } else { 0.0 },
        );
        shadow(snapshot, &shape);
        snapshot.push_rounded_clip(&shape);
        self.draw_layers(snapshot, |layer| match &*layer.art.borrow() {
            Some(art) => snapshot.append_scaled_texture(&art.picture, gsk::ScalingFilter::Trilinear, &area),
            None => {
                snapshot.append_color(&look.track.rgba(1.0), &area);
                snapshot.save();
                let size = side as f32 * 0.4;
                snapshot.translate(&point(x + side * 0.3, y + side * 0.3));
                snapshot.scale(size / 24.0, size / 24.0);
                let note = gsk::Path::parse(icon_path("music")).expect("icon paths are valid");
                snapshot.append_stroke(&note, &round_stroke(1.4), &look.dim.rgba(1.0));
                snapshot.restore();
            }
        });
        snapshot.pop();
    }

    /// Draws what is there now over what was there before.
    fn draw_layers(&self, snapshot: &gtk::Snapshot, draw: impl Fn(&imp::Layer)) {
        let own = self.imp();
        let fade = own.fade.at().clamp(0.0, 1.0);
        if fade < 1.0 {
            draw(&own.before);
            snapshot.push_opacity(fade);
            draw(&own.now);
            snapshot.pop();
        } else {
            draw(&own.now);
        }
    }

    /// Makes a round picture again only if it is about something else than last time.
    fn drawn(
        &self,
        place: &imp::Drawn,
        radius: f64,
        what: &str,
        draw: impl FnOnce(i32) -> Option<gdk::Texture>,
    ) -> Option<gdk::Texture> {
        let size = (radius * 2.0 * f64::from(self.scale_factor())).round() as i32;
        let style = self.imp().style.get();
        if let Some((_, texture)) = place
            .borrow()
            .as_ref()
            .filter(|((for_style, wide, is), _)| (*for_style, *wide, is.as_str()) == (style, size, what))
        {
            return Some(texture.clone());
        }
        let texture = if size > 0 { draw(size) } else { None };
        place.replace(texture.clone().map(|texture| ((style, size, what.into()), texture)));
        texture
    }

    fn draw_arm(&self, snapshot: &gtk::Snapshot, x: f64, y: f64, radius: f64) {
        let own = self.imp();
        let look = look();
        let on = own.arm.at();
        // From the first groove to the last one. It rests right beside the record.
        let place = 0.95 - (0.95 - LABEL - 0.05) * own.progress.get().clamp(0.0, 1.0);
        let angle = angle_of_arm(1.12) + (angle_of_arm(place) - angle_of_arm(1.12)) * on;
        let line = |from: f64, to: f64, thick: f64, color: gdk::RGBA| {
            let path = gsk::PathBuilder::new();
            path.move_to((from * radius) as f32, 0.0);
            path.line_to((to * radius) as f32, 0.0);
            snapshot.append_stroke(&path.to_path(), &round_stroke((thick * radius) as f32), &color);
        };
        let metal = look.dim.mix(look.text, 0.35).rgba(1.0);
        let dark = look.vinyl.mix(look.gloss, 0.16).rgba(1.0);
        snapshot.save();
        snapshot.translate(&point(x + PIVOT.0 * radius, y + PIVOT.1 * radius));
        let foot = circle(0.0, 0.0, radius * 0.1);
        fill(snapshot, &foot, &dark);
        snapshot.rotate(angle.to_degrees() as f32);
        line(-0.08, ARM - 0.08, 0.026, metal);
        line(ARM - 0.12, ARM - 0.02, 0.075, metal);
        fill(snapshot, &circle(0.0, 0.0, radius * 0.045), &metal);
        snapshot.restore();
    }
}

/// Only what is round turns.
fn is_round(style: Cover) -> bool {
    matches!(style, Cover::Record | Cover::Disc)
}

/// The direction of the arm whose needle is that far from the middle of the record.
fn angle_of_arm(place: f64) -> f64 {
    let away = PIVOT.0.hypot(PIVOT.1);
    let to_middle = (-PIVOT.1).atan2(-PIVOT.0);
    let between = (away * away + ARM * ARM - place * place) / (2.0 * away * ARM);
    to_middle - between.clamp(-1.0, 1.0).acos()
}

fn point(x: f64, y: f64) -> graphene::Point {
    graphene::Point::new(x as f32, y as f32)
}

fn circle(x: f64, y: f64, radius: f64) -> gsk::RoundedRect {
    let side = radius as f32 * 2.0;
    let area = graphene::Rect::new((x - radius) as f32, (y - radius) as f32, side, side);
    gsk::RoundedRect::from_rect(area, radius as f32)
}

fn fill(snapshot: &gtk::Snapshot, shape: &gsk::RoundedRect, color: &gdk::RGBA) {
    snapshot.push_rounded_clip(shape);
    snapshot.append_color(color, shape.bounds());
    snapshot.pop();
}

fn shadow(snapshot: &gtk::Snapshot, shape: &gsk::RoundedRect) {
    snapshot.append_outset_shadow(shape, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.3), 0.0, pxf(2.0), 0.0, pxf(10.0));
}

fn put(snapshot: &gtk::Snapshot, texture: Option<&gdk::Texture>, x: f64, y: f64, radius: f64) {
    if let Some(texture) = texture {
        snapshot.append_texture(texture, circle(x, y, radius).bounds());
    }
}

fn round_stroke(width: f32) -> gsk::Stroke {
    let stroke = gsk::Stroke::new(width);
    stroke.set_line_cap(gsk::LineCap::Round);
    stroke.set_line_join(gsk::LineJoin::Round);
    stroke
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_needle_lands_where_it_should() {
        for place in [1.12, 0.95, 0.7] {
            let angle = angle_of_arm(place);
            let (x, y) = (PIVOT.0 + ARM * angle.cos(), PIVOT.1 + ARM * angle.sin());
            assert!((x.hypot(y) - place).abs() < 0.001);
            // It comes from the right, and never reaches beyond the room it has.
            assert!(x > 0.0 && x + 0.04 < 2.0 * BREADTH - 1.0);
        }
    }
}
