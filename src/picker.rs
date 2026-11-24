use std::cell::RefCell;
use std::io;

use inquire::{InquireError, Select};

use crate::search;
use crate::ssh_config::Host;

const QUESTION: &str = "Host";
const HELP: &str = "type to filter, enter to connect, esc to cancel";
const PAGE_SIZE: usize = 15;
const COLUMN_GAP: &str = "  ";

pub fn pick<'a>(hosts: &[&'a Host], filter: &str) -> io::Result<Option<&'a Host>> {
    let labels = labels(hosts);
    let scored_query: RefCell<Option<(String, Vec<Option<i64>>)>> = RefCell::new(None);
    let scorer = |query: &str, _: &String, _: &str, position: usize| {
        let mut scored_query = scored_query.borrow_mut();
        if scored_query
            .as_ref()
            .is_none_or(|(scored, _)| scored != query)
        {
            *scored_query = Some((query.to_string(), search::scores(query, &labels)));
        }
        scored_query.as_ref()?.1[position]
    };
    let picked = Select::new(QUESTION, labels.clone())
        .with_help_message(HELP)
        .with_page_size(PAGE_SIZE)
        .with_scorer(&scorer)
        .with_starting_filter_input(filter)
        .raw_prompt();
    match picked {
        Ok(chosen) => Ok(Some(hosts[chosen.index])),
        Err(InquireError::OperationCanceled | InquireError::OperationInterrupted) => Ok(None),
        Err(error) => Err(io::Error::other(error)),
    }
}

pub fn labels(hosts: &[&Host]) -> Vec<String> {
    let name_width = hosts
        .iter()
        .map(|host| host.name.chars().count())
        .max()
        .unwrap_or(0);
    hosts
        .iter()
        .map(|host| match &host.hostname {
            Some(hostname) if *hostname != host.name => {
                format!("{:name_width$}{COLUMN_GAP}{hostname}", host.name)
            }
            _ => host.name.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn host(name: &str, hostname: Option<&str>) -> Host {
        Host {
            name: name.to_string(),
            hostname: hostname.map(String::from),
            source: PathBuf::from("/home/someone/.ssh/config"),
        }
    }

    #[test]
    fn shows_the_hostname_in_a_column_next_to_the_name() {
        let hosts = [
            host("garden", Some("203.0.113.10")),
            host("legacy-web01", Some("10.0.0.4")),
        ];

        assert_eq!(
            labels(&hosts.iter().collect::<Vec<_>>()),
            vec!["garden        203.0.113.10", "legacy-web01  10.0.0.4"]
        );
    }

    #[test]
    fn shows_only_the_name_when_the_hostname_adds_nothing() {
        let hosts = [
            host("web-01.dev.acme.internal", None),
            host("192.0.2.50", Some("192.0.2.50")),
        ];

        assert_eq!(
            labels(&hosts.iter().collect::<Vec<_>>()),
            vec!["web-01.dev.acme.internal", "192.0.2.50"]
        );
    }
}
