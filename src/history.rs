use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use crate::ssh_config::Host;

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;

const WEIGHT_WITHIN_HOUR: u64 = 16;
const WEIGHT_WITHIN_DAY: u64 = 8;
const WEIGHT_WITHIN_WEEK: u64 = 2;
const WEIGHT_OLDER: u64 = 1;

const MAX_TOTAL_VISITS: u64 = 1000;
const FIELD_SEPARATOR: char = '\t';

#[derive(Debug, Default, PartialEq, Eq)]
pub struct History {
    visits: BTreeMap<String, Visits>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Visits {
    count: u64,
    last_at: u64,
}

impl History {
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Ok(Self::parse(&text)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }
        let unfinished = path.with_extension("tmp");
        fs::write(&unfinished, self.render())?;
        fs::rename(unfinished, path)
    }

    pub fn record(&mut self, host: &str, now: u64) {
        if self.total_visits() >= MAX_TOTAL_VISITS {
            self.age();
        }
        let visits = self.visits.entry(host.to_string()).or_insert(Visits {
            count: 0,
            last_at: now,
        });
        visits.count += 1;
        visits.last_at = now;
    }

    pub fn rank(&self, hosts: &mut [&Host], now: u64) {
        hosts.sort_by_key(|host| Reverse(self.frecency(&host.name, now)));
    }

    fn frecency(&self, host: &str, now: u64) -> u64 {
        self.visits.get(host).map_or(0, |visits| {
            visits.count * recency_weight(now.saturating_sub(visits.last_at))
        })
    }

    fn total_visits(&self) -> u64 {
        self.visits.values().map(|visits| visits.count).sum()
    }

    fn age(&mut self) {
        for visits in self.visits.values_mut() {
            visits.count /= 2;
        }
        self.visits.retain(|_, visits| visits.count > 0);
    }

    fn parse(text: &str) -> Self {
        let visits = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(3, FIELD_SEPARATOR);
                let count = fields.next()?.parse().ok()?;
                let last_at = fields.next()?.parse().ok()?;
                let host = fields.next()?.to_string();
                Some((host, Visits { count, last_at }))
            })
            .collect();
        Self { visits }
    }

    fn render(&self) -> String {
        self.visits
            .iter()
            .map(|(host, visits)| {
                format!(
                    "{}{FIELD_SEPARATOR}{}{FIELD_SEPARATOR}{host}\n",
                    visits.count, visits.last_at
                )
            })
            .collect()
    }
}

fn recency_weight(age_in_seconds: u64) -> u64 {
    match age_in_seconds {
        age if age < HOUR => WEIGHT_WITHIN_HOUR,
        age if age < DAY => WEIGHT_WITHIN_DAY,
        age if age < WEEK => WEIGHT_WITHIN_WEEK,
        _ => WEIGHT_OLDER,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tempfile::TempDir;

    const NOW: u64 = 1_800_000_000;

    fn hosts(names: &[&str]) -> Vec<Host> {
        names
            .iter()
            .map(|name| Host {
                name: name.to_string(),
                hostname: None,
                source: PathBuf::from("/home/someone/.ssh/config"),
            })
            .collect()
    }

    fn ranked(history: &History, names: &[&str]) -> Vec<String> {
        let hosts = hosts(names);
        let mut ranked: Vec<&Host> = hosts.iter().collect();
        history.rank(&mut ranked, NOW);
        ranked.into_iter().map(|host| host.name.clone()).collect()
    }

    fn visit(history: &mut History, host: &str, times: u64, seconds_ago: u64) {
        for _ in 0..times {
            history.record(host, NOW - seconds_ago);
        }
    }

    #[test]
    fn hosts_without_visits_keep_the_order_of_the_config() {
        let history = History::default();

        assert_eq!(
            ranked(&history, &["nas", "garden", "printer"]),
            vec!["nas", "garden", "printer"]
        );
    }

    #[test]
    fn visited_hosts_come_first_by_how_often_and_how_recently() {
        let mut history = History::default();
        visit(&mut history, "nas", 10, 2 * WEEK);
        visit(&mut history, "garden", 2, 30 * MINUTE);
        visit(&mut history, "printer", 3, 5 * HOUR);

        assert_eq!(
            ranked(&history, &["web", "nas", "garden", "printer"]),
            vec!["garden", "printer", "nas", "web"]
        );
    }

    #[test]
    fn frequent_use_outweighs_a_single_recent_visit() {
        let mut history = History::default();
        visit(&mut history, "nas", 20, 2 * HOUR);
        visit(&mut history, "garden", 1, MINUTE);

        assert_eq!(ranked(&history, &["garden", "nas"]), vec!["nas", "garden"]);
    }

    #[test]
    fn halves_every_count_once_the_total_grows_too_large() {
        let mut history = History::default();
        visit(&mut history, "nas", MAX_TOTAL_VISITS - 1, DAY);
        visit(&mut history, "garden", 1, DAY);
        visit(&mut history, "printer", 1, 0);

        assert_eq!(history.visits["nas"].count, (MAX_TOTAL_VISITS - 1) / 2);
        assert!(!history.visits.contains_key("garden"));
        assert_eq!(history.visits["printer"].count, 1);
    }

    #[test]
    fn saves_and_loads_the_visits() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("state/hop/history");
        let mut history = History::default();
        visit(&mut history, "garden", 2, HOUR);

        history.save(&path).unwrap();

        assert_eq!(History::load(&path).unwrap(), history);
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("2\t{}\tgarden\n", NOW - HOUR)
        );
    }

    #[test]
    fn starts_empty_without_a_file() {
        let directory = TempDir::new().unwrap();

        let history = History::load(&directory.path().join("history")).unwrap();

        assert_eq!(history, History::default());
    }

    #[test]
    fn skips_lines_it_cannot_read() {
        let history = History::parse("2\t1700000000\tgarden\nnonsense\n3\tlater\tnas\n");

        assert_eq!(history.visits.len(), 1);
        assert!(history.visits.contains_key("garden"));
    }
}
