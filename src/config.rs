use std::collections::BTreeMap;
use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use glob::Pattern;
use serde::Deserialize;

use crate::ssh_config::Host;

const HOME_PREFIX: &str = "~/";
const SYNCED_DIRECTORY: &str = ".ssh/config.d";

#[derive(Debug)]
pub struct Settings {
    hidden: Vec<Pattern>,
    profiles: BTreeMap<String, Profile>,
    default_profile: Option<String>,
}

impl Settings {
    pub fn hides(&self, host: &str) -> bool {
        self.hidden.iter().any(|pattern| pattern.matches(host))
    }

    pub fn profile(&self, name: &str) -> Option<(&str, &Profile)> {
        self.profiles
            .get_key_value(name)
            .map(|(name, profile)| (name.as_str(), profile))
    }

    pub fn default_profile(&self) -> Option<(&str, &Profile)> {
        self.profile(self.default_profile.as_deref()?)
    }

    pub fn synced_profiles(&self) -> impl Iterator<Item = (&str, &Profile, &Inventories)> {
        self.profiles.iter().filter_map(|(name, profile)| {
            let inventories = profile.inventories.as_ref()?;
            Some((name.as_str(), profile, inventories))
        })
    }
}

#[derive(Debug)]
pub struct Profile {
    patterns: Vec<Pattern>,
    inventories: Option<Inventories>,
    pub synced_file: PathBuf,
}

impl Profile {
    pub fn includes(&self, host: &Host) -> bool {
        host.source == self.synced_file
            || self
                .patterns
                .iter()
                .any(|pattern| pattern.matches(&host.name))
    }
}

#[derive(Debug)]
pub struct Inventories {
    pub root: PathBuf,
    pub files: Vec<String>,
}

#[derive(Debug)]
pub struct ConfigError {
    path: PathBuf,
    reason: String,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{}: {}", self.path.display(), self.reason)
    }
}

impl std::error::Error for ConfigError {}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    #[serde(default)]
    hide: Vec<String>,
    #[serde(default)]
    profiles: BTreeMap<String, ProfileFile>,
    default_profile: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileFile {
    #[serde(default)]
    hosts: Vec<String>,
    inventories: Option<InventoriesFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InventoriesFile {
    root: String,
    files: Vec<String>,
}

pub fn load(home: &Path) -> Result<Settings, ConfigError> {
    load_from(&config_path(home), home)
}

fn config_path(home: &Path) -> PathBuf {
    env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"))
        .join("hop/config.toml")
}

fn load_from(path: &Path, home: &Path) -> Result<Settings, ConfigError> {
    let failure = |reason: String| ConfigError {
        path: path.to_path_buf(),
        reason,
    };
    match fs::read_to_string(path) {
        Ok(text) => parse(&text, home).map_err(failure),
        Err(error) if error.kind() == io::ErrorKind::NotFound => parse("", home).map_err(failure),
        Err(error) => Err(failure(error.to_string())),
    }
}

pub fn parse(text: &str, home: &Path) -> Result<Settings, String> {
    let file: ConfigFile = toml::from_str(text).map_err(|error| error.message().to_string())?;

    if let Some(name) = &file.default_profile
        && !file.profiles.contains_key(name)
    {
        return Err(format!(
            "default_profile: there is no profile named '{name}'"
        ));
    }

    let profiles = file
        .profiles
        .into_iter()
        .map(|(name, profile)| {
            let patterns = patterns(&profile.hosts, &format!("profiles.{name}.hosts"))?;
            let inventories = profile.inventories.map(|inventories| Inventories {
                root: expand_home(&inventories.root, home),
                files: inventories.files,
            });
            let synced_file = home.join(SYNCED_DIRECTORY).join(&name);
            Ok((
                name,
                Profile {
                    patterns,
                    inventories,
                    synced_file,
                },
            ))
        })
        .collect::<Result<_, String>>()?;

    Ok(Settings {
        hidden: patterns(&file.hide, "hide")?,
        profiles,
        default_profile: file.default_profile,
    })
}

fn patterns(texts: &[String], setting: &str) -> Result<Vec<Pattern>, String> {
    texts
        .iter()
        .map(|text| {
            Pattern::new(text)
                .map_err(|error| format!("{setting}: '{text}' is not a valid pattern ({error})"))
        })
        .collect()
}

fn expand_home(path: &str, home: &Path) -> PathBuf {
    match path.strip_prefix(HOME_PREFIX) {
        Some(inside_home) => home.join(inside_home),
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    const HOME: &str = "/home/someone";

    const EXAMPLE: &str = r#"
        hide = ["github.com", "gitlab.com"]
        default_profile = "acme"

        [profiles.acme]
        hosts = ["legacy-*"]

        [profiles.acme.inventories]
        root = "~/Documents/projects"
        files = ["shop/deploy/inventory.yml"]

        [profiles.home]
        hosts = ["nas", "garden"]
    "#;

    fn example() -> Settings {
        parse(EXAMPLE, Path::new(HOME)).unwrap()
    }

    fn host(name: &str, source: &str) -> Host {
        Host {
            name: name.to_string(),
            hostname: None,
            source: PathBuf::from(source),
        }
    }

    #[test]
    fn hides_the_listed_hosts() {
        let settings = example();

        assert!(settings.hides("github.com"));
        assert!(!settings.hides("garden"));
    }

    #[test]
    fn a_profile_includes_hosts_matching_its_patterns() {
        let settings = example();
        let (_, acme) = settings.profile("acme").unwrap();

        assert!(acme.includes(&host("legacy-web01", "/home/someone/.ssh/config")));
        assert!(!acme.includes(&host("garden", "/home/someone/.ssh/config")));
    }

    #[test]
    fn a_profile_includes_every_host_in_its_synced_file() {
        let settings = example();
        let (_, acme) = settings.profile("acme").unwrap();

        assert!(acme.includes(&host(
            "web-01.dev.acme.internal",
            "/home/someone/.ssh/config.d/acme"
        )));
    }

    #[test]
    fn lists_only_profiles_with_inventories_for_syncing() {
        let settings = example();

        let synced: Vec<_> = settings.synced_profiles().collect();

        assert_eq!(synced.len(), 1);
        let (name, _, inventories) = synced[0];
        assert_eq!(name, "acme");
        assert_eq!(
            inventories.root,
            PathBuf::from("/home/someone/Documents/projects")
        );
        assert_eq!(inventories.files, vec!["shop/deploy/inventory.yml"]);
    }

    #[test]
    fn names_the_default_profile() {
        assert_eq!(example().default_profile().unwrap().0, "acme");
    }

    #[test]
    fn refuses_a_default_profile_that_does_not_exist() {
        let error = parse("default_profile = \"work\"\n", Path::new(HOME)).unwrap_err();

        assert_eq!(error, "default_profile: there is no profile named 'work'");
    }

    #[test]
    fn refuses_an_invalid_pattern_naming_where_it_is() {
        let error = parse("[profiles.home]\nhosts = [\"[web\"]\n", Path::new(HOME)).unwrap_err();

        assert!(error.starts_with("profiles.home.hosts: '[web' is not a valid pattern"));
    }

    #[test]
    fn refuses_unknown_settings() {
        assert!(parse("hidden = [\"github.com\"]\n", Path::new(HOME)).is_err());
        assert!(
            parse(
                "[profiles.home.inventories]\nroot = \"~\"\nfile = []\n",
                Path::new(HOME)
            )
            .is_err()
        );
    }

    #[test]
    fn works_without_a_config_file() {
        let directory = TempDir::new().unwrap();

        let settings = load_from(&directory.path().join("config.toml"), Path::new(HOME)).unwrap();

        assert!(settings.default_profile().is_none());
        assert!(!settings.hides("github.com"));
    }

    #[test]
    fn names_the_config_file_when_it_is_invalid() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("config.toml");
        fs::write(&path, "hide = 1\n").unwrap();

        let error = load_from(&path, Path::new(HOME)).unwrap_err().to_string();

        assert!(error.starts_with(&path.display().to_string()));
    }
}
