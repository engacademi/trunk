//! Tells whether two DXF drawings show the same thing.
//!
//! A CAD program that saves a drawing gives every object a new number, writes its own name and the time into the
//! header, and spells out settings that were left at their default.
/// Properties of an object that mean nothing by themselves: its number, its owner, and which class wrote it.
const NUMBERING: [i32; 12] = [5, 100, 102, 105, 320, 330, 340, 350, 360, 390, 347, 348];

/// What a property is worth when it is left out.
fn default(code: i32) -> Option<&'static str> {
    Some(match code {
        6 => "bylayer",
        8 => "0",
        62 => "256",
        48 | 230 => "1",
        370 => "-1",
        38 | 39 | 60 | 67 | 70 | 210 | 220 | 30 | 31 | 32 | 33 | 42 | 43 | 50 | 51 | 71 | 72
        | 73 => "0",
        410 => "model",
        _ => return None,
    })
}

fn number(value: &str) -> Option<f64> {
    value.parse::<f64>().ok().filter(|n| n.is_finite())
}

/// The layers, blocks and objects of a text DXF in an order that does not depend on the file.
pub fn meaning(bytes: &[u8]) -> Option<Vec<String>> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines().map(str::trim);
    let mut pairs: Vec<(i32, &str)> = Vec::new();
    while let Some(code) = lines.next() {
        match (code.parse(), lines.next()) {
            (Ok(code), Some(value)) => pairs.push((code, value)),
            (Err(_), None) if code.is_empty() => break,
            _ => return None,
        }
    }
    let ended = pairs.iter().rev().find(|pair| pair.0 != 999)? == &(0, "EOF");
    let mut found = Vec::new();
    let (mut section, mut block) = ("", String::new());
    let mut start = 0;
    while start < pairs.len() {
        let next = pairs[start + 1..]
            .iter()
            .position(|pair| pair.0 == 0)
            .map_or(pairs.len(), |at| start + 1 + at);
        let (name, rest) = (pairs[start].1, &pairs[start + 1..next]);
        let value = |code| rest.iter().find(|pair| pair.0 == code).map(|pair| pair.1);
        start = next;
        // The only header setting that changes what is drawn: whether one is a millimetre or a metre.
        if let Some(units) = rest
            .iter()
            .position(|pair| *pair == (9, "$INSUNITS"))
            .and_then(|at| rest.get(at + 1))
        {
            found.push(format!("units {}", units.1));
        }
        match name {
            "SECTION" => section = value(2).unwrap_or(""),
            "ENDSEC" => section = "",
            "BLOCK" => block = value(2).unwrap_or("").to_lowercase(),
            "ENDBLK" => block.clear(),
            // The empty blocks every drawing has for its paper and model space.
            _ if block.starts_with("*model_space") || block.starts_with("*paper_space") => {}
            "LAYER" if section == "TABLES" && value(2).is_some_and(|name| name != "0") => {
                found.push(format!(
                    "layer {} {} {}",
                    value(2).unwrap_or("").to_lowercase(),
                    value(62).unwrap_or("7"),
                    value(6).unwrap_or("").to_lowercase()
                ));
            }
            _ if section == "ENTITIES" || section == "BLOCKS" => {
                found.push(format!("{block} {}", object(name, rest)))
            }
            _ => {}
        }
    }
    found.sort_unstable();
    ended.then_some(found)
}

fn object(name: &str, pairs: &[(i32, &str)]) -> String {
    let (mut looks, mut shape) = (Vec::new(), Vec::new());
    let mut inside = false;
    for &(code, value) in pairs {
        // What other programs keep for themselves stands between braces.
        if code == 102 {
            inside = value.starts_with('{');
        }
        if inside || NUMBERING.contains(&code) || code >= 1000 {
            continue;
        }
        let value = match number(value) {
            Some(n) if !matches!(code, 0..=9 | 300..=369) => {
                format!("{}", (n * 1e8).round() / 1e8 + 0.)
            }
            _ if matches!(code, 6 | 8 | 410) => value.to_lowercase(),
            _ => value.to_string(),
        };
        if default(code) == Some(value.as_str()) {
            continue;
        }
        // Colour, layer and line type are written in any order. Points belong to the shape in theirs.
        let looks_only = matches!(code, 6 | 8 | 48 | 60 | 62 | 370 | 410 | 420 | 440);
        if looks_only { &mut looks } else { &mut shape }.push(format!("|{code}={value}"));
    }
    looks.sort_unstable();
    format!("{name}{}{}", looks.concat(), shape.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing(entities: &str) -> Vec<u8> {
        format!("0\nSECTION\n2\nENTITIES\n{entities}0\nENDSEC\n0\nEOF\n").into_bytes()
    }

    #[test]
    fn numbers_and_defaults_are_not_changes() {
        let was = drawing("0\nLINE\n5\n1F\n8\nCUT\n62\n1\n10\n0\n20\n1.5\n11\n4\n21\n1.5\n0\nCIRCLE\n8\n0\n10\n1\n20\n1\n40\n2\n");
        let now = drawing("  0\r\nCIRCLE\r\n 10\r\n1.0\r\n 20\r\n1.000\r\n 30\r\n0.0\r\n 40\r\n2.0\r\n0\r\nLINE\r\n5\r\nA0\r\n100\r\nAcDbLine\r\n62\r\n1\r\n8\r\ncut\r\n10\r\n-0.0\r\n20\r\n1.5\r\n30\r\n0\r\n11\r\n4.0\r\n21\r\n1.5\r\n31\r\n0\r\n");
        assert!(meaning(&was).is_some());
        assert_eq!(meaning(&was), meaning(&now));
        assert_ne!(meaning(&was), meaning(&drawing("0\nLINE\n8\nCUT\n62\n1\n10\n0\n20\n1.5\n11\n4\n21\n1.6\n0\nCIRCLE\n8\n0\n10\n1\n20\n1\n40\n2\n")));
    }

    #[test]
    fn a_cut_off_drawing_has_no_meaning() {
        let whole = drawing("0\nLINE\n8\n0\n10\n0\n20\n0\n11\n1\n21\n1\n");
        for cut in 0..whole.len() - 4 {
            assert_eq!(meaning(&whole[..cut]), None, "{cut}");
        }
    }
}
