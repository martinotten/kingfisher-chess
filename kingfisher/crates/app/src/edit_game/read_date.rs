//! Reading a typed date into the form PGN uses.

/// Turns a date such as `2024-05-03`, `3.5.2024` or `2024` into
/// `2024.05.03` or `2024.??.??`. Text that is no such date stays as it is.
pub fn read_date(text: &str) -> String {
    pgn_date(text).unwrap_or_else(|| text.to_owned())
}

fn pgn_date(text: &str) -> Option<String> {
    let mut parts: Vec<&str> = text.split(['.', '-', '/']).collect();
    // Day first, as in German; a slash means month first in English, so
    // only a point is clear.
    let day_first = parts.last()?.len() == 4;
    if day_first && text.contains(['-', '/']) {
        return None;
    }
    if day_first {
        parts.reverse();
    }
    let year = parts.first().filter(|year| year.len() == 4)?;
    let known = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let year_known = known(year) || year.bytes().all(|byte| byte == b'?');
    if !year_known || parts.len() > 3 {
        return None;
    }
    let month = small_part(parts.get(1), 12)?;
    let day = small_part(parts.get(2), 31)?;
    Some(format!("{year}.{month}.{day}"))
}

/// A month or day with two digits; `??` when it is not known.
fn small_part(part: Option<&&str>, largest: u32) -> Option<String> {
    match part {
        None | Some(&"??") => Some("??".to_owned()),
        Some(part) => {
            let number: u32 = part.parse().ok()?;
            (1..=largest)
                .contains(&number)
                .then(|| format!("{number:02}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_ways_to_write_a_date_become_pgn_dates() {
        for (typed, date) in [
            ("2024.05.03", "2024.05.03"),
            ("2024-5-3", "2024.05.03"),
            ("2024/12/31", "2024.12.31"),
            ("3.5.2024", "2024.05.03"),
            ("31.12.2024", "2024.12.31"),
            ("5.2024", "2024.05.??"),
            ("2024", "2024.??.??"),
            ("2024.05", "2024.05.??"),
            ("2024.??.??", "2024.??.??"),
            ("????.??.??", "????.??.??"),
            ("????-5-3", "????.05.03"),
        ] {
            assert_eq!(read_date(typed), date, "{typed}");
        }
    }

    #[test]
    fn anything_else_stays_as_typed() {
        for text in [
            "",
            "spring 2024",
            "2024.13.01",
            "2024.12.32",
            "2024.0.1",
            "2024.1.0",
            "05/03/2024",
            "3-5-2024",
            "2024.1.1.1",
            "2024.0003",
            "20??.5.3",
            "20x4.01.01",
            "20x4.1.1",
            "99",
        ] {
            assert_eq!(read_date(text), text);
        }
    }
}
