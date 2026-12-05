package google

import (
	"strings"

	T "github.com/medulla-sh/cuet"
)

_#JobResourceName:     =~"^[A-Za-z_][A-Za-z0-9_-]*$"
_#TerraformExpression: =~#"^\$\{[^{}\r\n]+\}$"#
_#JobProject:          =~"^[A-Za-z0-9][A-Za-z0-9.:-]*$" | _#TerraformExpression
_#JobServiceAccount:   =~#"^[^@\s]+@[^@\s]+\.gserviceaccount\.com$"# | _#TerraformExpression

// Validate the five fields and their values. Google validates range ordering.
let cronFields = [
	"[0-5]?[0-9]",
	"[01]?[0-9]|2[0-3]",
	"0?[1-9]|[12][0-9]|3[01]",
	"0?[1-9]|1[0-2]|JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC",
	"[0-7]|SUN|MON|TUE|WED|THU|FRI|SAT",
]
let cronPatterns = [
	for values in cronFields {
		let value = "(?:\(values))"
		let item = #"(?:\*(?:/[1-9][0-9]*)?|\#(value)(?:-\#(value)(?:/[1-9][0-9]*)?)?)"#
		"\(item)(?:,\(item))*"
	},
]
_#CronSchedule: =~#"^\#(strings.Join(cronPatterns, #"[ \t]+"#))$"#

#CloudScheduleJob: {
	in: {
		#import?:    string
		#dependsOn?: [...string]

		name:         =~"^[A-Za-z0-9_-]{1,500}$"
		name:         _ | *resourceName
		resourceName: _#JobResourceName
		resourceName: _ | *name
		project:      _#JobProject
		location:     #Region
		schedule:     _#CronSchedule
		timeZone:     =~"^[A-Za-z][A-Za-z0-9_+-]*(/[A-Za-z0-9_+-]+)*$"
		timeZone:     _ | *"Etc/UTC"
		http: {
			uri:                  =~#"^https?://[^/\s?#]+[^\s]*$"# | _#TerraformExpression
			method:               "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS"
			method:               _ | *"POST"
			oauthServiceAccount?: _#JobServiceAccount
		}
	}

	ref: "google_cloud_scheduler_job.\(in.resourceName)"
	out: T.#TerraformInput & {
		resource: google_cloud_scheduler_job: (in.resourceName): {
			if in.#import != _|_ {
				#import: in.#import
			}
			if in.#dependsOn != _|_ {
				#dependsOn: in.#dependsOn
			}

			name:      in.name
			project:   in.project
			region:    in.location
			schedule:  in.schedule
			time_zone: in.timeZone
			http_target: {
				uri:         in.http.uri
				http_method: in.http.method
				if in.http.oauthServiceAccount != _|_ {
					oauth_token: service_account_email: in.http.oauthServiceAccount
				}
			}
		}
	}
}
