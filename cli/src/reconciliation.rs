use crate::cli::{Env, parse_env};
use crate::logger::Logger;
use crate::terraform::{self, CommandTimeout, INIT_STATE_FILE, read_timeout};
use crate::workspace::Workspace;
use miette::{IntoDiagnostic, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reconciliation<'a> {
    pub environment: &'a str,
    pub state_resources: Vec<HistoricalResource>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct HistoricalProvider {
    pub source: String,
    pub alias: String,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct HistoricalResource {
    pub address: String,
    #[serde(flatten)]
    pub provider: HistoricalProvider,
}

pub fn environment_names(workspace: &Workspace) -> Result<BTreeSet<Env>> {
    let root = workspace.target_dir().join(".cuet");
    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(BTreeSet::new());
        }
        Err(error) => {
            return Err(error).into_diagnostic().map_err(|error| {
                miette::miette!("Failed to inspect '{}': {error}", root.display())
            });
        }
    };
    let mut environments = BTreeSet::new();
    for entry in entries {
        let entry = entry.into_diagnostic()?;
        if !entry.file_type().into_diagnostic()?.is_dir() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let Ok(environment) = parse_env(name) else {
            continue;
        };
        let path = entry.path();
        if !path.join(INIT_STATE_FILE).is_file() {
            continue;
        }
        environments.insert(environment);
    }
    Ok(environments)
}

pub fn inspect<'a>(
    logger: &Logger,
    workspace: &Workspace,
    tf_bin: &Path,
    environment: &'a str,
    timeout: Option<Duration>,
    refresh_config: impl FnOnce() -> Result<()>,
) -> Result<Option<Reconciliation<'a>>> {
    let directory = workspace.target_dir().join(".cuet").join(environment);
    if !directory.join(INIT_STATE_FILE).is_file() {
        return Ok(None);
    }
    let state = inspect_state(
        logger,
        tf_bin,
        &directory,
        environment,
        CommandTimeout::new(read_timeout(timeout)),
        refresh_config,
    )?;
    if !state.has_state {
        return Ok(None);
    }
    Ok(Some(Reconciliation {
        environment,
        state_resources: state.resources.into_iter().collect(),
    }))
}

pub fn remove_if_empty(
    logger: &Logger,
    workspace: &Workspace,
    tf_bin: &Path,
    environment: &str,
    timeout: Option<Duration>,
) -> Result<()> {
    if inspect(logger, workspace, tf_bin, environment, timeout, || Ok(()))?.is_some() {
        return Ok(());
    }
    remove_local(workspace, environment)
}

pub fn remove_local(workspace: &Workspace, environment: &str) -> Result<()> {
    let directory = workspace.target_dir().join(".cuet").join(environment);
    if !directory.exists() {
        return Ok(());
    }
    std::fs::remove_dir_all(&directory)
        .into_diagnostic()
        .map_err(|error| {
            miette::miette!(
                "Failed to remove empty environment directory '{}': {error}",
                directory.display()
            )
        })
}

struct EnvironmentState {
    has_state: bool,
    resources: BTreeSet<HistoricalResource>,
}

#[derive(Deserialize)]
pub struct PulledState {
    pub version: u64,
    #[serde(default)]
    pub resources: Vec<StateResource>,
    #[serde(default)]
    outputs: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StateResourceMode {
    Managed,
    Data,
}

#[derive(Deserialize)]
pub struct StateResource {
    pub mode: StateResourceMode,
    #[serde(rename = "type")]
    pub resource_type: String,
    pub name: String,
    pub module: Option<String>,
    provider: String,
}

fn inspect_state(
    logger: &Logger,
    tf_bin: &Path,
    directory: &Path,
    environment: &str,
    timeout: CommandTimeout,
    refresh_config: impl FnOnce() -> Result<()>,
) -> Result<EnvironmentState> {
    let pull = || {
        let mut command = terraform::command(tf_bin, directory, ["state", "pull"]);
        terraform::capture(logger, &mut command, Some(timeout))
    };
    let mut state = pull()?;
    if !state.status.success()
        && String::from_utf8_lossy(&state.stderr).contains("Required plugins are not installed")
    {
        refresh_config()?;
        let mut command = terraform::init_command(tf_bin, directory, &[], &["-input=false"])?;
        let init = terraform::capture(logger, &mut command, Some(timeout))?;
        if !init.status.success() {
            return Err(miette::miette!(
                "Failed to initialize providers for '{environment}' ({}): {}",
                init.status,
                String::from_utf8_lossy(&init.stderr).trim()
            ));
        }
        state = pull()?;
    }
    if !state.status.success() {
        let stderr = String::from_utf8_lossy(&state.stderr);
        if state_missing(&stderr) {
            return Ok(EnvironmentState {
                has_state: false,
                resources: BTreeSet::new(),
            });
        }
        return Err(miette::miette!(
            "Failed to inspect state for environment '{environment}' ({}): {}",
            state.status,
            stderr.trim()
        ));
    }
    if state.stdout.is_empty() {
        return Ok(EnvironmentState {
            has_state: false,
            resources: BTreeSet::new(),
        });
    }

    let state: PulledState = serde_json::from_slice(&state.stdout)
        .into_diagnostic()
        .map_err(|error| {
            miette::miette!("OpenTofu returned invalid state for '{environment}': {error}")
        })?;
    let resources = state
        .resources
        .iter()
        .map(historical_resource)
        .collect::<Result<_>>()?;
    Ok(EnvironmentState {
        has_state: !state.resources.is_empty() || !state.outputs.is_empty(),
        resources,
    })
}

pub fn historical_resource(resource: &StateResource) -> Result<HistoricalResource> {
    let prefix = resource
        .module
        .as_deref()
        .map_or_else(String::new, |module| format!("{module}."));
    let mode = match resource.mode {
        StateResourceMode::Managed => "",
        StateResourceMode::Data => "data.",
    };
    Ok(HistoricalResource {
        address: format!("{prefix}{mode}{}.{}", resource.resource_type, resource.name),
        provider: historical_provider(resource)?,
    })
}

fn historical_provider(resource: &StateResource) -> Result<HistoricalProvider> {
    if resource.provider.starts_with("module.") {
        return Err(miette::miette!(
            "OpenTofu state contains an unsupported module-scoped provider configuration"
        ));
    }
    let address = resource
        .provider
        .strip_prefix("provider[\"")
        .ok_or_else(|| miette::miette!("OpenTofu returned invalid provider address"))?;
    let (source, suffix) = address
        .split_once("\"]")
        .ok_or_else(|| miette::miette!("OpenTofu returned invalid provider address"))?;
    let source = normalize_provider_source(source);
    let source_parts = source.split('/').collect::<Vec<_>>();
    if source != "terraform.io/builtin/terraform"
        && (!matches!(source_parts.len(), 2 | 3) || source_parts.iter().any(|part| part.is_empty()))
    {
        return Err(miette::miette!("OpenTofu returned invalid provider source"));
    }
    let alias = if suffix.is_empty() {
        ""
    } else {
        suffix
            .strip_prefix('.')
            .filter(|alias| !alias.is_empty() && !alias.contains(['.', '[', ']', '"']))
            .ok_or_else(|| miette::miette!("OpenTofu returned invalid provider alias"))?
    };
    Ok(HistoricalProvider {
        source: source.to_owned(),
        alias: alias.to_owned(),
    })
}

pub fn normalize_provider_source(source: &str) -> &str {
    source
        .strip_prefix("registry.opentofu.org/")
        .or_else(|| source.strip_prefix("registry.terraform.io/"))
        .unwrap_or(source)
}

fn state_missing(stderr: &str) -> bool {
    stderr.contains("No state file was found")
}

#[cfg(test)]
mod tests {
    use super::{
        HistoricalProvider, HistoricalResource, StateResource, StateResourceMode,
        environment_names, historical_provider, historical_resource, inspect, remove_if_empty,
    };
    use crate::logger::Logger;
    use crate::test_directory::TestDirectory;
    use crate::workspace::Workspace;
    use miette::{IntoDiagnostic, Result};
    use std::fs;
    use std::path::PathBuf;

    fn initialize_environment(workspace: &Workspace, environment: &str) -> Result<PathBuf> {
        let directory = workspace.target_dir().join(".cuet").join(environment);
        let init_state = directory.join(".terraform/terraform.tfstate");
        fs::create_dir_all(init_state.parent().expect("state should have parent"))
            .into_diagnostic()?;
        fs::write(init_state, "").into_diagnostic()?;
        Ok(directory)
    }

    fn state_resource(provider: &str) -> StateResource {
        StateResource {
            mode: StateResourceMode::Managed,
            resource_type: "example_resource".to_owned(),
            name: "example".to_owned(),
            module: None,
            provider: provider.to_owned(),
        }
    }

    #[test]
    fn test_historical_provider_reads_source_and_alias() -> Result<()> {
        assert_eq!(
            historical_provider(&state_resource(
                r#"provider["registry.opentofu.org/kislerdm/neon"]"#,
            ))?,
            HistoricalProvider {
                source: "kislerdm/neon".to_owned(),
                alias: String::new(),
            }
        );
        assert_eq!(
            historical_provider(&state_resource(
                r#"provider["registry.terraform.io/hashicorp/google-beta"].bootstrap"#,
            ))?,
            HistoricalProvider {
                source: "hashicorp/google-beta".to_owned(),
                alias: "bootstrap".to_owned(),
            }
        );
        assert_eq!(
            historical_provider(&state_resource(
                r#"provider["providers.example.com/acme/cloud"]"#,
            ))?,
            HistoricalProvider {
                source: "providers.example.com/acme/cloud".to_owned(),
                alias: String::new(),
            }
        );
        assert_eq!(
            historical_provider(&state_resource(
                r#"provider["terraform.io/builtin/terraform"]"#,
            ))?,
            HistoricalProvider {
                source: "terraform.io/builtin/terraform".to_owned(),
                alias: String::new(),
            }
        );
        Ok(())
    }

    #[test]
    fn test_historical_resource_preserves_terraform_address() -> Result<()> {
        let provider = r#"provider["registry.opentofu.org/hashicorp/google"]"#;

        let managed = historical_resource(&StateResource {
            mode: StateResourceMode::Managed,
            resource_type: "google_project".to_owned(),
            name: "example".to_owned(),
            module: None,
            provider: provider.to_owned(),
        })?;
        let data = historical_resource(&StateResource {
            mode: StateResourceMode::Data,
            resource_type: "google_project".to_owned(),
            name: "example".to_owned(),
            module: None,
            provider: provider.to_owned(),
        })?;
        let module = historical_resource(&StateResource {
            mode: StateResourceMode::Managed,
            resource_type: "google_project".to_owned(),
            name: "example".to_owned(),
            module: Some(r#"module.regions["west"]"#.to_owned()),
            provider: provider.to_owned(),
        })?;

        assert_eq!(managed.address, "google_project.example");
        assert_eq!(data.address, "data.google_project.example");
        assert_eq!(
            module.address,
            r#"module.regions["west"].google_project.example"#
        );
        Ok(())
    }

    #[test]
    fn test_historical_provider_rejects_invalid_source() {
        assert!(historical_provider(&state_resource(r#"provider["example"]"#)).is_err());
    }

    #[test]
    fn test_historical_provider_rejects_unsupported_configurations() {
        for provider in [
            r#"module.database.provider["registry.opentofu.org/hashicorp/google"]"#,
            r#"provider["registry.opentofu.org/hashicorp/aws"].by_region["eu-west-1"]"#,
        ] {
            assert!(historical_provider(&state_resource(provider)).is_err());
        }
    }

    #[test]
    fn test_environment_names_lists_initialized_directories_without_inspecting_state() -> Result<()>
    {
        let temp = TestDirectory::new()?;
        let workspace = temp.workspace()?;
        for environment in ["dev", "legacy"] {
            initialize_environment(&workspace, environment)?;
        }
        fs::create_dir_all(workspace.target_dir().join(".cuet/not:valid")).into_diagnostic()?;

        let environments = environment_names(&workspace)?;

        assert_eq!(
            environments.iter().map(String::as_str).collect::<Vec<_>>(),
            ["dev", "legacy"]
        );
        Ok(())
    }

    #[test]
    fn test_state_recovery_is_bounded_and_specific_to_provider_errors() -> Result<()> {
        let temp = TestDirectory::new()?;
        let workspace = temp.workspace()?;
        let tf_bin = temp.path().join("tofu");
        temp.write_executable(
            &tf_bin,
            r"#!/usr/bin/env bash
set -euo pipefail
case $1 in
    state)
        echo pull >> attempts
        cat diagnostic >&2
        exit 1 ;;
    init)
        echo init >> attempts
        [[ $* == 'init -input=false' && ! -f incompatible ]] ;;
esac
",
        )?;
        for (env, diagnostic, expected) in [
            ("denied", "Permission denied", "pull\n"),
            (
                "missing",
                "Required plugins are not installed",
                "pull\ninit\npull\n",
            ),
            (
                "conflict",
                "Required plugins are not installed",
                "pull\ninit\n",
            ),
        ] {
            let dir = initialize_environment(&workspace, env)?;
            fs::write(dir.join("diagnostic"), diagnostic).into_diagnostic()?;
            if env == "conflict" {
                fs::write(dir.join("incompatible"), "").into_diagnostic()?;
            }
            let result = inspect(&Logger::silent(), &workspace, &tf_bin, env, None, || Ok(()));
            assert!(result.is_err());
            assert_eq!(
                fs::read_to_string(dir.join("attempts")).into_diagnostic()?,
                expected
            );
        }
        Ok(())
    }

    #[test]
    fn test_inspect_reconciles_only_selected_environment() -> Result<()> {
        let temp = TestDirectory::new()?;
        let workspace = temp.workspace()?;
        let tf_bin = temp.path().join("tofu");
        temp.write_executable(
            &tf_bin,
            r#"#!/usr/bin/env bash
set -euo pipefail
environment="$(basename "$PWD")"
if [[ "$*" == "state pull" ]]; then
    case "$environment" in
        absent) ;;
        legacy) printf '%s' '{"version":4,"resources":[{"mode":"managed","type":"neon_project","name":"example","provider":"provider[\"registry.opentofu.org/kislerdm/neon\"]","instances":[{"index_key":0}]},{"mode":"data","type":"google_secret_manager_secret_version","name":"neon","provider":"provider[\"registry.opentofu.org/hashicorp/google\"].bootstrap","instances":[{"index_key":"current"}]}]}' ;;
        live) if [[ ! -f removed ]]; then printf '%s' '{"version":4,"resources":[{"mode":"managed","type":"neon_project","name":"example","provider":"provider[\"registry.opentofu.org/kislerdm/neon\"]"}]}'; else printf '{"version":4}'; fi ;;
        outputs) printf '%s' '{"version":4,"outputs":{"host":{"value":"example"}}}' ;;
        malformed) printf '{}' ;;
        *) printf '{"version":4}' ;;
    esac
fi
"#,
        )?;
        for environment in ["absent", "empty", "legacy", "live", "malformed", "outputs"] {
            initialize_environment(&workspace, environment)?;
        }

        let read = |env| {
            inspect(
                &Logger::new(false),
                &workspace,
                &tf_bin,
                env,
                None,
                || unreachable!(),
            )
        };
        let reconciliation = read("legacy")?.expect("legacy should have state");
        let output_reconciliation = read("outputs")?.expect("outputs should count as state");
        let absent = read("absent")?;
        let empty = read("empty")?;
        let malformed =
            remove_if_empty(&Logger::new(false), &workspace, &tf_bin, "malformed", None);

        assert_eq!(reconciliation.environment, "legacy");
        assert_eq!(
            reconciliation.state_resources,
            [
                HistoricalResource {
                    address: "data.google_secret_manager_secret_version.neon".to_owned(),
                    provider: HistoricalProvider {
                        source: "hashicorp/google".to_owned(),
                        alias: "bootstrap".to_owned(),
                    },
                },
                HistoricalResource {
                    address: "neon_project.example".to_owned(),
                    provider: HistoricalProvider {
                        source: "kislerdm/neon".to_owned(),
                        alias: String::new(),
                    },
                },
            ]
        );
        assert_eq!(output_reconciliation.state_resources, []);
        assert!(absent.is_none());
        assert!(empty.is_none());
        assert!(malformed.is_err());
        assert!(workspace.target_dir().join(".cuet/empty").is_dir());
        assert!(workspace.target_dir().join(".cuet/malformed").is_dir());

        fs::write(workspace.target_dir().join(".cuet/live/removed"), "").into_diagnostic()?;
        remove_if_empty(&Logger::new(false), &workspace, &tf_bin, "live", None)?;

        assert!(!workspace.target_dir().join(".cuet/live").exists());
        Ok(())
    }
}
