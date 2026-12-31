package buildkite

import T "github.com/medulla-sh/cuet"

#NotificationService: {
	in: {
		#import?:             string
		name:                 #TerraformName
		description?:         string
		enabled?:             bool
		branchConfiguration?: string
		({
			openTelemetryTracing?: _|_
			webhook: {
				url:    string & !=""
				token:  string & !=""
				events: [string, ...string]
			}
		} | {
			webhook?: _|_
			openTelemetryTracing: {
				endpoint:     string & !=""
				serviceName?: string & !=""
				headers?: [string]: string
			}
		})
	}
	ref: "buildkite_notification_service.\(in.name)"
	out: T.#TerraformInput & {
		resource: buildkite_notification_service: (in.name): {
			if in.#import != _|_ {#import: in.#import}
			if in.description != _|_ {description: in.description}
			if in.enabled != _|_ {enabled: in.enabled}
			if in.branchConfiguration != _|_ {branch_configuration: in.branchConfiguration}
			if in.webhook != _|_ {
				provider_type: "webhook"
				webhook: {
					url:        in.webhook.url
					token:      in.webhook.token
					token_mode: "signature"
					tls_verify: true
					version:    3
					events:     in.webhook.events
				}
			}
			if in.openTelemetryTracing != _|_ {
				let tracing = in.openTelemetryTracing
				provider_type: "open_telemetry_tracing"
				open_telemetry_tracing: {
					endpoint: tracing.endpoint
					if tracing.serviceName != _|_ {service_name: tracing.serviceName}
					if tracing.headers != _|_ {headers: tracing.headers}
				}
			}
		}
	}
}
