use miette::{IntoDiagnostic, Result, WrapErr};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;

#[derive(Deserialize)]
struct Plan {
    format_version: String,
    applyable: Option<bool>,
    complete: Option<bool>,
    #[serde(default)]
    errored: bool,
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

#[derive(Debug)]
pub struct PlannedChange {
    pub address: String,
    pub previous_address: Option<String>,
    pub actions: Vec<String>,
    pub importing: bool,
    pub output: bool,
}

impl fmt::Display for PlannedChange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.importing {
            write!(f, "import ")?;
        }
        if let Some(previous) = &self.previous_address {
            write!(f, "move {previous} to ")?;
        }
        if self.actions != ["no-op"] {
            write!(f, "{} ", self.actions.join(", "))?;
        }
        if self.output {
            write!(f, "output ")?;
        }
        f.write_str(&self.address)
    }
}

pub fn inspect_plan(json: &[u8], reports_changes: bool) -> Result<Vec<PlannedChange>> {
    let plan: Plan = serde_json::from_slice(json)
        .into_diagnostic()
        .wrap_err("Could not read OpenTofu/Terraform plan JSON")?;
    if plan.format_version.split('.').next() != Some("1") {
        return Err(miette::miette!(
            "Unsupported OpenTofu/Terraform plan format: {}",
            plan.format_version
        ));
    }
    if plan.errored || plan.complete == Some(false) {
        return Err(miette::miette!("OpenTofu/Terraform plan is incomplete"));
    }

    let has_checks = !plan.checks.is_empty();
    let mut failures = Vec::new();
    for check in plan.checks {
        let address = check.address.to_display;
        match check.status.as_str() {
            "pass" => {}
            "fail" => failures.push(format!("Assertion failed: {address}")),
            status => failures.push(format!("Assertion unverified: {address} ({status})")),
        }
    }
    if !failures.is_empty() {
        return Err(miette::miette!("{}", failures.join("\n  ")));
    }

    let mut changes = Vec::new();
    let mut has_check_reads = false;
    for resource in plan.resource_changes {
        if resource.is_check_read() {
            has_check_reads = true;
        } else if resource.changes_state() {
            changes.push(PlannedChange {
                address: resource.address,
                previous_address: resource.previous_address,
                actions: resource.change.actions,
                importing: resource.change.importing.is_some(),
                output: false,
            });
        }
    }
    changes.extend(
        plan.output_changes
            .into_iter()
            .filter(|(_, change)| change.actions != ["no-op"])
            .map(|(name, change)| PlannedChange {
                address: format!("output.{name}"),
                previous_address: None,
                actions: change.actions,
                importing: false,
                output: true,
            }),
    );
    if changes.is_empty() && reports_changes && (!has_check_reads || !has_checks) {
        return Err(miette::miette!(
            "OpenTofu/Terraform reported changes absent from the plan JSON"
        ));
    }
    if !changes.is_empty() && plan.applyable == Some(false) {
        return Err(miette::miette!("OpenTofu/Terraform plan is not applyable"));
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::inspect_plan;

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

        let result = inspect_plan(plan, false);

        assert!(result.is_ok());
    }
}
