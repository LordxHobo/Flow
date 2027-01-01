//! Sizes and dates the way they are shown.
use chrono::{DateTime, Local, NaiveDate};
use std::time::SystemTime;

pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return if bytes == 1 { "1 byte".into() } else { format!("{bytes} bytes") };
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    // 1023.95 would round to "1024", which belongs to the next unit.
    while value >= 1023.5 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value < 9.95 && unit > 0 { format!("{value:.1} {}", UNITS[unit]) } else { format!("{value:.0} {}", UNITS[unit]) }
}

pub fn date(time: SystemTime, today: NaiveDate) -> String {
    let local: DateTime<Local> = time.into();
    let day = local.date_naive();
    match (today - day).num_days() {
        0 => local.format("Today %H:%M").to_string(),
        1 => local.format("Yesterday %H:%M").to_string(),
        _ => local.format("%-d %b %Y").to_string(),
    }
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn count(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        return format!("1 {one}");
    }
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(d);
    }
    format!("{grouped} {many}")
}

/// How long something takes, or how far it is: 3:07, 1:02:09.
pub fn clock(seconds: f64) -> String {
    let s = if seconds.is_finite() { seconds.max(0.) as u64 } else { 0 };
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, m, s) => format!("{m}:{s:02}"),
        (h, m, s) => format!("{h}:{m:02}:{s:02}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn sizes() {
        assert_eq!(size(0), "0 bytes");
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(1023), "1023 bytes");
        assert_eq!(size(1024), "1 KB");
        assert_eq!(size(2_500_000), "2.4 MB");
        assert_eq!(size(88_080_384), "84 MB");
        assert_eq!(size(1024 * 1024 - 1), "1.0 MB");
        assert_eq!(size(1_200_000_000_000), "1.1 TB");
    }
    #[test]
    fn counts() {
        assert_eq!(count(1, "item", "items"), "1 item");
        assert_eq!(count(0, "item", "items"), "0 items");
        assert_eq!(count(999, "item", "items"), "999 items");
        assert_eq!(count(1_234_567, "item", "items"), "1,234,567 items");
    }
    #[test]
    fn dates() {
        let now = SystemTime::now();
        let today = today();
        assert!(date(now, today).starts_with("Today "));
        let old = date(now - Duration::from_secs(40 * 86400), today);
        assert!(!old.contains(':') && old.split(' ').count() == 3, "{old}");
    }
    #[test]
    fn clocks() {
        assert_eq!(clock(7.9), "0:07");
        assert_eq!(clock(187.), "3:07");
        assert_eq!(clock(3729.), "1:02:09");
        assert_eq!(clock(f64::NAN), "0:00");
    }
}
