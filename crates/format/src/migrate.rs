//! Version migrations.
//!
//! Each step rewrites the raw JSON tree of a file from version N to N + 1.
//! `MIGRATIONS[k]` upgrades version `k + 1` to `k + 2`, so the current version
//! is always `MIGRATIONS.len() + 1` (checked at compile time below).
//!
//! To change the schema: bump [`FORMAT_VERSION`], append a step here, update
//! `schema.rs`, and add an old-version fixture that exercises the step.

use serde_json::Value;

use crate::{FORMAT_VERSION, FormatError};

/// Upgrades a JSON tree by one version, or explains why it can't.
pub(crate) type Migration = fn(&mut Value) -> Result<(), String>;

/// All migration steps, oldest first. Empty while version 1 is the only version.
pub(crate) const MIGRATIONS: &[Migration] = &[];

const _: () = assert!(
    MIGRATIONS.len() + 1 == FORMAT_VERSION as usize,
    "every format version above 1 needs exactly one migration step"
);

/// Runs `steps` on `tree`, starting at version `from` (1-based), and sets
/// `version` to the final version.
pub(crate) fn run(tree: &mut Value, from: u32, steps: &[Migration]) -> Result<(), FormatError> {
    let first = (from as usize).saturating_sub(1);
    for (k, step) in steps.iter().enumerate().skip(first) {
        step(tree).map_err(|message| FormatError::Migration {
            from: k as u32 + 1,
            message,
        })?;
    }
    if let Some(object) = tree.as_object_mut() {
        object.insert("version".into(), Value::from(steps.len() + 1));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Test-only chain: v1 renames `w` to `width`, v2 adds a default `extra`.
    fn v1_to_v2(tree: &mut Value) -> Result<(), String> {
        let w = tree
            .as_object_mut()
            .and_then(|o| o.remove("w"))
            .ok_or("missing w")?;
        tree["width"] = w;
        Ok(())
    }

    fn v2_to_v3(tree: &mut Value) -> Result<(), String> {
        tree["extra"] = json!(true);
        Ok(())
    }

    const STEPS: &[Migration] = &[v1_to_v2, v2_to_v3];

    #[test]
    fn runs_full_chain() {
        let mut tree = json!({ "version": 1, "w": 5 });
        run(&mut tree, 1, STEPS).unwrap();
        assert_eq!(tree, json!({ "version": 3, "width": 5, "extra": true }));
    }

    #[test]
    fn starts_mid_chain() {
        let mut tree = json!({ "version": 2, "width": 5 });
        run(&mut tree, 2, STEPS).unwrap();
        assert_eq!(tree, json!({ "version": 3, "width": 5, "extra": true }));
    }

    #[test]
    fn reports_failing_step() {
        let mut tree = json!({ "version": 1 });
        let err = run(&mut tree, 1, STEPS).unwrap_err();
        assert_eq!(
            err,
            FormatError::Migration {
                from: 1,
                message: "missing w".into()
            }
        );
    }
}
