//! Photos and videos say where they were taken, often to within a few
//! metres. That's blanked in what's sent. The rest stays as it is: which way
//! up it is, when it was taken, and every pixel.

use std::{borrow::Cow, ops::Range};

use memchr::memmem;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The same file without the place it was taken at. Only photos and videos
/// are looked into.
pub(crate) fn without_place(bytes: &[u8]) -> Cow<'_, [u8]> {
    if !may_say(bytes) {
        return Cow::Borrowed(bytes);
    }
    let mut blanks = Vec::new();
    exif(bytes, &mut blanks);
    xmp(bytes, &mut blanks);
    video(bytes, &mut blanks);
    if blanks.is_empty() {
        return Cow::Borrowed(bytes);
    }
    let mut bytes = bytes.to_vec();
    for Blank { at, with } in blanks {
        match with {
            With::Byte(byte) => bytes[at].fill(byte),
            // Nothing's in one of these.
            With::Free => {
                bytes[at.clone()].fill(0);
                bytes[at.start..at.start + 4].copy_from_slice(b"free");
            }
        }
    }
    if bytes.starts_with(PNG) {
        seal_png(&mut bytes);
    }
    Cow::Owned(bytes)
}

struct Blank {
    at: Range<usize>,
    with: With,
}

enum With {
    Byte(u8),
    /// An MP4 box, from its name on.
    Free,
}

/// JPEG, PNG, WebP, HEIF and AVIF, TIFF and most raw photos, MP4 and MOV.
fn may_say(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xff, 0xd8, 0xff])
        || bytes.starts_with(PNG)
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"))
        || TIFF.iter().any(|start| bytes.starts_with(start))
        || bytes.get(4..8).is_some_and(|name| {
            [b"ftyp", b"moov", b"mdat", b"wide", b"free", b"skip"].iter().any(|known| name == *known)
        })
}

/// How Exif starts: it's a little TIFF file, in every kind of picture.
const TIFF: [&[u8]; 2] = [b"II*\0", b"MM\0*"];

/// Exif, wherever it is. There may be several: a phone's photo can hold
/// another photo, or a video.
fn exif(bytes: &[u8], blanks: &mut Vec<Blank>) {
    for start in TIFF {
        for at in memmem::find_iter(bytes, start) {
            gps_directory(&bytes[at..], at, start[0] == b'I', blanks);
        }
    }
}

/// `tiff` was found at `offset` in the file. Nothing if it isn't one after
/// all, or doesn't say the place.
fn gps_directory(tiff: &[u8], offset: usize, little: bool, blanks: &mut Vec<Blank>) -> Option<()> {
    let short = |at: usize| {
        let two = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(two) } else { u16::from_be_bytes(two) })
    };
    let long = |at: usize| {
        let four = tiff.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if little { u32::from_le_bytes(four) } else { u32::from_be_bytes(four) } as usize)
    };
    const GPS: u16 = 0x8825;
    let first = long(4).filter(|at| *at < tiff.len())?;
    let gps = (0..usize::from(short(first)?)).find_map(|entry| {
        let entry = first + 2 + entry * 12;
        (short(entry)? == GPS && long(entry + 4)? == 1).then(|| long(entry + 8))?
    })?;

    // There are 32 things it can say about the place.
    let count = Some(usize::from(short(gps)?)).filter(|count| *count <= 100)?;
    let all = gps..gps + 2 + count * 12;
    tiff.get(all.clone())?;
    let mut found = vec![all];
    for entry in (0..count).map(|entry| gps + 2 + entry * 12) {
        let size = match short(entry + 2)? {
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            _ => 1,
        };
        // What's longer than four bytes is somewhere else.
        let elsewhere = long(entry + 4)?
            .checked_mul(size)
            .filter(|length| (5..0xffff).contains(length))
            .zip(long(entry + 8))
            .and_then(|(length, at)| Some(at..at.checked_add(length)?))
            .filter(|at| tiff.get(at.clone()).is_some());
        found.extend(elsewhere);
    }
    blanks.extend(found.into_iter().map(|at| Blank { at: at.start + offset..at.end + offset, with: With::Byte(0) }));
    Some(())
}

/// Photo editors write it once more as text: `exif:GPSLatitude="52,31.2N"`,
/// or as an element.
fn xmp(bytes: &[u8], blanks: &mut Vec<Blank>) {
    for at in memmem::find_iter(bytes, b"exif:GPS") {
        if at > 0 && bytes[at - 1] == b'/' {
            continue;
        }
        let rest = &bytes[at..];
        let Some(name) = rest.iter().position(|byte| !byte.is_ascii_alphanumeric() && *byte != b':') else { continue };
        let (value, end) = match rest[name..] {
            [b'=', quote @ (b'"' | b'\''), ..] => (name + 2, quote),
            [b'>', ..] => (name + 1, b'<'),
            _ => continue,
        };
        if let Some(length) = rest[value..].iter().take(1000).position(|byte| *byte == end) {
            blanks.push(Blank { at: at + value..at + value + length, with: With::Byte(b' ') });
        }
    }
}

/// What a video says about itself, wherever it is: a moving photo is a photo
/// with a video after it.
fn video(bytes: &[u8], blanks: &mut Vec<Blank>) {
    for at in memmem::find_iter(bytes, b"moov") {
        // Its first part is always the same one.
        if at < 4 || bytes.get(at + 8..at + 12) != Some(b"mvhd") {
            continue;
        }
        let end = box_end(bytes, at, bytes.len()).unwrap_or(bytes.len());
        // iPhones have a list of names and one of values.
        let mut next = at;
        while next < end {
            match written_place(&bytes[next..end]) {
                Some(length) => {
                    blanks.push(Blank { at: next..next + length, with: With::Byte(b' ') });
                    next += length;
                }
                None => next += 1,
            }
        }
        // Android's and QuickTime's place, and the one of old phones.
        for name in [b"\xa9xyz", b"loci"] {
            for found in memmem::find_iter(&bytes[at..end], name).map(|found| at + found) {
                if let Some(end) = box_end(bytes, found, end)
                    && end - found < 2000
                {
                    blanks.push(Blank { at: found..end, with: With::Free });
                }
            }
        }
    }
}

/// Where the MP4 box ends whose name is at `name`, its length before it.
fn box_end(bytes: &[u8], name: usize, within: usize) -> Option<usize> {
    let length = bytes.get(name.checked_sub(4)?..name)?.try_into().ok().map(u32::from_be_bytes)? as usize;
    let end = (name - 4).checked_add(length)?;
    (length >= 8 && end <= within).then_some(end)
}

/// How long the place is that's written here, like `+52.5200+013.4050/`
/// (ISO 6709), if one is.
fn written_place(bytes: &[u8]) -> Option<usize> {
    // Sign, digits, and digits after the point.
    let number = |at: usize, digits: usize| {
        matches!(bytes.get(at)?, b'+' | b'-').then_some(())?;
        let run = |from: usize| bytes[from..].iter().take(12).take_while(|byte| byte.is_ascii_digit()).count();
        let whole = run(at + 1);
        let point = at + 1 + whole;
        (whole >= digits && bytes.get(point) == Some(&b'.')).then_some(())?;
        let part = run(point + 1);
        (part > 0).then_some(point + 1 + part)
    };
    let end = number(number(0, 2)?, 3)?;
    // How high up it is.
    let end = number(end, 1).unwrap_or(end);
    Some(if bytes.get(end) == Some(&b'/') { end + 1 } else { end })
}

/// Every part of a PNG ends with a checksum, which has to fit again.
fn seal_png(bytes: &mut [u8]) {
    let mut at = PNG.len();
    while let Some(length) = bytes.get(at..at + 4).and_then(|four| four.try_into().ok()).map(i32::from_be_bytes) {
        let Ok(length) = usize::try_from(length) else { return };
        let end = at + 8 + length;
        let Some(part) = bytes.get(at + 4..end) else { return };
        let says_things = matches!(&part[..4], b"eXIf" | b"iTXt" | b"tEXt");
        if says_things && bytes.len() >= end + 4 {
            let mut sum = flate2::Crc::new();
            sum.update(part);
            bytes[end..end + 4].copy_from_slice(&sum.sum().to_be_bytes());
        }
        at = end + 4;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exif that says which way up it is, and the place.
    fn tiff(little: bool) -> Vec<u8> {
        let short = |n: u16| if little { n.to_le_bytes() } else { n.to_be_bytes() };
        let long = |n: u32| if little { n.to_le_bytes() } else { n.to_be_bytes() };
        let mut out = if little { b"II*\0".to_vec() } else { b"MM\0*".to_vec() };
        let entry = |out: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: [u8; 4]| {
            out.extend(short(tag));
            out.extend(short(kind));
            out.extend(long(count));
            out.extend(value);
        };
        out.extend(long(8));
        out.extend(short(2));
        let upright = short(6);
        entry(&mut out, 0x112, 3, 1, [upright[0], upright[1], 0, 0]);
        entry(&mut out, 0x8825, 4, 1, long(38));
        out.extend(long(0));
        assert_eq!(out.len(), 38);
        out.extend(short(2));
        entry(&mut out, 1, 2, 2, *b"N\0\0\0");
        entry(&mut out, 2, 5, 3, long(68));
        out.extend(long(0));
        assert_eq!(out.len(), 68);
        for number in [52, 1, 31, 1, 12, 1] {
            out.extend(long(number));
        }
        out.extend(b"after");
        out
    }

    fn jpeg(parts: &[&[u8]]) -> Vec<u8> {
        let mut out = vec![0xff, 0xd8];
        for part in parts {
            out.extend([0xff, 0xe1]);
            out.extend((part.len() as u16 + 2).to_be_bytes());
            out.extend(*part);
        }
        out.extend([0xff, 0xda, 1, 2, 3, 0xff, 0xd9]);
        out
    }

    fn atom(name: &[u8; 4], content: &[u8]) -> Vec<u8> {
        [&(content.len() as u32 + 8).to_be_bytes()[..], name, content].concat()
    }

    #[test]
    fn a_photo_forgets_the_place_and_nothing_else() {
        for little in [true, false] {
            let photo = jpeg(&[&[b"Exif\0\0", &tiff(little)[..]].concat()]);
            let sent = without_place(&photo);
            assert_eq!(sent.len(), photo.len());
            assert_eq!(crate::shape::orientation(&sent), 6);
            // The directory (26 bytes, some of them 0 already) and what it points to.
            let start = 2 + 4 + 6 + 38;
            assert!(sent[start..start + 26].iter().all(|byte| *byte == 0));
            assert!(sent[start + 30..start + 54].iter().all(|byte| *byte == 0));
            assert_eq!(sent[..start], photo[..start]);
            assert_eq!(sent[start + 54..], photo[start + 54..]);
            // Once more changes nothing.
            assert_eq!(without_place(&sent), sent);
        }
    }

    #[test]
    fn what_an_editor_wrote_goes_too() {
        let text = br#"<x exif:GPSLatitude="52,31.2N" tiff:Make="Pear"><exif:GPSLongitude>13,24E</exif:GPSLongitude>"#;
        let sent = without_place(&jpeg(&[text])).into_owned();
        let blank = br#"<x exif:GPSLatitude="        " tiff:Make="Pear"><exif:GPSLongitude>      </exif:GPSLongitude>"#;
        assert_eq!(sent, jpeg(&[blank]));
    }

    #[test]
    fn a_png_stays_whole() {
        let part = |name: &[u8; 4], content: &[u8]| {
            let mut sum = flate2::Crc::new();
            sum.update(name);
            sum.update(content);
            [&(content.len() as u32).to_be_bytes()[..], name, content, &sum.sum().to_be_bytes()].concat()
        };
        let picture = |exif: &[u8]| [PNG, &part(b"IHDR", &[7; 13]), &part(b"eXIf", exif), &part(b"IEND", b"")].concat();
        let mut blank = tiff(true);
        blank[38..64].fill(0);
        blank[68..92].fill(0);
        assert_eq!(without_place(&picture(&tiff(true))), picture(&blank));
    }

    #[test]
    fn a_video_forgets_the_place() {
        let place = b"+52.5200+013.4050+034.100/";
        let inside = |xyz: Vec<u8>, value: &[u8]| {
            let header = atom(b"mvhd", &[0; 100]);
            let udta = atom(b"udta", &[atom(b"name", b"+1.5-2.0"), xyz].concat());
            let list = atom(b"meta", &atom(b"ilst", &atom(b"\0\0\0\x01", &atom(b"data", value))));
            atom(b"moov", &[header, udta, list].concat())
        };
        // The place can come up in what's said or written in a video, too.
        let film = atom(b"mdat", &[b"moov ", &place[..]].concat());
        let file = |moov: Vec<u8>| [atom(b"ftyp", b"isom"), film.clone(), moov].concat();
        let video = file(inside(atom(b"\xa9xyz", &[&[0, 26, 0x15, 0xc7][..], place].concat()), place));
        let blank = file(inside(atom(b"free", &[0; 30]), b"                          "));
        assert_eq!(without_place(&video), blank);

        // After the photo it moves in.
        let moving = [jpeg(&[]), video].concat();
        assert_eq!(without_place(&moving), [jpeg(&[]), blank].concat());
    }

    #[test]
    fn other_files_are_left_alone() {
        let text = [b"notes: ", &tiff(true)[..], br#"exif:GPSLatitude="52,31.2N""#].concat();
        assert!(matches!(without_place(&text), Cow::Borrowed(_)));
        assert!(matches!(without_place(&jpeg(&[b"nothing here"])), Cow::Borrowed(_)));
        assert!(matches!(without_place(b""), Cow::Borrowed(_)));
        // Cut off, or pointing nowhere.
        let photo = jpeg(&[&[b"Exif\0\0", &tiff(false)[..]].concat()]);
        for end in 0..photo.len() {
            without_place(&photo[..end]);
        }
        for at in 0..photo.len() {
            for byte in [0, 0x7f, 0xff] {
                let mut broken = photo.clone();
                broken[at] = byte;
                assert_eq!(without_place(&broken).len(), photo.len());
            }
        }
    }
}
