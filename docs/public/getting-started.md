# Getting Started

This guide walks through the minimum setup to evaluate a module and run the
current execution backend (OpenTofu/Terraform).

## Prerequisites

- `cue` available on your `PATH`
- `tofu` (or Terraform via `--tf-path`) available on your `PATH`
- A repository with a `.cuetroot.cue` marker at the workspace root
- A `cuet.cue` marker file in each module directory

## Minimal module

The marker can also contain module configuration. Save this example as
`infra/neon/cuet.cue`:

```cue
package neon

import (
    "example.com/cuet/primitives/google"
    "example.com/cuet/primitives/neon"
    I "example.com/infra"
)

I.#InfraModule

infra: in: {
    dev: {
        (google.#Secret & {in: secretId: "neon-dev"}).out
        (neon.#ApiKey & {in: name: "neon-dev"}).out
    }
}
```

## Run the module

```bash
cuet tf -t infra/neon:dev plan
```

`cuet` will:

1. Evaluate the selected module and environment.
1. Write `.cuet/dev/main.tf.json` under the module directory.
1. Execute `tofu init` in that generated directory.
1. Execute the requested `tofu` command after initialization succeeds.

Cuet runs initialization only when the generated directory does not contain
OpenTofu backend metadata. Initialization uses OpenTofu's default interactive
behavior. If the backend needs migration or reconfiguration, run `cuet tf init`
explicitly with the appropriate OpenTofu options.

The module target is relative to the current directory. Start it with `/` to
resolve it from the cuet workspace root, or set the exact workspace root with
`-w`:

```bash
cuet tf -t /infra/neon:dev plan
cuet -w /path/to/workspace tf -t /infra/neon:dev plan
```

The module and environment are independently optional. `-t :dev` selects `dev`
in the current module. When the environment is omitted, `cuet` automatically
uses the only populated environment or prompts when several exist:

```bash
cuet tf -t infra/neon plan
cuet tf plan
```

Non-interactive commands must provide `:ENV` when multiple populated
environments exist.

## Discover modules

List every module from anywhere inside the workspace:

```bash
cuet modules list
```

The command prints sorted, workspace-relative directories containing
`cuet.cue`. It does not require CUE, OpenTofu, or an environment.

Validate every populated environment in every module with:

```bash
cuet modules check
```

The command asks CUE to concretely export the final
`infra.out[ENV].terraform` value for each populated environment. It reports all
invalid module/environment pairs after checking the whole workspace. This
catches CUE evaluation, constraint, incompleteness, and export errors; it does
not run `cue vet` or OpenTofu/Terraform validation, initialization, or planning.

To also fail when a normal OpenTofu/Terraform plan reports changes, run:

```bash
cuet modules check --drift
```

Plan changes include both unapplied configuration and infrastructure changed
outside Terraform. Drift checks require OpenTofu/Terraform, backend access, and
any credentials needed to refresh providers and remote state. They may
initialize generated working directories, download providers, refresh remote
objects, and lock state. Plans run concurrently without printing their output.
Pass `--jobs COUNT` to share a concurrency limit across environment discovery,
CUE rendering, and planning. The default is the available CPU parallelism.
The same limit applies to checks without `--drift`. Without positional
targets, `modules check` checks every populated environment in the workspace.
To limit the check, pass module paths or `MODULE:ENV` pairs:

```bash
cuet modules check --drift infra/neon:dev /infra/backend:global
```

As with single-target commands, a bare path resolves from the current
directory and a path beginning with `/` resolves from the workspace root.

## Useful commands

```bash
# Inspect evaluated output for an environment
cuet cue -t infra/neon:dev export

# Read Terraform outputs after automatic initialization
cuet tf -t infra/neon:dev output -json

# Run with verbose logs
cuet -v tf -t infra/neon:dev plan

# Override tool locations
cuet --cue-path /path/to/cue --tf-path /path/to/tofu tf -t infra/neon:dev plan
```
