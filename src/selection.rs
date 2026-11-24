use std::fmt;

use crate::config::{Profile, Settings};
use crate::picker;
use crate::search;
use crate::ssh_config::Host;

type NamedProfile<'s> = (&'s str, &'s Profile);

#[derive(Debug, PartialEq, Eq)]
pub enum Choice<'a> {
    Connect(&'a Host),
    Pick {
        hosts: Vec<&'a Host>,
        filter: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum NothingToPick {
    NoHosts,
    EmptyProfile(String),
}

impl fmt::Display for NothingToPick {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::NoHosts => write!(formatter, "the SSH config has no hosts to pick from"),
            Self::EmptyProfile(name) => write!(
                formatter,
                "profile '{name}' matches none of the hosts in the SSH config"
            ),
        }
    }
}

impl std::error::Error for NothingToPick {}

pub fn choose<'a>(
    hosts: &'a [Host],
    settings: &Settings,
    words: &[String],
    all_profiles: bool,
) -> Result<Choice<'a>, NothingToPick> {
    let visible: Vec<&Host> = hosts
        .iter()
        .filter(|host| !settings.hides(&host.name))
        .collect();
    let (profile, query) = profile_and_query(settings, words, all_profiles);

    if let Some(host) = visible.iter().find(|host| host.name == query) {
        return Ok(Choice::Connect(host));
    }

    let in_profile: Vec<&Host> = match profile {
        Some((_, profile)) => visible
            .into_iter()
            .filter(|host| profile.includes(host))
            .collect(),
        None => visible,
    };
    if in_profile.is_empty() {
        return Err(match profile {
            Some((name, _)) => NothingToPick::EmptyProfile(name.to_string()),
            None => NothingToPick::NoHosts,
        });
    }
    if !query.is_empty()
        && let [only_match] = search::literal_matches(&query, &picker::labels(&in_profile))[..]
    {
        return Ok(Choice::Connect(in_profile[only_match]));
    }
    Ok(Choice::Pick {
        hosts: in_profile,
        filter: query,
    })
}

fn profile_and_query<'s>(
    settings: &'s Settings,
    words: &[String],
    all_profiles: bool,
) -> (Option<NamedProfile<'s>>, String) {
    if all_profiles {
        return (None, words.join(" "));
    }
    if let Some((first, rest)) = words.split_first()
        && let Some(named) = settings.profile(first)
    {
        return (Some(named), rest.join(" "));
    }
    (settings.default_profile(), words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config;
    use std::path::{Path, PathBuf};

    fn parse(config: &str) -> config::Settings {
        config::parse(config, Path::new("/home/someone")).unwrap()
    }

    const CONFIG: &str = r#"
        hide = ["github.com"]

        [profiles.acme]
        hosts = ["*.internal", "legacy-*"]

        [profiles.home]
        hosts = ["nas", "garden"]

        [profiles.empty]
        hosts = ["nothing-*"]
    "#;

    const HOSTS: [&str; 6] = [
        "nas",
        "github.com",
        "garden",
        "legacy-web01",
        "web-01.dev.acme.internal",
        "api-01.dev.acme.internal",
    ];

    fn hosts() -> Vec<Host> {
        HOSTS
            .iter()
            .map(|name| Host {
                name: name.to_string(),
                hostname: None,
                source: PathBuf::from("/home/someone/.ssh/config"),
            })
            .collect()
    }

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }

    fn with_default(profile: &str) -> String {
        format!("default_profile = \"{profile}\"\n{CONFIG}")
    }

    fn picked(choice: Choice) -> (Vec<String>, String) {
        match choice {
            Choice::Pick { hosts, filter } => (
                hosts.into_iter().map(|host| host.name.clone()).collect(),
                filter,
            ),
            Choice::Connect(host) => panic!("connected straight to {}", host.name),
        }
    }

    fn choose_with(
        config: &str,
        line: &str,
        all_profiles: bool,
    ) -> Result<(Vec<String>, String), NothingToPick> {
        let settings = parse(config);
        let hosts = hosts();
        choose(&hosts, &settings, &words(line), all_profiles).map(picked)
    }

    #[test]
    fn without_a_profile_offers_every_host_that_is_not_hidden() {
        let (offered, filter) = choose_with(CONFIG, "", false).unwrap();

        assert_eq!(
            offered,
            vec![
                "nas",
                "garden",
                "legacy-web01",
                "web-01.dev.acme.internal",
                "api-01.dev.acme.internal"
            ]
        );
        assert_eq!(filter, "");
    }

    #[test]
    fn a_profile_named_first_offers_only_its_hosts() {
        let (offered, _) = choose_with(CONFIG, "home", false).unwrap();

        assert_eq!(offered, vec!["nas", "garden"]);
    }

    #[test]
    fn words_after_the_profile_start_the_filter() {
        let (offered, filter) = choose_with(CONFIG, "acme dev master", false).unwrap();

        assert_eq!(
            offered,
            vec![
                "legacy-web01",
                "web-01.dev.acme.internal",
                "api-01.dev.acme.internal"
            ]
        );
        assert_eq!(filter, "dev master");
    }

    #[test]
    fn the_default_profile_applies_when_no_profile_is_named() {
        let (offered, filter) = choose_with(&with_default("acme"), "dev", false).unwrap();

        assert_eq!(
            offered,
            vec![
                "legacy-web01",
                "web-01.dev.acme.internal",
                "api-01.dev.acme.internal"
            ]
        );
        assert_eq!(filter, "dev");
    }

    #[test]
    fn a_named_profile_wins_over_the_default() {
        let (offered, _) = choose_with(&with_default("acme"), "home", false).unwrap();

        assert_eq!(offered, vec!["nas", "garden"]);
    }

    #[test]
    fn all_profiles_ignores_the_default_and_treats_every_word_as_filter() {
        let (offered, filter) = choose_with(&with_default("acme"), "home", true).unwrap();

        assert_eq!(offered.len(), 5);
        assert_eq!(filter, "home");
    }

    #[test]
    fn an_exact_host_name_connects_even_outside_the_profile() {
        let settings = parse(&with_default("acme"));
        let hosts = hosts();

        let choice = choose(&hosts, &settings, &words("garden"), false).unwrap();

        assert_eq!(choice, Choice::Connect(&hosts[2]));
    }

    #[test]
    fn connects_straight_away_when_one_host_contains_every_word() {
        let settings = parse(CONFIG);
        let hosts = hosts();

        let choice = choose(&hosts, &settings, &words("acme dev api"), false).unwrap();

        assert_eq!(choice, Choice::Connect(&hosts[5]));
    }

    #[test]
    fn offers_a_single_fuzzy_match_instead_of_connecting() {
        let (offered, filter) = choose_with(CONFIG, "home gardn", false).unwrap();

        assert_eq!(offered, vec!["nas", "garden"]);
        assert_eq!(filter, "gardn");
    }

    #[test]
    fn a_hidden_host_is_never_connected_to_by_name() {
        let (offered, filter) = choose_with(CONFIG, "github.com", false).unwrap();

        assert!(!offered.contains(&"github.com".to_string()));
        assert_eq!(filter, "github.com");
    }

    #[test]
    fn a_profile_without_hosts_is_an_error() {
        assert_eq!(
            choose_with(CONFIG, "empty", false).unwrap_err(),
            NothingToPick::EmptyProfile("empty".to_string())
        );
    }

    #[test]
    fn a_config_without_visible_hosts_is_an_error() {
        let settings = parse("hide = [\"*\"]\n");
        let hosts = hosts();

        assert_eq!(
            choose(&hosts, &settings, &[], false).unwrap_err(),
            NothingToPick::NoHosts
        );
    }
}
