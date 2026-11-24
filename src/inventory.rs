use std::fs;
use std::io;
use std::path::Path;

use serde_norway::{Mapping, Value};

const MERGE_KEY: &str = "<<";
const HIDDEN_HOST_PREFIX: char = '.';

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InventoryHost {
    pub hostname: String,
    pub stage: Option<String>,
}

pub fn read(path: &Path) -> io::Result<Vec<InventoryHost>> {
    let failure = |reason: String| io::Error::other(format!("{}: {reason}", path.display()));
    let text = fs::read_to_string(path).map_err(|error| failure(error.to_string()))?;
    parse(&text).map_err(failure)
}

fn parse(text: &str) -> Result<Vec<InventoryHost>, String> {
    let mut inventory: Value = serde_norway::from_str(text).map_err(|error| error.to_string())?;
    resolve_merges(&mut inventory);

    let entries = match inventory.get("hosts") {
        Some(hosts) => hosts,
        None => &inventory,
    };
    let Some(entries) = entries.as_mapping() else {
        return Ok(Vec::new());
    };

    Ok(entries
        .iter()
        .filter_map(|(key, settings)| host(key.as_str()?, settings))
        .collect())
}

fn host(key: &str, settings: &Value) -> Option<InventoryHost> {
    if key.starts_with(HIDDEN_HOST_PREFIX) {
        return None;
    }
    let hostname = text_at(settings, &["hostname"]).unwrap_or(key);
    if !is_domain_name(hostname) {
        return None;
    }
    let stage = text_at(settings, &["labels", "stage"]).or_else(|| text_at(settings, &["stage"]));
    Some(InventoryHost {
        hostname: hostname.to_string(),
        stage: stage.map(String::from),
    })
}

fn text_at<'a>(value: &'a Value, path: &[&str]) -> Option<&'a str> {
    path.iter()
        .try_fold(value, |value, key| value.get(key))?
        .as_str()
}

fn is_domain_name(hostname: &str) -> bool {
    let is_ip_address = hostname
        .chars()
        .all(|character| character.is_ascii_digit() || character == '.');
    hostname.contains('.') && !is_ip_address
}

fn resolve_merges(value: &mut Value) {
    match value {
        Value::Mapping(mapping) => {
            mapping.values_mut().for_each(resolve_merges);
            if let Some(merged) = mapping.remove(MERGE_KEY) {
                merge_into(mapping, merged);
            }
        }
        Value::Sequence(sequence) => sequence.iter_mut().for_each(resolve_merges),
        Value::Tagged(tagged) => resolve_merges(&mut tagged.value),
        _ => {}
    }
}

fn merge_into(mapping: &mut Mapping, merged: Value) {
    match merged {
        Value::Mapping(source) => {
            for (key, value) in source {
                mapping.entry(key).or_insert(value);
            }
        }
        Value::Sequence(sources) => {
            for source in sources {
                merge_into(mapping, source);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn host(hostname: &str, stage: Option<&str>) -> InventoryHost {
        InventoryHost {
            hostname: hostname.to_string(),
            stage: stage.map(String::from),
        }
    }

    #[test]
    fn reads_hosts_named_by_their_key_with_the_stage_from_their_labels() {
        let inventory = r#"
hosts:
  template-default: &default
    remote_user: deploy
    labels: &default-labels
      sentry: "true"
  web-01.dev.acme.internal:
    <<: *default
    labels: { <<: *default-labels, stage: development }
"#;

        assert_eq!(
            parse(inventory).unwrap(),
            vec![host("web-01.dev.acme.internal", Some("development"))]
        );
    }

    #[test]
    fn follows_a_chain_of_merges_for_the_stage() {
        let inventory = r#"
hosts:
  template-default: &default
    remote_user: deploy
  queue-01.dev.acme.internal: &development
    <<: *default
    labels: { stage: development }
  queue-01.stg.acme.internal: &staging
    <<: *development
    labels: { stage: staging }
  queue-02.stg.acme.internal: { <<: *staging }
"#;

        assert_eq!(
            parse(inventory).unwrap(),
            vec![
                host("queue-01.dev.acme.internal", Some("development")),
                host("queue-01.stg.acme.internal", Some("staging")),
                host("queue-02.stg.acme.internal", Some("staging")),
            ]
        );
    }

    #[test]
    fn prefers_the_hostname_over_the_key() {
        let inventory = r#"
hosts:
  template-default: &default
    hostname: ~
  acme.production.web.1:
    <<: *default
    hostname: web-01.prd.acme.internal
    labels: { stage: production }
"#;

        assert_eq!(
            parse(inventory).unwrap(),
            vec![host("web-01.prd.acme.internal", Some("production"))]
        );
    }

    #[test]
    fn skips_hosts_that_only_have_an_ip_address() {
        let inventory = r#"
hosts:
  production.web.1:
    hostname: 10.0.0.5
  production.legacy.1:
    hostname: 10.0.0.209
"#;

        assert!(parse(inventory).unwrap().is_empty());
    }

    #[test]
    fn reads_the_top_level_format_skipping_hidden_hosts() {
        let inventory = r#"
.base: &base
  forwardAgent: true
.default: &default
  <<: *base
prod.web:
  <<: *default
  hostname: erp.prd.acme.internal
  stage: prod
"#;

        assert_eq!(
            parse(inventory).unwrap(),
            vec![host("erp.prd.acme.internal", Some("prod"))]
        );
    }

    #[test]
    fn a_host_without_a_stage_has_none() {
        assert_eq!(
            parse("simulator-01.dev.acme.internal: {}\n").unwrap(),
            vec![host("simulator-01.dev.acme.internal", None)]
        );
    }

    #[test]
    fn reports_invalid_yaml() {
        assert!(parse("hosts: [unclosed\n").is_err());
    }
}
