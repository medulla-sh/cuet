# cuet

[![CLI CI](https://github.com/medulla-sh/cuet/actions/workflows/cli-ci.yml/badge.svg)](https://github.com/medulla-sh/cuet/actions/workflows/cli-ci.yml)
[![Module CI](https://github.com/medulla-sh/cuet/actions/workflows/mod-ci.yml/badge.svg)](https://github.com/medulla-sh/cuet/actions/workflows/mod-ci.yml)
[![YAML CI](https://github.com/medulla-sh/cuet/actions/workflows/yaml-ci.yml/badge.svg)](https://github.com/medulla-sh/cuet/actions/workflows/yaml-ci.yml)
[![CLI Release](https://github.com/medulla-sh/cuet/actions/workflows/cli-release.yml/badge.svg)](https://github.com/medulla-sh/cuet/actions/workflows/cli-release.yml)
[![Module Release](https://github.com/medulla-sh/cuet/actions/workflows/mod-release.yml/badge.svg)](https://github.com/medulla-sh/cuet/actions/workflows/mod-release.yml)

`cuet` is a framework + CLI for modeling deployment configuration in CUE,
keeping application deployment concerns close to each app while centralizing
platform policy and standards.

Today, the primary execution backend is Terraform/OpenTofu.

At a high level:

- `cuet.#InfraModule` provides the schema and generation pipeline.
- Primitive building blocks under `cuet/primitives/` generate deployment input.
- The `cuet` CLI evaluates a target module and writes
  `.cuet/<env>/main.tf.json`.

## Install

Install the CLI with Homebrew:

```bash
brew tap medulla-sh/tap
brew install cuet
```

Verify the installed version with:

```bash
cuet --version
```

Homebrew installs completions for Bash, Fish, and Zsh. For other installation
methods, generate completions for your shell with:

```
cuet completions <bash|elvish|fish|powershell|zsh>
```

For example, load completions for the current Bash session with:

```bash
source <(cuet completions bash)
```

Target completion discovers modules from the current cuet workspace and
traverses their paths one folder at a time. In Zsh, folders with descendants add
a temporary `/`; type `:` to replace it when the folder is also a module, or type
a space to select that module without an environment. Leaf modules add a
temporary `:` for completing populated environments. Other shells offer explicit
`/` and `:` alternatives where both are valid. Discovery failures are ignored,
so normal shell completion remains usable outside a workspace.

Install the required development tools from the repository `Brewfile`:

```bash
brew bundle
```

Alternatively, install `just`, CUE, tfmigrate, and OpenTofu with another package
manager and ensure they are available on `PATH`. tfmigrate is required only for
partial cross-state resource moves.

<details>
<summary>Using your own CUE or Terraform/OpenTofu binaries</summary>

`cuet` expects `cue` and `tofu` to be available on `PATH`. Partial cross-state
resource migrations also require `tfmigrate`; complete module migrations use
native OpenTofu backend migration. The CLI does not install or vendor these
tools. Manage them with Homebrew, Nix, mise, asdf, manual downloads, or your
team's existing toolchain.

Use `--cue-path` or `--tf-path` to point at alternate binaries, including
Terraform instead of OpenTofu. Use `--tfmigrate-path` to select an alternate
`tfmigrate` binary.

</details>

## Public docs

Start here for guides and examples:

- [`cuet/docs/public/README.md`](docs/public/README.md)
- [`cuet/docs/public/SUMMARY.md`](docs/public/SUMMARY.md)
- [`cuet/docs/public/module-model.md`](docs/public/module-model.md)
- [`cuet/docs/public/module-variables.md`](docs/public/module-variables.md)
- [`cuet/docs/public/moving-resources.md`](docs/public/moving-resources.md)

## Quick example

Each module directory has a marker file named `cuet.cue`. List all modules in
the current workspace with:

```bash
cuet modules list
cuet modules check --all
```

`modules check` uses CUE to concretely export the generated Terraform
configuration for every populated environment. By default, it does not require
OpenTofu or cloud credentials. To also fail when an OpenTofu/Terraform plan
reports unapplied configuration or infrastructure drift, run:

```bash
cuet modules check --all --drift
```

Drift checks require OpenTofu/Terraform, backend access, and any credentials
needed to refresh providers and remote state. They may initialize generated
working directories, download providers, and lock state. Plan output is
suppressed. Use `--jobs COUNT` to limit concurrent work across environment
discovery, CUE rendering, and planning. The default is the available CPU
parallelism. `--verbose` shows elapsed time and cumulative worker time by phase.
The report lists failures separately from targets with proposed changes and
prints a `cuet modules apply` command for the changed targets. Use `--verbose`
to see individual actions.

Replace `--all` with one or more targets to check a subset of the workspace:

```bash
cuet modules check --drift infra/neon:dev /infra/backend
```

A module path checks all its populated environments; `:ENV` selects one.
Paths are relative to the current directory, or to the workspace root when
prefixed with `/`.

To review and apply changes to explicitly selected environments:

```bash
cuet modules apply /infra/network:dev apps/service:dev
```

List prerequisites first. cuet plans every target before applying anything,
asks for approval before each apply, and re-plans the remaining targets after
an apply.

```bash
cuet tf infra/neon:dev plan
```

This will:

1. Evaluate the CUE module at `infra/neon` for `dev`.
1. Generate `.cuet/dev/main.tf.json`.
1. Run `tofu init` in that generated folder.
1. Run `tofu plan` after initialization succeeds.

Every `cuet tf` command initializes the generated working directory when it
does not contain OpenTofu backend metadata. Explicit `cuet tf . init` commands
run only the requested initialization, so backend migration and reconfiguration
options remain under your control.

Automatic initialization has five minutes to download providers. Each
remote-state read has its own 30-second timeout, including a retry after
installing missing providers. With `--timeout`, automatic initialization and
the command that required it share the specified time limit:

```bash
cuet --timeout 2m tf infra/neon:dev output -json
```

Other commands retain OpenTofu's defaults. CUE evaluation is not timed.

### Provider cache

When running `tofu`, cuet shares downloaded providers across modules,
environments and worktrees in `$XDG_CACHE_HOME/cuet/providers` (default
`~/.cache/cuet/providers`). Each environment keeps its own dependency lock
file, checksum verification and backend metadata. Existing installations
stay in place.

Set `TF_PLUGIN_CACHE_DIR` to choose a different cache. If you already use
OpenTofu CLI configuration files, cuet leaves cache selection to OpenTofu.
In that case, set `plugin_cache_dir` in your configuration or use the
environment variable. Use an existing directory on a local filesystem
that supports file locking for parallel initialization. cuet leaves caching
for Terraform and other executables under your control.

### Backend bootstrap

To bootstrap a backend for a new environment, use local state first:

```bash
cuet --use-local-backend tf infra/neon:dev init
```
