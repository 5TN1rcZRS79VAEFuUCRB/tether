//! How big pictures and videos are, read from the start of the file without
//! decoding it, so apps can leave room for them before they've loaded.

/// Width and height as they're meant to be seen, the right way up.
pub fn size_of(bytes: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = png(bytes)
        .or_else(|| gif(bytes))
        .or_else(|| webp(bytes))
        .or_else(|| jpeg(bytes).and_then(|(size, turn)| Some(if turn >= 5 { (size?.1, size?.0) } else { size? })))
        .or_else(|| mp4(bytes))?;
    sensible(width, height)
}

/// What kind of picture this is, by how it starts, of those that all apps
/// can show.
pub(crate) fn kind_of(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else {
        None
    }
}

/// Anyone can claim any size: nothing that would make a chat unusable.
pub(crate) fn sensible(width: u32, height: u32) -> Option<(u32, u32)> {
    let range = 1..=50_000;
    (range.contains(&width) && range.contains(&height)).then_some((width, height))
}

/// How a JPEG has to be turned to be upright, as Exif numbers it: 1 is not
/// at all. Phones save photos sideways and note which way is up.
pub fn orientation(bytes: &[u8]) -> u8 {
    jpeg(bytes).map_or(1, |(_, turn)| turn)
}

/// Whether a picture moves: a GIF or WebP with more than one frame.
pub fn moves(bytes: &[u8]) -> bool {
    let webp = bytes.starts_with(b"RIFF") && bytes.get(8..16) == Some(b"WEBPVP8X");
    (webp && bytes.get(20).is_some_and(|flags| flags & 2 != 0)) || gif_frames(bytes, 2) == 2
}

/// How many whole frames a GIF has, up to `most`.
pub(crate) fn gif_frames(bytes: &[u8], most: usize) -> usize {
    let mut frames = 0;
    // `None`: it ends too early.
    let mut count = || {
        bytes.starts_with(b"GIF8").then_some(())?;
        // How long the table of colours is that these flags announce.
        let colours = |flags: u8| if flags & 0x80 != 0 { 3 << ((flags & 7) + 1) } else { 0 };
        let mut at = 13 + colours(*bytes.get(10)?);
        while frames < most {
            let frame = match *bytes.get(at)? {
                // Something about the next frame, or a comment.
                0x21 => {
                    at += 2;
                    0
                }
                0x2c => {
                    at += 11 + colours(*bytes.get(at + 9)?);
                    1
                }
                _ => break,
            };
            // What's in it comes in pieces, each after its length.
            loop {
                let length = usize::from(*bytes.get(at)?);
                at += 1 + length;
                if length == 0 {
                    break;
                }
            }
            frames += frame;
        }
        Some(())
    };
    count();
    frames
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

fn big16(bytes: &[u8], at: usize) -> Option<u32> {
    number(bytes, at).map(|bytes| u16::from_be_bytes(bytes).into())
}

fn big32(bytes: &[u8], at: usize) -> Option<u32> {
    number(bytes, at).map(u32::from_be_bytes)
}

fn little16(bytes: &[u8], at: usize) -> Option<u32> {
    number(bytes, at).map(|bytes| u16::from_le_bytes(bytes).into())
}

fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n").then_some(())?;
    Some((big32(bytes, 16)?, big32(bytes, 20)?))
}

fn gif(bytes: &[u8]) -> Option<(u32, u32)> {
    bytes.starts_with(b"GIF8").then_some(())?;
    Some((little16(bytes, 6)?, little16(bytes, 8)?))
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    (bytes.starts_with(b"RIFF") && bytes.get(8..12)? == b"WEBP").then_some(())?;
    match bytes.get(12..16)? {
        b"VP8X" => {
            let three = |at| number::<3>(bytes, at).map(|[a, b, c]| u32::from_le_bytes([a, b, c, 0]) + 1);
            Some((three(24)?, three(27)?))
        }
        b"VP8L" => {
            let bits = number(bytes, 21).map(u32::from_le_bytes)?;
            Some(((bits & 0x3fff) + 1, ((bits >> 14) & 0x3fff) + 1))
        }
        b"VP8 " => Some((little16(bytes, 26)? & 0x3fff, little16(bytes, 28)? & 0x3fff)),
        _ => None,
    }
}

/// The size as stored, if found, and the orientation.
#[allow(clippy::type_complexity)]
fn jpeg(bytes: &[u8]) -> Option<(Option<(u32, u32)>, u8)> {
    bytes.starts_with(&[0xff, 0xd8]).then_some(())?;
    let mut turn = None;
    let mut at = 2;
    while bytes.get(at) == Some(&0xff) {
        let Some(&kind) = bytes.get(at + 1) else { break };
        // Padding, and markers with nothing after them.
        if kind == 0xff {
            at += 1;
            continue;
        }
        if matches!(kind, 0x01 | 0xd0..=0xd7) {
            at += 2;
            continue;
        }
        let Some(length) = big16(bytes, at + 2) else { break };
        match kind {
            0xc0..=0xcf if !matches!(kind, 0xc4 | 0xc8 | 0xcc) => {
                let size = big16(bytes, at + 7).zip(big16(bytes, at + 5));
                return Some((size, turn.unwrap_or(1)));
            }
            0xe1 if turn.is_none() => {
                turn = bytes.get(at + 4..at + 2 + length as usize).and_then(exif_orientation);
            }
            // The picture itself.
            0xda => break,
            _ => {}
        }
        at += 2 + length as usize;
    }
    Some((None, turn.unwrap_or(1)))
}

fn exif_orientation(segment: &[u8]) -> Option<u8> {
    let tiff = segment.strip_prefix(b"Exif\0\0")?;
    let little = tiff.starts_with(b"II");
    let two = |at| if little { little16(tiff, at) } else { big16(tiff, at) };
    let first = if little { number(tiff, 4).map(u32::from_le_bytes)? } else { big32(tiff, 4)? } as usize;
    let entry = |index: u32| first.checked_add(2 + index as usize * 12);
    (0..two(first)?)
        .filter_map(entry)
        .find(|&at| two(at) == Some(0x0112))
        .and_then(|at| two(at + 8))
        .and_then(|turn| u8::try_from(turn).ok())
        .filter(|turn| (1..=8).contains(turn))
}

/// The boxes MP4 and QuickTime files are made of: kinds and contents.
fn boxes(mut bytes: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (length, kind) = (big32(bytes, 0)?, bytes.get(4..8)?);
        let (start, length) = match length {
            0 => (8, bytes.len()),
            1 => (16, usize::try_from(number(bytes, 8).map(u64::from_be_bytes)?).ok()?),
            length => (8, length as usize),
        };
        let content = bytes.get(start..length)?;
        bytes = &bytes[length..];
        Some((kind, content))
    })
}

fn mp4(bytes: &[u8]) -> Option<(u32, u32)> {
    (bytes.get(4..8)? == b"ftyp").then_some(())?;
    let (_, movie) = boxes(bytes).find(|(kind, _)| kind == b"moov")?;
    boxes(movie).filter(|(kind, _)| kind == b"trak").find_map(|(_, track)| {
        let (_, header) = boxes(track).find(|(kind, _)| kind == b"tkhd")?;
        // Newer headers have longer times in front.
        let matrix = if header.first()? == &1 { 52 } else { 40 };
        let (width, height) = (big32(header, matrix + 36)? >> 16, big32(header, matrix + 40)? >> 16);
        // Sound has no size.
        (width > 0 && height > 0).then_some(())?;
        // Filmed sideways: turned a quarter.
        let sideways = big32(header, matrix)? == 0 && big32(header, matrix + 4)? != 0;
        Some(if sideways { (height, width) } else { (width, height) })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg_turned(turn: Option<u8>) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8];
        if let Some(turn) = turn {
            bytes.extend([0xff, 0xe1, 0, 34]);
            bytes.extend(b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0");
            bytes.extend([turn, 0, 0, 0, 0, 0, 0]);
        }
        bytes.extend([0xff, 0xc0, 0, 17, 8, 0x01, 0x2c, 0x01, 0x90, 3]);
        bytes
    }

    #[test]
    fn pictures() {
        assert_eq!(size_of(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x02\x80\0\0\x01\xe0"), Some((640, 480)));
        assert_eq!(size_of(b"GIF89a\x80\x02\xe0\x01"), Some((640, 480)));
        assert_eq!(size_of(b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0\x7f\x02\0\xdf\x01\0"), Some((640, 480)));
        assert_eq!(size_of(&jpeg_turned(None)), Some((400, 300)));
        assert_eq!((size_of(&jpeg_turned(Some(3))), orientation(&jpeg_turned(Some(3)))), (Some((400, 300)), 3));
        // Held upright, saved sideways.
        assert_eq!((size_of(&jpeg_turned(Some(6))), orientation(&jpeg_turned(Some(6)))), (Some((300, 400)), 6));
    }

    #[test]
    fn pictures_that_move() {
        // One dot, with a colour table of its own; then a comment.
        let frame = b"\x21\xf9\x04\0\x0a\0\0\0\x2c\0\0\0\0\x01\0\x01\0\x80\0\0\0\xff\xff\xff\x02\x02\x44\x01\0";
        let comment = b"\x21\xfe\x02\x2c\x2c\0";
        let still = [&b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff"[..], frame, comment, b";"].concat();
        let moving = [&still[..still.len() - 1], frame, b";"].concat();
        assert_eq!((moves(&still), moves(&moving)), (false, true));
        for end in 0..moving.len() - 20 {
            assert!(!moves(&moving[..end]), "{end}");
        }
        let webp = |flags| [&b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0"[..], &[flags, 0, 0, 0, 0, 0, 0, 0, 0, 0]].concat();
        assert_eq!((moves(&webp(0x10)), moves(&webp(0x12))), (false, true));
        assert!(!moves(&jpeg_turned(None)));
    }

    #[test]
    fn videos() {
        assert_eq!(size_of(include_bytes!("../../ios/Tests/clip.mp4")), Some((320, 180)));
    }

    #[test]
    fn damaged_files_have_no_size() {
        let clip = include_bytes!("../../ios/Tests/clip.mp4");
        for whole in [clip.to_vec(), jpeg_turned(Some(6))] {
            for end in 0..whole.len().min(3000) {
                let _ = size_of(&whole[..end]);
            }
        }
        assert_eq!(size_of(b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\xff\xff\xff\xff\0\0\x01\xe0"), None);
        assert_eq!(size_of(b"\0\0\0\x08ftyp\0\0\0\x02moov"), None);
        assert_eq!(size_of(b"hello"), None);
    }
}
