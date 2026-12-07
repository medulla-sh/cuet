use crate::cli::{
    Cli, Commands, CueCommand, MigrationCommand, ModuleTarget, ModulesCommand, Target,
};
use crate::completions;
use crate::drift::DriftReport;
use crate::environment;
use crate::execution::{
    TerraformMetadata, TerraformPlanner, check_cue_export, resolve_tool, run_cue,
    run_tf_with_metadata,
};
use crate::logger::Logger;
use crate::migration::MigrationRunner;
use crate::module_apply;
use crate::progress::CheckProgress;
use crate::reconciliation;
use crate::terraform;
use crate::workspace::{Workspace, discover_modules, resolve_root};
use clap::CommandFactory;
use miette::{IntoDiagnostic, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;

const DEFAULT_CUE_BIN: &str = "cue";
const DEFAULT_TF_BIN: &str = "tofu";
const LOCAL_BACKEND_OVERRIDE_VALUE: &str = r#""local.tfstate""#;

#[derive(Clone, Copy, Debug)]
enum TargetCommand<'a> {
    Cue(&'a CueCommand),
    Tf(&'a [String]),
    Migrate(&'a MigrationCommand),
}

pub fn run(cli: &Cli) -> Result<Option<ExitStatus>> {
    let current_dir = std::env::current_dir().into_diagnostic()?;
    run_from(cli, &current_dir, &mut io::stdout().lock())
}

fn run_from(
    cli: &Cli,
    current_dir: &std::path::Path,
    output: &mut impl Write,
) -> Result<Option<ExitStatus>> {
    match &cli.command {
        Commands::Version => {
            write!(output, "{}", Cli::command().render_version()).into_diagnostic()?;
            Ok(None)
        }
        Commands::Completions { shell } => {
            completions::write_registration(*shell, output)?;
            Ok(None)
        }
        Commands::Modules { command } => {
            if matches!(command, ModulesCommand::Check { drift: true, .. }) && cli.use_local_backend
            {
                return Err(miette::miette!(
                    "--drift cannot be used with --use-local-backend; drift checks must plan against the configured backend"
                ));
            }
            run_modules(command, current_dir, cli, output)?;
            Ok(None)
        }
        Commands::Cue { target, command } => run_target_command(
            cli,
            target.as_ref(),
            TargetCommand::Cue(command),
            current_dir,
            output,
        ),
        Commands::Tf { target, args } => run_target_command(
            cli,
            target.as_ref(),
            TargetCommand::Tf(args),
            current_dir,
            output,
        ),
        Commands::Migrate { target, command } => run_target_command(
            cli,
            target.as_ref(),
            TargetCommand::Migrate(command),
            current_dir,
            output,
        ),
        Commands::MigrationTofu {
            tf_bin,
            source_dir,
            args,
        } => crate::migration_state::run_tfmigrate_terraform(tf_bin, source_dir, current_dir, args)
            .map(Some),
    }
}

fn run_target_command(
    cli: &Cli,
    target: Option<&Target>,
    command: TargetCommand<'_>,
    current_dir: &std::path::Path,
    output: &mut impl Write,
) -> Result<Option<ExitStatus>> {
    let cue_bin = resolve_tool(
        cli.cue_path
            .as_deref()
            .unwrap_or_else(|| std::path::Path::new(DEFAULT_CUE_BIN)),
    )?;
    let workspace = if let Some(target) = target {
        Workspace::resolve(current_dir, cli.workspace.as_deref(), &target.module)?
    } else {
        Workspace::resolve_current(current_dir, cli.workspace.as_deref())?
    };
    let target_environment = target.and_then(|target| target.environment.as_deref());
    let backend_override_value = if cli.use_local_backend {
        LOCAL_BACKEND_OVERRIDE_VALUE
    } else {
        "null"
    };
    let logger = Logger::new(cli.verbose);

    if let TargetCommand::Tf(args) = command {
        return run_terraform_target(
            cli,
            args,
            target_environment,
            &cue_bin,
            &workspace,
            backend_override_value,
            &logger,
        );
    }

    let discovered_env;
    let env = if let Some(env) = target_environment {
        env
    } else {
        debug!(logger, "Discovering populated environments");
        discovered_env = environment::discover(&cue_bin, &workspace, backend_override_value)?;
        discovered_env.as_str()
    };

    log_target_configuration(&logger, &workspace, env, &cue_bin, &command);

    match command {
        TargetCommand::Cue(command) => run_cue(
            &logger,
            &workspace,
            env,
            &cue_bin,
            backend_override_value,
            command,
        )
        .map(Some),
        TargetCommand::Tf(_) => {
            unreachable!("Terraform commands return before environment selection")
        }
        TargetCommand::Migrate(command) => {
            let tf_bin = if matches!(
                command,
                MigrationCommand::Plan { .. } | MigrationCommand::Apply { .. }
            ) {
                Some(resolve_tool(
                    cli.tf_path
                        .as_deref()
                        .unwrap_or_else(|| std::path::Path::new(DEFAULT_TF_BIN)),
                )?)
            } else {
                None
            };
            MigrationRunner::new(
                &logger,
                &workspace,
                env,
                &cue_bin,
                tf_bin.as_deref(),
                cli.tfmigrate_path.as_deref(),
                cli.timeout,
                backend_override_value,
            )
            .run(command, output)
        }
    }
}

fn run_terraform_target(
    cli: &Cli,
    args: &[String],
    target_environment: Option<&str>,
    cue_bin: &std::path::Path,
    workspace: &Workspace,
    backend_override_value: &str,
    logger: &Logger,
) -> Result<Option<ExitStatus>> {
    let tf_bin = resolve_tool(
        cli.tf_path
            .as_deref()
            .unwrap_or_else(|| std::path::Path::new(DEFAULT_TF_BIN)),
    )?;
    debug!(logger, "Tf Bin: {:?}", tf_bin);
    let desired_environments = environment::populated(cue_bin, workspace, backend_override_value)?;
    let initialized_environments = reconciliation::environment_names(workspace)?;
    let env = if let Some(env) = target_environment {
        env
    } else {
        environment::select(
            desired_environments
                .union(&initialized_environments)
                .map(String::as_str),
        )?
    };
    let command = terraform::subcommand(args).map(|(_, command)| command);
    let reconciliation = if command == Some("init") && desired_environments.contains(env) {
        None
    } else {
        reconciliation::inspect(logger, workspace, &tf_bin, env, cli.timeout)?
    };
    if !desired_environments.contains(env) && reconciliation.is_none() {
        reconciliation::remove_local(workspace, env)?;
        return Err(miette::miette!(
            "Environment '{env}' has no remaining state"
        ));
    }

    log_target_configuration(logger, workspace, env, cue_bin, &TargetCommand::Tf(args));
    let metadata = TerraformMetadata {
        backend_override_value,
        reconciliation: reconciliation.as_ref(),
    };
    let status = run_tf_with_metadata(
        logger,
        workspace,
        env,
        cue_bin,
        &tf_bin,
        &metadata,
        args,
        &[],
        cli.timeout,
    )?
    .into_status();
    if status.success()
        && !desired_environments.contains(env)
        && command.is_some_and(|command| matches!(command, "apply" | "destroy"))
    {
        reconciliation::remove_if_empty(logger, workspace, &tf_bin, env, cli.timeout)?;
    }
    Ok(Some(status))
}

fn log_target_configuration(
    logger: &Logger,
    workspace: &Workspace,
    env: &str,
    cue_bin: &std::path::Path,
    command: &TargetCommand<'_>,
) {
    info!(
        logger,
        "Module: {}\nEnvironment: {}",
        workspace.module_name(),
        env
    );
    debug!(
        logger,
        "Configuration:\n    \
            - Cue Bin: {:?}\n    \
            - Root: {:?}\n    \
            - Module Location: {:?}\n    \
            - Module Name: {}\n    \
            - Module Package: {}\n    \
            - Env: {}\n    \
            - Command: {:?}",
        cue_bin,
        workspace.root(),
        workspace.target_dir(),
        workspace.module_name(),
        workspace.module_package(),
        env,
        command
    );
}

fn run_modules(
    command: &ModulesCommand,
    current_dir: &std::path::Path,
    cli: &Cli,
    output: &mut impl Write,
) -> Result<()> {
    let root = resolve_root(current_dir, cli.workspace.as_deref())?;
    match command {
        ModulesCommand::List => {
            for module in discover_modules(&root)? {
                writeln!(output, "{module}").into_diagnostic()?;
            }
            Ok(())
        }
        ModulesCommand::Check {
            targets,
            drift,
            jobs,
        } => {
            let selection = resolve_check_targets(&root, current_dir, targets)?;
            let cue_bin = resolve_tool(
                cli.cue_path
                    .as_deref()
                    .unwrap_or_else(|| std::path::Path::new(DEFAULT_CUE_BIN)),
            )?;
            let tf_bin = drift
                .then(|| {
                    resolve_tool(
                        cli.tf_path
                            .as_deref()
                            .unwrap_or_else(|| std::path::Path::new(DEFAULT_TF_BIN)),
                    )
                })
                .transpose()?;
            let backend_override_value = if cli.use_local_backend {
                LOCAL_BACKEND_OVERRIDE_VALUE
            } else {
                "null"
            };
            let report = drift.then(|| DriftReport {
                failures: Vec::new(),
                changed: BTreeMap::new(),
                apply_options: apply_options(cli, &root, &cue_bin, tf_bin.as_deref()),
                verbose: cli.verbose,
            });
            check_modules(
                &selection,
                &cue_bin,
                tf_bin.as_deref(),
                backend_override_value,
                cli.timeout,
                *jobs,
                report,
            )
        }
        ModulesCommand::Apply { targets } => {
            if cli.use_local_backend {
                return Err(miette::miette!(
                    "modules apply cannot be used with --use-local-backend"
                ));
            }
            let cue_bin = resolve_tool(
                cli.cue_path
                    .as_deref()
                    .unwrap_or_else(|| std::path::Path::new(DEFAULT_CUE_BIN)),
            )?;
            let tf_bin = resolve_tool(
                cli.tf_path
                    .as_deref()
                    .unwrap_or_else(|| std::path::Path::new(DEFAULT_TF_BIN)),
            )?;
            module_apply::run(
                &root,
                current_dir,
                targets,
                &TerraformPlanner {
                    logger: &Logger::silent(),
                    cue_bin: &cue_bin,
                    tf_bin: &tf_bin,
                    backend_override_value: "null",
                    timeout: cli.timeout,
                },
            )
        }
    }
}

fn apply_options(
    cli: &Cli,
    root: &std::path::Path,
    cue_bin: &std::path::Path,
    tf_bin: Option<&std::path::Path>,
) -> Vec<String> {
    let mut options = Vec::new();
    for (flag, path) in [
        ("--workspace", cli.workspace.as_ref().map(|_| root)),
        ("--cue-path", cli.cue_path.as_ref().map(|_| cue_bin)),
        ("--tf-path", cli.tf_path.as_ref().and(tf_bin)),
    ] {
        if let Some(path) = path {
            options.extend([flag.to_owned(), path.display().to_string()]);
        }
    }
    if let Some(timeout) = cli.timeout {
        options.extend([
            "--timeout".to_owned(),
            humantime::format_duration(timeout).to_string(),
        ]);
    }
    options
}

struct ModuleCheck {
    workspace: Workspace,
    all_environments: bool,
    environments: BTreeSet<String>,
}

fn resolve_check_targets(
    root: &std::path::Path,
    current_dir: &std::path::Path,
    targets: &[Target],
) -> Result<Vec<(String, ModuleCheck)>> {
    let discovered;
    let targets = if targets.is_empty() {
        discovered = discover_modules(root)?
            .into_iter()
            .map(|module| Target {
                module: ModuleTarget::WorkspaceRelative(module.into()),
                environment: None,
            })
            .collect::<Vec<_>>();
        &discovered
    } else {
        targets
    };

    let mut selection = BTreeMap::new();
    for target in targets {
        let workspace = Workspace::resolve_module(current_dir, root, &target.module)?;
        let module = match workspace.module_name() {
            "" => ".".to_owned(),
            name => name.to_owned(),
        };
        let check = selection.entry(module).or_insert_with(|| ModuleCheck {
            workspace,
            all_environments: false,
            environments: BTreeSet::new(),
        });
        if let Some(environment) = &target.environment {
            check.environments.insert(environment.clone());
        } else {
            check.all_environments = true;
        }
    }
    Ok(selection.into_iter().collect())
}

#[allow(clippy::too_many_lines)]
fn check_modules(
    selection: &[(String, ModuleCheck)],
    cue_bin: &std::path::Path,
    tf_bin: Option<&std::path::Path>,
    backend_override_value: &str,
    timeout: Option<std::time::Duration>,
    jobs: Option<NonZeroUsize>,
    mut report: Option<DriftReport>,
) -> Result<()> {
    let mut failures = Vec::new();
    let workers = thread::available_parallelism().map_or(1, usize::from);
    let mut checks = Vec::new();
    let mut successful_checks = Vec::new();

    for chunk in selection.chunks(workers) {
        let results = thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(_, check)| {
                    scope.spawn(|| {
                        environment::populated(cue_bin, &check.workspace, backend_override_value)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .map_err(|_| miette::miette!("Environment discovery worker panicked"))
                })
                .collect::<Result<Vec<_>>>()
        })?;

        for ((module, check), result) in chunk.iter().zip(results) {
            match result {
                Ok(environments) => {
                    failures.extend(check.environments.difference(&environments).map(
                        |environment| {
                            format!("{module}:{environment}: Environment is not populated")
                        },
                    ));
                    checks.extend(
                        environments
                            .into_iter()
                            .filter(|env| {
                                check.all_environments || check.environments.contains(env)
                            })
                            .map(|env| (module.as_str(), &check.workspace, env)),
                    );
                }
                Err(error) => failures.push(format!("{module}: {error}")),
            }
        }
    }

    let mut progress = CheckProgress::new(
        checks
            .iter()
            .map(|(module, _, environment)| format!("{module}:{environment}")),
    );
    for (chunk_index, chunk) in checks.chunks(workers).enumerate() {
        let results = thread::scope(|scope| {
            let handles: Vec<_> = chunk
                .iter()
                .map(|(_, workspace, environment)| {
                    scope.spawn(|| {
                        check_cue_export(workspace, environment, cue_bin, backend_override_value)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|handle| {
                    handle
                        .join()
                        .map_err(|_| miette::miette!("CUE check worker panicked"))
                })
                .collect::<Result<Vec<_>>>()
        })?;

        for (index, ((module, _, environment), result)) in chunk.iter().zip(results).enumerate() {
            match result {
                Ok(output) if output.status.success() => {
                    let check_index = chunk_index * workers + index;
                    successful_checks.push(check_index);
                    if tf_bin.is_none() {
                        progress.succeed(check_index);
                    }
                }
                Ok(output) => {
                    if report.is_some() {
                        failures.push(format!(
                            "{module}:{environment}: Terraform configuration export failed: {}",
                            output.status
                        ));
                        progress.fail(chunk_index * workers + index);
                        continue;
                    }
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let stderr = stderr.trim();
                    let detail = if stderr.is_empty() {
                        String::new()
                    } else {
                        format!("\n  {}", stderr.replace('\n', "\n  "))
                    };
                    failures.push(format!("{module}:{environment}: {}{detail}", output.status));
                    progress.fail(chunk_index * workers + index);
                }
                Err(error) => {
                    failures.push(format!("{module}:{environment}: {error}"));
                    progress.fail(chunk_index * workers + index);
                }
            }
        }
    }

    if let (Some(tf_bin), Some(report)) = (tf_bin, report.as_mut()) {
        let worker_count = jobs.map_or(successful_checks.len(), NonZeroUsize::get);
        let worker_count = worker_count.min(successful_checks.len());
        let planner = TerraformPlanner {
            logger: &Logger::silent(),
            cue_bin,
            tf_bin,
            backend_override_value,
            timeout,
        };
        let next = AtomicUsize::new(0);
        thread::scope(|scope| -> Result<()> {
            let (sender, receiver) = mpsc::channel();
            let handles: Vec<_> = (0..worker_count)
                .map(|_| {
                    let sender = sender.clone();
                    let next = &next;
                    let successful_checks = &successful_checks;
                    let checks = &checks;
                    let planner = &planner;
                    scope.spawn(move || {
                        loop {
                            let task_index = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&check_index) = successful_checks.get(task_index) else {
                                break;
                            };
                            let (_, workspace, environment) = &checks[check_index];
                            let result = planner
                                .plan(workspace, environment)
                                .map(|plan| plan.changes);
                            if sender.send((check_index, result)).is_err() {
                                break;
                            }
                        }
                    })
                })
                .collect();
            drop(sender);

            let mut completed = 0;
            while completed < successful_checks.len() {
                let Ok((index, result)) = receiver.recv() else {
                    break;
                };
                completed += 1;
                let (module, _, environment) = &checks[index];
                match result {
                    Ok(changes) if changes.is_empty() => progress.succeed(index),
                    Ok(changes) => {
                        let module = if *module == "." { "" } else { module };
                        report
                            .changed
                            .insert(format!("/{module}:{environment}"), changes);
                        progress.fail(index);
                    }
                    Err(error) => {
                        failures.push(format!("{module}:{environment}: {error}"));
                        progress.fail(index);
                    }
                }
            }

            for handle in handles {
                handle
                    .join()
                    .map_err(|_| miette::miette!("Terraform plan worker panicked"))?;
            }
            if completed != successful_checks.len() {
                return Err(miette::miette!(
                    "Terraform plan worker stopped unexpectedly"
                ));
            }
            Ok(())
        })?;
    }

    progress.print_results(report.is_none());

    failures.sort();
    if let Some(mut report) = report {
        if failures.is_empty() && report.changed.is_empty() {
            return Ok(());
        }
        report.failures = failures;
        return Err(report.into());
    }
    if failures.is_empty() {
        return Ok(());
    }

    Err(miette::miette!(
        "Module checks failed:\n- {}",
        failures.join("\n- ")
    ))
}

#[cfg(test)]
mod tests {
    use super::run_from;
    use crate::cli::{Cli, Commands, MigrationCommand, ModuleTarget, ModulesCommand, Target};
    use crate::migration::{
        DestinationAction, StateSnapshot, StateSnapshotMetadata, destination_action,
        ensure_default_workspace, ensure_migrated_snapshot, ensure_module_migration_files,
        inspected_backend, parse_history_target, state_snapshot_missing,
    };
    use crate::test_directory::TestDirectory;
    use miette::{IntoDiagnostic, Result};
    use std::collections::BTreeMap;
    use std::fs;
    use std::io::{self, Write};
    use std::path::{Path, PathBuf};

    fn modules_cli(temp: &TestDirectory) -> Result<Cli> {
        let root = temp.path().join("workspace");
        fs::create_dir(&root).into_diagnostic()?;
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        fs::write(root.join("cuet.cue"), "").into_diagnostic()?;
        Ok(Cli {
            verbose: false,
            workspace: Some(root),
            cue_path: Some(temp.path().join("missing-cue")),
            tf_path: Some(temp.path().join("missing-tofu")),
            tfmigrate_path: Some(temp.path().join("missing-tfmigrate")),
            timeout: None,
            use_local_backend: false,
            command: Commands::Modules {
                command: ModulesCommand::List,
            },
        })
    }

    fn module_migration_cli(
        root: &Path,
        cue_bin: &Path,
        tf_bin: &Path,
        temp: &TestDirectory,
        command: MigrationCommand,
    ) -> Cli {
        Cli {
            verbose: false,
            workspace: Some(root.to_owned()),
            cue_path: Some(cue_bin.to_owned()),
            tf_path: Some(tf_bin.to_owned()),
            tfmigrate_path: Some(temp.path().join("missing-tfmigrate")),
            timeout: None,
            use_local_backend: false,
            command: Commands::Migrate {
                target: Some(Target {
                    module: ModuleTarget::WorkspaceRelative(PathBuf::from("new")),
                    environment: Some("prod".to_owned()),
                }),
                command,
            },
        }
    }

    fn write_module_migration_tools(
        temp: &TestDirectory,
    ) -> Result<(PathBuf, PathBuf, PathBuf, PathBuf)> {
        let cue_bin = temp.path().join("cue");
        let cue_marker = temp.path().join("cue-invocations");
        temp.write_executable(
            &cue_bin,
            &format!(
                r#"#!/usr/bin/env bash
set -euo pipefail
expression=""
output=""
while [[ $# -gt 0 ]]; do
	case $1 in
	-e) expression=$2; shift 2 ;;
	-o) output=$2; shift 2 ;;
	*) shift ;;
	esac
done
printf '%s\n' "$expression" >> '{}'
if [[ $expression == *'#migration'* ]]; then
	printf '{{"moduleHistory":["/old:prod"],"resourceTransitions":[]}}'
	exit 0
fi
if [[ $expression == *'#backends'* ]]; then
	config='{{"terraform":{{"backend":{{"local":{{"path":"historical.tfstate"}}}},"required_version":"0.12.0"}}}}'
elif [[ $expression == *'localBackendOverride: "local.tfstate"'* ]]; then
	config='{{"terraform":{{"backend":{{"local":{{"path":"local.tfstate"}}}},"required_providers":{{"example":{{"source":"example/example","version":"1.0.0"}}}}}},"resource":{{"terraform_data":{{"current":{{}}}}}},"output":{{"current":{{"value":"current"}}}}}}'
else
	config='{{"terraform":{{"backend":{{"local":{{"path":"destination.tfstate"}}}},"required_providers":{{"example":{{"source":"example/example","version":"1.0.0"}}}}}},"resource":{{"terraform_data":{{"current":{{}}}}}},"output":{{"current":{{"value":"current"}}}}}}'
fi
if [[ -n $output ]]; then
	printf '%s' "$config" > "$output"
else
	printf '%s' "$config"
fi
"#,
                cue_marker.display()
            ),
        )?;
        let tf_bin = temp.path().join("tofu");
        let tf_marker = temp.path().join("tofu-invocations");
        temp.write_executable(
            &tf_bin,
            &format!(
                r#"#!/usr/bin/env bash
set -euo pipefail
if [[ $1 == init && ! -f .terraform.lock.hcl ]]; then
	printf 'provider lock missing\n' >&2
	exit 41
fi
printf '%s\n' "$*" >> '{}'
if [[ $* == 'workspace list -no-color' ]]; then
	printf '* default\n'
elif [[ $* == 'state pull' ]]; then
	if [[ $PWD == *.destination ]]; then
		printf 'No state file was found!\n' >&2
		exit 1
	fi
	printf '{{"version":4,"lineage":"test-lineage","serial":1}}'
fi
"#,
                tf_marker.display()
            ),
        )?;
        Ok((cue_bin, cue_marker, tf_bin, tf_marker))
    }

    #[test]
    fn test_terraform_apply_reconciles_and_removes_historical_environment() -> Result<()> {
        let temp = TestDirectory::new()?;
        let root = temp.path().join("workspace");
        let module = root.join("service");
        let environment_dir = module.join(".cuet/global");
        let unrelated_dir = module.join(".cuet/unrelated");
        fs::create_dir_all(environment_dir.join(".terraform")).into_diagnostic()?;
        fs::create_dir_all(unrelated_dir.join(".terraform")).into_diagnostic()?;
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        fs::write(module.join("cuet.cue"), "").into_diagnostic()?;
        fs::write(environment_dir.join(".terraform/terraform.tfstate"), "").into_diagnostic()?;
        fs::write(unrelated_dir.join(".terraform/terraform.tfstate"), "").into_diagnostic()?;

        let cue_bin = temp.path().join("cue");
        let cue_expression = temp.path().join("cue-expression");
        temp.write_executable(
            &cue_bin,
            &format!(
                r#"#!/usr/bin/env bash
set -euo pipefail
expression=""
output=""
while [[ $# -gt 0 ]]; do
    case $1 in
        -e) expression=$2; shift 2 ;;
        -o) output=$2; shift 2 ;;
        *) shift ;;
    esac
done
if [[ $expression == \[* ]]; then
    printf '[]'
elif [[ -n $output ]]; then
    printf '%s' "$expression" > '{}'
    printf '{{}}' > "$output"
fi
"#,
                cue_expression.display()
            ),
        )?;
        let tf_bin = temp.path().join("tofu");
        let applied = temp.path().join("applied");
        temp.write_executable(
            &tf_bin,
            &format!(
                r#"#!/usr/bin/env bash
set -euo pipefail
case "$*" in
    "state pull")
        if [[ $PWD == */unrelated ]]; then exit 99; fi
        if [[ ! -f '{}' ]]; then
            printf '%s' '{{"version":4,"resources":[{{"mode":"managed","type":"neon_project","name":"legacy","provider":"provider[\"registry.opentofu.org/kislerdm/neon\"].readonly"}}]}}'
        else
            printf '{{"version":4}}'
        fi
        ;;
    "apply") touch '{}' ;;
esac
"#,
                applied.display(),
                applied.display()
            ),
        )?;
        let cli = Cli {
            verbose: false,
            workspace: Some(root),
            cue_path: Some(cue_bin),
            tf_path: Some(tf_bin),
            tfmigrate_path: None,
            timeout: None,
            use_local_backend: false,
            command: Commands::Tf {
                target: Some(Target {
                    module: ModuleTarget::WorkspaceRelative(PathBuf::from("service")),
                    environment: Some("global".to_owned()),
                }),
                args: vec!["apply".to_owned()],
            },
        };

        let status = run_from(&cli, temp.path(), &mut Vec::new())?
            .expect("Terraform command should return a status");

        assert!(status.success());
        assert!(applied.is_file());
        assert!(!environment_dir.exists());
        assert!(unrelated_dir.exists());
        let expression = fs::read_to_string(cue_expression).into_diagnostic()?;
        assert!(
            expression.contains(
                r#"reconciliation: {"environment":"global","stateResources":[{"address":"neon_project.legacy","source":"kislerdm/neon","alias":"readonly"}]}"#
            )
        );
        Ok(())
    }

    #[test]
    fn test_terraform_rejects_selected_historical_environment_without_state() -> Result<()> {
        let temp = TestDirectory::new()?;
        let root = temp.path().join("workspace");
        let module = root.join("service");
        let environment_dir = module.join(".cuet/old");
        fs::create_dir_all(environment_dir.join(".terraform")).into_diagnostic()?;
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        fs::write(module.join("cuet.cue"), "").into_diagnostic()?;
        fs::write(environment_dir.join(".terraform/terraform.tfstate"), "").into_diagnostic()?;
        let cue_bin = temp.path().join("cue");
        temp.write_executable(
            &cue_bin,
            r"#!/usr/bin/env bash
set -euo pipefail
printf '[]'
",
        )?;
        let tf_bin = temp.path().join("tofu");
        let invocations = temp.path().join("tofu-invocations");
        temp.write_executable(
            &tf_bin,
            &format!(
                r#"#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> '{}'
if [[ $* == 'state pull' ]]; then printf '{{"version":4}}'; fi
"#,
                invocations.display()
            ),
        )?;
        let cli = Cli {
            verbose: false,
            workspace: Some(root),
            cue_path: Some(cue_bin),
            tf_path: Some(tf_bin),
            tfmigrate_path: None,
            timeout: None,
            use_local_backend: false,
            command: Commands::Tf {
                target: Some(Target {
                    module: ModuleTarget::WorkspaceRelative(PathBuf::from("service")),
                    environment: Some("old".to_owned()),
                }),
                args: vec!["plan".to_owned()],
            },
        };

        let error = run_from(&cli, temp.path(), &mut Vec::new())
            .expect_err("empty historical environment should be rejected");

        assert!(error.to_string().contains("has no remaining state"));
        assert!(!environment_dir.exists());
        assert_eq!(
            fs::read_to_string(invocations).into_diagnostic()?,
            "state pull\n"
        );
        Ok(())
    }

    #[test]
    fn test_terraform_init_runs_when_existing_backend_cannot_be_inspected() -> Result<()> {
        let temp = TestDirectory::new()?;
        let root = temp.path().join("workspace");
        let module = root.join("service");
        let environment_dir = module.join(".cuet/global");
        fs::create_dir_all(environment_dir.join(".terraform")).into_diagnostic()?;
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        fs::write(module.join("cuet.cue"), "").into_diagnostic()?;
        fs::write(environment_dir.join(".terraform/terraform.tfstate"), "").into_diagnostic()?;

        let cue_bin = temp.path().join("cue");
        temp.write_executable(
            &cue_bin,
            r#"#!/usr/bin/env bash
set -euo pipefail
expression=""
output=""
while [[ $# -gt 0 ]]; do
    case $1 in
        -e) expression=$2; shift 2 ;;
        -o) output=$2; shift 2 ;;
        *) shift ;;
    esac
done
if [[ $expression == \[* ]]; then
    printf '["global"]'
elif [[ -n $output ]]; then
    printf '{}' > "$output"
fi
"#,
        )?;
        let tf_bin = temp.path().join("tofu");
        let invocations = temp.path().join("tofu-invocations");
        temp.write_executable(
            &tf_bin,
            &format!(
                r#"#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >> '{}'
if [[ $* == 'state pull' ]]; then exit 99; fi
"#,
                invocations.display()
            ),
        )?;
        let cli = Cli {
            verbose: false,
            workspace: Some(root),
            cue_path: Some(cue_bin),
            tf_path: Some(tf_bin),
            tfmigrate_path: None,
            timeout: None,
            use_local_backend: false,
            command: Commands::Tf {
                target: Some(Target {
                    module: ModuleTarget::WorkspaceRelative(PathBuf::from("service")),
                    environment: Some("global".to_owned()),
                }),
                args: vec!["init".to_owned(), "-reconfigure".to_owned()],
            },
        };

        let status = run_from(&cli, temp.path(), &mut Vec::new())?
            .expect("Terraform command should return a status");

        assert!(status.success());
        assert_eq!(
            fs::read_to_string(invocations).into_diagnostic()?,
            "init -reconfigure\n"
        );
        Ok(())
    }

    #[test]
    fn test_modules_requires_no_environment_or_tools() -> Result<()> {
        let temp = TestDirectory::new()?;
        let cli = modules_cli(&temp)?;

        let mut output = Vec::new();
        let status = run_from(&cli, temp.path(), &mut output)?;

        assert!(status.is_none());
        assert_eq!(output, b".\n");
        Ok(())
    }

    #[test]
    fn test_version_requires_no_workspace_or_tools() -> Result<()> {
        let cli = Cli {
            verbose: false,
            workspace: Some(PathBuf::from("/missing-workspace")),
            cue_path: Some(PathBuf::from("/missing-cue")),
            tf_path: Some(PathBuf::from("/missing-tofu")),
            tfmigrate_path: Some(PathBuf::from("/missing-tfmigrate")),
            timeout: None,
            use_local_backend: false,
            command: Commands::Version,
        };

        let mut output = Vec::new();
        let status = run_from(&cli, Path::new("/missing-directory"), &mut output)?;

        assert!(status.is_none());
        assert_eq!(
            output,
            format!("cuet {}\n", env!("CARGO_PKG_VERSION")).as_bytes()
        );
        Ok(())
    }

    #[test]
    fn test_migration_inspect_writes_to_output_sink() -> Result<()> {
        let temp = TestDirectory::new()?;
        let root = temp.path().join("workspace");
        let module = root.join("service");
        fs::create_dir_all(&module).into_diagnostic()?;
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        fs::write(module.join("cuet.cue"), "").into_diagnostic()?;
        let cue_bin = temp.path().join("cue");
        temp.write_executable(
            &cue_bin,
            r#"#!/usr/bin/env bash
set -euo pipefail
printf '%s' '{"moduleHistory":[],"resourceTransitions":[{"resourceType":"neon_project","from":{"module":"old","env":"dev","name":"old"},"to":{"module":"service","env":"dev","name":"new"}}]}'
"#,
        )?;
        let cli = Cli {
            verbose: false,
            workspace: Some(root),
            cue_path: Some(cue_bin),
            tf_path: None,
            tfmigrate_path: None,
            timeout: None,
            use_local_backend: false,
            command: Commands::Migrate {
                target: Some(Target {
                    module: ModuleTarget::WorkspaceRelative(PathBuf::from("service")),
                    environment: Some("dev".to_owned()),
                }),
                command: MigrationCommand::Inspect,
            },
        };
        let mut output = Vec::new();

        let status = run_from(&cli, temp.path(), &mut output)?;

        assert!(status.is_none());
        assert!(output.ends_with(b"\n"));
        let inspection: serde_json::Value = serde_json::from_slice(&output).into_diagnostic()?;
        assert_eq!(
            inspection["resourceTransitions"][0]["to"]["module"],
            "service"
        );
        Ok(())
    }

    #[test]
    fn test_history_target_defaults_environment_and_accepts_workspace_prefix() -> Result<()> {
        assert_eq!(
            parse_history_target("/infra/old", "prod")?,
            ("infra/old", "prod")
        );
        assert_eq!(
            parse_history_target("infra/old:dev", "prod")?,
            ("infra/old", "dev")
        );
        Ok(())
    }

    #[test]
    fn test_module_migration_requires_only_default_workspace() {
        ensure_default_workspace(b"* default\n").unwrap();

        let error = ensure_default_workspace(b"* default\n  development\n")
            .expect_err("additional workspaces should be rejected");

        assert!(error.to_string().contains("default, development"));
    }

    #[test]
    fn test_module_migration_requires_destination_snapshot() {
        let source = StateSnapshotMetadata {
            lineage: "source".to_owned(),
            serial: 4,
            contents: BTreeMap::new(),
        };
        let current_destination = StateSnapshotMetadata {
            lineage: "source".to_owned(),
            serial: 5,
            contents: BTreeMap::new(),
        };
        let stale_destination = StateSnapshotMetadata {
            lineage: "source".to_owned(),
            serial: 3,
            contents: BTreeMap::new(),
        };

        ensure_migrated_snapshot(&source, &current_destination).unwrap();
        let error = ensure_migrated_snapshot(&source, &stale_destination)
            .expect_err("stale destination should be rejected");

        assert!(error.to_string().contains("migrated source snapshot"));
    }

    #[test]
    fn test_module_migration_guards_destination_state() {
        let source = StateSnapshotMetadata {
            lineage: "source".to_owned(),
            serial: 4,
            contents: BTreeMap::new(),
        };
        let current = StateSnapshot::Present(StateSnapshotMetadata {
            lineage: "source".to_owned(),
            serial: 4,
            contents: BTreeMap::new(),
        });
        let stale = StateSnapshot::Present(StateSnapshotMetadata {
            lineage: "source".to_owned(),
            serial: 3,
            contents: BTreeMap::new(),
        });
        let unrelated = StateSnapshot::Present(StateSnapshotMetadata {
            lineage: "other".to_owned(),
            serial: 5,
            contents: BTreeMap::new(),
        });
        let divergent = StateSnapshot::Present(StateSnapshotMetadata {
            lineage: "source".to_owned(),
            serial: 4,
            contents: BTreeMap::from([("outputs".to_owned(), serde_json::json!({"x": 1}))]),
        });

        assert!(matches!(
            destination_action(&source, &StateSnapshot::Missing).unwrap(),
            DestinationAction::Copy
        ));
        assert!(destination_action(&source, &stale).is_err());
        assert!(matches!(
            destination_action(&source, &current).unwrap(),
            DestinationAction::Current
        ));
        assert!(destination_action(&source, &unrelated).is_err());
        assert!(destination_action(&source, &divergent).is_err());
        assert!(state_snapshot_missing("Error: No state file was found!"));
        assert!(!state_snapshot_missing("permission denied"));
    }

    #[test]
    fn test_module_migration_checks_repository_files() -> Result<()> {
        let temp = TestDirectory::new()?;
        let source_lock = temp.path().join("old/.cuet/prod/.terraform.lock.hcl");
        let destination_lock = temp.path().join("new/.cuet/prod/.terraform.lock.hcl");
        let output_dir = temp.path().join("new/.cuet/prod");
        let scratch_dir = temp.path().join("new/.cuet/prod.migrate");
        fs::create_dir_all(
            source_lock
                .parent()
                .expect("source lock should have parent"),
        )
        .into_diagnostic()?;
        fs::write(&source_lock, "").into_diagnostic()?;

        let lock_error = ensure_module_migration_files(
            &source_lock,
            &destination_lock,
            &output_dir,
            &scratch_dir,
        )
        .expect_err("historical lock should be rejected");
        fs::remove_file(&source_lock).into_diagnostic()?;
        fs::create_dir_all(&output_dir).into_diagnostic()?;
        fs::write(output_dir.join("tfmigrate.json"), "").into_diagnostic()?;
        let artifact_error = ensure_module_migration_files(
            &source_lock,
            &destination_lock,
            &output_dir,
            &scratch_dir,
        )
        .expect_err("tfmigrate artifact should be rejected");

        assert!(lock_error.to_string().contains("move it"));
        assert!(
            artifact_error
                .to_string()
                .contains("Stale tfmigrate artifact")
        );
        Ok(())
    }

    #[test]
    fn test_migration_inspection_redacts_backend_secrets() {
        let config = serde_json::json!({
            "terraform": {"backend": {"gcs": {
                "bucket": "state",
                "credentials": "secret-json",
                "conn_str": "postgres://secret"
            }}},
        });

        let (backend, complete) = inspected_backend(config).unwrap();

        assert!(complete);
        assert_eq!(backend["gcs"]["bucket"], "state");
        assert!(backend["gcs"].get("credentials").is_none());
        assert!(backend["gcs"].get("conn_str").is_none());
    }

    #[test]
    fn test_modules_reports_output_failure() -> Result<()> {
        struct BrokenPipe;

        impl Write for BrokenPipe {
            fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
                Err(io::Error::from(io::ErrorKind::BrokenPipe))
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let temp = TestDirectory::new()?;
        let cli = modules_cli(&temp)?;

        let error = run_from(&cli, temp.path(), &mut BrokenPipe)
            .expect_err("output failure should be reported");

        assert!(error.to_string().to_lowercase().contains("broken pipe"));
        Ok(())
    }

    #[test]
    fn test_modules_check_aggregates_failures_and_continues() -> Result<()> {
        let temp = TestDirectory::new()?;
        let root = temp.path().join("workspace");
        for module in ["alpha", "beta", "gamma"] {
            let directory = root.join(module);
            fs::create_dir_all(&directory).into_diagnostic()?;
            fs::write(directory.join("cuet.cue"), "").into_diagnostic()?;
        }
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        let cue_bin = temp.path().join("cue");
        let marker = temp.path().join("cue-ran");
        temp.write_executable(
            &cue_bin,
            &format!(
                r#"#!/usr/bin/env bash
# Fake CUE records every query and returns module-specific results.
set -euo pipefail
expression=""
while [[ $# -gt 0 ]]; do
	case $1 in
	-e)
		expression=$2
		shift 2
		;;
	*) shift ;;
	esac
done
module=${{PWD##*/}}
printf '%s:%s\n' "$module" "$expression" >> '{}'
if [[ $expression == *'["in"]'* ]]; then
	case $module in
	alpha) printf '["prod","dev"]' ;;
	beta)
		printf 'invalid environments' >&2
		exit 11
		;;
	gamma) printf '["stage"]' ;;
	esac
	exit 0
fi
if [[ $module == alpha && $expression == *'["prod"]'* ]]; then
	printf 'first export error\nsecond export error\n' >&2
	exit 7
fi
"#,
                marker.display()
            ),
        )?;
        let cli = Cli {
            verbose: false,
            workspace: Some(root),
            cue_path: Some(cue_bin),
            tf_path: Some(temp.path().join("missing-tofu")),
            tfmigrate_path: Some(temp.path().join("missing-tfmigrate")),
            timeout: None,
            use_local_backend: false,
            command: Commands::Modules {
                command: ModulesCommand::Check {
                    targets: Vec::new(),
                    drift: false,
                    jobs: None,
                },
            },
        };

        let error = run_from(&cli, temp.path(), &mut Vec::new())
            .expect_err("invalid modules should be reported");

        let message = error.to_string();
        assert!(message.contains("alpha:prod: exit status: 7"));
        assert!(message.contains("first export error"));
        assert!(message.contains("second export error"));
        assert!(message.contains("beta: Failed to discover populated environments"));
        assert!(message.contains("invalid environments"));
        let invocations = fs::read_to_string(marker).into_diagnostic()?;
        assert!(invocations.contains(r#"["dev"]"#));
        assert!(invocations.contains(r#"["prod"]"#));
        assert!(invocations.matches("gamma:").count() >= 2);
        Ok(())
    }

    #[test]
    fn test_modules_check_succeeds_without_terraform() -> Result<()> {
        let temp = TestDirectory::new()?;
        let cue_bin = temp.path().join("cue");
        temp.write_executable(
            &cue_bin,
            r#"#!/usr/bin/env bash
# Fake CUE returns one environment and accepts its export.
set -euo pipefail
while [[ $# -gt 0 ]]; do
	if [[ $1 == -e ]]; then
		expression=$2
		break
	fi
	shift
done
if [[ $expression == *'["in"]'* ]]; then
	printf '["dev"]'
fi
"#,
        )?;
        let mut cli = modules_cli(&temp)?;
        cli.cue_path = Some(cue_bin);
        cli.command = Commands::Modules {
            command: ModulesCommand::Check {
                targets: Vec::new(),
                drift: false,
                jobs: None,
            },
        };

        let status = run_from(&cli, temp.path(), &mut Vec::new())?;

        assert!(status.is_none());
        Ok(())
    }

    #[test]
    fn test_modules_check_deduplicates_relative_and_workspace_targets() -> Result<()> {
        let temp = TestDirectory::new()?;
        let mut cli = modules_cli(&temp)?;
        let root = cli.workspace.as_ref().unwrap();
        let current = root.join("infra");
        let selected = current.join("selected");
        let other = root.join("other");
        for module in [&selected, &other] {
            fs::create_dir_all(module).into_diagnostic()?;
            fs::write(module.join("cuet.cue"), "").into_diagnostic()?;
        }
        let cue_bin = temp.path().join("cue");
        temp.write_executable(
            &cue_bin,
            r#"#!/usr/bin/env bash
# Fake CUE reports and records exports for the selected modules only.
set -euo pipefail
case ${PWD##*/} in
    selected|other) ;;
    *) exit 9 ;;
esac
case $4 in
    *'["in"]'*) printf '["prod","dev"]' ;;
    *'["prod"]'*) printf 'prod\n' >> exports ;;
    *'["dev"]'*) printf 'dev\n' >> exports ;;
    *) exit 9 ;;
esac
"#,
        )?;
        cli.cue_path = Some(cue_bin);
        cli.command = Commands::Modules {
            command: ModulesCommand::Check {
                targets: [
                    "selected",
                    "/infra/selected:prod",
                    "/other:dev",
                    "../other:dev",
                ]
                .into_iter()
                .map(|target| target.parse().unwrap())
                .collect(),
                drift: false,
                jobs: None,
            },
        };

        run_from(&cli, &current, &mut Vec::new())?;

        let recorded = fs::read_to_string(selected.join("exports")).into_diagnostic()?;
        let mut environments: Vec<_> = recorded.lines().collect();
        environments.sort_unstable();
        assert_eq!(environments, ["dev", "prod"]);
        assert_eq!(
            fs::read_to_string(other.join("exports")).into_diagnostic()?,
            "dev\n"
        );

        cli.command = Commands::Modules {
            command: ModulesCommand::Check {
                targets: vec!["selected:missing".parse().unwrap()],
                drift: false,
                jobs: None,
            },
        };
        assert!(run_from(&cli, &current, &mut Vec::new()).is_err());
        assert_eq!(
            fs::read_to_string(selected.join("exports")).into_diagnostic()?,
            recorded
        );
        Ok(())
    }

    #[test]
    fn test_modules_check_drift_rejects_local_backend() -> Result<()> {
        let temp = TestDirectory::new()?;
        let mut cli = modules_cli(&temp)?;
        cli.use_local_backend = true;
        cli.command = Commands::Modules {
            command: ModulesCommand::Check {
                targets: Vec::new(),
                drift: true,
                jobs: None,
            },
        };

        let error = run_from(&cli, temp.path(), &mut Vec::new())
            .expect_err("drift checks should reject a local backend");

        assert!(error.to_string().contains("--drift cannot be used"));
        Ok(())
    }

    #[test]
    fn test_modules_check_drift_aggregates_plan_changes_and_failures() -> Result<()> {
        let temp = TestDirectory::new()?;
        let root = temp.path().join("workspace");
        fs::create_dir(&root).into_diagnostic()?;
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        for module in ["alpha", "beta", "gamma", "delta", "epsilon"] {
            let directory = root.join(module);
            fs::create_dir(&directory).into_diagnostic()?;
            fs::write(directory.join("cuet.cue"), "").into_diagnostic()?;
        }
        let cue_bin = temp.path().join("cue");
        temp.write_executable(
            &cue_bin,
            r#"#!/usr/bin/env bash
# Fake CUE discovers one environment and writes requested Terraform exports.
set -euo pipefail
expression=""
output=""
while [[ $# -gt 0 ]]; do
	case $1 in
	-e) expression=$2; shift 2 ;;
	-o) output=$2; shift 2 ;;
	*) shift ;;
	esac
done
if [[ $expression == *'["in"]'* ]]; then
	printf '["dev"]'
	exit 0
fi
if [[ -n $output ]]; then
	printf '{}' > "$output"
fi
"#,
        )?;
        let tf_bin = temp.path().join("tofu");
        let marker = temp.path().join("tofu-invocations");
        write_drift_test_terraform(&temp, &tf_bin, &marker)?;
        let cli = Cli {
            verbose: false,
            workspace: Some(root),
            cue_path: Some(cue_bin),
            tf_path: Some(tf_bin),
            tfmigrate_path: Some(temp.path().join("missing-tfmigrate")),
            timeout: None,
            use_local_backend: false,
            command: Commands::Modules {
                command: ModulesCommand::Check {
                    targets: Vec::new(),
                    drift: true,
                    jobs: None,
                },
            },
        };

        let error = run_from(&cli, temp.path(), &mut Vec::new())
            .expect_err("changed and failed plans should fail the check");

        let message = error.to_string();
        assert!(!message.contains("alpha:dev"));
        assert!(!message.contains("terraform_data.changed"));
        assert!(message.contains("/beta:dev  0 added, 0 removed, 1 changed"));
        assert!(message.contains("gamma:dev: OpenTofu/Terraform plan failed: exit status: 9"));
        assert!(message.contains("check.unmanaged_member"));
        assert!(message.contains("check.lookup_denied"));
        let apply_command = message
            .lines()
            .find(|line| line.starts_with("  cuet "))
            .unwrap();
        let args = shell_words::split(apply_command).unwrap();
        assert_eq!(&args[args.len() - 3..], ["modules", "apply", "/beta:dev"]);
        let invocations = fs::read_to_string(marker).into_diagnostic()?;
        for module in ["alpha", "beta", "gamma", "delta", "epsilon"] {
            assert!(invocations.contains(&format!("{module}:init -input=false")));
            assert!(
                invocations.contains(&format!("{module}:plan -detailed-exitcode -input=false"))
            );
        }
        Ok(())
    }

    fn write_drift_test_terraform(
        temp: &TestDirectory,
        tf_bin: &Path,
        marker: &Path,
    ) -> Result<()> {
        temp.write_executable(
            tf_bin,
            &format!(
                r#"#!/usr/bin/env bash
# Fake OpenTofu saves a different plan for each module.
set -euo pipefail
module=$(basename "$(dirname "$(dirname "$PWD")")")
printf '%s:%s\n' "$module" "$*" >> '{}'
case $1 in
init|state) exit 0 ;;
show) cat "$3"; exit 0 ;;
plan) plan=${{4#-out=}} ;;
esac
case $module in
alpha)
	cat > "$plan" <<'JSON'
{{
  "format_version": "1.2",
  "resource_changes": [
    {{
      "address": "data.directory.members",
      "mode": "data",
      "action_reason": "read_because_check_nested",
      "change": {{"actions": ["read"]}}
    }}
  ],
  "checks": [{{"address": {{"to_display": "check.healthy"}}, "status": "pass"}}]
}}
JSON
	exit 2 ;;
beta)
	cat > "$plan" <<'JSON'
{{
  "format_version": "1.2",
  "resource_changes": [
    {{
      "address": "data.directory.members",
      "mode": "data",
      "action_reason": "read_because_check_nested",
      "change": {{"actions": ["read"]}}
    }},
    {{
      "address": "terraform_data.changed",
      "mode": "managed",
      "change": {{"actions": ["update"]}}
    }}
  ],
  "checks": [{{"address": {{"to_display": "check.healthy"}}, "status": "pass"}}]
}}
JSON
	exit 2 ;;
gamma) exit 9 ;;
delta)
	printf '%s\n' '{{"format_version":"1.2","checks":[{{"address":{{"to_display":"check.unmanaged_member"}},"status":"fail"}}]}}' > "$plan"
	exit 0 ;;
epsilon)
	printf '%s\n' '{{"format_version":"1.2","checks":[{{"address":{{"to_display":"check.lookup_denied"}},"status":"error"}}]}}' > "$plan"
	exit 0 ;;
esac
"#,
                marker.display()
            ),
        )
    }

    #[test]
    fn test_modules_check_drift_does_not_treat_cue_exit_two_as_plan_changes() -> Result<()> {
        let temp = TestDirectory::new()?;
        let cue_bin = temp.path().join("cue");
        temp.write_executable(
            &cue_bin,
            r#"#!/usr/bin/env bash
# Fake CUE accepts checks but fails file exports with the plan-changes exit code.
set -euo pipefail
expression=""
output=""
while [[ $# -gt 0 ]]; do
	case $1 in
	-e) expression=$2; shift 2 ;;
	-o) output=$2; shift 2 ;;
	*) shift ;;
	esac
done
if [[ $expression == *'["in"]'* ]]; then
	printf '["dev"]'
	exit 0
fi
if [[ -n $output ]]; then
	exit 2
fi
"#,
        )?;
        let tf_bin = temp.path().join("tofu");
        let marker = temp.path().join("tofu-ran");
        temp.write_executable(
            &tf_bin,
            &format!(
                r"#!/usr/bin/env bash
# Fake OpenTofu records unexpected execution.
set -euo pipefail
touch '{}'
",
                marker.display()
            ),
        )?;
        let mut cli = modules_cli(&temp)?;
        cli.cue_path = Some(cue_bin);
        cli.tf_path = Some(tf_bin);
        cli.command = Commands::Modules {
            command: ModulesCommand::Check {
                targets: Vec::new(),
                drift: true,
                jobs: None,
            },
        };

        let error = run_from(&cli, temp.path(), &mut Vec::new())
            .expect_err("the Terraform configuration export should fail");

        let message = error.to_string();
        assert!(message.contains("Terraform configuration export failed: exit status: 2"));
        assert!(!message.contains("plan reports changes"));
        assert!(!marker.exists());
        Ok(())
    }

    #[test]
    fn test_tfmigrate_derives_move_from_history() -> Result<()> {
        let temp = TestDirectory::new()?;
        let root = temp.path().join("workspace");
        let from_module = root.join("from");
        let to_module = root.join("to");
        fs::create_dir_all(&from_module).into_diagnostic()?;
        fs::create_dir_all(&to_module).into_diagnostic()?;
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        fs::write(from_module.join("cuet.cue"), "").into_diagnostic()?;
        fs::write(to_module.join("cuet.cue"), "").into_diagnostic()?;
        let cue_bin = temp.path().join("cue");
        temp.write_executable(
            &cue_bin,
            r#"#!/usr/bin/env bash
# Fake CUE returns migration history or writes a requested export file.
set -euo pipefail
expression=""
output=""
while [[ $# -gt 0 ]]; do
	case $1 in
	-e)
		expression=$2
		shift 2
		;;
	-o)
		output=$2
		shift 2
		;;
	*) shift ;;
	esac
done
if [[ $expression == *'["in"]'* ]]; then
	printf '["prod"]'
	exit 0
fi
if [[ $expression == *'#migration'* ]]; then
	printf '{"moduleHistory":[],"resourceTransitions":[{"resourceType":"terraform_data","from":{"module":"from","env":"prod","name":"old"},"to":{"module":"to","env":"prod","name":"new"}}]}'
	exit 0
fi
printf '{}' > "$output"
"#,
        )?;
        let tf_bin = temp.path().join("tofu");
        temp.write_executable(
            &tf_bin,
            "#!/usr/bin/env bash\n# Fake OpenTofu is resolved but run by tfmigrate.\nset -euo pipefail\n",
        )?;
        let tfmigrate_bin = temp.path().join("tfmigrate");
        let migration_marker = temp.path().join("migration.json");
        temp.write_executable(
            &tfmigrate_bin,
            &format!(
                r#"#!/usr/bin/env bash
# Fake tfmigrate preserves the generated migration.
set -euo pipefail
cp "$2" '{}'
"#,
                migration_marker.display()
            ),
        )?;
        let cli = Cli {
            verbose: false,
            workspace: Some(root),
            cue_path: Some(cue_bin),
            tf_path: Some(tf_bin),
            tfmigrate_path: Some(tfmigrate_bin),
            timeout: None,
            use_local_backend: false,
            command: Commands::Migrate {
                target: Some(Target {
                    module: ModuleTarget::WorkspaceRelative(PathBuf::from("to")),
                    environment: Some("prod".to_owned()),
                }),
                command: MigrationCommand::Plan { args: Vec::new() },
            },
        };

        let status = run_from(&cli, temp.path(), &mut Vec::new())?
            .expect("migration should return its process status");

        assert!(status.success());
        assert!(from_module.join(".cuet/prod/main.tf.json").is_file());
        assert!(to_module.join(".cuet/prod/main.tf.json").is_file());
        assert!(to_module.join(".cuet/prod/tfmigrate.json").is_file());
        let migration: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(migration_marker).into_diagnostic()?)
                .into_diagnostic()?;
        assert_eq!(
            migration["migration"]["multi_state"]["cuet"]["actions"][0],
            "mv terraform_data.old terraform_data.new"
        );
        Ok(())
    }

    #[test]
    fn test_module_migration_uses_native_backend_migration() -> Result<()> {
        let temp = TestDirectory::new()?;
        let root = temp.path().join("workspace");
        let module = root.join("new");
        fs::create_dir_all(&module).into_diagnostic()?;
        fs::write(root.join(".cuetroot.cue"), "").into_diagnostic()?;
        fs::write(module.join("cuet.cue"), "").into_diagnostic()?;
        fs::create_dir_all(module.join(".cuet/prod")).into_diagnostic()?;
        fs::write(
            module.join(".cuet/prod/.terraform.lock.hcl"),
            "# provider lock\n",
        )
        .into_diagnostic()?;
        let (cue_bin, cue_marker, tf_bin, tf_marker) = write_module_migration_tools(&temp)?;
        let cli = module_migration_cli(&root, &cue_bin, &tf_bin, &temp, MigrationCommand::Check);

        let status = run_from(&cli, temp.path(), &mut Vec::new())?;

        assert!(status.is_none());
        assert!(!tf_marker.exists());
        let cli = module_migration_cli(
            &root,
            &cue_bin,
            &tf_bin,
            &temp,
            MigrationCommand::Plan { args: Vec::new() },
        );

        let status = run_from(&cli, temp.path(), &mut Vec::new())?
            .expect("migration should return its process status");

        assert!(status.success());
        assert_eq!(
            fs::read_to_string(&tf_marker).into_diagnostic()?,
            "init -input=false -lockfile=readonly\nworkspace list -no-color\nstate pull\ninit -migrate-state -force-copy -input=false -lockfile=readonly -lock-timeout=5m\nplan -detailed-exitcode -lock-timeout=5m\n"
        );
        let cue_invocations = fs::read_to_string(cue_marker).into_diagnostic()?;
        assert!(cue_invocations.contains(r#"#backends)["prod"]"#));
        assert!(cue_invocations.contains(r#"module: "old""#));
        assert!(!cue_invocations.contains("backendModule"));
        assert!(!cue_invocations.contains("backendEnvironment"));
        assert!(cue_invocations.contains(r#"localBackendOverride: "local.tfstate""#));
        assert!(!module.join(".cuet/prod.migrate").exists());

        fs::write(&tf_marker, "").into_diagnostic()?;
        let cli = module_migration_cli(
            &root,
            &cue_bin,
            &tf_bin,
            &temp,
            MigrationCommand::Apply { args: Vec::new() },
        );

        let status = run_from(&cli, temp.path(), &mut Vec::new())?
            .expect("migration should return its process status");

        assert!(status.success());
        assert_eq!(
            fs::read_to_string(&tf_marker).into_diagnostic()?,
            "init -input=false -lockfile=readonly\nworkspace list -no-color\nstate pull\ninit -migrate-state -force-copy -input=false -lockfile=readonly -lock-timeout=5m\nplan -detailed-exitcode -lock-timeout=5m\ninit -input=false -lockfile=readonly\nworkspace list -no-color\nstate pull\ninit -input=false -lockfile=readonly\nstate pull\ninit -migrate-state -lockfile=readonly -lock-timeout=5m\nstate pull\nplan -detailed-exitcode -lock-timeout=5m\n"
        );
        Ok(())
    }
}
