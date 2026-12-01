use crate::reconciliation::{
    PulledState, StateResourceMode, historical_resource, normalize_provider_source,
};
use miette::{IntoDiagnostic, Result};
use serde_json::Value;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};

pub fn run_tfmigrate_terraform(
    tf_bin: &Path,
    source_dir: &Path,
    current_dir: &Path,
    args: &[String],
) -> Result<ExitStatus> {
    // Only the source half of tfmigrate's move has stale data. Both state
    // arguments must point to temporary snapshots, not the module backend.
    if current_dir == source_dir
        && let [state, mv, options @ ..] = args
        && state == "state"
        && mv == "mv"
        && let Some(snapshot) = options.iter().find_map(|arg| arg.strip_prefix("-state="))
        && let Some(destination) = options
            .iter()
            .find_map(|arg| arg.strip_prefix("-state-out="))
        && Path::new(snapshot).is_absolute()
        && Path::new(destination).is_absolute()
        && snapshot != destination
    {
        let state = std::fs::read(snapshot).into_diagnostic()?;
        if !state.is_empty() {
            let state = serde_json::from_slice(&state).into_diagnostic()?;
            let config = std::fs::read(source_dir.join("main.tf.json")).into_diagnostic()?;
            let config = serde_json::from_slice(&config).into_diagnostic()?;
            let addresses = orphaned_data_addresses(&state, &config);
            if !addresses.is_empty() {
                // An empty working directory keeps state rm off the backend.
                let scratch = tempfile::tempdir().into_diagnostic()?;
                let status = Command::new(tf_bin)
                    .current_dir(scratch.path())
                    .env_remove("TF_DATA_DIR")
                    .args(["state", "rm", "-backup=/dev/null"])
                    .arg(format!("-state={snapshot}"))
                    .args(addresses)
                    .stdout(Stdio::null())
                    .status()
                    .into_diagnostic()?;
                if !status.success() {
                    return Ok(status);
                }
            }
        }
    }
    Command::new(tf_bin)
        .current_dir(current_dir)
        .args(args)
        .status()
        .into_diagnostic()
}

fn orphaned_data_addresses(state: &PulledState, config: &Value) -> Vec<String> {
    if state.version != 4 {
        return Vec::new();
    }
    let providers: std::collections::BTreeSet<_> = config
        .pointer("/terraform/required_providers")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(serde_json::Map::values)
        .filter_map(|provider| provider.get("source")?.as_str())
        .map(normalize_provider_source)
        .collect();
    state
        .resources
        .iter()
        .filter(|entry| {
            matches!(entry.mode, StateResourceMode::Data)
                && entry.module.is_none()
                && config["data"][&entry.resource_type]
                    .get(&entry.name)
                    .is_none()
        })
        .filter_map(|entry| historical_resource(entry).ok())
        .filter(|entry| {
            entry.provider.source != "terraform.io/builtin/terraform"
                && !providers.contains(entry.provider.source.as_str())
        })
        .map(|entry| entry.address)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{PulledState, orphaned_data_addresses};
    use serde_json::json;

    #[test]
    fn test_orphan_cleanup_only_selects_removed_root_data_with_missing_providers() {
        let removed_provider = r#"provider["registry.opentofu.org/hashicorp/kubernetes"].dev"#;
        let state: PulledState = serde_json::from_value(json!({
            "version": 4,
            "resources": [
                {"mode": "data", "type": "kubernetes_service_v1", "name": "old", "provider": removed_provider},
                {"mode": "data", "type": "kubernetes_service_v1", "name": "current", "provider": removed_provider},
                {"mode": "managed", "type": "kubernetes_service_v1", "name": "managed", "provider": removed_provider},
                {"mode": "data", "type": "kubernetes_service_v1", "name": "old", "provider": removed_provider, "module": "module.child"},
                {"mode": "data", "type": "cloudflare_zone", "name": "old", "provider": "provider[\"registry.terraform.io/cloudflare/cloudflare\"]"},
                {"mode": "data", "type": "terraform_remote_state", "name": "old", "provider": "provider[\"terraform.io/builtin/terraform\"]"}
            ]
        }))
        .unwrap();
        let config = json!({
            "terraform": {"required_providers": {"cloudflare": {"source": "cloudflare/cloudflare"}}},
            "data": {"kubernetes_service_v1": {"current": {}}}
        });

        let addresses = orphaned_data_addresses(&state, &config);

        assert_eq!(addresses, ["data.kubernetes_service_v1.old"]);
    }
}
