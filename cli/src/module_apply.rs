use crate::cli::{Env, Target};
use crate::environment;
use crate::execution::TerraformPlanner;
use crate::workspace::Workspace;
use inquire::Confirm;
use miette::{IntoDiagnostic, Result, WrapErr};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::io::{IsTerminal, stderr, stdin};
use std::path::Path;

struct ApplyTarget {
    workspace: Workspace,
    environment: Env,
    label: String,
}

pub fn run(
    root: &Path,
    current_dir: &Path,
    targets: &[Target],
    planner: &TerraformPlanner<'_>,
) -> Result<()> {
    if !stdin().is_terminal() || !stderr().is_terminal() {
        return Err(miette::miette!(
            "modules apply requires an interactive terminal"
        ));
    }
    let targets = select_targets(root, current_dir, targets, planner)?;
    apply_targets(&targets, planner, |target| {
        Confirm::new(&format!("Apply the reviewed plan for {target}?"))
            .with_default(false)
            .prompt_skippable()
            .into_diagnostic()
            .map(|approved| approved == Some(true))
    })
}

fn select_targets(
    root: &Path,
    current_dir: &Path,
    targets: &[Target],
    planner: &TerraformPlanner<'_>,
) -> Result<Vec<ApplyTarget>> {
    let mut discovered = BTreeMap::new();
    let mut selected = BTreeSet::new();
    let mut result = Vec::new();
    for target in targets {
        let Some(environment) = &target.environment else {
            return Err(miette::miette!(
                "modules apply targets must include an environment (MODULE:ENV)"
            ));
        };
        let workspace = Workspace::resolve_module(current_dir, root, &target.module)?;
        let module = workspace.module_name();
        let label = format!("/{module}:{environment}");
        if !selected.insert(label.clone()) {
            continue;
        }
        let available = match discovered.entry(module.to_owned()) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(environment::populated(
                planner.cue_bin,
                &workspace,
                planner.backend_override_value,
            )?),
        };
        if !available.contains(environment) {
            return Err(miette::miette!("{label}: Environment is not populated"));
        }
        result.push(ApplyTarget {
            workspace,
            environment: environment.clone(),
            label,
        });
    }
    Ok(result)
}

fn apply_targets(
    targets: &[ApplyTarget],
    planner: &TerraformPlanner<'_>,
    mut approve: impl FnMut(&str) -> Result<bool>,
) -> Result<()> {
    let mut initial_plans = Vec::new();
    for target in targets {
        eprintln!("Planning {}", target.label);
        initial_plans.push(
            planner
                .plan(&target.workspace, &target.environment)
                .wrap_err_with(|| format!("{}: Preflight failed; nothing applied", target.label))?,
        );
    }

    for (target, plan) in targets.iter().zip(&initial_plans) {
        if !plan.changes.is_empty() {
            eprintln!("{}:", target.label);
            for change in &plan.changes {
                eprintln!("  {change}");
            }
        }
    }

    let mut applied = Vec::new();
    for (index, (target, initial_plan)) in targets.iter().zip(initial_plans).enumerate() {
        let result = (|| {
            let plan = if applied.is_empty() {
                initial_plan
            } else {
                // Another module may read state that was just updated.
                drop(initial_plan);
                eprintln!("Re-planning {}", target.label);
                planner.plan(&target.workspace, &target.environment)?
            };
            if plan.changes.is_empty() {
                return Ok(false);
            }
            eprintln!("Reviewing {}", target.label);
            planner.show(&plan)?;
            if !approve(&target.label)? {
                return Err(miette::miette!("Apply declined"));
            }
            planner.apply(&plan)?;
            Ok(true)
        })();
        match result {
            Ok(true) => applied.push(target.label.as_str()),
            Ok(false) => {}
            Err(error) => {
                let pending = targets[index + 1..]
                    .iter()
                    .map(|target| target.label.as_str())
                    .collect::<Vec<_>>();
                let list = |items: &[&str]| {
                    if items.is_empty() {
                        "none".to_owned()
                    } else {
                        items.join(", ")
                    }
                };
                return Err(error).wrap_err(format!(
                    "Stopped at {}\nApplied: {}\nNot attempted: {}",
                    target.label,
                    list(&applied),
                    list(&pending),
                ));
            }
        }
    }
    if applied.is_empty() {
        eprintln!("No changes to apply.");
    } else {
        eprintln!("Applied: {}", applied.join(", "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ApplyTarget, apply_targets, select_targets};
    use crate::cli::Target;
    use crate::execution::TerraformPlanner;
    use crate::logger::Logger;
    use crate::test_directory::TestDirectory;
    use miette::{IntoDiagnostic, Result};
    use std::fs;
    use std::path::Path;

    fn prepare(temp: &TestDirectory) -> Result<()> {
        fs::write(temp.path().join(".cuetroot.cue"), "").into_diagnostic()?;
        for name in ["upstream", "downstream"] {
            let module = temp.path().join(name);
            fs::create_dir(&module).into_diagnostic()?;
            fs::write(module.join("cuet.cue"), "").into_diagnostic()?;
        }
        temp.write_executable(
            &temp.path().join("cue"),
            r#"#!/usr/bin/env bash
set -euo pipefail
if [[ $4 == *'["in"]'* ]]; then
    printf '["dev"]'
else
    printf '{}' > "$7"
fi
"#,
        )?;
        temp.write_executable(
            &temp.path().join("tofu"),
            r#"#!/usr/bin/env bash
set -euo pipefail
module=$(cd ../.. && pwd)
workspace=${module%/*}
case $1 in
    init)
        [[ $(cat main.tf.json) == '{}' ]]
        if [[ -f .terraform.lock.hcl ]]; then
            [[ $* == 'init -input=false -lockfile=readonly' ]]
            cp .terraform.lock.hcl installed
        else
            [[ $* == 'init -input=false' ]]
        fi ;;
    state)
        [[ $2 == pull ]]
        if ! cmp -s .terraform.lock.hcl installed; then
            echo 'Error: Required plugins are not installed' >&2
            exit 1
        fi
        touch inspected
        printf '{"version":4}' ;;
    plan)
        [[ ! -f "$module/reject-plan" ]] || exit 1
        if [[ ${module##*/} == downstream && ! -f "$workspace/upstream/applied" ]]; then
            printf '{"format_version":"1.2"}' > "${4#-out=}"
            exit 0
        fi
        cat > "${4#-out=}" <<'JSON'
{
  "format_version":"1.2",
  "resource_changes":[{
    "address":"terraform_data.example","mode":"managed","change":{"actions":["update"]}
  }]
}
JSON
        exit 2 ;;
    show)
        if [[ $2 == -json ]]; then cat "$3"; else printf '%s' "$2" > "$module/reviewed"; fi ;;
    apply)
        [[ $(cat "$module/reviewed") == "$3" && -s "$3" ]]
        [[ ! -f "$module/reject-apply" ]] || exit 1
        touch "$module/applied" ;;
    *) exit 9 ;;
esac
"#,
        )
    }

    fn run_fixture(root: &Path, approve: impl FnMut(&str) -> Result<bool>) -> Result<()> {
        let planner = TerraformPlanner {
            logger: &Logger::silent(),
            cue_bin: &root.join("cue"),
            tf_bin: &root.join("tofu"),
            backend_override_value: "null",
            timeout: None,
        };
        let targets =
            ["upstream:dev", "downstream:dev"].map(|target| target.parse::<Target>().unwrap());
        let selected: Vec<ApplyTarget> = select_targets(root, root, &targets, &planner)?;
        apply_targets(&selected, &planner, approve)
    }

    #[test]
    fn test_preflight_recovers_when_checkout_changes_locked_provider() -> Result<()> {
        let temp = TestDirectory::new()?;
        prepare(&temp)?;
        let dir = temp.path().join("upstream/.cuet/dev");
        fs::create_dir_all(dir.join(".terraform")).into_diagnostic()?;
        fs::write(dir.join(".terraform/terraform.tfstate"), "").into_diagnostic()?;
        fs::write(dir.join("main.tf.json"), "stale").into_diagnostic()?;
        fs::write(dir.join("installed"), "7.44.0").into_diagnostic()?;
        fs::write(dir.join(".terraform.lock.hcl"), "7.46.2").into_diagnostic()?;

        run_fixture(temp.path(), |_| Ok(true))?;

        assert!(dir.join("inspected").is_file());
        assert_eq!(
            fs::read_to_string(dir.join("installed")).into_diagnostic()?,
            "7.46.2"
        );
        Ok(())
    }

    #[test]
    fn test_modules_apply_reviews_a_new_plan_after_an_upstream_apply() -> Result<()> {
        let temp = TestDirectory::new()?;
        prepare(&temp)?;
        let root = temp.path();
        let mut approvals = Vec::new();

        run_fixture(root, |target| {
            approvals.push(target.to_owned());
            Ok(true)
        })?;

        assert_eq!(approvals, ["/upstream:dev", "/downstream:dev"]);
        assert!(root.join("upstream/applied").is_file());
        assert!(root.join("downstream/applied").is_file());
        Ok(())
    }

    #[test]
    fn test_modules_apply_does_not_apply_when_preflight_fails() -> Result<()> {
        let temp = TestDirectory::new()?;
        prepare(&temp)?;
        let root = temp.path();
        fs::write(root.join("downstream/reject-plan"), "").into_diagnostic()?;

        let result = run_fixture(root, |_| panic!("preflight did not finish"));

        assert!(result.is_err());
        assert!(!root.join("upstream/applied").exists());
        Ok(())
    }

    #[test]
    fn test_modules_apply_does_not_apply_a_declined_plan() -> Result<()> {
        let temp = TestDirectory::new()?;
        prepare(&temp)?;
        let root = temp.path();

        let result = run_fixture(root, |_| Ok(false));

        assert!(result.is_err());
        assert!(!root.join("upstream/applied").exists());
        Ok(())
    }

    #[test]
    fn test_modules_apply_stops_on_the_first_apply_failure() -> Result<()> {
        let temp = TestDirectory::new()?;
        prepare(&temp)?;
        let root = temp.path();
        fs::write(root.join("upstream/reject-apply"), "").into_diagnostic()?;
        let mut approvals = Vec::new();

        let result = run_fixture(root, |target| {
            approvals.push(target.to_owned());
            Ok(true)
        });

        assert!(result.is_err());
        assert_eq!(approvals, ["/upstream:dev"]);
        assert!(!root.join("downstream/applied").exists());
        Ok(())
    }
}
