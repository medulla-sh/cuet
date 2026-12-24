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

#MonitoringPromQLAlert: {
	in: {
		name:                    string & !=""
		projectId:               string & !=""
		displayName:             string & !=""
		query:                   =~"\\S"
		durationSeconds:         int & >=0
		disableMetricValidation: bool
		disableMetricValidation: _ | *false
		channels:                [string & !="", ...string & !=""]
	}
	ref: "google_monitoring_alert_policy.\(in.name)"
	out: T.#TerraformInput & {
		resource: google_monitoring_alert_policy: (in.name): {
			project:               in.projectId
			display_name:          in.displayName
			combiner:              "OR"
			notification_channels: in.channels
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
