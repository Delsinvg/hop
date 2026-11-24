use std::fs;
use std::io;
use std::mem;
use std::path::{Path, PathBuf};

const MAX_INCLUDE_DEPTH: usize = 16;
const WILDCARDS: [char; 2] = ['*', '?'];
const NEGATION: char = '!';

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub name: String,
    pub hostname: Option<String>,
    pub source: PathBuf,
}

pub fn hosts(config: &Path, home: &Path) -> io::Result<Vec<Host>> {
    let reader = Reader { home };
    let mut blocks = Vec::new();
    reader.read(config, 0, &mut blocks)?;
    Ok(merge_by_name(blocks))
}

struct Block {
    name: Option<String>,
    hostname: Option<String>,
    source: PathBuf,
}

struct Reader<'a> {
    home: &'a Path,
}

impl Reader<'_> {
    fn read(&self, file: &Path, depth: usize, blocks: &mut Vec<Block>) -> io::Result<()> {
        if depth > MAX_INCLUDE_DEPTH {
            return Err(io::Error::other(format!(
                "{}: Includes are nested more than {MAX_INCLUDE_DEPTH} deep",
                file.display()
            )));
        }
        let text = fs::read_to_string(file).map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", file.display()))
        })?;

        let mut current_block = None;
        for (keyword, value) in text.lines().filter_map(directive) {
            match keyword.as_str() {
                "host" => {
                    blocks.push(Block {
                        name: first_concrete_name(&value),
                        hostname: None,
                        source: file.to_path_buf(),
                    });
                    current_block = Some(blocks.len() - 1);
                }
                "match" => current_block = None,
                "hostname" => {
                    if let Some(block) = current_block.map(|index| &mut blocks[index]) {
                        block.hostname.get_or_insert_with(|| first_argument(&value));
                    }
                }
                "include" => {
                    for included in arguments(&value)
                        .iter()
                        .flat_map(|pattern| self.matching_files(pattern))
                    {
                        self.read(&included, depth + 1, blocks)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn matching_files(&self, pattern: &str) -> Vec<PathBuf> {
        let path = self.resolve(pattern);
        let Ok(matches) = glob::glob(&path.to_string_lossy()) else {
            return Vec::new();
        };
        matches
            .filter_map(Result::ok)
            .filter(|path| path.is_file())
            .collect()
    }

    fn resolve(&self, pattern: &str) -> PathBuf {
        if let Some(below_home) = pattern.strip_prefix("~/") {
            return self.home.join(below_home);
        }
        if Path::new(pattern).is_absolute() {
            return PathBuf::from(pattern);
        }
        self.home.join(".ssh").join(pattern)
    }
}

fn directive(line: &str) -> Option<(String, String)> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return None;
    }
    let keyword_end = line
        .find(|character: char| character.is_whitespace() || character == '=')
        .unwrap_or(line.len());
    let (keyword, rest) = line.split_at(keyword_end);
    let rest = rest.trim_start();
    let value = rest.strip_prefix('=').unwrap_or(rest).trim_start();
    Some((keyword.to_ascii_lowercase(), value.to_string()))
}

fn arguments(value: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut argument = String::new();
    let mut quoted = false;
    for character in value.chars() {
        match character {
            '"' => quoted = !quoted,
            separator if separator.is_whitespace() && !quoted => {
                if !argument.is_empty() {
                    arguments.push(mem::take(&mut argument));
                }
            }
            other => argument.push(other),
        }
    }
    if !argument.is_empty() {
        arguments.push(argument);
    }
    arguments
}

fn first_argument(value: &str) -> String {
    arguments(value).into_iter().next().unwrap_or_default()
}

fn first_concrete_name(value: &str) -> Option<String> {
    arguments(value)
        .into_iter()
        .find(|pattern| !pattern.starts_with(NEGATION) && !pattern.contains(WILDCARDS))
}

fn merge_by_name(blocks: Vec<Block>) -> Vec<Host> {
    let mut hosts: Vec<Host> = Vec::new();
    for block in blocks {
        let Some(name) = block.name else {
            continue;
        };
        match hosts.iter_mut().find(|host| host.name == name) {
            Some(known) => {
                if known.hostname.is_none() {
                    known.hostname = block.hostname;
                }
            }
            None => hosts.push(Host {
                name,
                hostname: block.hostname,
                source: block.source,
            }),
        }
    }
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    struct SshDirectory {
        home: TempDir,
    }

    impl SshDirectory {
        fn new() -> Self {
            let home = TempDir::new().unwrap();
            fs::create_dir(home.path().join(".ssh")).unwrap();
            Self { home }
        }

        fn write(&self, relative_path: &str, text: &str) -> &Self {
            let path = self.home.path().join(".ssh").join(relative_path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
            self
        }

        fn read(&self) -> io::Result<Vec<Host>> {
            hosts(&self.home.path().join(".ssh/config"), self.home.path())
        }

        fn hosts(&self) -> io::Result<Vec<NameAndHostname>> {
            Ok(self
                .read()?
                .into_iter()
                .map(|host| (host.name, host.hostname))
                .collect())
        }

        fn names(&self) -> Vec<String> {
            self.read()
                .unwrap()
                .into_iter()
                .map(|host| host.name)
                .collect()
        }
    }

    type NameAndHostname = (String, Option<String>);

    fn host(name: &str, hostname: Option<&str>) -> NameAndHostname {
        (name.to_string(), hostname.map(String::from))
    }

    #[test]
    fn remembers_the_file_each_host_is_in() {
        let ssh = SshDirectory::new();
        ssh.write(
            "config",
            "Host garden
Include config.d/*
",
        )
        .write(
            "config.d/acme",
            "Host web-01.dev.acme.internal
",
        );

        let sources: Vec<PathBuf> = ssh
            .read()
            .unwrap()
            .into_iter()
            .map(|host| host.source)
            .collect();

        let ssh_directory = ssh.home.path().join(".ssh");
        assert_eq!(
            sources,
            vec![
                ssh_directory.join("config"),
                ssh_directory.join("config.d/acme")
            ]
        );
    }

    #[test]
    fn lists_hosts_in_the_order_of_the_file() {
        let ssh = SshDirectory::new();
        ssh.write(
            "config",
            "Host garden\n  HostName 203.0.113.10\n\nHost nas\n  User root\n",
        );

        assert_eq!(
            ssh.hosts().unwrap(),
            vec![host("garden", Some("203.0.113.10")), host("nas", None)]
        );
    }

    #[test]
    fn skips_wildcard_and_negated_patterns() {
        let ssh = SshDirectory::new();
        ssh.write(
            "config",
            "Host *\nHost *.internal 10.0.?\nHost web !web-old\n",
        );

        assert_eq!(ssh.names(), vec!["web"]);
    }

    #[test]
    fn lists_only_the_first_name_of_a_host_line() {
        let ssh = SshDirectory::new();
        ssh.write(
            "config",
            "Host nas 192.0.2.50\n  HostName 192.0.2.50\nHost *.local printer printer.local\n",
        );

        assert_eq!(
            ssh.hosts().unwrap(),
            vec![host("nas", Some("192.0.2.50")), host("printer", None)]
        );
    }

    #[test]
    fn accepts_any_case_equals_signs_and_quotes() {
        let ssh = SshDirectory::new();
        ssh.write("config", "host=\"db primary\"\n\thostname = 10.0.0.3\n");

        assert_eq!(
            ssh.hosts().unwrap(),
            vec![host("db primary", Some("10.0.0.3"))]
        );
    }

    #[test]
    fn ignores_comments_and_settings_outside_a_host_block() {
        let ssh = SshDirectory::new();
        ssh.write(
            "config",
            "# HostName comment\nHostName global.example\n# Host commented-out\nHost web\n",
        );

        assert_eq!(ssh.hosts().unwrap(), vec![host("web", None)]);
    }

    #[test]
    fn does_not_give_a_host_the_hostname_of_a_match_block() {
        let ssh = SshDirectory::new();
        ssh.write(
            "config",
            "Host web\nMatch user deploy\n  HostName 10.0.0.9\n",
        );

        assert_eq!(ssh.hosts().unwrap(), vec![host("web", None)]);
    }

    #[test]
    fn follows_includes_relative_to_the_ssh_directory_in_place() {
        let ssh = SshDirectory::new();
        ssh.write("config", "Host first\nInclude config.d/*\nHost last\n")
            .write("config.d/b-acme", "Host web-01.dev.acme.internal\n")
            .write("config.d/a-lab", "Host nas\n");

        assert_eq!(
            ssh.names(),
            vec!["first", "nas", "web-01.dev.acme.internal", "last"]
        );
    }

    #[test]
    fn follows_includes_starting_at_the_home_directory() {
        let ssh = SshDirectory::new();
        ssh.write("config", "Include ~/.ssh/extra/hosts\n")
            .write("extra/hosts", "Host garden\n");

        assert_eq!(ssh.names(), vec!["garden"]);
    }

    #[test]
    fn keeps_filling_the_host_block_after_an_include() {
        let ssh = SshDirectory::new();
        ssh.write("config", "Host web\nInclude other\n  HostName 10.0.0.5\n")
            .write("other", "");

        assert_eq!(ssh.hosts().unwrap(), vec![host("web", Some("10.0.0.5"))]);
    }

    #[test]
    fn skips_includes_that_match_nothing() {
        let ssh = SshDirectory::new();
        ssh.write("config", "Include missing/*\nHost web\n");

        assert_eq!(ssh.names(), vec!["web"]);
    }

    #[test]
    fn lists_a_host_named_twice_once_with_its_first_hostname() {
        let ssh = SshDirectory::new();
        ssh.write(
            "config",
            "Host web\nHost web\n  HostName 10.0.0.5\nHost web\n  HostName 10.0.0.6\n",
        );

        assert_eq!(ssh.hosts().unwrap(), vec![host("web", Some("10.0.0.5"))]);
    }

    #[test]
    fn refuses_includes_that_loop() {
        let ssh = SshDirectory::new();
        ssh.write("config", "Include config\n");

        assert!(ssh.hosts().is_err());
    }

    #[test]
    fn names_the_file_it_could_not_read() {
        let ssh = SshDirectory::new();

        let error = ssh.hosts().unwrap_err();

        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(error.to_string().contains(".ssh/config"));
    }
}
