//! Loads the cover of what is playing.
//!
//! The address comes from another program and the picture from anywhere, so nothing about them is trusted. All of this
//! can take seconds, so `load` belongs on another thread.

use std::{cell::Cell, fs::File, io::Read, ops::Range, rc::Rc, time::Duration};

use gtk::{
    gdk_pixbuf::{InterpType, Pixbuf, PixbufLoader},
    glib,
    prelude::*,
};
use ureq::{
    Agent,
    tls::{RootCerts, TlsConfig},
};

/// Bigger files are no covers.
const HEAVIEST: usize = 10 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(10);
const REDIRECTS: u32 = 3;
/// A small file can claim to be a huge picture. Formats that cannot shrink while they are read need 4 bytes for each of
/// these.
const MOST_PIXELS: i64 = 36_000_000;
const LARGEST: u32 = 4096;
/// What goes to the decoder at once. It can stop between two of them.
const PIECE: usize = 64 * 1024;
const GLOW: usize = 8;

pub struct Cover {
    pub size: u32,
    /// Red, green, blue and opacity of every pixel. The picture is a square, cut out of the middle.
    pub pixels: Vec<u8>,
    /// The same as nothing but soft light, for a background. It has no holes.
    pub glow: Vec<u8>,
    pub glow_size: u32,
}

/// Loads a cover from a file, from the web or out of the address itself. It waits for all of that.
pub fn load(url: &str, size: u32) -> Option<Cover> {
    if !(1..=LARGEST).contains(&size) {
        return None;
    }
    let picture = square(&decode(&fetch(url)?, i32::try_from(size).ok()?)?, i32::try_from(size).ok()?)?;
    let pixels = pixels(&picture)?;
    let average = average(pixels.as_chunks().0.iter()).unwrap_or_default();
    Some(Cover { size, glow: glow(&pixels, size as usize, average), glow_size: GLOW as u32, pixels })
}

fn fetch(url: &str) -> Option<Vec<u8>> {
    let (scheme, rest) = url.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "file" => read(url),
        "http" | "https" => download(url),
        "data" => unpack(rest),
        _ => None,
    }
}

fn read(url: &str) -> Option<Vec<u8>> {
    let (path, host) = glib::filename_from_uri(url).ok()?;
    if host.is_some_and(|host| !host.is_empty() && host != "localhost") {
        return None;
    }
    // Opening a pipe would wait for somebody to write into it.
    if !path.metadata().ok()?.is_file() {
        return None;
    }
    let mut data = Vec::new();
    File::open(path).ok()?.take(HEAVIEST as u64 + 1).read_to_end(&mut data).ok()?;
    (data.len() <= HEAVIEST).then_some(data)
}

/// Goes through the proxy of the environment, if there is one, and trusts whom the system trusts.
fn download(url: &str) -> Option<Vec<u8>> {
    let agent: Agent = Agent::config_builder()
        .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
        .timeout_global(Some(PATIENCE))
        .max_redirects(REDIRECTS)
        .user_agent(concat!("setsound/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut answer = agent.get(url).call().ok()?;
    answer.body_mut().with_config().limit(HEAVIEST as u64).read_to_vec().ok()
}

/// Takes a picture out of what follows "data:".
fn unpack(rest: &str) -> Option<Vec<u8>> {
    let (kind, text) = rest.split_once(',')?;
    let kind = kind.to_ascii_lowercase();
    // Four letters stand for three bytes, and every letter can be written as three.
    if !kind.starts_with("image/") || !kind.ends_with(";base64") || text.len() > HEAVIEST * 4 {
        return None;
    }
    let text = glib::Uri::unescape_string(text, None)?;
    let data = glib::base64_decode(&text);
    (!data.is_empty() && data.len() <= HEAVIEST).then_some(data)
}

fn decode(data: &[u8], size: i32) -> Option<Pixbuf> {
    let loader = PixbufLoader::new();
    let is_fine = Rc::new(Cell::new(false));
    let verdict = Rc::clone(&is_fine);
    // This comes before there is any memory for the picture.
    loader.connect_size_prepared(move |loader, width, height| {
        let wanted = shrunk(width, height, size);
        verdict.set(wanted.is_some());
        // No size at all makes the decoder give up.
        let (width, height) = wanted.unwrap_or_default();
        loader.set_size(width, height);
    });
    let is_read = data.chunks(PIECE).all(|piece| loader.write(piece).is_ok());
    // It has to be closed in any case, or it complains.
    let is_whole = loader.close().is_ok();
    if !(is_read && is_whole && is_fine.get()) {
        return None;
    }
    let picture = loader.pixbuf()?;
    Some(picture.apply_embedded_orientation().unwrap_or(picture))
}

/// The size at which the shorter side is just long enough. It never grows, because a picture that is very long and thin
/// would become gigantic.
fn shrunk(width: i32, height: i32, size: i32) -> Option<(i32, i32)> {
    let short = width.min(height);
    if short < 1 || i64::from(width) * i64::from(height) > MOST_PIXELS {
        return None;
    }
    if short <= size {
        return Some((width, height));
    }
    let scaled = |side: i32| i32::try_from(i64::from(side) * i64::from(size) / i64::from(short)).ok();
    Some((scaled(width)?, scaled(height)?))
}

/// Cuts a square out of the middle and gives it the size that is wanted.
fn square(picture: &Pixbuf, size: i32) -> Option<Pixbuf> {
    let (width, height) = (picture.width(), picture.height());
    let side = width.min(height);
    let middle = picture.new_subpixbuf((width - side) / 2, (height - side) / 2, side, side);
    if side == size { Some(middle) } else { middle.scale_simple(size, size, InterpType::Bilinear) }
}

/// Every pixel with its opacity and without gaps between the lines.
fn pixels(picture: &Pixbuf) -> Option<Vec<u8>> {
    let (width, parts) =
        (usize::try_from(picture.width()).ok()?, usize::try_from(picture.n_channels()).ok()?);
    let (line, height) =
        (usize::try_from(picture.rowstride()).ok()?, usize::try_from(picture.height()).ok()?);
    if picture.bits_per_sample() != 8 || parts < 3 || line < width * parts {
        return None;
    }
    let data = picture.read_pixel_bytes();
    let mut pixels = Vec::with_capacity(width * height * 4);
    for row in data.chunks(line).take(height) {
        for pixel in row.get(..width * parts)?.chunks_exact(parts) {
            pixels.extend_from_slice(&[pixel[0], pixel[1], pixel[2], pixel.get(3).copied().unwrap_or(255)]);
        }
    }
    (pixels.len() == width * height * 4).then_some(pixels)
}

/// The average color of pixels. Those that nobody can see do not count.
fn average<'a>(pixels: impl Iterator<Item = &'a [u8; 4]>) -> Option<[f64; 3]> {
    let mut sum = [0.0; 3];
    let mut weight = 0.0;
    for pixel in pixels {
        let opacity = f64::from(pixel[3]);
        weight += opacity;
        for (sum, part) in sum.iter_mut().zip(pixel) {
            *sum += f64::from(*part) * opacity;
        }
    }
    (weight > 0.0).then(|| sum.map(|sum| sum / weight))
}

/// Shrinks the picture to a few spots and lets them run into each other. Empty spots take the color of the whole.
fn glow(pixels: &[u8], size: usize, whole: [f64; 3]) -> Vec<u8> {
    let part = |index: usize| -> Range<usize> {
        let start = index * size / GLOW;
        start..((index + 1) * size / GLOW).max(start + 1)
    };
    let mut spots = [[whole; GLOW]; GLOW];
    for (y, row) in spots.iter_mut().enumerate() {
        for (x, spot) in row.iter_mut().enumerate() {
            let lines = part(y).map(|line| &pixels[(line * size + part(x).start) * 4..][..part(x).len() * 4]);
            *spot = average(lines.flat_map(|line| line.as_chunks().0)).unwrap_or(whole);
        }
    }
    for _ in 0..2 {
        spots = blurred(&spots);
    }
    spots.iter().flatten().flat_map(|[r, g, b]| [*r, *g, *b, 255.0]).map(|part| part.round() as u8).collect()
}

/// Mixes every spot with those around it.
fn blurred(spots: &[[[f64; 3]; GLOW]; GLOW]) -> [[[f64; 3]; GLOW]; GLOW] {
    // Beyond the edge, the picture goes on as it is there.
    let near = |index: usize| [index.saturating_sub(1), index, (index + 1).min(GLOW - 1)];
    std::array::from_fn(|y| {
        std::array::from_fn(|x| {
            std::array::from_fn(|part| {
                near(y).iter().flat_map(|y| near(x).map(|x| spots[*y][x][part])).sum::<f64>() / 9.0
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        net::TcpListener,
        path::{Path, PathBuf},
        thread,
    };

    use gtk::gdk_pixbuf::Colorspace;

    use super::*;

    const RED: [u8; 4] = [220, 30, 30, 255];
    const BLUE: [u8; 4] = [20, 40, 230, 255];

    fn paint(width: i32, height: i32, color: impl Fn(i32, i32) -> [u8; 4]) -> Pixbuf {
        let data: Vec<u8> =
            (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).fold(Vec::new(), |mut data, (x, y)| {
                data.extend(color(x, y));
                data
            });
        Pixbuf::from_bytes(&glib::Bytes::from_owned(data), Colorspace::Rgb, true, 8, width, height, width * 4)
    }

    fn file(picture: &Pixbuf, kind: &str) -> Vec<u8> {
        picture.save_to_bufferv(kind, &[]).unwrap()
    }

    fn address(kind: &str, data: &[u8]) -> String {
        format!("data:image/{kind};base64,{}", glib::base64_encode(data))
    }

    /// A folder that is gone after the test.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("setsound-cover-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn url(path: &Path) -> String {
            glib::filename_to_uri(path, None).unwrap().to_string()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_middle_is_cut_out() {
        // Red at both ends and blue in the middle.
        let wide = paint(300, 100, |x, _| if (100..200).contains(&x) { BLUE } else { RED });
        let tall = paint(100, 300, |_, y| if (100..200).contains(&y) { BLUE } else { RED });
        for picture in [wide, tall] {
            for size in [100, 40, 160] {
                let cover = load(&address("png", &file(&picture, "png")), size).unwrap();
                assert_eq!((cover.size, cover.pixels.len()), (size, (size * size * 4) as usize));
                let middle = ((size / 2 * size + size / 2) * 4) as usize;
                assert_eq!(cover.pixels[middle..middle + 4], BLUE);
            }
        }
    }

    #[test]
    fn pictures_shrink_but_never_grow() {
        assert_eq!(shrunk(4000, 4000, 200), Some((200, 200)));
        assert_eq!(shrunk(1000, 500, 100), Some((200, 100)));
        assert_eq!(shrunk(50, 60, 100), Some((50, 60)));
        assert_eq!(shrunk(1, 30_000, 100), Some((1, 30_000)));
        assert_eq!(shrunk(30_000, 30_000, 100), None);
        assert_eq!(shrunk(i32::MAX, i32::MAX, 100), None);
        assert_eq!(shrunk(0, 10, 100), None);
        assert_eq!(shrunk(-5, 10, 100), None);
    }

    #[test]
    fn small_and_transparent_pictures_work() {
        let dot = load(&address("png", &file(&paint(1, 1, |_, _| RED), "png")), 3).unwrap();
        assert_eq!(dot.pixels, RED.repeat(9));
        let nothing = load(&address("png", &file(&paint(9, 9, |_, _| [0; 4]), "png")), 9).unwrap();
        assert!(nothing.pixels.chunks(4).all(|pixel| pixel[3] == 0));
        assert!(nothing.glow.chunks(4).all(|pixel| pixel[3] == 255));
        // What is invisible has no say in the color.
        let half = paint(20, 20, |x, _| if x < 10 { [0, 255, 0, 0] } else { RED });
        assert_eq!(load(&address("png", &file(&half, "png")), 20).unwrap().glow, RED.repeat(64));
    }

    #[test]
    fn the_glow_is_soft() {
        let halves = paint(80, 80, |x, _| if x < 40 { [0, 0, 0, 255] } else { [255, 255, 255, 255] });
        let cover = load(&address("png", &file(&halves, "png")), 80).unwrap();
        assert_eq!((cover.glow_size, cover.glow.len()), (8, 8 * 8 * 4));
        let row: Vec<u8> = cover.glow.chunks(4).take(8).map(|pixel| pixel[0]).collect();
        assert!(row.is_sorted() && row[0] == 0 && row[7] == 255);
        assert!(row.windows(2).all(|pair| pair[1] - pair[0] < 100), "{row:?}");
        for size in [1, 5, 9] {
            assert_eq!(load(&address("png", &file(&halves, "png")), size).unwrap().glow.len(), 256);
        }
    }

    #[test]
    fn bad_addresses_are_refused() {
        let folder = Folder::new("bad");
        let png = file(&paint(4, 4, |_, _| RED), "png");
        std::fs::write(folder.0.join("a.png"), &png).unwrap();
        let path = folder.0.join("a.png").display().to_string();
        let encoded = glib::base64_encode(&png);
        for url in [
            "",
            ":",
            "cover.png",
            &path,
            &format!("ftp://{path}"),
            &format!("resource://{path}"),
            &format!("file://example.org{path}"),
            &format!("file://{path}.missing"),
            "file:",
            "file://",
            "file:///",
            "file:///dev/zero",
            "file:///%00",
            "http://",
            "https://:::",
            "http://\n",
            "data:",
            "data:,",
            "data:image/png;base64,",
            "data:image/png;base64,%00%zz",
            "data:image/png;base64,!!!!",
            &format!("data:image/png,{encoded}"),
            &format!("data:text/html;base64,{encoded}"),
        ] {
            assert!(load(url, 16).is_none(), "{url}");
        }
        assert!(load(&format!("FILE://{path}"), 16).is_some());
        assert!(load(&format!("data:image/png;base64,{}", encoded.replace('=', "%3D")), 16).is_some());
        assert!(load(&format!("file://{path}"), 0).is_none());
        assert!(load(&format!("file://{path}"), u32::MAX).is_none());
    }

    #[test]
    fn a_pipe_does_not_block() {
        let folder = Folder::new("pipe");
        let path = folder.0.join("pipe.png");
        assert!(std::process::Command::new("mkfifo").arg(&path).status().unwrap().success());
        assert!(load(&Folder::url(&path), 16).is_none());
    }

    #[test]
    fn files_with_odd_names_work() {
        let folder = Folder::new("odd");
        let path = folder.0.join("Grüße & 100% #1.jpg");
        std::fs::write(&path, file(&paint(64, 64, |_, _| BLUE), "jpeg")).unwrap();
        let color = load(&Folder::url(&path), 16).unwrap().glow;
        assert!(color.iter().zip(BLUE).all(|(is, was)| is.abs_diff(was) < 6), "{color:?}");
    }

    #[test]
    fn damaged_pictures_are_refused() {
        let picture = paint(200, 200, |x, y| [x as u8, y as u8, (x * y) as u8, 255]);
        for kind in ["png", "jpeg", "bmp", "tiff", "ico"] {
            let picture = if kind == "ico" { picture.new_subpixbuf(0, 0, 64, 64) } else { picture.clone() };
            let data = file(&picture, kind);
            assert!(load(&address(kind, &data), 50).is_some(), "{kind}");
            // None of these may crash. Some decoders are happy with less than everything.
            for length in [1, 10, 30, 100, data.len() / 2] {
                let _ = load(&address(kind, &data[..length]), 50);
            }
            for place in 0..data.len().min(400) {
                let mut data = data.clone();
                data[place] ^= 0xff;
                let _ = load(&address(kind, &data), 50);
            }
        }
        assert!(load(&address("png", &[7; 100_000]), 50).is_none());
    }

    #[test]
    fn huge_pictures_are_refused_before_they_are_decoded() {
        // Only the beginning of a picture, which claims 60000 pixels on both sides.
        let mut png = file(&paint(4, 4, |_, _| RED), "png");
        png[16..24].copy_from_slice(&[0, 0, 0xea, 0x60, 0, 0, 0xea, 0x60]);
        let sum = checksum(&png[12..29]);
        png[29..33].copy_from_slice(&sum.to_be_bytes());
        assert!(decode(&png, 50).is_none());
        let mut bmp = file(&paint(4, 4, |_, _| RED), "bmp");
        bmp[18..26].copy_from_slice(&[0x60, 0xea, 0, 0, 0x60, 0xea, 0, 0]);
        assert!(decode(&bmp, 50).is_none());
        let gif =
            b"GIF89a\x60\xea\x60\xea\x80\0\0\0\0\0\xff\xff\xff,\0\0\0\0\x60\xea\x60\xea\0\x02\x02D\x01\0;";
        assert!(decode(gif, 50).is_none());
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="60000" height="60000"/>"#;
        assert!(decode(svg, 50).is_none());
    }

    fn checksum(data: &[u8]) -> u32 {
        !data.iter().fold(!0, |sum: u32, byte| {
            (0..8).fold(sum ^ u32::from(*byte), |sum, _| (sum >> 1) ^ (0xedb8_8320 * (sum & 1)))
        })
    }

    /// Answers every request on a port of its own, and says what it was asked.
    fn serve(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = [0; 4096];
                let length = stream.read(&mut request).unwrap();
                let _ = stream.write_all(&answer(&String::from_utf8_lossy(&request[..length])));
            }
        });
        address
    }

    fn page(data: &[u8]) -> Vec<u8> {
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len());
        [head.as_bytes(), data].concat()
    }

    #[test]
    fn covers_come_from_the_web() {
        let png = file(&paint(8, 8, |_, _| RED), "png");
        let url = serve(move |request| {
            assert!(
                request.to_lowercase().contains(concat!("user-agent: setsound/", env!("CARGO_PKG_VERSION")))
            );
            let to = |place: &str| {
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {place}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                )
            };
            match request.split(' ').nth(1).unwrap_or_default() {
                "/cover" => page(&png),
                "/moved" => to("/cover").into_bytes(),
                "/around" => to("/around").into_bytes(),
                "/file" => to("file:///etc/hostname").into_bytes(),
                "/heavy" => page(&vec![0; HEAVIEST + 1]),
                // Neither a length nor an end.
                "/endless" => [b"HTTP/1.1 200 OK\r\n\r\n".as_slice(), &vec![0; HEAVIEST * 2]].concat(),
                _ => b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
            }
        });
        assert_eq!(load(&format!("{url}/cover"), 8).unwrap().glow, RED.repeat(64));
        assert!(load(&format!("{url}/moved"), 8).is_some());
        for page in ["around", "file", "heavy", "endless", "missing"] {
            assert!(fetch(&format!("{url}/{page}")).is_none(), "{page}");
        }
    }
}
