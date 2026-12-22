package cloudflare

#ZeroTrustOrganization: {
	in: {
		name:                         string & !=""
		accountId:                    string & !=""
		#import?:                     accountId
		displayName:                  string & !=""
		teamName:                     =~#"^[a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?$"#
		inactiveSeatExpirationHours?: int & >=730
	}
	ref: "cloudflare_zero_trust_organization.\(in.name)"
	out: resource: cloudflare_zero_trust_organization: (in.name): {
		if in.#import != _|_ {
			#import: in.#import
		}
		account_id:  in.accountId
		name:        in.displayName
		auth_domain: "\(in.teamName).cloudflareaccess.com"
		if in.inactiveSeatExpirationHours != _|_ {
			user_seat_expiration_inactive_time: "\(in.inactiveSeatExpirationHours)h"
		}
	}
}

_#IdentityProvider: {
	in: {
		name:        string & !=""
		accountId:   string & !=""
		#import?:    string & !=""
		displayName: string & !=""
	}
	ref: "cloudflare_zero_trust_access_identity_provider.\(in.name)"
	out: resource: cloudflare_zero_trust_access_identity_provider: (in.name): {
		if in.#import != _|_ {
			#import: in.#import
		}
		account_id: in.accountId
		name:       in.displayName
		...
	}
}

#GoogleWorkspaceIdentityProvider: {
	_#IdentityProvider
	in: {
		displayName: _ | *"Google Workspace"
		domain:      string & !=""
		clientId:    string & !=""
		// Resolve the secret in Terraform so it stays out of generated JSON.
		clientSecret: =~#"^\$\{.+\}$"#
		pkceEnabled?: bool
	}
	out: resource: cloudflare_zero_trust_access_identity_provider: (in.name): {
		type: "google-apps"
		config: {
			apps_domain:   in.domain
			client_id:     in.clientId
			client_secret: in.clientSecret
			if in.pkceEnabled != _|_ {
				pkce_enabled: in.pkceEnabled
			}
		}
	}
}

#OneTimePinIdentityProvider: {
	_#IdentityProvider
	in: displayName: _ | *"One-time PIN"
	out: resource: cloudflare_zero_trust_access_identity_provider: (in.name): {
		type:   "onetimepin"
		config: {}
	}
}
