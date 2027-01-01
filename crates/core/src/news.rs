//! What changed in each version, and which of two versions is the newer one.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct News {
    pub version: String,
    pub date: String,
    /// The headline of each change, and what it means.
    pub points: Vec<(String, String)>,
}

/// From the list of changes that comes with Flow, newest first.
pub fn parse(text: &str) -> Vec<News> {
    let mut all: Vec<News> = Vec::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("## ") {
            let (version, date) = head.split_once(" - ").unwrap_or((head, ""));
            all.push(News { version: version.trim().into(), date: date.trim().into(), points: Vec::new() });
        } else if let (Some(point), Some(news)) = (line.strip_prefix("- "), all.last_mut()) {
            let (head, more) = point.strip_prefix("**").and_then(|p| p.split_once("**")).unwrap_or(("", point));
            news.points.push((head.trim_end_matches('.').into(), more.trim().into()));
        }
    }
    all
}

/// Three numbers and nothing else.
pub fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.split('.').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten());
    let all = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(all)
}
pub fn newer(this: &str, than: &str) -> bool {
    version(this).zip(version(than)).is_some_and(|(a, b)| a > b)
}

/// What to tell after an update: everything since the version that was used last.
pub fn since(all: &[News], seen: Option<&str>) -> Vec<News> {
    match seen {
        Some(seen) => all.iter().filter(|n| newer(&n.version, seen)).cloned().collect(),
        // From before Flow remembered this.
        None => all.iter().take(1).cloned().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.10.0", "0.9.9") && !newer("0.4.0", "0.4.0") && !newer("0.3.9", "0.4.0"));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "../1.2.3", "1.2.+3", "99999999999.0.0", "1..2"] {
            assert_eq!(version(bad), None, "{bad}");
        }
        assert!(!newer("rubbish", "0.1.0"));
    }
    #[test]
    fn the_list() {
        let all = parse(include_str!("../../../CHANGELOG.md"));
        assert_eq!(all[0].version, env!("CARGO_PKG_VERSION"), "the newest version has to be in CHANGELOG.md");
        assert!(all.iter().all(|n| version(&n.version).is_some() && !n.date.is_empty() && !n.points.is_empty()));
        assert!(all.iter().flat_map(|n| &n.points).all(|p| !p.0.is_empty() && !p.1.is_empty()));
        assert!(all.windows(2).all(|w| newer(&w[0].version, &w[1].version)));
        assert_eq!(since(&all, None).len(), 1);
        assert_eq!(since(&all, Some("0.2.0")).last().unwrap().version, "0.2.1");
        assert!(since(&all, Some(&all[0].version)).is_empty());
    }
}
