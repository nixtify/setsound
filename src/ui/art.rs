//! Pictures for the player: covers, and the records they lie on.

use std::{cell::RefCell, collections::HashMap, f64::consts::PI, rc::Rc};

use gtk::{
    gdk,
    gdk_pixbuf::{Colorspace, InterpType, Pixbuf},
    glib,
    prelude::*,
};

use super::{App, widgets::background};
use crate::{cover, theme::Color};

/// The hole in the middle of a record and of a disc, as a part of the radius.
pub const SPINDLE: f64 = 0.022;
pub const HUB: f64 = 0.2;
/// The label of a record is larger than in reality, because it carries the cover.
pub const LABEL: f64 = 0.62;

/// A cover that is ready to be drawn.
pub struct Art {
    pixels: Pixbuf,
    pub picture: gdk::Texture,
    /// Nothing but its light.
    pub glow: gdk::Texture,
}

impl Art {
    fn new(cover: cover::Cover) -> Self {
        let pixbuf = |pixels: Vec<u8>, size: u32| {
            let size = size as i32;
            Pixbuf::from_bytes(
                &glib::Bytes::from_owned(pixels),
                Colorspace::Rgb,
                true,
                8,
                size,
                size,
                size * 4,
            )
        };
        let pixels = pixbuf(cover.pixels, cover.size);
        Self { picture: texture(&pixels), glow: texture(&pixbuf(cover.glow, cover.glow_size)), pixels }
    }

    /// The cover as a circle of some pixels, with a hole in the middle.
    pub fn round(&self, size: i32, hole: f64) -> Option<gdk::Texture> {
        let picture = self.pixels.scale_simple(size, size, InterpType::Bilinear)?;
        let mut pixels = picture.read_pixel_bytes().to_vec();
        cut(&mut pixels, size, hole);
        Some(from_pixels(pixels, size))
    }
}

fn texture(picture: &Pixbuf) -> gdk::Texture {
    from_pixels(picture.read_pixel_bytes().to_vec(), picture.width())
}

fn from_pixels(pixels: Vec<u8>, size: i32) -> gdk::Texture {
    let line = size as usize * 4;
    gdk::MemoryTexture::new(size, size, gdk::MemoryFormat::R8g8b8a8, &glib::Bytes::from_owned(pixels), line)
        .upcast()
}

/// Goes through all pixels of a square with their distance from the middle, in pixels, and their angle.
fn each(pixels: &mut [u8], size: i32, mut paint: impl FnMut(&mut [u8; 4], f64, f64)) {
    let middle = f64::from(size) / 2.0;
    for (index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (index % size as usize, index / size as usize);
        let (x, y) = (x as f64 + 0.5 - middle, y as f64 + 0.5 - middle);
        paint(pixel, x.hypot(y), y.atan2(x));
    }
}

/// How much of a pixel lies within a circle.
fn inside(radius: f64, away: f64) -> f64 {
    (radius - away + 0.5).clamp(0.0, 1.0)
}

fn cut(pixels: &mut [u8], size: i32, hole: f64) {
    let radius = f64::from(size) / 2.0;
    each(pixels, size, |pixel, away, _| {
        let seen = inside(radius, away) * (1.0 - inside(radius * hole, away));
        pixel[3] = (f64::from(pixel[3]) * seen).round() as u8;
    });
}

/// Makes a picture out of a color and an opacity for every place.
fn painted(size: i32, color: impl Fn(f64, f64) -> (Color, f64)) -> gdk::Texture {
    let mut pixels = vec![0; (size * size * 4) as usize];
    each(&mut pixels, size, |pixel, away, angle| {
        let (color, opacity) = color(away, angle);
        let [red, green, blue] = color.parts();
        *pixel = [red, green, blue, (opacity.clamp(0.0, 1.0) * 255.0).round() as u8];
    });
    from_pixels(pixels, size)
}

/// The shadow of something round whose radius is that part of the picture. Drawn once, because blurring it again for
/// every turn of the record would be most of the work.
pub fn shade(size: i32, part: f64) -> gdk::Texture {
    let end = f64::from(size) / 2.0;
    let start = end * part;
    painted(size, |away, _| {
        let left = ((end - away) / (end - start)).clamp(0.0, 1.0);
        (Color::BLACK, 0.32 * left * left)
    })
}

/// Two bright cones on opposite sides, as light lies on something round and shiny.
fn shine(angle: f64, at: f64, sharp: i32) -> f64 {
    (angle - at).cos().abs().powi(sharp)
}

/// A black record without its label. It looks the same from all sides, so it does not have to turn.
pub fn vinyl(size: i32, base: Color, light: Color) -> gdk::Texture {
    let radius = f64::from(size) / 2.0;
    painted(size, |away, angle| {
        let part = away / radius;
        // Fine grooves, and a few smooth rings between the songs.
        let is_smooth = part > 0.965
            || part < LABEL + 0.03
            || [0.73, 0.85].iter().any(|ring| (part - ring).abs() < 0.006);
        let groove = if is_smooth { 0.0 } else { (away * PI / 1.7).sin() * 0.5 + 0.5 };
        let shine = shine(angle, -PI / 4.0, 26) * 0.26 + shine(angle, PI / 5.0, 60) * 0.1;
        let rim = 0.22 * (1.0 - ((radius - 1.5 - away).abs() / 1.2).min(1.0));
        let bright = 0.035 + groove * 0.05 + shine * (0.55 + 0.45 * groove) + rim;
        (base.mix(light, bright as f32), inside(radius, away))
    })
}

/// The light on a disc, and the clear ring in its middle. It lies above the cover and does not turn.
pub fn gloss(size: i32, light: Color) -> gdk::Texture {
    let radius = f64::from(size) / 2.0;
    let hub = radius * HUB;
    painted(size, |away, angle| {
        let seen = inside(radius, away) * (1.0 - inside(radius * 0.07, away));
        let shine = shine(angle, -PI / 4.0, 14) * 0.3 + shine(angle, PI / 5.0, 40) * 0.16;
        let edge = |at: f64| 0.35 * (1.0 - ((away - at).abs() / 1.2).min(1.0));
        let clear = inside(hub, away) * 0.14;
        let edges = edge(hub) + edge(radius - 1.0) + edge(radius * 0.13);
        (light, (shine + clear + edges).min(0.7) * seen)
    })
}

/// What lies on a record that has no cover: plain paper that catches a little light, so that one can see it turn.
pub fn paper(size: i32, color: Color, light: Color, hole: f64) -> gdk::Texture {
    let radius = f64::from(size) / 2.0;
    painted(size, |away, angle| {
        let line = 0.3 * (1.0 - ((away - radius * 0.8).abs() / 1.0).min(1.0));
        let mark = shine(angle, 0.0, 10) * 0.28;
        let seen = inside(radius, away) * (1.0 - inside(radius * hole, away));
        (color.mix(light, (line + mark) as f32), seen)
    })
}

/// How far the search for a cover is.
pub enum Found {
    Loading,
    Nothing,
    Art(Rc<Art>),
}

/// The covers of everything that plays right now, by address.
#[derive(Default)]
pub struct Covers(RefCell<HashMap<String, Wanted>>);

struct Wanted {
    size: i32,
    /// Nothing until the search is over, which can also find nothing.
    found: Option<Option<Rc<Art>>>,
}

impl Covers {
    pub fn find(&self, address: &str) -> Found {
        match self.0.borrow().get(address).map(|wanted| &wanted.found) {
            _ if address.is_empty() => Found::Nothing,
            Some(Some(Some(art))) => Found::Art(Rc::clone(art)),
            Some(Some(None)) => Found::Nothing,
            Some(None) | None => Found::Loading,
        }
    }

    /// Loads what is missing or too small with that many pixels, and calls `done` after every cover. All others are forgotten.
    pub fn want(app: &Rc<App>, addresses: &[&str], size: i32, done: fn(&Rc<App>)) {
        let mut covers = app.covers.0.borrow_mut();
        covers.retain(|address, _| addresses.contains(&address.as_str()));
        for address in addresses.iter().filter(|address| !address.is_empty()) {
            if covers.get(*address).is_some_and(|wanted| wanted.size >= size) {
                continue;
            }
            // Until a larger one is there, the smaller one stays.
            let found = covers.remove(*address).and_then(|wanted| wanted.found);
            covers.insert((*address).into(), Wanted { size, found });
            let (wanted, address, app) = (address.to_string(), address.to_string(), Rc::clone(app));
            background(
                move || cover::load(&wanted, size.unsigned_abs()),
                move |cover| {
                    if let Some(wanted) = app.covers.0.borrow_mut().get_mut(&address)
                        && wanted.size == size
                    {
                        wanted.found = Some(cover.flatten().map(|cover| Rc::new(Art::new(cover))));
                    }
                    done(&app);
                },
            );
        }
    }
}
