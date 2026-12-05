package google

import T "github.com/medulla-sh/cuet"

#CloudRunJob: {
	in: {
		#import?:    string
		#dependsOn?: [...string]

		name:           =~"^[a-z]([a-z0-9-]{0,47}[a-z0-9])?$"
		name:           _ | *resourceName
		resourceName:   _#JobResourceName
		resourceName:   _ | *name
		project:        _#JobProject
		location:       #Region
		image:          =~#"^[^\s]+$"# | _#TerraformExpression
		serviceAccount: _#JobServiceAccount
		command:        [...(string & !="")]
		args:           [...string]
		maxRetries?:    int & >=0 & <=10
		secretEnv: [...{
			name:    =~"^[A-Za-z_][A-Za-z0-9_]*$"
			secret:  =~"^([A-Za-z0-9_-]{1,255}|projects/[^/]+/secrets/[A-Za-z0-9_-]{1,255})$" | _#TerraformExpression
			version: =~"^([1-9][0-9]*|[A-Za-z][A-Za-z0-9_-]{0,62})$" | _#TerraformExpression
			version: _ | *"latest"
		}]
		invokers: [=~"^[A-Za-z0-9_-]+$"]: string & !=""
	}

	refs: {
		job: "google_cloud_run_v2_job.\(in.resourceName)"
		invokers: {
			for name, _ in in.invokers {
				(name): "google_cloud_run_v2_job_iam_member.\(in.resourceName)-\(name)"
			}
		}
	}
	runURI: "https://run.googleapis.com/v2/projects/\(in.project)/locations/\(in.location)/jobs/${\(refs.job).name}:run"

	out: T.#TerraformInput & {
		resource: google_cloud_run_v2_job: (in.resourceName): {
			if in.#import != _|_ {
				#import: in.#import
			}
			if in.#dependsOn != _|_ {
				#dependsOn: in.#dependsOn
			}

			name:     in.name
			project:  in.project
			location: in.location
			template: template: {
				service_account: in.serviceAccount
				if in.maxRetries != _|_ {
					max_retries: in.maxRetries
				}
				containers: [{
					image: in.image
					if len(in.command) > 0 {
						command: in.command
					}
					if len(in.args) > 0 {
						args: in.args
					}
					env: [
						for entry in in.secretEnv {
							name: entry.name
							value_source: secret_key_ref: {
								secret:  entry.secret
								version: entry.version
							}
						},
					]
				}]
			}
		}

		for name, member in in.invokers {
			resource: google_cloud_run_v2_job_iam_member: ("\(in.resourceName)-\(name)"): {
				project:  in.project
				location: in.location
				name:     "${\(refs.job).name}"
				role:     "roles/run.invoker"
				"member": member
			}
		}
	}
}
