use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Component, Path};

use crate::config::Inventories;
use crate::inventory::{self, InventoryHost};

const OWNERSHIP_MARKER: &str = "# Written by hop sync";

pub struct Synced {
    pub text: String,
    pub host_count: usize,
}

pub fn collect(profile: &str, inventories: &Inventories) -> io::Result<Synced> {
    let mut usages_per_host: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in &inventories.files {
        let project = project_of(file);
        for host in inventory::read(&inventories.root.join(file))? {
            let usage = usage(&project, &host);
            let usages = usages_per_host.entry(host.hostname).or_default();
            if !usages.contains(&usage) {
                usages.push(usage);
            }
        }
    }
    Ok(Synced {
        host_count: usages_per_host.len(),
        text: render(profile, &usages_per_host),
    })
}

pub fn write(path: &Path, text: &str) -> io::Result<()> {
    match fs::read_to_string(path) {
        Ok(existing) if !existing.starts_with(OWNERSHIP_MARKER) => {
            return Err(io::Error::other(format!(
                "{}: not overwriting a file that hop sync did not write",
                path.display()
            )));
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    if let Some(directory) = path.parent() {
        fs::create_dir_all(directory)?;
    }
    fs::write(path, text)
}

fn project_of(inventory_file: &str) -> String {
    match Path::new(inventory_file).components().next() {
        Some(Component::Normal(first)) => first.to_string_lossy().into_owned(),
        _ => inventory_file.to_string(),
    }
}

fn usage(project: &str, host: &InventoryHost) -> String {
    match &host.stage {
        Some(stage) => format!("{project} ({stage})"),
        None => project.to_string(),
    }
}

fn render(profile: &str, usages_per_host: &BTreeMap<String, Vec<String>>) -> String {
    let header = format!(
        "{OWNERSHIP_MARKER} for the profile '{profile}'. Run hop sync again instead of editing this file.\n"
    );
    let blocks = usages_per_host
        .iter()
        .map(|(hostname, usages)| format!("\n# {}\nHost {hostname}\n", usages.join(", ")));
    std::iter::once(header).chain(blocks).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn inventories_in(directory: &TempDir, files: &[(&str, &str)]) -> Inventories {
        for (path, text) in files {
            let path = directory.path().join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Inventories {
            root: directory.path().to_path_buf(),
            files: files.iter().map(|(path, _)| path.to_string()).collect(),
        }
    }

    #[test]
    fn writes_each_host_once_with_the_projects_and_stages_that_use_it() {
        let directory = TempDir::new().unwrap();
        let inventories = inventories_in(
            &directory,
            &[
                (
                    "billing/deploy/inventory.yml",
                    "hosts:\n  web-01.dev.acme.internal: { labels: { stage: development } }\n",
                ),
                (
                    "shop/deploy/inventory.yml",
                    "hosts:\n  web-01.dev.acme.internal: { labels: { stage: development } }\n  api-01.dev.acme.internal: {}\n",
                ),
            ],
        );

        let synced = collect("acme", &inventories).unwrap();

        assert_eq!(synced.host_count, 2);
        assert_eq!(
            synced.text,
            "# Written by hop sync for the profile 'acme'. Run hop sync again instead of editing this file.\n\
             \n# shop\nHost api-01.dev.acme.internal\n\
             \n# billing (development), shop (development)\nHost web-01.dev.acme.internal\n"
        );
    }

    #[test]
    fn names_the_inventory_it_could_not_read() {
        let directory = TempDir::new().unwrap();
        let inventories = Inventories {
            root: directory.path().to_path_buf(),
            files: vec!["missing/deploy/inventory.yml".to_string()],
        };

        let error = collect("acme", &inventories).err().unwrap();

        assert!(error.to_string().contains("missing/deploy/inventory.yml"));
    }

    #[test]
    fn creates_the_file_and_its_directory() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join(".ssh/config.d/acme");

        write(&path, "# Written by hop sync for the profile 'acme'.\n").unwrap();

        assert!(
            fs::read_to_string(&path)
                .unwrap()
                .starts_with(OWNERSHIP_MARKER)
        );
    }

    #[test]
    fn overwrites_a_file_it_wrote_before() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("acme");
        fs::write(&path, "# Written by hop sync, old\nHost gone\n").unwrap();

        write(&path, "# Written by hop sync, new\n").unwrap();

        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# Written by hop sync, new\n"
        );
    }

    #[test]
    fn leaves_a_file_it_did_not_write_alone() {
        let directory = TempDir::new().unwrap();
        let path = directory.path().join("acme");
        fs::write(&path, "Host handwritten\n").unwrap();

        assert!(write(&path, "# Written by hop sync\n").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "Host handwritten\n");
    }
}
