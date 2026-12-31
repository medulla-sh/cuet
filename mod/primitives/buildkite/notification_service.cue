package buildkite

import T "github.com/medulla-sh/cuet"

#NotificationService: {
	in: {
		name:                 #TerraformName
		description?:         string
		branchConfiguration?: string
		webhook: {
			url:    string & !=""
			token:  string & !=""
			events: [string, ...string]
		}
	}
	ref: "buildkite_notification_service.\(in.name)"
	out: T.#TerraformInput & {
		resource: buildkite_notification_service: (in.name): {
			provider_type: "webhook"
			if in.description != _|_ {description: in.description}
			if in.branchConfiguration != _|_ {branch_configuration: in.branchConfiguration}
			webhook: {
				url:        in.webhook.url
				token:      in.webhook.token
				token_mode: "signature"
				tls_verify: true
				version:    3
				events:     in.webhook.events
			}
		}
	}
}
