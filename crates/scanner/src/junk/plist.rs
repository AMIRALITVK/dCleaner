//! Minimal reader for the few `Info.plist` strings the junk scanner needs.
//!
//! Only top-level string values for [`KEYS`] are extracted. Both XML and
//! binary (`bplist00`) plists are supported, so no extra dependency is needed.
//! Malformed input yields an empty map instead of an error or a panic.

use std::collections::HashMap;

/// Keys read from an app's `Info.plist`.
pub const KEYS: [&str; 4] = [
    "CFBundleIdentifier",
    "CFBundleName",
    "CFBundleDisplayName",
    "CFBundleExecutable",
];

/// Upper bound for reading an app's `Info.plist`; real ones are a few KiB.
pub const MAX_PLIST_BYTES: u64 = 2 * 1024 * 1024;

const MAX_OBJECTS: usize = 1_000_000;
const MAX_STRING_BYTES: usize = 1_000_000;

pub fn parse_plist(data: &[u8]) -> HashMap<String, String> {
    if data.starts_with(b"bplist00") {
        parse_bplist(data)
    } else if let Ok(text) = std::str::from_utf8(data) {
        parse_xml(text)
    } else {
        HashMap::new()
    }
}

fn parse_xml(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for key in KEYS {
        let open = format!("<key>{key}</key>");
        let Some(pos) = text.find(&open) else {
            continue;
        };
        let rest = text[pos + open.len()..].trim_start();
        let Some(after) = rest.strip_prefix("<string>") else {
            continue;
        };
        let Some(end) = after.find("</string>") else {
            continue;
        };
        out.insert(key.to_string(), decode_entities(after[..end].trim()));
    }
    out
}

fn decode_entities(value: &str) -> String {
    value
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn parse_bplist(data: &[u8]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(trailer_start) = data.len().checked_sub(32) else {
        return out;
    };
    let Some(trailer) = data.get(trailer_start..) else {
        return out;
    };
    let Some(offset_size) = trailer.get(6).map(|b| usize::from(*b)) else {
        return out;
    };
    let Some(ref_size) = trailer.get(7).map(|b| usize::from(*b)) else {
        return out;
    };
    if !(1..=8).contains(&offset_size) || !(1..=8).contains(&ref_size) {
        return out;
    }
    let Some(num_objects) = trailer.get(8..16).map(read_be) else {
        return out;
    };
    let Some(top) = trailer.get(16..24).map(read_be) else {
        return out;
    };
    let Some(table) = trailer.get(24..32).map(read_be) else {
        return out;
    };
    let Ok(num_objects) = usize::try_from(num_objects) else {
        return out;
    };
    let Ok(top) = usize::try_from(top) else {
        return out;
    };
    let Ok(table) = usize::try_from(table) else {
        return out;
    };
    if num_objects == 0 || num_objects > MAX_OBJECTS || top >= num_objects {
        return out;
    }
    let Some(table_end) = num_objects
        .checked_mul(offset_size)
        .and_then(|n| table.checked_add(n))
    else {
        return out;
    };
    if table_end > trailer_start {
        return out;
    }
    let Some(top_offset) = read_sized(data, table + top * offset_size, offset_size) else {
        return out;
    };
    let Ok(top_offset) = usize::try_from(top_offset) else {
        return out;
    };
    let Some(marker) = data.get(top_offset).copied() else {
        return out;
    };
    if marker & 0xF0 != 0xD0 {
        return out;
    }
    let mut pos = top_offset + 1;
    let Some((count, next)) = bplist_len(data, &mut pos, marker & 0x0F) else {
        return out;
    };
    let Ok(count) = usize::try_from(count) else {
        return out;
    };
    let Some(refs_bytes) = count.checked_mul(ref_size) else {
        return out;
    };
    let Some(value_refs) = next.checked_add(refs_bytes) else {
        return out;
    };
    let Some(refs_end) = value_refs.checked_add(refs_bytes) else {
        return out;
    };
    if refs_end > data.len() {
        return out;
    }
    for i in 0..count {
        let Some(off) = i.checked_mul(ref_size) else {
            continue;
        };
        let Some(key_ref) = read_sized(data, next + off, ref_size) else {
            continue;
        };
        let Ok(key_idx) = usize::try_from(key_ref) else {
            continue;
        };
        let Some(key) = string_at(data, table, offset_size, num_objects, key_idx) else {
            continue;
        };
        if !KEYS.contains(&key.as_str()) {
            continue;
        }
        let Some(val_ref) = read_sized(data, value_refs + off, ref_size) else {
            continue;
        };
        let Ok(val_idx) = usize::try_from(val_ref) else {
            continue;
        };
        if let Some(value) = string_at(data, table, offset_size, num_objects, val_idx) {
            out.insert(key, value);
        }
    }
    out
}

fn read_be(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0u64, |acc, b| (acc << 8) | u64::from(*b))
}

fn read_sized(data: &[u8], offset: usize, size: usize) -> Option<u64> {
    let end = offset.checked_add(size)?;
    data.get(offset..end).map(read_be)
}

fn bplist_len(data: &[u8], pos: &mut usize, low: u8) -> Option<(u64, usize)> {
    if low != 0x0F {
        return Some((u64::from(low), *pos));
    }
    let marker = *data.get(*pos)?;
    *pos = pos.checked_add(1)?;
    if marker & 0xF0 != 0x10 {
        return None;
    }
    let size = 1usize << usize::from(marker & 0x0F).min(3);
    let end = pos.checked_add(size)?;
    let bytes = data.get(*pos..end)?;
    *pos = end;
    Some((read_be(bytes), end))
}

fn string_at(
    data: &[u8],
    table: usize,
    offset_size: usize,
    num_objects: usize,
    idx: usize,
) -> Option<String> {
    if idx >= num_objects {
        return None;
    }
    let entry = table.checked_add(idx.checked_mul(offset_size)?)?;
    let offset = usize::try_from(read_sized(data, entry, offset_size)?).ok()?;
    bplist_string(data, offset)
}

fn bplist_string(data: &[u8], offset: usize) -> Option<String> {
    let marker = *data.get(offset)?;
    let high = marker & 0xF0;
    if high != 0x50 && high != 0x60 && high != 0x70 {
        return None;
    }
    let mut pos = offset.checked_add(1)?;
    let (len, end) = bplist_len(data, &mut pos, marker & 0x0F)?;
    let len = usize::try_from(len).ok()?;
    match high {
        0x60 => {
            let bytes_len = len.checked_mul(2)?;
            if bytes_len > MAX_STRING_BYTES {
                return None;
            }
            let bytes = data.get(end..end.checked_add(bytes_len)?)?;
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|c| u16::from_be_bytes([c[0], c[1]]))
                .collect();
            Some(String::from_utf16_lossy(&units))
        }
        _ => {
            if len > MAX_STRING_BYTES {
                return None;
            }
            let bytes = data.get(end..end.checked_add(len)?)?;
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ascii_object(value: &str) -> Vec<u8> {
        let bytes = value.as_bytes();
        let mut out = Vec::new();
        if bytes.len() < 15 {
            out.push(0x50 | bytes.len() as u8);
        } else {
            out.extend_from_slice(&[0x5F, 0x10, bytes.len() as u8]);
        }
        out.extend_from_slice(bytes);
        out
    }

    fn tiny_bplist(entries: &[(&str, &str)]) -> Vec<u8> {
        let count = entries.len();
        let mut objects: Vec<Vec<u8>> = Vec::new();
        let mut dict = vec![0xD0 | count as u8];
        for i in 0..count {
            dict.push((1 + i * 2) as u8);
        }
        for i in 0..count {
            dict.push((2 + i * 2) as u8);
        }
        objects.push(dict);
        for (key, value) in entries {
            objects.push(ascii_object(key));
            objects.push(ascii_object(value));
        }
        let mut out = b"bplist00".to_vec();
        let mut offsets: Vec<u8> = Vec::new();
        for object in &objects {
            offsets.push(out.len() as u8);
            out.extend_from_slice(object);
        }
        let table_offset = out.len() as u64;
        out.extend_from_slice(&offsets);
        let mut trailer = vec![0u8; 32];
        trailer[6] = 1;
        trailer[7] = 1;
        trailer[8..16].copy_from_slice(&(objects.len() as u64).to_be_bytes());
        trailer[24..32].copy_from_slice(&table_offset.to_be_bytes());
        out.extend_from_slice(&trailer);
        out
    }

    #[test]
    fn xml_plist_reads_bundle_fields() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key>
<string>com.example.MyApp</string>
<key>CFBundleName</key>
<string>My &amp; App</string>
<key>Other</key>
<string>ignored</string>
</dict></plist>"#;
        let values = parse_plist(xml.as_bytes());
        assert_eq!(
            values.get("CFBundleIdentifier").map(String::as_str),
            Some("com.example.MyApp")
        );
        assert_eq!(
            values.get("CFBundleName").map(String::as_str),
            Some("My & App")
        );
        assert_eq!(values.len(), 2);
    }

    #[test]
    fn binary_plist_reads_bundle_fields() {
        let data = tiny_bplist(&[
            ("CFBundleIdentifier", "com.example.Other"),
            ("CFBundleName", "Other"),
            ("CFBundleExecutable", "OtherBin"),
            ("Ignored", "x"),
        ]);
        let values = parse_plist(&data);
        assert_eq!(
            values.get("CFBundleIdentifier").map(String::as_str),
            Some("com.example.Other")
        );
        assert_eq!(
            values.get("CFBundleExecutable").map(String::as_str),
            Some("OtherBin")
        );
        assert_eq!(values.len(), 3);
    }

    #[test]
    fn malformed_plists_yield_no_values_and_never_panic() {
        assert!(parse_plist(b"").is_empty());
        assert!(parse_plist(b"not a plist").is_empty());
        assert!(parse_plist(b"bplist00").is_empty());
        assert!(parse_plist(&[0u8; 64]).is_empty());
        let mut truncated = tiny_bplist(&[("CFBundleIdentifier", "com.example.App")]);
        truncated.truncate(truncated.len() - 10);
        assert!(parse_plist(&truncated).is_empty());
    }
}
