use miette::{IntoDiagnostic, Result, WrapErr};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
struct Plan {
    format_version: String,
    #[serde(default)]
    resource_changes: Vec<ResourceChange>,
    #[serde(default)]
    output_changes: BTreeMap<String, Change>,
    #[serde(default)]
    checks: Vec<Check>,
}

#[derive(Deserialize)]
struct ResourceChange {
    address: String,
    previous_address: Option<String>,
    mode: String,
    action_reason: Option<String>,
    change: Change,
}

#[derive(Deserialize)]
struct Change {
    actions: Vec<String>,
    importing: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct Check {
    address: CheckAddress,
    status: String,
}

#[derive(Deserialize)]
struct CheckAddress {
    to_display: String,
}

impl ResourceChange {
    fn changes_state(&self) -> bool {
        self.previous_address.is_some()
            || self.change.importing.is_some()
            || self.change.actions != ["no-op"]
    }

    fn is_check_read(&self) -> bool {
        self.mode == "data"
            && self.action_reason.as_deref() == Some("read_because_check_nested")
            && self.change.actions == ["read"]
            && self.previous_address.is_none()
            && self.change.importing.is_none()
    }
}

pub fn check_plan(json: &[u8], reports_changes: bool) -> Result<()> {
    let plan: Plan = serde_json::from_slice(json)
        .into_diagnostic()
        .wrap_err("Could not read OpenTofu/Terraform plan JSON")?;
    if plan.format_version.split('.').next() != Some("1") {
        return Err(miette::miette!(
            "Unsupported OpenTofu/Terraform plan format: {}",
            plan.format_version
        ));
    }

    let mut changes = Vec::new();
    let mut has_check_reads = false;
    for resource in &plan.resource_changes {
        if resource.is_check_read() {
            has_check_reads = true;
        } else if resource.changes_state() {
            changes.push(resource.address.clone());
        }
    }
    changes.extend(
        plan.output_changes
            .iter()
            .filter(|(_, change)| change.actions != ["no-op"])
            .map(|(name, _)| format!("output.{name}")),
    );

    let mut failures = Vec::new();
    if !changes.is_empty() {
        failures.push(format!(
            "OpenTofu/Terraform plan reports changes: {}",
            changes.join(", ")
        ));
    } else if reports_changes && (!has_check_reads || plan.checks.is_empty()) {
        failures.push("OpenTofu/Terraform plan reports changes".to_owned());
    }
    for check in plan.checks {
        let address = check.address.to_display;
        match check.status.as_str() {
            "pass" => {}
            "fail" => failures.push(format!("Assertion failed: {address}")),
            status => failures.push(format!("Assertion unverified: {address} ({status})")),
        }
    }

    if failures.is_empty() {
        Ok(())
    } else {
        Err(miette::miette!("{}", failures.join("\n  ")))
    }
}

#[cfg(test)]
mod tests {
    use super::check_plan;

    #[test]
    fn test_refresh_differences_without_proposed_changes_pass() {
        let plan = br#"{
            "format_version": "1.2",
            "resource_drift": [{
                "address": "example_resource.refresh_only",
                "mode": "managed",
                "change": {"actions": ["update"]}
            }]
        }"#;

        let result = check_plan(plan, false);

        assert!(result.is_ok());
    }
}
