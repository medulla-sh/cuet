@if(test)

package google

let mail = #MonitoringEmailChannel & {
	in: {name: "ops", projectId: "example", email: "ops@example.org"}
}
let policy = #MonitoringPromQLAlert & {
	in: {
		name:            "missing"
		projectId:       "example"
		displayName:     "Missing metric"
		query:           "absent(up)"
		durationSeconds: 300
		channels:        [mail.channel, "projects/example/notificationChannels/123"]
	}
}
let alert = policy.out.resource.google_monitoring_alert_policy.missing
monitoringResult: [
	(alert.notification_channels == ["${google_monitoring_notification_channel.ops.name}", "projects/example/notificationChannels/123"]) & true,
	(alert.conditions[0].condition_prometheus_query_language.duration == "300s") & true,
]
