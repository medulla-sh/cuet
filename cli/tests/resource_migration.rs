use serde_json::json;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

#[test]
#[ignore = "requires OpenTofu and tfmigrate on PATH"]
fn plan_cross_state_move_when_source_no_longer_needs_data_provider() {
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path().canonicalize().unwrap();
    fs::write(root.join(".cuetroot.cue"), "").unwrap();
    let source_state = root.join("source.tfstate");
    let destination_state = root.join("destination.tfstate");
    for (module, state) in [
        ("source", &source_state),
        ("destination", &destination_state),
    ] {
        let directory = root.join(module);
        fs::create_dir(&directory).unwrap();
        fs::write(directory.join("cuet.cue"), "").unwrap();
        let mut configuration = json!({"terraform": {"backend": {"local": {"path": state}}}});
        if module == "destination" {
            configuration["resource"] = json!({"terraform_data": {"moved": {}}});
        }
        fs::write(directory.join("export.json"), configuration.to_string()).unwrap();
    }
    let snapshot = json!({
        "version": 4,
        "terraform_version": "1.11.0",
        "serial": 1,
        "lineage": "source",
        "outputs": {},
        "resources": [
            {
                "mode": "managed", "type": "terraform_data", "name": "moved",
                "provider": "provider[\"terraform.io/builtin/terraform\"]",
                "instances": [{"schema_version": 0, "attributes": {"id": "unchanged", "input": null, "output": null, "triggers_replace": null}, "sensitive_attributes": []}]
            },
            {
                "mode": "data", "type": "kubernetes_service_v1", "name": "old",
                "provider": "provider[\"registry.opentofu.org/hashicorp/kubernetes\"].dev",
                "instances": [{"schema_version": 0, "attributes": {}, "sensitive_attributes": []}]
            }
        ]
    })
    .to_string();
    fs::write(&source_state, &snapshot).unwrap();
    let cue = root.join("cue");
    fs::write(
        &cue,
        r#"#!/bin/sh
set -eu
while [ "$#" -gt 0 ]; do
    case "$1" in
        -e) expression=$2; shift ;;
        -o) output=$2; shift ;;
    esac
    shift
done
case "$expression" in
    *'#migration'*) printf '%s' '{"moduleHistory":[],"resourceTransitions":[{"resourceType":"terraform_data","from":{"module":"source","env":"dev","name":"moved"},"to":{"module":"destination","env":"dev","name":"moved"}}]}' ;;
    *'["in"]'*) printf '%s' '["dev"]' ;;
    *) cp export.json "$output" ;;
esac
"#,
    )
    .unwrap();
    fs::set_permissions(&cue, fs::Permissions::from_mode(0o755)).unwrap();

    let plan = Command::new(env!("CARGO_BIN_EXE_cuet"))
        .current_dir(&root)
        .args(["--target", "/destination:dev", "--cue-path"])
        .arg(cue)
        .args(["migrate", "plan"])
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&plan.stderr);
    assert!(plan.status.success(), "{stderr}");
    assert_eq!(fs::read_to_string(source_state).unwrap(), snapshot);
    assert!(!destination_state.exists());
}
