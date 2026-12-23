//! The mute button. Its picture shows how loud it is, and crosses itself out when there is no sound.

use std::{cell::Cell, f64::consts::PI, rc::Rc};

use gtk::{Align, cairo, prelude::*};

use super::{look, motion, motion::Spring, widgets::px};

struct Picture {
    area: gtk::DrawingArea,
    listens: bool,
    volume: Cell<f64>,
    is_muted: Cell<bool>,
    is_moving: Cell<bool>,
    shown_volume: Spring,
    /// How far the line has got.
    line: Spring,
}

pub struct Mute {
    pub button: gtk::Button,
    picture: Rc<Picture>,
    name: String,
}

impl Mute {
    pub fn new(name: &str, listens: bool, is_main: bool, pressed: impl Fn() + 'static) -> Self {
        let size = px(if is_main { 26.0 } else { 23.0 });
        let area = gtk::DrawingArea::builder()
            .content_width(size)
            .content_height(size)
            .halign(Align::Center)
            .valign(Align::Center)
            .build();
        let button = gtk::Button::builder().child(&area).css_classes(["mute"]).valign(Align::Center).build();
        // After a click, the space bar still belongs to the player.
        button.set_focus_on_click(false);
        button.set_halign(Align::Center);
        if is_main {
            button.add_css_class("main");
        }
        button.connect_clicked(move |_| pressed());
        let picture = Rc::new(Picture {
            area,
            listens,
            volume: Cell::default(),
            is_muted: Cell::default(),
            is_moving: Cell::default(),
            shown_volume: Spring::default(),
            line: Spring::default(),
        });
        let drawn = Rc::downgrade(&picture);
        picture.area.set_draw_func(move |area, context, width, height| {
            if let Some(picture) = drawn.upgrade() {
                let side = f64::from(width.min(height));
                context.scale(side / 24.0, side / 24.0);
                let color = area.color();
                let (red, green, blue) = (color.red().into(), color.green().into(), color.blue().into());
                picture.draw(context, &|alpha| context.set_source_rgba(red, green, blue, alpha));
            }
        });
        let shown = Rc::downgrade(&picture);
        picture.area.connect_map(move |_| {
            if let Some(picture) = shown.upgrade() {
                picture.settle();
            }
        });
        Self { button, picture, name: name.into() }
    }

    pub fn show(&self, volume: f64, is_muted: bool) {
        let picture = &self.picture;
        picture.volume.set(volume);
        picture.is_muted.set(is_muted);
        if is_muted {
            self.button.add_css_class("off");
        } else {
            self.button.remove_css_class("off");
        }
        let words = format!("{} {} (M)", if is_muted { "Unmute" } else { "Mute" }, self.name);
        if self.button.tooltip_text().as_deref() != Some(&words) {
            self.button.set_tooltip_text(Some(&words));
            self.button.update_property(&[gtk::accessible::Property::Label(&words)]);
        }
        Picture::move_on(picture);
    }
}

impl Picture {
    fn goals(&self) -> (f64, f64) {
        let is_muted = self.is_muted.get();
        (if is_muted { 0.0 } else { self.volume.get() }, f64::from(u8::from(is_muted)))
    }

    fn settle(&self) {
        let (volume, line) = self.goals();
        self.shown_volume.jump(volume);
        self.line.jump(line);
        self.area.queue_draw();
    }

    fn move_on(picture: &Rc<Self>) {
        if !picture.area.is_mapped() || !look().animations {
            picture.settle();
        } else if !picture.is_moving.replace(true) {
            let moving = Rc::downgrade(picture);
            motion::run(&picture.area, move |_, seconds| {
                let Some(picture) = moving.upgrade() else { return false };
                let (volume, line) = picture.goals();
                let moves =
                    picture.shown_volume.step(volume, seconds, 0.0) | picture.line.step(line, seconds, 0.25);
                picture.is_moving.set(moves);
                moves
            });
        }
    }

    /// Draws on a field of 24 by 24. `ink` sets the color of the button with some opacity.
    fn draw(&self, context: &cairo::Context, ink: &dyn Fn(f64)) {
        context.set_line_cap(cairo::LineCap::Round);
        context.set_line_join(cairo::LineJoin::Round);
        context.set_line_width(1.8);
        if self.listens { self.draw_microphone(context, ink) } else { self.draw_speaker(context, ink) }
    }

    fn draw_speaker(&self, context: &cairo::Context, ink: &dyn Fn(f64)) {
        ink(1.0);
        context.move_to(3.9, 9.6);
        context.line_to(6.9, 9.6);
        context.line_to(11.1, 5.9);
        context.line_to(11.1, 18.1);
        context.line_to(6.9, 14.4);
        context.line_to(3.9, 14.4);
        context.close_path();
        let _ = context.fill_preserve();
        let _ = context.stroke();
        // One wave after the other appears. The faint ones say that it could be louder.
        let volume = self.shown_volume.at();
        let off = self.line.at();
        let on = 1.0 - off.clamp(0.0, 1.0);
        for (index, radius) in [3.6, 7.0].into_iter().enumerate() {
            let from = 0.01 + 0.5 * index as f64;
            ink(((volume - from) / 0.12).clamp(0.22, 1.0) * on);
            context.arc(12.6, 12.0, radius * on, -PI / 3.6, PI / 3.6);
            let _ = context.stroke();
        }
        // Without sound, a cross grows where the waves were.
        if off > 0.02 {
            let arm = 2.6 * off;
            ink(off.min(1.0));
            for side in [-1.0, 1.0] {
                context.move_to(17.6 - arm, 12.0 - arm * side);
                context.line_to(17.6 + arm, 12.0 + arm * side);
                let _ = context.stroke();
            }
        }
    }

    /// The capsule fills up with the volume. Without sound it is full, and a line goes through it.
    fn draw_microphone(&self, context: &cairo::Context, ink: &dyn Fn(f64)) {
        let off = self.line.at().clamp(0.0, 1.0);
        let capsule = || {
            context.new_sub_path();
            context.arc(12.0, 6.4, 3.1, PI, 0.0);
            context.arc(12.0, 11.4, 3.1, 0.0, PI);
            context.close_path();
        };
        // The gap beside the line is only possible on a layer of its own.
        context.push_group();
        let full = self.shown_volume.at().clamp(0.0, 1.0).max(off);
        if context.save().is_ok() {
            capsule();
            context.clip();
            context.rectangle(8.0, 14.5 - 11.2 * full, 8.0, 11.2 * full);
            ink(1.0);
            let _ = context.fill();
            let _ = context.restore();
        }
        ink(1.0);
        capsule();
        let _ = context.stroke();
        context.arc(12.0, 11.4, 6.4, 0.0, PI);
        context.move_to(12.0, 17.8);
        context.line_to(12.0, 20.6);
        let _ = context.stroke();
        if off > 0.02 {
            let line = |aside: f64| {
                context.move_to(4.4 + aside, 4.4 - aside);
                context.line_to(4.4 + 15.2 * off + aside, 4.4 + 15.2 * off - aside);
                let _ = context.stroke();
            };
            // Only on one side, or too little of the small drawing would be left.
            context.set_operator(cairo::Operator::Clear);
            context.set_line_width(2.4);
            line(1.45);
            context.set_operator(cairo::Operator::Over);
            context.set_line_width(1.8);
            line(0.0);
        }
        if context.pop_group_to_source().is_ok() {
            let _ = context.paint();
        }
    }
}
