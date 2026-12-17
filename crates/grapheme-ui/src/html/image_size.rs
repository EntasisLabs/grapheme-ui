//! Width and height from a local image header. No decode, no network.

/// Pixel size of the image at `path`, when the header is a PNG, GIF, JPEG, or WebP.
pub(crate) fn dimensions(path: &str) -> Option<(u32, u32)> {
    let bytes = read_header(path)?;
    decode(&bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn read_header(path: &str) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    let mut buf = Vec::new();
    file.take(512 * 1024).read_to_end(&mut buf).ok()?;
    Some(buf)
}

#[cfg(target_arch = "wasm32")]
fn read_header(path: &str) -> Option<Vec<u8>> {
    let _ = path;
    None
}

fn decode(bytes: &[u8]) -> Option<(u32, u32)> {
    png(bytes)
        .or_else(|| gif(bytes))
        .or_else(|| webp(bytes))
        .or_else(|| jpeg(bytes))
}

fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
    nonzero(width, height)
}

fn gif(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 10 || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) {
        return None;
    }
    let width = u16::from_le_bytes([bytes[6], bytes[7]]) as u32;
    let height = u16::from_le_bytes([bytes[8], bytes[9]]) as u32;
    nonzero(width, height)
}

fn webp(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 30 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    if &bytes[12..16] == b"VP8X" {
        let width = 1 + u32::from_le_bytes([bytes[24], bytes[25], bytes[26], 0]);
        let height = 1 + u32::from_le_bytes([bytes[27], bytes[28], bytes[29], 0]);
        return nonzero(width, height);
    }
    if &bytes[12..16] == b"VP8 " && bytes.len() >= 30 {
        // Lossy bitstream: width and height are 14-bit little-endian at the frame tag.
        let start = bytes.iter().skip(20).position(|b| *b == 0x9d)?;
        let i = 20 + start;
        if bytes.get(i + 1) != Some(&0x01) || bytes.get(i + 2) != Some(&0x2a) || bytes.len() < i + 7
        {
            return None;
        }
        let width = u16::from_le_bytes([bytes[i + 3], bytes[i + 4]]) as u32 & 0x3fff;
        let height = u16::from_le_bytes([bytes[i + 5], bytes[i + 6]]) as u32 & 0x3fff;
        return nonzero(width, height);
    }
    if &bytes[12..16] == b"VP8L" && bytes.len() >= 25 && bytes[20] == 0x2f {
        let bits = u32::from_le_bytes([bytes[21], bytes[22], bytes[23], bytes[24]]);
        let width = (bits & 0x3fff) + 1;
        let height = ((bits >> 14) & 0x3fff) + 1;
        return nonzero(width, height);
    }
    None
}

fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return None;
    }
    let mut i = 2;
    while i + 8 < bytes.len() {
        if bytes[i] != 0xff {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xff {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;
        if marker == 0xd8 || marker == 0xd9 || (0xd0..=0xd7).contains(&marker) {
            continue;
        }
        if i + 1 >= bytes.len() {
            break;
        }
        let len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if len < 2 || i + len > bytes.len() {
            break;
        }
        if matches!(
            marker,
            0xc0 | 0xc1
                | 0xc2
                | 0xc3
                | 0xc5
                | 0xc6
                | 0xc7
                | 0xc9
                | 0xca
                | 0xcb
                | 0xcd
                | 0xce
                | 0xcf
        ) && len >= 7
        {
            let height = u16::from_be_bytes([bytes[i + 3], bytes[i + 4]]) as u32;
            let width = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
            return nonzero(width, height);
        }
        i += len;
    }
    None
}

fn nonzero(width: u32, height: u32) -> Option<(u32, u32)> {
    if width == 0 || height == 0 {
        None
    } else {
        Some((width, height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_ihdr_width_and_height() {
        let mut bytes = vec![0; 24];
        bytes[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
        bytes[12..16].copy_from_slice(b"IHDR");
        bytes[16..20].copy_from_slice(&2u32.to_be_bytes());
        bytes[20..24].copy_from_slice(&3u32.to_be_bytes());
        assert_eq!(decode(&bytes), Some((2, 3)));
    }

    #[test]
    fn gif_header_width_and_height() {
        let mut bytes = b"GIF89a".to_vec();
        bytes.extend_from_slice(&4u16.to_le_bytes());
        bytes.extend_from_slice(&5u16.to_le_bytes());
        assert_eq!(decode(&bytes), Some((4, 5)));
    }

    #[test]
    fn html_is_not_an_image() {
        assert_eq!(decode(b"<img width=\"10\" height=\"10\">"), None);
    }
}
