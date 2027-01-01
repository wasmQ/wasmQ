use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use wasmq::proto::task::TaskIdentifier;

use super::{Redactor, Result, SecretStore, validate_name};

/// A string in job arguments starting with this is a reference to a secret
pub const REFERENCE_PREFIX: &str = "$secret.";

/// Arguments for a single attempt. Holds secret values: must not be stored.
pub struct Resolved {
    pub args: Value,
    pub redactor: Redactor,
}

/// Names of the secrets referred to by `args`
pub fn references(args: &Value) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    collect(args, &mut names);
    names
}

/// Replaces every reference in `args` by its value.
///
/// The store is only used if there are references.
pub fn resolve(args: &Value, task: &TaskIdentifier, store: &dyn SecretStore) -> Result<Resolved> {
    let names = references(args);
    let mut args = args.clone();

    if names.is_empty() {
        return Ok(Resolved {
            args,
            redactor: Redactor::default(),
        });
    }

    for name in &names {
        validate_name(name)?;
    }

    let values = store.get(&names, task)?;
    substitute(&mut args, &values);

    Ok(Resolved {
        args,
        redactor: Redactor::new(values.values()),
    })
}

fn collect(value: &Value, names: &mut BTreeSet<String>) {
    match value {
        Value::String(string) => {
            if let Some(name) = string.strip_prefix(REFERENCE_PREFIX) {
                names.insert(name.to_string());
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect(item, names)),
        Value::Object(map) => map.values().for_each(|item| collect(item, names)),
        _ => {}
    }
}

fn substitute(value: &mut Value, values: &BTreeMap<String, String>) {
    match value {
        Value::String(string) => {
            if let Some(secret) = string
                .strip_prefix(REFERENCE_PREFIX)
                .and_then(|name| values.get(name))
            {
                *string = secret.clone();
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| substitute(item, values)),
        Value::Object(map) => map.values_mut().for_each(|item| substitute(item, values)),
        _ => {}
    }
}
