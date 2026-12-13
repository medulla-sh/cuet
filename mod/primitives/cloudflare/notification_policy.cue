package cloudflare

#NotificationPolicy: {
	in: {
		#import?:  string
		name:      string & !=""
		accountId: string & !=""
		alertType: string & !=""
		emails:    [string & !="", ...string & !=""]
		if alertType == "health_check_status_notification" {
			statuses: ["Healthy" | "Unhealthy", ...("Healthy" | "Unhealthy")]
		}
	}

	ref: "cloudflare_notification_policy.\(in.name)"
	out: resource: cloudflare_notification_policy: (in.name): {
		if in.#import != _|_ {
			#import: in.#import
		}
		account_id: in.accountId
		name:       in.name
		alert_type: in.alertType
		enabled:    true
		mechanisms: email: [for address in in.emails {id: address}]
		if in.alertType == "health_check_status_notification" {
			filters: status: in.statuses
		}
	}
}
