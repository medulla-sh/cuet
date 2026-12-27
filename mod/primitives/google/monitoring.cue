package google

import T "github.com/medulla-sh/cuet"

#MonitoringEmailChannel: {
	in: {
		name:      string & !=""
		projectId: string & !=""
		email:     =~"^[^@ ]+@[^@ ]+$"
	}
	ref:     "google_monitoring_notification_channel.\(in.name)"
	channel: "${\(ref).name}"
	out: T.#TerraformInput & {
		resource: google_monitoring_notification_channel: (in.name): {
			project:      in.projectId
			display_name: in.name
			type:         "email"
			labels: email_address: in.email
		}
	}
}

#MonitoringSlackChannel: {
	in: {
		name:        string & !=""
		projectId:   string & !=""
		channelName: =~"^#[a-z0-9_-]{1,80}$"
		// Require an expression so callers don't embed a Slack credential.
		authToken:    =~"^\\$\\{.+\\}$"
		tokenVersion: string & !=""
	}
	ref:     "google_monitoring_notification_channel.\(in.name)"
	channel: "${\(ref).name}"
	out: T.#TerraformInput & {
		resource: google_monitoring_notification_channel: (in.name): {
			project:      in.projectId
			display_name: in.name
			type:         "slack"
			labels: channel_name: in.channelName
			// Cloud Monitoring adds the output-only workspace name on read.
			lifecycle: ignore_changes: [#"labels["team"]"#]
			sensitive_labels: [{
				auth_token_wo:         in.authToken
				auth_token_wo_version: in.tokenVersion
			}]
		}
	}
}

// Look up a channel authorized outside Terraform, such as Google-managed Slack OAuth.
#MonitoringNotificationChannel: {
	in: {
		name:      string & !=""
		projectId: string & !=""
		type:      string & !=""
		labels: [string]: string
	}
	ref:     "data.google_monitoring_notification_channel.\(in.name)"
	channel: "${\(ref).name}"
	out: T.#TerraformInput & {
		data: google_monitoring_notification_channel: (in.name): {
			project: in.projectId
			type:    in.type
			labels:  in.labels
		}
	}
}

#MonitoringPromQLAlert: {
	in: {
		name:                    string & !=""
		projectId:               string & !=""
		displayName:             string & !=""
		severity?:               "CRITICAL" | "ERROR" | "WARNING"
		documentation?:          =~"\\S"
		query:                   =~"\\S"
		durationSeconds:         int & >=0
		disableMetricValidation: bool
		disableMetricValidation: _ | *false
		channels:                [string & !="", ...string & !=""]
		renotifySeconds?:        int & >=1800 & <=86400
		notifyOnClose?:          bool
	}
	ref: "google_monitoring_alert_policy.\(in.name)"
	out: T.#TerraformInput & {
		resource: google_monitoring_alert_policy: (in.name): {
			project:               in.projectId
			display_name:          in.displayName
			combiner:              "OR"
			notification_channels: in.channels
			if in.severity != _|_ {severity: in.severity}
			if in.documentation != _|_ {
				documentation: [{
					content:   in.documentation
					mime_type: "text/markdown"
				}]
			}
			if in.renotifySeconds != _|_ || in.notifyOnClose != _|_ {
				alert_strategy: [{
					if in.notifyOnClose != _|_ {
						notification_prompts: ["OPENED", if in.notifyOnClose {"CLOSED"}]
					}
					if in.renotifySeconds != _|_ {
						notification_channel_strategy: [{
							notification_channel_names: in.channels
							renotify_interval:          "\(in.renotifySeconds)s"
						}]
					}
				}]
			}
			conditions: [{
				display_name: in.displayName
				condition_prometheus_query_language: {
					disable_metric_validation: in.disableMetricValidation
					query:                     in.query
					duration:                  "\(in.durationSeconds)s"
					evaluation_interval:       "60s"
				}
			}]
		}
	}
}
