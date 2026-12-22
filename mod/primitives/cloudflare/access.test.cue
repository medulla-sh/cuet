@if(test)

package cloudflare

#AccessTests: {
	let policy = #AccessPolicy & {in: {accountId: "account", name: "example", loginMethodId: "idp"}}
	let employee = (policy & {in: emailDomain: "example.com"}).out.resource.cloudflare_zero_trust_access_policy.example
	assert: employee.include == [{login_method: id: "idp"}]
	assert: employee.require == [{email_domain: domain: "example.com"}]
	assert: employee.approval_groups == _|_

	let guest = (policy & {in: approval: {approvers: ["a@example.com", "b@example.com"], prompt: "Why?"}}).out.resource.cloudflare_zero_trust_access_policy.example
	assert: guest.approval_required && guest.purpose_justification_required
	assert: guest.session_duration == "24h"
	assert: guest.approval_groups == [{approvals_needed: 1, email_addresses: ["a@example.com", "b@example.com"]}]
	assert: (policy & {in: approval: approvers: []}) == _|_

	let app = #AccessApplication & {
		in: {
			name:                "site"
			accountId:           "account"
			domain:              "example.com"
			identityProviderIds: ["idp"]
			policyIds:           ["employee", "guest"]
		}
	}
	let site = app.out.resource.cloudflare_zero_trust_access_application.site
	assert: site.destinations == [{type: "public", uri: site.domain}]
	assert: site.policies == [{id: "employee", precedence: 1}, {id: "guest", precedence: 2}]
	let repeated = (app & {in: {#forEach: "${local.sites}", displayName: "${each.key}"}}).out.resource.cloudflare_zero_trust_access_application.site
	assert: repeated.#forEach == "${local.sites}"
	assert: repeated.name == "${each.key}"
	let dynamic = (#AccessApplication & {
		in: {
			name:                "workers"
			accountId:           "account"
			#forEach:            "${local.workers}"
			domain:              "${each.key}"
			identityProviderIds: "${each.value.providers}"
			policyIds:           "${each.value.policies}"
		}
	}).out.resource.cloudflare_zero_trust_access_application.workers
	assert: dynamic.allowed_idps == "${each.value.providers}"
	assert: dynamic.policies == "${[for i, id in (each.value.policies) : {id = id, precedence = i + 1}]}"
	let approvals = (policy & {
		in: {
			#forEach: "${local.guests}"
			approval: {approvers: "${each.value.approvers}", prompt: "Why?"}
		}
	}).out.resource.cloudflare_zero_trust_access_policy.example
	assert: approvals.#forEach == "${local.guests}"
	assert: approvals.approval_groups[0].email_addresses == "${each.value.approvers}"
}
