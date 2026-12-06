//! Voice messages on iPhones. Tether's voice messages are Opus in an Ogg
//! file, which every other app plays and records. iPhones have the codec but
//! want it in Apple's CAF files, so these move the same Opus packets from
//! one container to the other, without re-encoding.
//!
//! The files come from other people: damaged ones give an error, never a
//! panic.

use crate::TetherError;

/// Opus always counts time in 48 kHz samples.
const RATE: f64 = 48_000.0;
/// An Opus packet holds at most 120 ms.
const LONGEST_PACKET: u32 = 5_760;
/// Samples at the start of a stream that only warm up the decoder, for
/// files that don't say how many.
const USUAL_PRE_SKIP: u16 = 312;

struct Opus {
    channels: u8,
    /// Samples to drop from the start.
    pre_skip: u16,
    /// Samples to play, after `pre_skip`.
    length: u64,
    packets: Vec<Vec<u8>>,
}

/// An Ogg Opus voice message as a CAF file that iPhones play.
#[uniffi::export]
pub fn voice_to_caf(ogg: Vec<u8>) -> Result<Vec<u8>, TetherError> {
    read_ogg(&ogg).and_then(|opus| write_caf(&opus)).ok_or_else(damaged)
}

/// An iPhone's Opus recording (CAF) as the Ogg file the other apps play.
#[uniffi::export]
pub fn voice_from_caf(caf: Vec<u8>) -> Result<Vec<u8>, TetherError> {
    read_caf(&caf).and_then(|opus| write_ogg(&opus)).ok_or_else(damaged)
}

fn damaged() -> TetherError {
    TetherError::Invalid { message: "This recording can't be read.".into() }
}

/// How many samples a packet holds, from its first bytes (RFC 6716, 3.1).
fn samples(packet: &[u8]) -> Option<u32> {
    let toc = *packet.first()?;
    let config = toc >> 3;
    let frame = match config {
        0..=11 => [480, 960, 1920, 2880][usize::from(config & 3)],
        12..=15 => [480, 960][usize::from(config & 1)],
        _ => [120, 240, 480, 960][usize::from(config & 3)],
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(packet.get(1)? & 0x3f),
    };
    let total = frame * frames;
    (1..=LONGEST_PACKET).contains(&total).then_some(total)
}

fn total_samples(packets: &[Vec<u8>]) -> Option<u64> {
    packets.iter().map(|packet| samples(packet).map(u64::from)).sum()
}

/// The first `count` bytes, taken off the front of `bytes`.
fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (taken, rest) = bytes.split_at_checked(count)?;
    *bytes = rest;
    Some(taken)
}

fn take_array<const N: usize>(bytes: &mut &[u8]) -> Option<[u8; N]> {
    take(bytes, N)?.try_into().ok()
}

// Ogg (RFC 3533) and Opus in it (RFC 7845).

fn read_ogg(mut bytes: &[u8]) -> Option<Opus> {
    let mut packets: Vec<Vec<u8>> = Vec::new();
    let mut partial = Vec::new();
    let mut stream = None;
    let mut end = 0u64;
    // A recording cut off mid-page still plays up to there.
    while let Some(page) = read_page(&mut bytes) {
        if *stream.get_or_insert(page.stream) != page.stream {
            continue;
        }
        // All ones: no packet ends on this page.
        if page.position != u64::MAX {
            end = page.position;
        }
        let mut body = page.body;
        for &size in page.sizes {
            partial.extend_from_slice(take(&mut body, usize::from(size))?);
            if size < 255 {
                packets.push(std::mem::take(&mut partial));
            }
        }
    }
    if packets.len() < 3 {
        return None;
    }
    let sound = packets.split_off(2);
    let head = &packets[0];
    if !head.starts_with(b"OpusHead") || !packets[1].starts_with(b"OpusTags") {
        return None;
    }
    let channels = *head.get(9)?;
    let pre_skip = u16::from_le_bytes(head.get(10..12)?.try_into().ok()?);
    let available = total_samples(&sound)?.checked_sub(u64::from(pre_skip))?;
    // The last page says where the sound ends; some writers leave it out.
    let length = match end.saturating_sub(u64::from(pre_skip)) {
        0 => available,
        length => length.min(available),
    };
    ((1..=2).contains(&channels) && length > 0).then_some(Opus { channels, pre_skip, length, packets: sound })
}

struct Page<'a> {
    position: u64,
    stream: [u8; 4],
    sizes: &'a [u8],
    body: &'a [u8],
}

fn read_page<'a>(bytes: &mut &'a [u8]) -> Option<Page<'a>> {
    if take(bytes, 5)? != b"OggS\0" {
        return None;
    }
    take(bytes, 1)?;
    let position = u64::from_le_bytes(take_array(bytes)?);
    let stream = take_array(bytes)?;
    // The page number and checksum: the attachment's own hash was checked.
    take(bytes, 8)?;
    let count = usize::from(take(bytes, 1)?[0]);
    let sizes = take(bytes, count)?;
    let body = take(bytes, sizes.iter().map(|&size| usize::from(size)).sum())?;
    Some(Page { position, stream, sizes, body })
}

fn write_ogg(opus: &Opus) -> Option<Vec<u8>> {
    let mut head = b"OpusHead\x01".to_vec();
    head.push(opus.channels);
    head.extend(opus.pre_skip.to_le_bytes());
    head.extend(48_000u32.to_le_bytes());
    head.extend([0; 3]); // No gain; plain mono or stereo.
    let mut tags = b"OpusTags".to_vec();
    tags.extend(6u32.to_le_bytes());
    tags.extend(b"Tether");
    tags.extend(0u32.to_le_bytes());

    let mut out = Vec::new();
    write_page(&mut out, 0, 0x02, 0, &[&head])?;
    write_page(&mut out, 1, 0, 0, &[&tags])?;
    let end = u64::from(opus.pre_skip) + opus.length;
    let mut position = 0;
    let mut number = 2;
    let mut page: Vec<&[u8]> = Vec::new();
    let mut segments = 0;
    for packet in &opus.packets {
        let needed = packet.len() / 255 + 1;
        // Full, or a second of sound.
        if !page.is_empty() && (segments + needed > 255 || page.len() == 50) {
            write_page(&mut out, number, 0, position, &page)?;
            number += 1;
            page.clear();
            segments = 0;
        }
        page.push(packet);
        segments += needed;
        position += u64::from(samples(packet)?);
    }
    write_page(&mut out, number, 0x04, end.min(position), &page)?;
    Some(out)
}

fn write_page(out: &mut Vec<u8>, number: u32, flags: u8, position: u64, packets: &[&[u8]]) -> Option<()> {
    let mut sizes = Vec::new();
    for packet in packets {
        sizes.resize(sizes.len() + packet.len() / 255, 255);
        sizes.push((packet.len() % 255) as u8);
    }
    let start = out.len();
    out.extend(b"OggS\0");
    out.push(flags);
    out.extend(position.to_le_bytes());
    out.extend(1u32.to_le_bytes()); // The only stream in the file.
    out.extend(number.to_le_bytes());
    out.extend([0; 4]);
    out.push(u8::try_from(sizes.len()).ok()?);
    out.extend(sizes);
    for packet in packets {
        out.extend_from_slice(packet);
    }
    let checksum = checksum(&out[start..]);
    out[start + 22..start + 26].copy_from_slice(&checksum.to_le_bytes());
    Some(())
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0u32, |sum, &byte| {
        (0..8).fold(sum ^ (u32::from(byte) << 24), |sum, _| (sum << 1) ^ if sum >> 31 == 1 { 0x04c1_1db7 } else { 0 })
    })
}

// CAF (Apple's Core Audio Format specification).

fn read_caf(mut bytes: &[u8]) -> Option<Opus> {
    if take(&mut bytes, 8)? != b"caff\0\x01\0\0" {
        return None;
    }
    let (mut channels, mut packet_bytes, mut packet_samples) = (None, 0, 0);
    let (mut table, mut data) = (None, None);
    while let Some(kind) = take(&mut bytes, 4) {
        // Sound still being written when the file was closed has size -1.
        let size = match i64::from_be_bytes(take_array(&mut bytes)?) {
            -1 if kind == b"data" => bytes.len(),
            size => usize::try_from(size).ok()?,
        };
        let mut chunk = take(&mut bytes, size)?;
        match kind {
            b"desc" => {
                let rate = f64::from_be_bytes(take_array(&mut chunk)?);
                if rate != RATE || take(&mut chunk, 4)? != b"opus" {
                    return None;
                }
                take(&mut chunk, 4)?;
                packet_bytes = u32::from_be_bytes(take_array(&mut chunk)?);
                packet_samples = u32::from_be_bytes(take_array(&mut chunk)?);
                channels = Some(u8::try_from(u32::from_be_bytes(take_array(&mut chunk)?)).ok()?);
            }
            b"pakt" => table = Some(chunk),
            b"data" => data = Some(chunk.get(4..)?),
            _ => {}
        }
    }
    let (channels, mut table, mut data) = (channels?, table?, data?);
    let count = usize::try_from(i64::from_be_bytes(take_array(&mut table)?)).ok()?;
    let valid = u64::try_from(i64::from_be_bytes(take_array(&mut table)?)).ok()?;
    let priming = i32::from_be_bytes(take_array(&mut table)?);
    take(&mut table, 4)?;
    let mut packets = Vec::new();
    for _ in 0..count {
        let size = if packet_bytes == 0 { take_number(&mut table)? } else { packet_bytes };
        if packet_samples == 0 {
            // How long it lasts, which the packet itself says too.
            take_number(&mut table)?;
        }
        packets.push(take(&mut data, usize::try_from(size).ok()?)?.to_vec());
    }
    let pre_skip = match u16::try_from(priming).ok()? {
        0 => USUAL_PRE_SKIP,
        priming => priming,
    };
    let available = total_samples(&packets)?.checked_sub(u64::from(pre_skip))?;
    let length = if valid == 0 { available } else { valid.min(available) };
    ((1..=2).contains(&channels) && length > 0).then_some(Opus { channels, pre_skip, length, packets })
}

/// A number in a packet table: seven bits a byte, biggest first.
fn take_number(bytes: &mut &[u8]) -> Option<u32> {
    let mut number = 0u32;
    for _ in 0..5 {
        let byte = take(bytes, 1)?[0];
        number = number.checked_mul(128)? | u32::from(byte & 0x7f);
        if byte & 0x80 == 0 {
            return Some(number);
        }
    }
    None
}

fn put_number(out: &mut Vec<u8>, number: u32) {
    let groups = (32 - number.leading_zeros()).div_ceil(7).max(1);
    for group in (0..groups).rev() {
        let more = if group > 0 { 0x80 } else { 0 };
        out.push(((number >> (group * 7)) & 0x7f) as u8 | more);
    }
}

fn write_caf(opus: &Opus) -> Option<Vec<u8>> {
    let lengths: Vec<u32> = opus.packets.iter().map(|packet| samples(packet)).collect::<Option<_>>()?;
    // Zero when packets differ; the table then says how long each one is.
    let every = if lengths.iter().all(|length| *length == lengths[0]) { lengths[0] } else { 0 };

    let mut desc = Vec::new();
    desc.extend(RATE.to_be_bytes());
    desc.extend(b"opus");
    for field in [0, 0, every, u32::from(opus.channels), 0] {
        desc.extend(field.to_be_bytes());
    }
    // Mono or stereo, as a Core Audio layout tag.
    let mut chan = ((99 + u32::from(opus.channels)) << 16 | u32::from(opus.channels)).to_be_bytes().to_vec();
    chan.extend([0; 8]);

    let total: u64 = lengths.iter().copied().map(u64::from).sum();
    let remainder = total.checked_sub(u64::from(opus.pre_skip) + opus.length)?;
    let mut pakt = Vec::new();
    pakt.extend((opus.packets.len() as i64).to_be_bytes());
    pakt.extend((opus.length as i64).to_be_bytes());
    pakt.extend(i32::from(opus.pre_skip).to_be_bytes());
    pakt.extend(i32::try_from(remainder).ok()?.to_be_bytes());
    for (packet, length) in opus.packets.iter().zip(&lengths) {
        put_number(&mut pakt, u32::try_from(packet.len()).ok()?);
        if every == 0 {
            put_number(&mut pakt, *length);
        }
    }
    let mut data = vec![0; 4];
    data.extend(opus.packets.concat());

    let mut out = b"caff\0\x01\0\0".to_vec();
    for (kind, chunk) in [(b"desc", desc), (b"chan", chan), (b"pakt", pakt), (b"data", data)] {
        out.extend(kind);
        out.extend((chunk.len() as i64).to_be_bytes());
        out.extend(chunk);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 20 ms packets of various sizes (one over 255 bytes, one a multiple).
    fn sample(count: usize) -> Opus {
        let packets: Vec<Vec<u8>> = (0..count)
            .map(|index| {
                let mut packet = vec![index as u8; [40, 255, 300, 127, 128, 510][index % 6]];
                packet[0] = 0x78; // Fullband, 20 ms, one frame.
                packet
            })
            .collect();
        Opus { channels: 1, pre_skip: 312, length: count as u64 * 960 - 312 - 100, packets }
    }

    #[test]
    fn packets_survive_both_ways() {
        for count in [1, 49, 50, 51, 400] {
            let opus = sample(count);
            let ogg = write_ogg(&opus).unwrap();
            let caf = voice_to_caf(ogg.clone()).unwrap();
            assert_eq!(voice_from_caf(caf).unwrap(), ogg);
            let read = read_ogg(&ogg).unwrap();
            assert_eq!(read.packets, opus.packets);
            assert_eq!((read.pre_skip, read.length), (opus.pre_skip, opus.length));
        }
    }

    #[test]
    fn packets_of_different_lengths_survive() {
        let mut opus = sample(10);
        opus.packets[3][0] = 0x70; // 10 ms.
        opus.length -= 480;
        let ogg = write_ogg(&opus).unwrap();
        assert_eq!(voice_from_caf(voice_to_caf(ogg.clone()).unwrap()).unwrap(), ogg);
    }

    #[test]
    fn damaged_files_are_errors_not_panics() {
        let ogg = write_ogg(&sample(60)).unwrap();
        let caf = voice_to_caf(ogg.clone()).unwrap();
        for file in [&ogg, &caf] {
            for end in 0..file.len().min(600) {
                let _ = voice_to_caf(file[..end].to_vec());
                let _ = voice_from_caf(file[..end].to_vec());
            }
            for at in 0..file.len().min(600) {
                for value in [0, 1, 0x7f, 0x80, 0xff] {
                    let mut broken = file.clone();
                    broken[at] = value;
                    let _ = voice_to_caf(broken.clone());
                    let _ = voice_from_caf(broken);
                }
            }
        }
        assert!(voice_to_caf(Vec::new()).is_err());
        assert!(voice_from_caf(ogg).is_err());
    }

    /// `TETHER_OGG=in.ogg cargo test -p tether-ffi real_file`: writes
    /// in.ogg.caf and in.ogg.again.ogg, to check with other software.
    #[test]
    fn real_file() {
        let Ok(path) = std::env::var("TETHER_OGG") else { return };
        let caf = voice_to_caf(std::fs::read(&path).unwrap()).unwrap();
        std::fs::write(format!("{path}.caf"), &caf).unwrap();
        std::fs::write(format!("{path}.again.ogg"), voice_from_caf(caf).unwrap()).unwrap();
    }
}
