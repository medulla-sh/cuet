@if(test)

package cloudflare

#ZeroTrustTests: {
	assert: true
	let org = #ZeroTrustOrganization & {
		in: {
			name:        "org"
			accountId:   "account"
			displayName: "Example Inc."
			teamName:    "example-team"
		}
	}
	let managed = (org & {
		in: {
			#import:                     "account"
			inactiveSeatExpirationHours: 730
		}
	}).out.resource.cloudflare_zero_trust_organization.org
	assert: managed.#import == managed.account_id
	assert: managed.name == org.in.displayName
	assert: managed.auth_domain == "example-team.cloudflareaccess.com"
	assert: managed.user_seat_expiration_inactive_time == "730h"
	assert: org.out.resource.cloudflare_zero_trust_organization.org.user_seat_expiration_inactive_time == _|_
	assert: (org & {in: inactiveSeatExpirationHours: 729}) == _|_

	let google = #GoogleWorkspaceIdentityProvider & {
		in: {
			name:        "employees"
			accountId:   "account"
			#import:     "accounts/account/idp"
			domain:      "example.com"
			clientId:    "client"
			pkceEnabled: true
		}
	}
	let login = (google & {in: clientSecret: "${var.oauth_secret}"}).out.resource.cloudflare_zero_trust_access_identity_provider.employees
	assert: login.#import == google.in.#import
	assert: login.type == "google-apps"
	assert: login.config == {apps_domain: google.in.domain, client_id: google.in.clientId, client_secret: "${var.oauth_secret}", pkce_enabled: true}
	assert: (google & {in: clientSecret: "literal"}) == _|_

	let otp = #OneTimePinIdentityProvider & {in: {name: "guests", accountId: "account", displayName: "Guest login"}}
	let guests = otp.out.resource.cloudflare_zero_trust_access_identity_provider.guests
	assert: guests.type == "onetimepin"
	assert: guests.name == otp.in.displayName
	assert: guests.config == {}
	assert: guests.#import == _|_
	assert: (otp & {in: clientSecret: "${var.oauth_secret}"}) == _|_
}
