@if(test)

package buildkite

notificationServiceResult: {
	let service = #NotificationService & {
		in: {
			name: "reviews"
			webhook: {
				url:    "https://example.org/events"
				token:  "${random_password.webhook.result}"
				events: ["build.finished"]
			}
		}
	}
	let filtered = service & {in: branchConfiguration: "review/*"}
	let unrestricted = service.out.resource.buildkite_notification_service.reviews
	assert: (unrestricted.branch_configuration == _|_) & true
	assert: (filtered.out.resource.buildkite_notification_service.reviews == {
		branch_configuration: "review/*"
		provider_type:        "webhook"
		webhook:              service.in.webhook & {token_mode: "signature", tls_verify: true, version: 3}
	}) & true

	let traces = #NotificationService & {
		in: {
			#import: "existing-service"
			name:    "traces"
			enabled: false
			openTelemetryTracing: {
				endpoint:    "https://example.org"
				serviceName: "ci"
				headers: Authorization: "Bearer ${random_password.traces.result}"
			}
		}
	}
	let imported = traces.out.resource.buildkite_notification_service.traces
	assert: (imported.#import == traces.in.#import) & true
	assert: (imported == {
		enabled:       false
		provider_type: "open_telemetry_tracing"
		open_telemetry_tracing: {
			endpoint:     traces.in.openTelemetryTracing.endpoint
			service_name: traces.in.openTelemetryTracing.serviceName
			headers:      traces.in.openTelemetryTracing.headers
		}
	}) & true
	assert: ((traces.in & {webhook: service.in.webhook}) == _|_) & true
}
