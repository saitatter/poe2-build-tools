// SPDX-License-Identifier: AGPL-3.0-only
//! Small things that the standard library lacks.

/// The value with so many digits behind the point.
pub fn round(value: f64, digits: usize) -> f64 {
    format!("{value:.digits$}").parse().unwrap_or(value)
}

/// A number as people write it, with at most so many digits that count: "%.4g" of other languages.
pub fn general(value: f64, digits: usize) -> String {
    let short = |text: &str| if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text.to_owned() };
    let written = format!("{value:.*e}", digits - 1);
    let Some((number, power)) = written.split_once('e') else { return written };
    match power.parse::<i32>().unwrap_or(0) {
        power if power < -4 || power >= digits as i32 => format!("{}e{}{:02}", short(number), if power < 0 { '-' } else { '+' }, power.abs()),
        power => short(&format!("{value:.*}", (digits as i32 - 1 - power) as usize)),
    }
}

/// The middle of the values, or None without any.
pub fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let (low, high) = (values.get(values.len().checked_sub(1)? / 2)?, values.get(values.len() / 2)?);
    Some((low + high) / 2.0)
}

/// Text as it goes into an address.
pub fn quote(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_as_people_write_them() {
        let said =
            [(300.0, 4), (0.05, 4), (1234567.0, 6), (0.00001234, 3), (2.70, 6), (0.0, 6), (99999.96, 6), (15.0 / 7.0, 4)].map(|(value, digits)| general(value, digits));
        assert_eq!(said, ["300", "0.05", "1.23457e+06", "1.23e-05", "2.7", "0", "100000", "2.143"]); // as Python says
        assert_eq!((round(2.675, 2), round(-0.12345, 4), median(vec![3.0, 1.0, 2.0, 10.0]), median(vec![])), (2.67, -0.1235, Some(2.5), None));
        assert_eq!(quote("Rise & \u{e9}/x"), "Rise%20%26%20%C3%A9/x");
    }
}
