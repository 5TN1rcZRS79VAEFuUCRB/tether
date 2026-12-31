//! A picture that moves made as small as an emoji has to be: they come from
//! the web with hundreds of pictures, each larger than a phone's display shows
//! them.

use std::io::Cursor;

use gif::{ColorOutput, DecodeOptions, DisposalMethod, Encoder, Frame, MemoryLimit, Repeat};
use image_webp::WebPDecoder;

use crate::{
    error::{Error, Result},
    shape,
};

/// How long it may be in the end.
const MOST: usize = 512 * 1024;
/// A GIF that isn't larger than this stays as it is. So does a WebP, up to
/// what's allowed: it has all colours and soft edges, which a GIF hasn't.
const SMALL: u32 = 160;
const SMALL_WEBP: u32 = crate::own::LARGEST_SIDE;
/// How large to make it, and for how many hundredths of a second each picture
/// stays at least: the best first, until one is short enough.
const TRIES: [(u32, u32); 6] = [(128, 6), (128, 9), (112, 10), (96, 12), (80, 15), (64, 20)];
/// Each picture, and all of them together: what's more than that is refused
/// before anybody has waited for it.
const LARGEST: u64 = 1 << 24;
const MOST_PIXELS: u64 = 600_000_000;
/// The most memory for reading one.
const MEMORY: u32 = 256 << 20;
/// As far as two colours can be apart and still look the same.
const ALIKE: u8 = 6;

/// One of its pictures, with four bytes for each pixel, and how many
/// hundredths of a second it stays.
#[derive(Clone)]
struct Picture {
    pixels: Vec<u8>,
    stays: u32,
}

/// The same GIF or WebP, or a small GIF of it.
pub(crate) fn moving(bytes: &[u8]) -> Result<Vec<u8>> {
    let webp = shape::kind_of(bytes) == Some("image/webp");
    let (width, height) = shape::size_of(bytes).ok_or_else(unreadable)?;
    if width.max(height) <= if webp { SMALL_WEBP } else { SMALL } && bytes.len() <= MOST {
        return Ok(bytes.to_vec());
    }
    let mut size = fitting((width, height), TRIES[0].0);
    let mut pictures = if webp { read_webp(bytes, size) } else { read(bytes, size) }.ok_or_else(unreadable)??;
    // What it would come to, going by the last one.
    let mut expected = 0.0;
    let mut last = TRIES[0];
    for (side, stays) in TRIES {
        let share = f64::from(side * side) / f64::from(last.0 * last.0) * f64::from(last.1) / f64::from(stays);
        if expected * share > MOST as f64 * 1.3 {
            continue;
        }
        let smaller = fitting(size, side);
        if smaller != size {
            for picture in &mut pictures {
                picture.pixels = scaled(&picture.pixels, size, smaller);
            }
            size = smaller;
        }
        let written = write(size, &thinned(&pictures, stays)).ok_or_else(unreadable)?;
        if written.len() <= MOST {
            return Ok(written);
        }
        (expected, last) = (written.len() as f64, (side, stays));
    }
    Err(too_long())
}

/// All the pictures of one that moves in a single large one, for an app to
/// show one after the other.
pub struct Sheet {
    /// How large each is.
    pub width: u32,
    pub height: u32,
    /// As many as that stand beside each other, the next ones under them. After
    /// each there's a clear pixel, to the right and below, so that nothing of
    /// its neighbours shows when it's drawn in another size.
    pub across: u32,
    /// Four bytes for each pixel: red, green and blue, and how much of it is
    /// there, which they're multiplied with already.
    pub pixels: Vec<u8>,
    /// How many thousandths of a second each stays.
    pub stays: Vec<u32>,
}

/// How long the pixels of a sheet may be: phones show several of them at once.
const LONGEST_SHEET: f64 = 12e6;

/// Each picture of a GIF or WebP as large as fits into a square with this
/// side; smaller if there are very many. `None`: it doesn't move, or can't be
/// read.
pub fn sheet(bytes: &[u8], side: u32) -> Option<Sheet> {
    if !shape::moves(bytes) {
        return None;
    }
    let webp = shape::kind_of(bytes) == Some("image/webp");
    let many = if webp {
        WebPDecoder::new(Cursor::new(bytes)).ok()?.num_frames() as usize
    } else {
        shape::gif_frames(bytes, usize::MAX)
    };
    let mut size = fitting(shape::size_of(bytes)?, side.max(1));
    let room = |(width, height): (u32, u32)| (width as usize + 1, height as usize + 1);
    let (wide, high) = room(size);
    let share = LONGEST_SHEET / (many * wide * high * 4) as f64;
    if share < 1.0 {
        size = fitting(size, ((f64::from(size.0.max(size.1)) * share.sqrt()) as u32).max(1));
    }
    let pictures = if webp { read_webp(bytes, size) } else { read(bytes, size) }?.ok()?;
    // About as high as it's wide: no display draws one that's very long.
    let (wide, high) = room(size);
    let across =
        ((pictures.len() * high) as f64 / wide as f64).sqrt().ceil().clamp(1.0, pictures.len() as f64) as usize;
    let mut pixels = vec![0; pictures.len().div_ceil(across) * high * across * wide * 4];
    for (number, picture) in pictures.iter().enumerate() {
        let (left, top) = (number % across * wide, number / across * high);
        for (line, row) in picture.pixels.chunks_exact(size.0 as usize * 4).enumerate() {
            let there = &mut pixels[((top + line) * across * wide + left) * 4..][..row.len()];
            for (there, [colours @ .., alpha]) in there.as_chunks_mut::<4>().0.iter_mut().zip(row.as_chunks::<4>().0) {
                let part = |colour: u8| ((u16::from(colour) * u16::from(*alpha) + 127) / 255) as u8;
                *there = [part(colours[0]), part(colours[1]), part(colours[2]), *alpha];
            }
        }
    }
    let stays = pictures.iter().map(|picture| picture.stays * 10).collect();
    Some(Sheet { width: size.0, height: size.1, across: across as u32, pixels, stays })
}

fn unreadable() -> Error {
    Error::Invalid("That picture can't be read.".into())
}

fn too_large() -> Error {
    Error::Invalid("That picture is too large for an emoji.".into())
}

fn too_long() -> Error {
    Error::Invalid("That's too long for an emoji. Choose something shorter.".into())
}

/// As large as fits into a square with this side, but no larger than it is.
fn fitting((width, height): (u32, u32), side: u32) -> (u32, u32) {
    let longer = width.max(height);
    if longer <= side {
        return (width, height);
    }
    let fit = |length: u32| ((length * side + longer / 2) / longer).max(1);
    (fit(width), fit(height))
}

/// Whether so many pictures with so many pixels each can be read.
fn allowed(pixels: u64, many: usize) -> Result<()> {
    if pixels > LARGEST {
        Err(too_large())
    } else if pixels * many as u64 > MOST_PIXELS {
        Err(too_long())
    } else {
        Ok(())
    }
}

/// All its pictures as they're seen, in this size. `None`: it's damaged from
/// the start; what's there up to a damaged one counts.
fn read(bytes: &[u8], size: (u32, u32)) -> Option<Result<Vec<Picture>>> {
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::RGBA);
    options.set_memory_limit(MemoryLimit::Bytes(std::num::NonZeroU64::new(MEMORY.into())?));
    let mut decoder = options.read_info(bytes).ok()?;
    let (width, height) = (usize::from(decoder.width()), usize::from(decoder.height()));
    let whole = (width as u64) * (height as u64);
    let many = shape::gif_frames(bytes, usize::MAX);
    if let Err(error) = allowed(whole, many) {
        return Some(Err(error));
    }
    let mut canvas = vec![0; width * height * 4];
    let mut pictures = Vec::new();
    while pictures.len() < many
        && let Ok(Some(frame)) = decoder.read_next_frame()
    {
        let before = (frame.dispose == DisposalMethod::Previous).then(|| canvas.clone());
        let (left, top) = (usize::from(frame.left), usize::from(frame.top));
        let row = usize::from(frame.width) * 4;
        let shown = row.min(width.saturating_sub(left) * 4);
        let lines = || (top..height).zip(0..usize::from(frame.height));
        for (line, from) in lines().filter(|_| shown > 0) {
            let there = &mut canvas[(line * width + left) * 4..][..shown];
            for (pixel, new) in
                there.as_chunks_mut::<4>().0.iter_mut().zip(frame.buffer.get(from * row..)?.as_chunks::<4>().0)
            {
                if new[3] != 0 {
                    pixel.copy_from_slice(new);
                }
            }
        }
        // As browsers have it: next to none means nobody thought about it.
        let stays = if frame.delay <= 1 { 10 } else { u32::from(frame.delay) };
        pictures.push(Picture { pixels: scaled(&canvas, (width as u32, height as u32), size), stays });
        match frame.dispose {
            DisposalMethod::Background => {
                for (line, _) in lines().filter(|_| shown > 0) {
                    canvas[(line * width + left) * 4..][..shown].fill(0);
                }
            }
            DisposalMethod::Previous => canvas = before?,
            _ => {}
        }
    }
    (!pictures.is_empty()).then_some(Ok(pictures))
}

/// The same for a WebP.
fn read_webp(bytes: &[u8], size: (u32, u32)) -> Option<Result<Vec<Picture>>> {
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).ok()?;
    decoder.set_memory_limit(MEMORY as usize);
    let from = decoder.dimensions();
    if !decoder.is_animated() {
        return None;
    }
    let many = decoder.num_frames();
    if let Err(error) = allowed(u64::from(from.0) * u64::from(from.1), many as usize) {
        return Some(Err(error));
    }
    let mut there = vec![0; decoder.output_buffer_size()?];
    let mut pictures = Vec::new();
    // When the last one goes, in thousandths of a second: hundredths alone
    // would have it all go faster or slower.
    let (mut time, mut told) = (0_u64, 0);
    for _ in 0..many {
        let Ok(stays) = decoder.read_frame(&mut there) else { break };
        time += if stays <= 10 { 100 } else { u64::from(stays) };
        let stays = (time / 10 - told) as u32;
        told = time / 10;
        let pixels = if decoder.has_alpha() {
            scaled(&there, from, size)
        } else {
            let whole: Vec<u8> = there.as_chunks::<3>().0.iter().flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect();
            scaled(&whole, from, size)
        };
        pictures.push(Picture { pixels, stays });
    }
    (!pictures.is_empty()).then_some(Ok(pictures))
}

/// The pixels in another size, each the mean of those it stands for.
fn scaled(pixels: &[u8], from: (u32, u32), to: (u32, u32)) -> Vec<u8> {
    if from == to {
        return pixels.to_vec();
    }
    // Which ones go into each along a side, and how much of the first and
    // the last.
    let shares = |from: u32, to: u32| -> Vec<(usize, Vec<f32>)> {
        let step = from as f32 / to as f32;
        (0..to)
            .map(|at| {
                let (start, end) = (at as f32 * step, ((at + 1) as f32 * step).min(from as f32));
                let first = start as usize;
                let last = (end.ceil() as usize).clamp(first + 1, from as usize);
                let share = |one: usize| (end.min(one as f32 + 1.0) - start.max(one as f32)).max(0.0) / (end - start);
                (first, (first..last).map(share).collect())
            })
            .collect()
    };
    let (across, down) = (shares(from.0, to.0), shares(from.1, to.1));
    // What can be seen through counts less, colours included.
    let mut rows: Vec<[f32; 4]> = Vec::with_capacity((to.0 * from.1) as usize);
    for row in pixels.chunks_exact(from.0 as usize * 4) {
        rows.extend(across.iter().map(|(first, shares)| {
            let mut sum = [0.0; 4];
            for (pixel, share) in row[first * 4..].as_chunks::<4>().0.iter().zip(shares) {
                let alpha = f32::from(pixel[3]) * share;
                (0..3).for_each(|colour| sum[colour] += f32::from(pixel[colour]) * alpha);
                sum[3] += alpha;
            }
            sum
        }));
    }
    let mut done = Vec::with_capacity((to.0 * to.1 * 4) as usize);
    for (first, shares) in down {
        for column in 0..to.0 as usize {
            let mut sum = [0.0; 4];
            for (line, share) in shares.iter().enumerate() {
                let there = rows[(first + line) * to.0 as usize + column];
                (0..4).for_each(|part| sum[part] += there[part] * share);
            }
            let whole = |value: f32| value.round().clamp(0.0, 255.0) as u8;
            done.extend((0..3).map(|colour| if sum[3] > 0.0 { whole(sum[colour] / sum[3]) } else { 0 }));
            done.push(whole(sum[3]));
        }
    }
    done
}

/// Those that stay for that long at least, with the time of what's left out.
fn thinned(pictures: &[Picture], least: u32) -> Vec<Picture> {
    let mut kept: Vec<Picture> = Vec::new();
    for picture in pictures {
        match kept.last_mut() {
            Some(last) if last.stays < least => last.stays += picture.stays,
            _ => kept.push(picture.clone()),
        }
    }
    kept
}

fn write((width, height): (u32, u32), pictures: &[Picture]) -> Option<Vec<u8>> {
    let (width, height) = (u16::try_from(width).ok()?, u16::try_from(height).ok()?);
    // A pixel is there or it isn't.
    let mut pictures = pictures.to_vec();
    for pixel in pictures.iter_mut().flat_map(|picture| picture.pixels.as_chunks_mut::<4>().0) {
        if pixel[3] < 128 {
            pixel.fill(0);
        } else {
            pixel[3] = 255;
        }
    }
    // As long as nothing vanishes, only what's new has to be drawn.
    let goes = |(before, now): (&Picture, &Picture)| {
        before
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(now.pixels.as_chunks::<4>().0)
            .any(|(before, now)| before[3] > now[3])
    };
    // Going round, the first one comes after the last on a clean slate.
    let grows = !pictures.iter().zip(&pictures[1..]).any(goes);
    let mut frames: Vec<Frame> = Vec::new();
    let mut shown = vec![0; pictures.first()?.pixels.len()];
    for Picture { mut pixels, stays } in pictures {
        let stays = u16::try_from(stays).unwrap_or(u16::MAX);
        let mut part = (0, 0, width, height);
        if grows {
            part = new_part(&mut shown, &mut pixels, width);
            if part.2 == 0 {
                // Nothing new: the last one stays longer.
                if let Some(last) = frames.last_mut() {
                    last.delay = last.delay.saturating_add(stays);
                    continue;
                }
                part = (0, 0, 1, 1);
            }
            pixels = cut(&pixels, width, part);
        }
        let mut frame = Frame::from_rgba_speed(part.2, part.3, &mut pixels, 10);
        (frame.left, frame.top, frame.delay) = (part.0, part.1, stays);
        frame.dispose = if grows { DisposalMethod::Keep } else { DisposalMethod::Background };
        frames.push(frame);
    }
    let mut bytes = Vec::new();
    let mut encoder = Encoder::new(&mut bytes, width, height, &[]).ok()?;
    if frames.len() > 1 {
        encoder.set_repeat(Repeat::Infinite).ok()?;
    }
    for frame in &frames {
        encoder.write_frame(frame).ok()?;
    }
    drop(encoder);
    Some(bytes)
}

/// Leaves in `pixels` only what isn't `shown` already, which it's added to.
/// The part of the picture that has any: left, top, width, height.
fn new_part(shown: &mut [u8], pixels: &mut [u8], width: u16) -> (u16, u16, u16, u16) {
    let (mut left, mut top, mut right, mut bottom) = (u16::MAX, u16::MAX, 0, 0);
    for (at, (shown, new)) in shown.as_chunks_mut::<4>().0.iter_mut().zip(pixels.as_chunks_mut::<4>().0).enumerate() {
        if shown[3] == new[3] && (0..3).all(|colour| shown[colour].abs_diff(new[colour]) <= ALIKE) {
            new.fill(0);
            continue;
        }
        shown.copy_from_slice(new);
        let (x, y) = ((at % usize::from(width)) as u16, (at / usize::from(width)) as u16);
        (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1));
    }
    (left.min(right), top.min(bottom), right.saturating_sub(left), bottom.saturating_sub(top))
}

fn cut(pixels: &[u8], width: u16, (left, top, wide, high): (u16, u16, u16, u16)) -> Vec<u8> {
    let bytes = |pixels: u16| usize::from(pixels) * 4;
    pixels
        .chunks_exact(bytes(width))
        .skip(usize::from(top))
        .take(usize::from(high))
        .flat_map(|row| &row[bytes(left)..][..bytes(wide)])
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLEAR: [u8; 4] = [0; 4];

    /// One whose pictures are drawn by `pixel` (which picture, across, down),
    /// each new altogether.
    fn drawn(
        (width, height): (u16, u16),
        pictures: u16,
        delay: u16,
        dispose: DisposalMethod,
        pixel: impl Fn(u16, u16, u16) -> [u8; 4],
    ) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, width, height, &[]).unwrap();
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for number in 0..pictures {
            let mut pixels: Vec<u8> = (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .flat_map(|(x, y)| pixel(number, x, y))
                .collect();
            let mut frame = Frame::from_rgba_speed(width, height, &mut pixels, 10);
            (frame.delay, frame.dispose) = (delay, dispose);
            encoder.write_frame(&frame).unwrap();
        }
        drop(encoder);
        bytes
    }

    fn size(bytes: &[u8]) -> (u32, u32) {
        shape::size_of(bytes).unwrap()
    }

    fn pictures(bytes: &[u8]) -> Vec<Picture> {
        read(bytes, size(bytes)).unwrap().unwrap()
    }

    /// The pixel there, on a picture with this many in a row.
    fn at(picture: &Picture, wide: u32, x: u32, y: u32) -> [u8; 4] {
        picture.pixels[((y * wide + x) * 4) as usize..][..4].try_into().unwrap()
    }

    fn near(a: [u8; 4], b: [u8; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 24)
    }

    #[test]
    fn it_fits_and_never_grows() {
        for (from, side, to) in [
            ((480, 270), 128, (128, 72)),
            ((100, 300), 128, (43, 128)),
            ((1000, 1), 64, (64, 1)),
            ((50, 20), 64, (50, 20)),
        ] {
            assert_eq!(fitting(from, side), to);
        }
    }

    #[test]
    fn a_small_one_stays_as_it_is() {
        let small = drawn((120, 90), 3, 5, DisposalMethod::Keep, |number, x, _| [number as u8 * 80, x as u8, 9, 255]);
        assert_eq!(moving(&small).unwrap(), small);
    }

    #[test]
    fn a_large_one_is_made_small() {
        // A ball that goes across a sky, 2 seconds long.
        let ball =
            |number: u16, x: u16, y: u16| (x as i32 - i32::from(number) * 10 - 40).pow(2) + (y as i32 - 135).pow(2);
        let large = drawn((480, 270), 40, 5, DisposalMethod::Keep, |number, x, y| {
            if ball(number, x, y) < 30 * 30 { [250, 60, 40, 255] } else { [40, 90, (120 + y / 4) as u8, 255] }
        });
        let small = moving(&large).unwrap();
        assert!(small.len() <= MOST && small.len() < large.len(), "{} of {}", small.len(), large.len());
        assert_eq!(size(&small), (128, 72));
        assert!(small.windows(11).any(|what| what == b"NETSCAPE2.0"), "it goes on and on");
        let small = pictures(&small);
        assert_eq!(small.iter().map(|picture| picture.stays).sum::<u32>(), 200);
        // The ball is where it was at that time.
        let mut time = 0;
        for picture in &small {
            let x = 40 + time / 5 * 10;
            assert!(near(at(picture, 128, x * 128 / 480, 36), [250, 60, 40, 255]), "after {time}");
            assert!(near(at(picture, 128, 127, 2), [40, 90, 122, 255]));
            time += picture.stays;
        }
        // Not more pictures than one can see.
        assert!(small.iter().rev().skip(1).all(|picture| picture.stays >= TRIES[0].1));
    }

    #[test]
    fn what_vanishes_leaves_nothing_behind() {
        // A bar that goes down, with nothing around it.
        for dispose in [DisposalMethod::Background, DisposalMethod::Previous] {
            let bar = drawn((400, 400), 8, 10, dispose, |number, x, y| {
                if y / 50 == number && (100..300).contains(&x) { [20, 200, 90, 255] } else { CLEAR }
            });
            let small = moving(&bar).unwrap();
            assert_eq!(size(&small), (128, 128));
            let small = pictures(&small);
            assert_eq!(small.len(), 8);
            for (number, picture) in (0..).zip(&small) {
                for row in 0..8 {
                    let pixel = at(picture, 128, 64, row * 16 + 8);
                    let there = if row == number { [20, 200, 90, 255] } else { CLEAR };
                    assert!(near(pixel, there), "{dispose:?} {number} {row}: {pixel:?}");
                }
                assert_eq!(at(picture, 128, 10, number * 16 + 8), CLEAR);
            }
        }
    }

    #[test]
    fn what_was_there_before_comes_back() {
        // A box in front of a meadow, here and then there.
        let (green, red) = ([0, 160, 60, 255], [200, 30, 30, 255]);
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, 200, 200, &[]).unwrap();
        for (left, wide, colour, dispose) in [
            (0, 200, green, DisposalMethod::Keep),
            (0, 100, red, DisposalMethod::Previous),
            (100, 100, red, DisposalMethod::Previous),
        ] {
            let mut frame = Frame::from_rgba_speed(wide, 200, &mut colour.repeat(usize::from(wide) * 200), 10);
            (frame.left, frame.delay, frame.dispose) = (left, 20, dispose);
            encoder.write_frame(&frame).unwrap();
        }
        drop(encoder);
        let small = pictures(&moving(&bytes).unwrap());
        assert_eq!(small.len(), 3);
        for (picture, there) in small.iter().zip([[green, green], [red, green], [green, red]]) {
            for (x, colour) in [20, 100].into_iter().zip(there) {
                assert!(near(at(picture, 128, x, 64), colour), "{:?} at {x}", at(picture, 128, x, 64));
            }
        }
    }

    #[test]
    fn one_that_is_hard_to_make_short_gets_smaller() {
        // Nothing but noise, which can't be written shorter than it is.
        let noise = |side: u16, pictures: u16, delay: u16| {
            let mut bits = 1_u32;
            let mut next = || {
                bits ^= bits << 13;
                bits ^= bits >> 17;
                bits ^= bits << 5;
                bits as u8
            };
            let palette: Vec<u8> =
                (0..=255).flat_map(|colour: u8| [colour, colour.wrapping_mul(37), !colour]).collect();
            let mut bytes = Vec::new();
            let mut encoder = Encoder::new(&mut bytes, side, side, &palette).unwrap();
            for _ in 0..pictures {
                let pixels: Vec<u8> = (0..u32::from(side) * u32::from(side)).map(|_| next()).collect();
                let mut frame = Frame::from_indexed_pixels(side, side, pixels, None);
                frame.delay = delay;
                encoder.write_frame(&frame).unwrap();
            }
            drop(encoder);
            bytes
        };
        for side in [200, 150] {
            let small = moving(&noise(side, 60, 6)).unwrap();
            assert!(small.len() <= MOST, "{}", small.len());
            assert!((TRIES[5].0..TRIES[0].0).contains(&size(&small).0), "{:?}", size(&small));
            assert_eq!(pictures(&small).iter().map(|picture| picture.stays).sum::<u32>(), 360);
        }
        let error = moving(&noise(170, 180, 20)).unwrap_err();
        assert!(error.to_string().contains("too long"), "{error}");
    }

    #[test]
    fn those_that_go_too_quickly_are_left_out() {
        let all = [6, 6, 3, 3, 3, 10].into_iter().zip(0..);
        let all: Vec<Picture> = all.map(|(stays, number)| Picture { pixels: vec![number; 4], stays }).collect();
        let kept: Vec<_> = thinned(&all, 6).into_iter().map(|picture| (picture.pixels[0], picture.stays)).collect();
        assert_eq!(kept, [(0, 6), (1, 6), (2, 6), (4, 13)]);
    }

    #[test]
    fn a_pixel_is_there_or_it_isnt() {
        let pixels = [[90, 0, 0, 0], [90, 0, 0, 127], [90, 0, 0, 128], [90, 0, 0, 255]].concat();
        let there = pictures(&write((4, 1), &[Picture { pixels, stays: 9 }]).unwrap());
        assert_eq!(there[0].pixels.as_chunks::<4>().0, [CLEAR, CLEAR, [90, 0, 0, 255], [90, 0, 0, 255]]);
    }

    #[test]
    fn what_stays_as_it_is_is_written_once() {
        // Nothing for a while, then a bar, and later another one below.
        let bars = |number| [0, 0, 1, 1, 1, 2, 2][usize::from(number)];
        let colour = |bar: u16| [20 + bar as u8 * 100, 200, 90, 255];
        let large = drawn((400, 400), 7, 10, DisposalMethod::Keep, |number, x, y| {
            if y / 100 < bars(number) && x < 200 { colour(y / 100) } else { CLEAR }
        });
        let small = moving(&large).unwrap();
        let there = pictures(&small);
        assert_eq!(there.iter().map(|picture| picture.stays).collect::<Vec<_>>(), [20, 30, 20]);
        for (picture, bars) in there.iter().zip(0..) {
            for bar in 0..4 {
                let pixel = at(picture, 128, 30, u32::from(bar) * 32 + 16);
                assert!(near(pixel, if bar < bars { colour(bar) } else { CLEAR }), "{bar} of {bars}: {pixel:?}");
            }
        }
        // Each has only what's new in it.
        let mut options = DecodeOptions::new();
        options.set_color_output(ColorOutput::Indexed);
        let mut decoder = options.read_info(&small[..]).unwrap();
        let mut parts = Vec::new();
        while let Some(frame) = decoder.read_next_frame().unwrap() {
            parts.push((frame.left, frame.top, frame.width, frame.height));
        }
        assert_eq!(parts, [(0, 0, 1, 1), (0, 0, 64, 32), (0, 32, 64, 32)]);
    }

    #[test]
    fn what_would_take_minutes_is_refused_at_once() {
        // As large as that, with next to nothing in it.
        let gif = |side: u16, pictures: u16| {
            let mut bytes = Vec::new();
            let mut encoder = Encoder::new(&mut bytes, side, side, &[0, 0, 0]).unwrap();
            for _ in 0..pictures {
                encoder.write_frame(&Frame::from_indexed_pixels(1, 1, vec![0], None)).unwrap();
            }
            drop(encoder);
            bytes
        };
        for (file, why) in [
            (gif(4097, 2), "too large"),
            (gif(4096, 36), "too long"),
            (gif(500, 2401), "too long"),
            (webp_on(4097, 8, true, 2, 50), "too large"),
            (webp_on(4096, 8, true, 36, 50), "too long"),
        ] {
            let error = moving(&file).unwrap_err().to_string();
            assert!(error.contains(why), "{error}");
        }
        assert!(sheet(&gif(500, 2401), 40).is_none());
        assert_eq!(sheet(&gif(500, 3), 40).unwrap().stays.len(), 3);
    }

    /// The same as a WebP: half of it can be seen through, and each picture is
    /// one more piece of it.
    fn webp(side: u32, pictures: u8, stays: u32) -> Vec<u8> {
        webp_on(side, side, true, pictures, stays)
    }

    /// In the corner of something larger, or with nothing `clear`.
    fn webp_on(large: u32, side: u32, clear: bool, pictures: u8, stays: u32) -> Vec<u8> {
        let chunk = |name: &[u8; 4], what: &[u8]| {
            let mut chunk = [name.as_slice(), &(what.len() as u32).to_le_bytes(), what].concat();
            chunk.resize(chunk.len().next_multiple_of(2), 0);
            chunk
        };
        let three = |number: u32| number.to_le_bytes()[..3].to_vec();
        let flags = if clear { 0x12 } else { 2 };
        let mut whole = chunk(b"VP8X", &[vec![flags, 0, 0, 0], three(large - 1), three(large - 1)].concat());
        whole.extend(chunk(b"ANIM", &[0; 6]));
        for number in 0..pictures {
            let alpha = |at: u32| clear.then_some(if at / side < side / 2 { 255 } else { 0 });
            let pixels: Vec<u8> = (0..side * side)
                .flat_map(|at| [number.wrapping_mul(20), 90, 200].into_iter().chain(alpha(at)))
                .collect();
            let kind = if clear { image_webp::ColorType::Rgba8 } else { image_webp::ColorType::Rgb8 };
            let mut one = Vec::new();
            image_webp::WebPEncoder::new(&mut one).encode(&pixels, side, side, kind).unwrap();
            // Behind its own head: without that there's only the picture.
            let head = [three(0), three(0), three(side - 1), three(side - 1), three(stays), vec![0b10]].concat();
            whole.extend(chunk(b"ANMF", &[&head, &one[12..]].concat()));
        }
        [b"RIFF".as_slice(), &(whole.len() as u32 + 4).to_le_bytes(), b"WEBP", &whole].concat()
    }

    #[test]
    fn a_webp_that_moves_is_made_small_as_well() {
        let small = webp(SMALL_WEBP, 3, 40);
        assert!(shape::moves(&small));
        assert_eq!(moving(&small).unwrap(), small, "as good as it is");
        let large = webp(600, 10, 85);
        let small = moving(&large).unwrap();
        assert_eq!((shape::kind_of(&small), size(&small)), (Some("image/gif"), (128, 128)));
        assert!(shape::moves(&small));
        let small = pictures(&small);
        assert_eq!(small.iter().map(|picture| picture.stays).sum::<u32>(), 85, "it takes as long");
        for (number, picture) in (0..).zip(&small) {
            assert!(near(at(picture, 128, 64, 20), [number * 20, 90, 200, 255]), "{number}");
            assert_eq!(at(picture, 128, 64, 100), CLEAR);
        }
        // One with nothing to see through.
        let whole = pictures(&moving(&webp_on(600, 600, false, 3, 100)).unwrap());
        assert_eq!(whole.len(), 3);
        for (number, picture) in (0..).zip(&whole) {
            assert!([20, 100].iter().all(|y| near(at(picture, 128, 64, *y), [number * 20, 90, 200, 255])), "{number}");
        }
        assert!(moving(&large[..large.len() / 2]).is_ok(), "what there is of it");
        assert!(moving(&large[..60]).is_err());
    }

    #[test]
    fn a_sheet_has_all_of_its_pictures() {
        // Each its own colour above, and nothing below.
        let colour = |number: u32| [(number % 8) as u8 * 30, 200, 90, 255];
        let gif = drawn(
            (60, 40),
            7,
            4,
            DisposalMethod::Background,
            |number, _, y| {
                if y < 20 { colour(number.into()) } else { CLEAR }
            },
        );
        let there = |sheet: &Sheet, number: u32, x: u32, y: u32| -> [u8; 4] {
            let wide = sheet.across * (sheet.width + 1);
            let (left, top) = (number % sheet.across * (sheet.width + 1), number / sheet.across * (sheet.height + 1));
            sheet.pixels[(((top + y) * wide + left + x) * 4) as usize..][..4].try_into().unwrap()
        };
        let small = sheet(&gif, 30).unwrap();
        assert_eq!((small.width, small.height, small.across), (30, 20, 3));
        assert_eq!(small.pixels.len(), 3 * 31 * 3 * 21 * 4);
        assert_eq!(small.stays, [40; 7]);
        for number in 0..7 {
            for (x, y) in [(0, 0), (29, 9), (15, 5)] {
                assert!(near(there(&small, number, x, y), colour(number)), "{number} at {x} {y}");
            }
            for (x, y) in [(30, 0), (0, 10), (29, 19), (12, 20)] {
                assert_eq!(there(&small, number, x, y), CLEAR, "{number} at {x} {y}");
            }
        }
        assert_eq!(sheet(&gif, 500).unwrap().width, 60, "never larger than it is");
        // What's half there has half of its colours.
        let webp = sheet(&webp(41, 3, 55), 40).unwrap();
        assert_eq!((webp.width, webp.stays), (40, vec![50, 60, 50]));
        let edge = webp.pixels.as_chunks::<4>().0.iter().find(|pixel| pixel[3] > 0 && pixel[3] < 255).unwrap();
        assert!(edge[2].abs_diff((200 * u16::from(edge[3]) / 255) as u8) <= 1, "{edge:?}");
        // With very many they're smaller.
        let long = sheet(&drawn((150, 150), 180, 4, DisposalMethod::Keep, |number, _, _| colour(number.into())), 150);
        let long = long.unwrap();
        assert!((120..145).contains(&long.width) && long.pixels.len() < 13_000_000, "{}", long.width);
        assert_eq!(long.stays.len(), 180);
        assert_eq!(
            (long.across, long.pixels.len()),
            (14, 14 * 13 * ((long.width + 1) * (long.width + 1) * 4) as usize)
        );
        // One that doesn't move has none.
        assert!(sheet(&drawn((20, 20), 1, 4, DisposalMethod::Keep, |_, _, _| colour(1)), 20).is_none());
        assert!(sheet(b"\x89PNG\r\n\x1a\n", 20).is_none());
    }

    #[test]
    fn no_time_at_all_is_a_tenth_of_a_second() {
        let gif = |delay| sheet(&drawn((9, 9), 2, delay, DisposalMethod::Keep, |n, _, _| [n as u8 * 99, 0, 0, 255]), 9);
        assert_eq!([0, 1, 2].map(|delay| gif(delay).unwrap().stays), [[100; 2], [100; 2], [20; 2]]);
        assert_eq!([0, 10, 20].map(|stays| sheet(&webp(9, 2, stays), 9).unwrap().stays), [[100; 2], [100; 2], [20; 2]]);
    }

    #[test]
    fn a_damaged_one_is_as_long_as_it_can_be_read() {
        let whole = drawn((200, 200), 6, 10, DisposalMethod::Keep, |number, x, y| {
            [number as u8 * 40, (x / 40) as u8 * 40, (y / 40) as u8 * 40, 255]
        });
        let half = pictures(&moving(&whole[..whole.len() / 2]).unwrap()).len();
        assert!((1..6).contains(&half), "{half}");
        for bytes in [&whole[..13], &whole[..40], b"GIF89a", b"", b"\x89PNG\r\n\x1a\n"] {
            assert!(moving(bytes).is_err());
        }
    }
}
