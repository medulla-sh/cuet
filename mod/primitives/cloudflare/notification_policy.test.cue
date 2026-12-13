@if(test)

package cloudflare

#NotificationPolicyTests: {
	let policy = #NotificationPolicy & {
		in: {
			accountId: "account-id"
			name:      "alerts"
			emails:    ["first@example.com", "second@example.com"]
		}
	}

	"unfiltered": {
		let input = policy & {in: alertType: "dos_attack_l7"}
		let resource = input.out.resource.cloudflare_notification_policy.alerts
		assert: resource.filters == _|_
		assert: resource.mechanisms.email == [{id: "first@example.com"}, {id: "second@example.com"}]
	}

	"health-check": {
		let input = policy & {
			in: {
				alertType: "health_check_status_notification"
				statuses:  ["Unhealthy"]
			}
		}
		assert: input.out.resource.cloudflare_notification_policy.alerts.filters.status == ["Unhealthy"]
	}
}
