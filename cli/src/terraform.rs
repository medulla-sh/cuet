use crate::logger::Logger;
use miette::{IntoDiagnostic, Result};
use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read};
use std::os::fd::AsFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::LazyLock;
use std::thread;
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

pub const INIT_STATE_FILE: &str = ".terraform/terraform.tfstate";
const DEFAULT_READ_TIMEOUT: Duration = Duration::from_secs(30);
const DEFAULT_INIT_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Copy)]
pub struct CommandTimeout {
    duration: Duration,
    started: Instant,
}

impl CommandTimeout {
    pub fn new(duration: Duration) -> Self {
        Self {
            duration,
            started: Instant::now(),
        }
    }

    fn remaining(self) -> Duration {
        self.duration.saturating_sub(self.started.elapsed())
    }
}

// Only OpenTofu locks the shared cache during concurrent provider installs.
// Leave alternate executables and their cache policies under user control.
pub fn configure_provider_cache(command: &mut Command, tf_bin: &Path) {
    static CACHE: LazyLock<Option<PathBuf>> = LazyLock::new(default_provider_cache);
    if tf_bin.file_name() == Some(OsStr::new("tofu"))
        && let Some(path) = CACHE.as_ref()
    {
        command.env("TF_PLUGIN_CACHE_DIR", path);
    }
}

fn default_provider_cache() -> Option<PathBuf> {
    // Environment settings override CLI files. Defer to OpenTofu whenever
    // the user supplies configuration rather than parsing HCL ourselves.
    if [
        "TF_PLUGIN_CACHE_DIR",
        "TF_CLI_CONFIG_FILE",
        "TERRAFORM_CONFIG",
    ]
    .iter()
    .any(|key| std::env::var_os(key).is_some())
    {
        return None;
    }
    let home = std::env::home_dir().filter(|path| path.is_absolute())?;
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| home.join(".config"), PathBuf::from)
        .join("opentofu");
    // OpenTofu can resolve relative paths from each module's working directory.
    if !xdg.is_absolute() {
        return None;
    }
    if home.join(".tofurc").exists()
        || home.join(".terraformrc").exists()
        || xdg.join("tofurc").exists()
    {
        return None;
    }
    for dir in [home.join(".terraform.d"), xdg] {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return None,
        };
        for entry in entries {
            let name = entry.ok()?.file_name();
            let name = name.to_string_lossy();
            if name.ends_with(".tfrc") || name.ends_with(".tfrc.json") {
                return None;
            }
        }
    }
    let path = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| home.join(".cache"))
        .join("cuet/providers");
    // A read-only home should still allow an ordinary module-local install.
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&path)
        .ok()?;
    Some(path)
}

pub fn command<I, S>(tf_bin: &Path, output_dir: &Path, args: I) -> Command
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut process = Command::new(tf_bin);
    configure_provider_cache(&mut process, tf_bin);
    process
        .current_dir(output_dir)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    process
}

pub fn init_command(
    tf_bin: &Path,
    output_dir: &Path,
    global_args: &[String],
    additional_args: &[&str],
) -> Result<Command> {
    // Keep requested command output isolated on stdout while retaining init prompts.
    let stderr = io::stderr()
        .as_fd()
        .try_clone_to_owned()
        .into_diagnostic()?;
    let mut process = command(tf_bin, output_dir, global_args);
    process.arg("init").args(additional_args);
    if working_dir(output_dir, global_args)
        .join(".terraform.lock.hcl")
        .try_exists()
        .into_diagnostic()?
    {
        process.arg("-lockfile=readonly");
    }
    process.stdout(Stdio::from(stderr));
    Ok(process)
}

pub fn subcommand(args: &[String]) -> Option<(usize, &str)> {
    args.iter()
        .enumerate()
        .find(|(_, argument)| !argument.starts_with('-'))
        .map(|(index, argument)| (index, argument.as_str()))
}

/// An explicit deadline spans automatic initialization and the requested
/// command. Default timers start separately so downloads cannot exhaust a read.
pub struct Timeouts {
    explicit: Option<CommandTimeout>,
}

impl Timeouts {
    pub fn new(explicit: Option<Duration>) -> Self {
        Self {
            explicit: explicit.map(CommandTimeout::new),
        }
    }

    pub fn automatic_init(&self) -> CommandTimeout {
        self.explicit
            .unwrap_or_else(|| CommandTimeout::new(DEFAULT_INIT_TIMEOUT))
    }

    pub fn read(&self) -> CommandTimeout {
        self.explicit
            .unwrap_or_else(|| CommandTimeout::new(DEFAULT_READ_TIMEOUT))
    }

    pub fn command(&self, args: &[String]) -> Option<CommandTimeout> {
        if reads_remote_state(args) {
            Some(self.read())
        } else {
            self.explicit
        }
    }
}

pub fn read_timeout(explicit: Option<Duration>) -> Duration {
    explicit.unwrap_or(DEFAULT_READ_TIMEOUT)
}

fn reads_remote_state(args: &[String]) -> bool {
    let Some((index, command)) = subcommand(args) else {
        return false;
    };
    match command {
        "output" => true,
        "show" => subcommand(&args[index + 1..]).is_none(),
        "state" => matches!(
            subcommand(&args[index + 1..]).map(|(_, command)| command),
            Some("list" | "pull" | "show")
        ),
        "workspace" => matches!(
            subcommand(&args[index + 1..]).map(|(_, command)| command),
            Some("list" | "show")
        ),
        _ => false,
    }
}

pub fn initialized(output_dir: &Path, global_args: &[String]) -> Result<bool> {
    let dir = working_dir(output_dir, global_args);
    if !dir.join(INIT_STATE_FILE).is_file() {
        return Ok(false);
    }
    // State pull can succeed without a lockfile. Provider-free modules
    // legitimately have none, even after a successful init.
    let config = dir.join("main.tf.json");
    if dir
        .join(".terraform.lock.hcl")
        .try_exists()
        .into_diagnostic()?
        || !config.is_file()
    {
        return Ok(true);
    }
    let config: serde_json::Value =
        serde_json::from_reader(std::fs::File::open(config).into_diagnostic()?)
            .into_diagnostic()?;
    Ok(config["terraform"]["required_providers"]
        .as_object()
        .is_none_or(serde_json::Map::is_empty))
}

fn working_dir(output_dir: &Path, global_args: &[String]) -> std::path::PathBuf {
    if let Some(path) = global_args
        .iter()
        .find_map(|argument| argument.strip_prefix("-chdir="))
    {
        return output_dir.join(path);
    }
    output_dir.to_owned()
}

pub fn run_in(
    logger: &Logger,
    tf_bin: &Path,
    output_dir: &Path,
    args: &[&str],
    timeout: Option<Duration>,
) -> Result<ExitStatus> {
    run_with_timeout(
        logger,
        &mut command(tf_bin, output_dir, args),
        timeout.map(CommandTimeout::new),
    )
}

pub fn output_in(
    logger: &Logger,
    tf_bin: &Path,
    output_dir: &Path,
    args: &[&str],
    timeout: Option<Duration>,
) -> Result<Output> {
    let mut command = command(tf_bin, output_dir, args);
    command.stdin(Stdio::null()).stdout(Stdio::piped());
    output(logger, &mut command, timeout.map(CommandTimeout::new))
}

pub fn capture_in(
    logger: &Logger,
    tf_bin: &Path,
    output_dir: &Path,
    args: &[&str],
    timeout: Option<Duration>,
) -> Result<Output> {
    capture(
        logger,
        &mut command(tf_bin, output_dir, args),
        timeout.map(CommandTimeout::new),
    )
}

pub fn capture(
    logger: &Logger,
    command: &mut Command,
    timeout: Option<CommandTimeout>,
) -> Result<Output> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    output(logger, command, timeout)
}

pub fn run(logger: &Logger, command: &mut Command) -> Result<ExitStatus> {
    log_command(logger, command);
    command.status().into_diagnostic()
}

pub fn run_with_timeout(
    logger: &Logger,
    command: &mut Command,
    timeout: Option<CommandTimeout>,
) -> Result<ExitStatus> {
    let Some(timeout) = timeout else {
        return run(logger, command);
    };
    let command_string = log_command(logger, command);
    command.process_group(0);
    let mut child = command.spawn().into_diagnostic()?;
    let Some(status) = child.wait_timeout(timeout.remaining()).into_diagnostic()? else {
        kill_process_group(&mut child)?;
        child.wait().into_diagnostic()?;
        return Err(miette::miette!(
            "Command timed out after {}: {command_string}",
            humantime::format_duration(timeout.duration)
        ));
    };
    Ok(status)
}

pub fn output(
    logger: &Logger,
    command: &mut Command,
    timeout: Option<CommandTimeout>,
) -> Result<Output> {
    let Some(timeout) = timeout else {
        log_command(logger, command);
        return command.output().into_diagnostic();
    };
    let command_string = log_command(logger, command);
    command.process_group(0);
    let mut child = command.spawn().into_diagnostic()?;
    let stdout = child.stdout.take().map(|mut stdout| {
        thread::spawn(move || {
            let mut output = Vec::new();
            stdout.read_to_end(&mut output).map(|_| output)
        })
    });
    let stderr = child.stderr.take().map(|mut stderr| {
        thread::spawn(move || {
            let mut output = Vec::new();
            stderr.read_to_end(&mut output).map(|_| output)
        })
    });
    let (status, timed_out) =
        if let Some(status) = child.wait_timeout(timeout.remaining()).into_diagnostic()? {
            (status, false)
        } else {
            kill_process_group(&mut child)?;
            (child.wait().into_diagnostic()?, true)
        };
    let stdout = join_output(stdout)?;
    let stderr = join_output(stderr)?;
    if timed_out {
        return Err(miette::miette!(
            "Command timed out after {}: {command_string}",
            humantime::format_duration(timeout.duration)
        ));
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

fn kill_process_group(child: &mut Child) -> Result<()> {
    let process_group = i32::try_from(child.id())
        .map_err(|_| miette::miette!("Child process ID does not fit in a Unix process ID"))?;
    // Negative PIDs address process groups. The child becomes its own group leader before spawn.
    if unsafe { libc::kill(-process_group, libc::SIGKILL) } == -1 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(error).into_diagnostic();
        }
    }
    Ok(())
}

fn join_output(handle: Option<thread::JoinHandle<io::Result<Vec<u8>>>>) -> Result<Vec<u8>> {
    let Some(handle) = handle else {
        return Ok(Vec::new());
    };
    handle
        .join()
        .map_err(|_| miette::miette!("Command output reader panicked"))?
        .into_diagnostic()
}

fn command_string(command: &Command) -> String {
    let program = command.get_program().to_string_lossy();
    let args = command.get_args().map(OsStr::to_string_lossy);
    shell_words::join(std::iter::once(program).chain(args))
}

fn log_command(logger: &Logger, command: &Command) -> String {
    let command_string = command_string(command);
    info!(
        logger,
        "From: {}\n   Running: {}",
        command
            .get_current_dir()
            .map_or(Cow::from("<None>"), Path::to_string_lossy),
        command_string
    );
    command_string
}

#[cfg(test)]
mod tests {
    use super::{CommandTimeout, Timeouts, output, run_with_timeout};
    use crate::logger::Logger;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn test_initialized_backend_requires_a_lock_only_for_providers() -> miette::Result<()> {
        use miette::IntoDiagnostic;
        let temp = tempfile::tempdir().into_diagnostic()?;
        let dir = temp.path();
        std::fs::create_dir(dir.join(".terraform")).into_diagnostic()?;
        std::fs::write(dir.join(super::INIT_STATE_FILE), "").into_diagnostic()?;
        let config = dir.join("main.tf.json");
        std::fs::write(&config, "{}").into_diagnostic()?;
        assert!(super::initialized(dir, &[])?);

        std::fs::write(
            &config,
            r#"{"terraform":{"required_providers":{"google":{"version":"~> 7.0"}}}}"#,
        )
        .into_diagnostic()?;
        assert!(!super::initialized(dir, &[])?);
        std::fs::write(dir.join(".terraform.lock.hcl"), "").into_diagnostic()?;
        assert!(super::initialized(dir, &[])?);
        Ok(())
    }

    #[test]
    fn automatic_init_and_state_reads_have_separate_defaults() {
        let timeouts = Timeouts::new(None);
        let first = timeouts.read();
        assert_eq!(first.duration, Duration::from_secs(30));
        assert_eq!(timeouts.automatic_init().duration, Duration::from_secs(300));
        let after_init = Instant::now();
        let retry = timeouts.command(&["state".into(), "pull".into()]).unwrap();
        assert!(retry.started >= after_init);
        assert_eq!(retry.duration, first.duration);
    }

    #[test]
    fn explicit_deadline_is_shared_across_provider_recovery() {
        let duration = Duration::from_secs(90);
        let timeouts = Timeouts::new(Some(duration));
        let first = timeouts.read();
        for next in [
            timeouts.automatic_init(),
            timeouts.read(),
            timeouts.command(&["output".into()]).unwrap(),
            timeouts.command(&["apply".into()]).unwrap(),
        ] {
            assert_eq!(next.started, first.started);
            assert_eq!(next.duration, duration);
        }
    }

    #[test]
    fn test_run_with_timeout_kills_process_group() {
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 30 & wait"]);
        let started = Instant::now();

        let error = run_with_timeout(
            &Logger::new(false),
            &mut command,
            Some(CommandTimeout::new(Duration::from_millis(50))),
        )
        .expect_err("command should time out");

        assert!(error.to_string().contains("timed out"));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn test_output_timeout_kills_descendant_holding_pipe() {
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 30 & wait"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let started = Instant::now();

        let error = output(
            &Logger::new(false),
            &mut command,
            Some(CommandTimeout::new(Duration::from_millis(50))),
        )
        .expect_err("command should time out");

        assert!(error.to_string().contains("timed out"));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
