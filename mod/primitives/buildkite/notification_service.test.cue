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
}
