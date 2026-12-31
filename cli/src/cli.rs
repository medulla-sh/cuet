use clap::{Parser, Subcommand, ValueHint};
use clap_complete::engine::ArgValueCompleter;
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::str::FromStr;
use std::time::Duration;

#[derive(Parser, Debug)]
#[command(name = "cuet")]
#[command(about = "A CLI for interacting with CUE-based Terraform setups")]
#[command(version)]
pub struct Cli {
    /// Verbosity
    #[arg(short = 'v', long, global = true)]
    pub verbose: bool,

    /// Exact cuet workspace root. Defaults to discovery from the current directory.
    #[arg(
        short = 'w',
        long,
        value_name = "PATH",
        value_hint = ValueHint::DirPath
    )]
    pub workspace: Option<PathBuf>,

    /// Path to the 'cue' binary
    #[arg(long, value_hint = ValueHint::ExecutablePath)]
    pub cue_path: Option<PathBuf>,

    /// Path to the 'tofu' (or terraform) binary
    #[arg(long, value_hint = ValueHint::ExecutablePath)]
    pub tf_path: Option<PathBuf>,

    /// Path to the 'tfmigrate' binary
    #[arg(long, value_hint = ValueHint::ExecutablePath)]
    pub tfmigrate_path: Option<PathBuf>,

    /// Maximum duration for `OpenTofu` operations. Automatic init defaults to 5m and remote-state reads to 30s.
    #[arg(long, global = true, value_name = "DURATION", value_parser = humantime::parse_duration)]
    pub timeout: Option<Duration>,

    /// If set, will override to use a local backend instead of the framework configured backend.
    /// This is useful when creating a backend for the first time.
    #[arg(long, default_value_t = false)]
    pub use_local_backend: bool,

    #[command(subcommand)]
    pub command: Commands,
}

pub type Env = String;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub module: ModuleTarget,
    pub environment: Option<Env>,
}

impl FromStr for Target {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if value.is_empty() {
            return Err("expected a module or :ENV".into());
        }
        let (module, environment) = match value.split_once(':') {
            Some((module, environment)) => (module, Some(parse_env(environment)?)),
            None => (value, None),
        };

        let module = ModuleTarget::from_cli_component(module);

        Ok(Self {
            module,
            environment,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleTarget {
    Relative(PathBuf),
    WorkspaceRelative(PathBuf),
}

impl ModuleTarget {
    pub fn from_cli_component(module: &str) -> Self {
        if module.is_empty() {
            Self::Relative(PathBuf::from("."))
        } else if let Some(path) = module.strip_prefix('/') {
            Self::WorkspaceRelative(PathBuf::from(path))
        } else {
            Self::Relative(PathBuf::from(module))
        }
    }
}

pub fn parse_env(value: impl Into<String>) -> Result<Env, String> {
    let value = value.into();
    validate_env(&value)?;
    Ok(value)
}

pub fn validate_env(value: &str) -> Result<(), String> {
    if value.is_empty()
        || !value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err("environment must match [A-Za-z0-9_-]+".to_owned());
    }
    Ok(())
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Print version information
    Version,

    /// Generate shell completions
    Completions {
        /// Shell to generate completions for
        shell: clap_complete::Shell,
    },

    /// Manage modules in the cuet workspace
    Modules {
        #[command(subcommand)]
        command: ModulesCommand,
    },

    Cue {
        /// Module path relative to the current directory or, with /, the workspace root.
        /// Use . or :ENV for the current module.
        #[arg(value_name = "MODULE[:ENV]", add = ArgValueCompleter::new(crate::completions::target_candidates))]
        target: Target,
        #[command(subcommand)]
        command: CueCommand,
    },

    Tf {
        /// Module path relative to the current directory or, with /, the workspace root.
        /// Use . or :ENV for the current module.
        #[arg(value_name = "MODULE[:ENV]", add = ArgValueCompleter::new(crate::completions::target_candidates))]
        target: Target,
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        args: Vec<String>,
    },

    /// Migrate state for the selected module environment
    Migrate {
        /// Module path relative to the current directory or, with /, the workspace root.
        /// Use . or :ENV for the current module.
        #[arg(value_name = "MODULE[:ENV]", add = ArgValueCompleter::new(crate::completions::target_candidates))]
        target: Target,
        #[command(subcommand)]
        command: MigrationCommand,
    },

    #[command(name = "__migration-tofu", hide = true)]
    MigrationTofu {
        tf_bin: PathBuf,
        source_dir: PathBuf,
        #[arg(last = true, required = true)]
        args: Vec<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum MigrationCommand {
    /// Validate migration history and repository layout
    Check,
    /// Print migration details as JSON
    Inspect,
    /// Validate a migration without updating remote state
    Plan {
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        args: Vec<String>,
    },
    /// Apply a migration to remote state
    Apply {
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        args: Vec<String>,
    },
}

impl MigrationCommand {
    pub fn tfmigrate_command_and_args(&self) -> Option<(&'static str, &[String])> {
        match self {
            Self::Plan { args } => Some(("plan", args)),
            Self::Apply { args } => Some(("apply", args)),
            Self::Check | Self::Inspect => None,
        }
    }

    pub fn args(&self) -> &[String] {
        match self {
            Self::Plan { args } | Self::Apply { args } => args,
            Self::Check | Self::Inspect => &[],
        }
    }
}

#[derive(Subcommand, Debug)]
pub enum ModulesCommand {
    /// List modules in the cuet workspace
    List,
    /// Check CUE exports for populated module environments
    ///
    /// For each selected environment, exports the final
    /// infra.out[ENV].terraform value with CUE.
    ///
    /// Without --drift, this only checks that the generated Terraform configuration
    /// can be evaluated and concretely exported. It does not run cue vet,
    /// OpenTofu/Terraform validate, init, or plan, and it does not write generated
    /// Terraform or state files.
    ///
    /// Pass --drift to additionally run an OpenTofu/Terraform plan for every
    /// selected environment and fail if any plan reports changes. Changes include
    /// both unapplied configuration and infrastructure changed outside Terraform.
    /// Differences found during refresh do not fail the check unless the plan
    /// proposes changes for them.
    /// Scheduled rereads for check blocks do not count as changes, but assertions
    /// that fail or cannot be verified still fail the drift check.
    /// Drift checks may initialize generated working directories, download
    /// providers, refresh remote objects, and lock state.
    /// The report summarizes proposed changes per target and prints an apply
    /// command for the changed targets. Use --verbose to list individual actions.
    ///
    /// Failures are collected and reported after all selected environments have
    /// been checked.
    Check {
        /// Check every populated environment in the workspace.
        #[arg(long, conflicts_with = "targets")]
        all: bool,

        /// Modules or module environments to check. Paths are relative to the
        /// current directory, or to the workspace root if prefixed with `/`.
        #[arg(required_unless_present = "all", value_name = "MODULE[:ENV]", add = ArgValueCompleter::new(crate::completions::target_candidates))]
        targets: Vec<Target>,

        /// Run a plan for every environment to check for drift and assertion failures
        #[arg(long)]
        drift: bool,

        /// Maximum concurrent discovery and target checks, including plans.
        /// Defaults to the available CPU parallelism.
        #[arg(short = 'j', long, value_name = "COUNT")]
        jobs: Option<NonZeroUsize>,
    },
    /// Review and apply saved plans for explicitly selected environments
    ///
    /// List prerequisites first. Plans every target before applying anything,
    /// then applies in the order given. Asks for approval before each apply
    /// and re-plans remaining targets after a successful apply. Requires an
    /// interactive terminal.
    Apply {
        /// Exact environments to apply. Paths are relative to the current
        /// directory, or to the workspace root if prefixed with `/`.
        #[arg(required = true, value_name = "MODULE:ENV", add = ArgValueCompleter::new(crate::completions::target_candidates))]
        targets: Vec<Target>,
    },
}

#[derive(Subcommand, Debug)]
pub enum CueCommand {
    /// Evaluate CUE
    Eval {
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        args: Vec<String>,
    },
    /// Define CUE
    Def {
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        args: Vec<String>,
    },
    /// Export CUE
    Export {
        #[arg(allow_hyphen_values = true, trailing_var_arg = true)]
        args: Vec<String>,
    },
}

impl CueCommand {
    pub fn command_and_args(&self) -> (&'static str, &[String]) {
        match self {
            Self::Eval { args } => ("eval", args),
            Self::Def { args } => ("def", args),
            Self::Export { args } => ("export", args),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Cli, Commands, CueCommand, MigrationCommand, ModuleTarget, ModulesCommand, Target,
    };
    use clap::Parser;
    use clap::error::ErrorKind;
    use clap_complete::Shell;
    use std::path::PathBuf;
    use std::time::Duration;

    #[test]
    fn test_cli_parses_cue_arguments() {
        let cli = Cli::try_parse_from([
            "cuet",
            "cue",
            "infra/neon:dev",
            "export",
            "-t",
            "name=value",
            "--out",
            "yaml",
        ])
        .unwrap();

        let Commands::Cue {
            target,
            command: CueCommand::Export { args },
        } = cli.command
        else {
            panic!("expected cue export command");
        };
        assert_eq!(args, ["-t", "name=value", "--out", "yaml"]);
        assert_eq!(
            target,
            Target {
                module: ModuleTarget::Relative(PathBuf::from("infra/neon")),
                environment: Some("dev".to_owned()),
            }
        );
    }

    #[test]
    fn test_cli_parses_terraform_arguments() {
        let cli = Cli::try_parse_from([
            "cuet",
            "tf",
            ":global",
            "plan",
            "-target=google_project.main",
        ])
        .unwrap();

        let Commands::Tf { target, args } = cli.command else {
            panic!("expected tf command");
        };
        assert_eq!(
            target,
            Target {
                module: ModuleTarget::Relative(PathBuf::from(".")),
                environment: Some("global".to_owned()),
            }
        );
        assert_eq!(args, ["plan", "-target=google_project.main"]);
    }

    #[test]
    fn test_cli_parses_timeout() {
        let cli = Cli::try_parse_from(["cuet", "--timeout", "250ms", "tf", ".", "output"]).unwrap();

        assert_eq!(cli.timeout, Some(Duration::from_millis(250)));
    }

    #[test]
    fn test_cli_parses_workspace_relative_module() {
        let cli =
            Cli::try_parse_from(["cuet", "-w", "/repo", "tf", "/infra/neon:prod", "plan"]).unwrap();

        assert_eq!(cli.workspace, Some(PathBuf::from("/repo")));
        let Commands::Tf { target, .. } = cli.command else {
            panic!("expected tf command");
        };
        assert_eq!(
            target,
            Target {
                module: ModuleTarget::WorkspaceRelative(PathBuf::from("infra/neon")),
                environment: Some("prod".to_owned()),
            }
        );
    }

    #[test]
    fn test_cli_parses_module_without_environment() {
        let cli = Cli::try_parse_from(["cuet", "cue", "../neon", "export"]).unwrap();

        let Commands::Cue { target, .. } = cli.command else {
            panic!("expected cue command");
        };
        assert_eq!(
            target,
            Target {
                module: ModuleTarget::Relative(PathBuf::from("../neon")),
                environment: None,
            }
        );
    }

    #[test]
    fn test_cli_parses_modules_without_target() {
        let cli = Cli::try_parse_from(["cuet", "modules", "list"]).unwrap();

        assert!(matches!(
            cli.command,
            Commands::Modules {
                command: ModulesCommand::List
            }
        ));
    }

    #[test]
    fn test_cli_rejects_target_on_modules_check() {
        let error =
            Cli::try_parse_from(["cuet", "modules", "check", "-t", "module:dev"]).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::UnknownArgument);
    }

    #[test]
    fn test_cli_requires_explicit_selection() {
        for (command, action) in [("tf", "plan"), ("cue", "export"), ("migrate", "plan")] {
            assert!(Cli::try_parse_from(["cuet", command]).is_err());
            for flag in ["-t", "--target"] {
                assert!(Cli::try_parse_from(["cuet", command, flag, ".", action]).is_err());
            }
        }
        assert!(Cli::try_parse_from(["cuet", "modules", "check"]).is_err());
        assert!(Cli::try_parse_from(["cuet", "modules", "check", "--all", "."]).is_err());
    }

    #[test]
    fn test_current_module_shorthand() {
        assert_eq!(
            ":prod".parse::<Target>().unwrap(),
            ".:prod".parse().unwrap()
        );
    }

    #[test]
    fn test_cli_parses_modules_check() {
        let cli = Cli::try_parse_from(["cuet", "modules", "check", "--all"]).unwrap();

        assert!(matches!(
            cli.command,
            Commands::Modules {
                command: ModulesCommand::Check {
                    targets,
                    all: true,
                    drift: false,
                    jobs: None,
                }
            } if targets.is_empty()
        ));
    }

    #[test]
    fn test_cli_parses_modules_check_drift() {
        let cli = Cli::try_parse_from([
            "cuet",
            "modules",
            "check",
            "--drift",
            "infra/onepass:global",
            "/infra/neon",
        ])
        .unwrap();

        assert!(matches!(
            cli.command,
            Commands::Modules {
                command: ModulesCommand::Check {
                    targets,
                    all: false,
                    drift: true,
                    jobs: None,
                }
            } if targets == vec![
                "infra/onepass:global".parse::<Target>().unwrap(),
                "/infra/neon".parse::<Target>().unwrap(),
            ]
        ));
    }

    #[test]
    fn test_cli_parses_modules_check_jobs() {
        let cli = Cli::try_parse_from([
            "cuet", "modules", "check", "--all", "--drift", "--jobs", "3",
        ])
        .unwrap();

        assert!(matches!(
            cli.command,
            Commands::Modules {
                command: ModulesCommand::Check {
                    drift: true,
                    jobs: Some(jobs),
                    ..
                }
            } if jobs.get() == 3
        ));
    }

    #[test]
    fn test_cli_rejects_zero_check_workers() {
        assert!(Cli::try_parse_from(["cuet", "modules", "check", "--all", "--jobs", "0"]).is_err());
    }

    #[test]
    fn test_cli_explains_modules_check() {
        let error = Cli::try_parse_from(["cuet", "modules", "check", "--help"]).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::DisplayHelp);
        let help = error.to_string();
        assert!(help.contains("exports the final infra.out[ENV].terraform value with CUE"));
        assert!(help.contains("both unapplied configuration and infrastructure changed"));
        assert!(help.contains("MODULE[:ENV]"));
        assert!(help.contains("--drift"));
    }

    #[test]
    fn test_cli_parses_version_command() {
        let cli = Cli::try_parse_from(["cuet", "version"]).unwrap();

        assert!(matches!(cli.command, Commands::Version));
    }

    #[test]
    fn test_cli_displays_version_from_flags() {
        for flag in ["-V", "--version"] {
            let error = Cli::try_parse_from(["cuet", flag]).unwrap_err();

            assert_eq!(error.kind(), ErrorKind::DisplayVersion);
            assert_eq!(
                error.to_string(),
                format!("cuet {}\n", env!("CARGO_PKG_VERSION"))
            );
        }
    }

    #[test]
    fn test_cli_preserves_verbose_short_flag() {
        let cli = Cli::try_parse_from(["cuet", "-v", "modules", "list"]).unwrap();

        assert!(cli.verbose);
    }

    #[test]
    fn test_cli_parses_completion_shell() {
        let cli = Cli::try_parse_from(["cuet", "completions", "bash"]).unwrap();

        assert!(matches!(
            cli.command,
            Commands::Completions { shell: Shell::Bash }
        ));
    }

    #[test]
    fn test_cli_rejects_unknown_completion_shell() {
        let error = Cli::try_parse_from(["cuet", "completions", "unknown"]).unwrap_err();

        assert_eq!(error.kind(), ErrorKind::InvalidValue);
    }

    #[test]
    fn test_cli_parses_migrate_command() {
        let cli = Cli::try_parse_from(["cuet", "migrate", "/infra/new:prod", "plan"]).unwrap();

        let Commands::Migrate {
            target,
            command: MigrationCommand::Plan { args },
        } = cli.command
        else {
            panic!("expected migrate plan command");
        };
        assert_eq!(args, Vec::<String>::new());
        assert_eq!(
            target,
            Target {
                module: ModuleTarget::WorkspaceRelative(PathBuf::from("infra/new")),
                environment: Some("prod".to_owned()),
            }
        );
    }

    #[test]
    fn test_cli_parses_migration_automation_commands() {
        let check = Cli::try_parse_from(["cuet", "migrate", ".", "check"]).unwrap();
        let inspect = Cli::try_parse_from(["cuet", "migrate", ".", "inspect"]).unwrap();
        let apply =
            Cli::try_parse_from(["cuet", "migrate", ".", "apply", "--config=ci.hcl"]).unwrap();

        assert!(matches!(
            check.command,
            Commands::Migrate {
                target: _,
                command: MigrationCommand::Check
            }
        ));
        assert!(matches!(
            inspect.command,
            Commands::Migrate {
                target: _,
                command: MigrationCommand::Inspect
            }
        ));
        assert!(matches!(
            apply.command,
            Commands::Migrate {
                target: _,
                command: MigrationCommand::Apply { args }
            }
            if args == ["--config=ci.hcl"]
        ));
    }

    #[test]
    fn test_cli_requires_modules_subcommand() {
        let error = Cli::try_parse_from(["cuet", "modules"]).unwrap_err();

        assert_eq!(
            error.kind(),
            ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand
        );
    }

    #[test]
    fn test_cli_rejects_empty_environment() {
        let error = Cli::try_parse_from(["cuet", "tf", "infra/neon:", "plan"]).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("environment must match [A-Za-z0-9_-]+")
        );
    }

    #[test]
    fn test_cli_allows_empty_module_component() {
        let cli = Cli::try_parse_from(["cuet", "tf", "/infra//neon:dev", "plan"]).unwrap();

        let Commands::Tf { target, .. } = cli.command else {
            panic!("expected tf command");
        };
        assert_eq!(
            target,
            Target {
                module: ModuleTarget::WorkspaceRelative(PathBuf::from("infra//neon")),
                environment: Some("dev".to_owned()),
            }
        );
    }

    #[test]
    fn test_cli_rejects_environment_path() {
        let error = Cli::try_parse_from(["cuet", "tf", ":../../prod", "plan"]).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("environment must match [A-Za-z0-9_-]+")
        );
    }
}
