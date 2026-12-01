package google

import T "github.com/medulla-sh/cuet"

#ServiceAccountAccessToken: {
	in: {
		name:                 string & !=""
		targetServiceAccount: string & !=""
		scopes:               [string & !="", ...(string & !="")]
		lifetime?:            string & !=""
		delegates:            [...(string & !="")]
	}

	ref: "ephemeral.google_service_account_access_token.\(in.name)"
	out: T.#TerraformInput & {
		ephemeral: google_service_account_access_token: (in.name): {
			target_service_account: in.targetServiceAccount
			scopes:                 in.scopes
			if in.lifetime != _|_ {
				lifetime: in.lifetime
			}
			if len(in.delegates) > 0 {
				delegates: in.delegates
			}
		}
	}
}

#ServiceAccount: {
	in: {
		#import?:    string
		#dependsOn?: [...string]

		accountId: string

		name: string
		name: _ | *accountId

		displayName: string
		displayName: _ | *accountId

		description?: string
		project: {
			name: string
			id?:  string
		}
		iam: [string]: {
			#import?: string
			role:     string
			member:   string
		}

		roles: [...string]
	}

	ref: "google_service_account.\(in.name)"
	let serviceAccountName = in.name
	let serviceAccountRef = ref
	let serviceAccountProject = in.project
	out: T.#TerraformInput & {
		data: google_project: (in.project.name): {
			if in.project.id != _|_ {
				project_id: in.project.id
			}
		}

		resource: google_service_account: (in.name): {
			if in.#dependsOn != _|_ {
				#dependsOn: in.#dependsOn
			}
			if in.#import != _|_ {
				#import: in.#import
			}

			account_id: in.accountId

			display_name: in.displayName

			if in.description != _|_ {
				description: in.description
			}

			project: "${data.google_project.\(in.project.name).project_id}"
		}

		for name, iam in in.iam {
			resource: google_service_account_iam_member: ("\(serviceAccountName)-\(name)"): {
				if iam.#import != _|_ {
					#import: iam.#import
				}

				service_account_id: "${\(serviceAccountRef).name}"
				role:               iam.role
				member:             iam.member
			}
		}

		for role in in.roles {
			let iamMember = #IamMember & {
				"in": {
					"role": role
					member: "serviceAccount:${\(serviceAccountRef).email}"

					if serviceAccountProject.id != _|_ {
						"project": serviceAccountProject
					}
				}
			}
			iamMember.out
		}
	}
}
