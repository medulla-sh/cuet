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
let annotated = policy & {in: {severity: "ERROR", documentation: "Check the exporter."}}
let rendered = annotated.out.resource.google_monitoring_alert_policy.missing
let slack = #MonitoringSlackChannel & {
	in: {name: "ops", projectId: "example", channelName: "#ops", authToken: "${var.token}", tokenVersion: "2"}
}
let existing = #MonitoringNotificationChannel & {
	in: {name: "chat", projectId: "example", type: "slack", labels: channel_name: "#ops"}
}
let repeat = (policy & {in: {notifyOnClose: true, renotifySeconds: 1800}}).out.resource.google_monitoring_alert_policy.missing.alert_strategy[0]
monitoringResult: [
	(slack.out.resource.google_monitoring_notification_channel.ops.lifecycle.ignore_changes == [#"labels["team"]"#]) & true,
	(alert.severity == _|_) & true,
	(alert.documentation == _|_) & true,
	(rendered.severity == annotated.in.severity) & true,
	(rendered.documentation == [{content: annotated.in.documentation, mime_type: "text/markdown"}]) & true,
	(slack.out.resource.google_monitoring_notification_channel.ops.sensitive_labels[0].auth_token_wo == slack.in.authToken) & true,
	(existing.channel == "${data.google_monitoring_notification_channel.chat.name}") & true,
	(existing.out.data.google_monitoring_notification_channel.chat.labels.channel_name == slack.in.channelName) & true,
	(alert.alert_strategy == _|_) & true,
	(repeat.notification_channel_strategy[0].notification_channel_names == alert.notification_channels) & true,
	(repeat.notification_channel_strategy[0].renotify_interval == "1800s") & true,
	(repeat.notification_prompts == ["OPENED", "CLOSED"]) & true,
	(alert.notification_channels == ["${google_monitoring_notification_channel.ops.name}", "projects/example/notificationChannels/123"]) & true,
	(alert.conditions[0].condition_prometheus_query_language.duration == "300s") & true,
]
