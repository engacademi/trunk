//! Firmware container headers only; these routines never load or run application code.
use super::Document;

pub(super) fn elf(bytes: &[u8]) -> Result<Document, String> {
    if bytes.get(..4) != Some(b"\x7fELF") || bytes.len() < 52 {
        return Err("Invalid ELF identification or truncated header.".into());
    }
    let wide = match bytes[4] {
        1 => false,
        2 => true,
        _ => return Err("Unknown ELF class.".into()),
    };
    if wide && bytes.len() < 64 {
        return Err("Truncated ELF64 header.".into());
    }
    let little = match bytes[5] {
        1 => true,
        2 => false,
        _ => return Err("Unknown ELF byte order.".into()),
    };
    if bytes[6] != 1 {
        return Err("Unsupported ELF header version.".into());
    }
    let read = |offset: usize, len: usize| {
        let data = &bytes[offset..offset + len];
        if little {
            data.iter()
                .rev()
                .fold(0u64, |n, b| (n << 8) | u64::from(*b))
        } else {
            data.iter().fold(0u64, |n, b| (n << 8) | u64::from(*b))
        }
    };
    let mut doc = Document::new("ELF firmware");
    doc.field("Word size", if wide { "64-bit" } else { "32-bit" });
    doc.field(
        "Byte order",
        if little {
            "Little endian"
        } else {
            "Big endian"
        },
    );
    doc.field("Machine ID", read(18, 2).to_string());
    doc.field("Object type", read(16, 2).to_string());
    doc.field(
        "Entry address",
        format!("0x{:X}", read(24, if wide { 8 } else { 4 })),
    );
    doc.field(
        "Program headers",
        read(if wide { 56 } else { 44 }, 2).to_string(),
    );
    doc.field(
        "Section headers",
        read(if wide { 60 } else { 48 }, 2).to_string(),
    );
    Ok(doc)
}

pub(super) fn uf2(bytes: &[u8]) -> Result<Document, String> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(512) {
        return Err("UF2 requires complete 512-byte blocks.".into());
    }
    let mut doc = Document::new("UF2 firmware");
    let mut total = 0;
    let mut blocks = std::collections::BTreeSet::new();
    let count = bytes.len() / 512;
    for chunk in bytes.as_chunks::<512>().0 {
        let read = |i: usize| u32::from_le_bytes(chunk[i..i + 4].try_into().unwrap());
        if read(0) != 0x0A324655 || read(4) != 0x9E5D5157 || read(508) != 0x0AB16F30 {
            return Err("UF2 block signature mismatch.".into());
        }
        let size = read(16);
        let num = read(20);
        if size > 476 || read(24) as usize != count || num as usize >= count || !blocks.insert(num)
        {
            return Err("Invalid UF2 block table.".into());
        }
        total += size as u64;
        if num < 512 {
            doc.field(
                format!("Block {num}"),
                format!("0x{:08X} · {size} bytes", read(12)),
            );
        }
        if read(8) & 0x2000 != 0 {
            doc.field("Target family", format!("0x{:08X}", read(28)));
        }
    }
    doc.field("Blocks", count.to_string());
    doc.field("Payload bytes", total.to_string());
    if count > 512 {
        doc.field("Block preview", "First 512 block addresses");
    }
    Ok(doc)
}

pub(super) fn intel_hex(source: &str) -> Result<Document, String> {
    let mut doc = Document::new("Intel HEX firmware");
    let mut base = 0u32;
    let mut eof = false;
    let mut records = 0;
    let mut size = 0usize;
    for raw in source.lines().map(str::trim).filter(|s| !s.is_empty()) {
        let data = raw
            .strip_prefix(':')
            .ok_or("Missing Intel HEX record prefix")?
            .as_bytes();
        if eof || data.len() < 10 || data.len() > 520 || data.len() % 2 != 0 {
            return Err("Malformed Intel HEX record.".into());
        }
        let mut r = Vec::with_capacity(data.len() / 2);
        for d in data.as_chunks::<2>().0 {
            let v = std::str::from_utf8(d)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .ok_or("Invalid Intel HEX digit")?;
            r.push(v);
        }
        if r.len() != r[0] as usize + 5 || r.iter().fold(0u8, |n, b| n.wrapping_add(*b)) != 0 {
            return Err("Intel HEX byte count or checksum failed.".into());
        }
        let offset = u32::from(u16::from_be_bytes([r[1], r[2]]));
        let payload = &r[4..r.len() - 1];
        match r[3] {
            0 => {
                let addr = base
                    .checked_add(offset)
                    .ok_or("Intel HEX address overflow")?;
                size += payload.len();
                records += 1;
                if records <= 1024 {
                    doc.field(
                        format!("Address 0x{addr:08X} / record {records}"),
                        payload
                            .iter()
                            .map(|v| format!("{v:02X}"))
                            .collect::<String>(),
                    );
                }
            }
            1 if payload.is_empty() && offset == 0 => eof = true,
            kind @ (2 | 4) if payload.len() == 2 && offset == 0 => {
                base = u32::from(u16::from_be_bytes([payload[0], payload[1]]))
                    << if kind == 2 { 4 } else { 16 };
            }
            kind @ (3 | 5) if payload.len() == 4 && offset == 0 => {
                doc.field(
                    if kind == 3 {
                        "Start segment bytes"
                    } else {
                        "Entry address"
                    },
                    format!("0x{:08X}", u32::from_be_bytes(payload.try_into().unwrap())),
                );
            }
            _ => return Err("Unsupported or malformed Intel HEX record type.".into()),
        }
    }
    if !eof {
        return Err("Missing Intel HEX end-of-file record.".into());
    }
    doc.field("Data records", records.to_string());
    doc.field("Data bytes", size.to_string());
    if records > 1024 {
        doc.field("Address preview", "First 1,024 data records");
    }
    doc.excerpt(source);
    Ok(doc)
}
