package cloudflare

import (
	"strings"
	T "github.com/medulla-sh/cuet"
)

// Terraform can determine collection membership at plan time.
#AccessIDs: [string & !="", ...string & !=""] | =~#"(?s)^\$\{.+\}$"#

#ZeroTrustOrganizationData: {
	in: {
		name:      string & !=""
		accountId: string & !=""
	}
	ref: "data.cloudflare_zero_trust_organization.\(in.name)"
	out: data: cloudflare_zero_trust_organization: (in.name): account_id: in.accountId
}

#ZeroTrustIdentityProvidersData: {
	in: {
		name:      string & !=""
		accountId: string & !=""
	}
	ref: "data.cloudflare_zero_trust_access_identity_providers.\(in.name)"
	out: data: cloudflare_zero_trust_access_identity_providers: (in.name): {
		account_id: in.accountId
	}
}

// Restrict automatic grants to a specific email domain and login method.
// A login method alone is sufficient only with explicit human approval.
#AccessPolicy: {
	in: {
		#forEach?:     T.#ForEach
		displayName:   string & !=""
		displayName:   _ | *name
		#import?:      string
		name:          string & !=""
		accountId:     string & !=""
		loginMethodId: string & !=""
		({
			emailDomain: string & !=""
			approval?:   _|_
		} | {
			emailDomain?: _|_
			approval: {
				approvers: #AccessIDs
				prompt:    string & !=""
			}
		})
	}
	ref: "cloudflare_zero_trust_access_policy.\(in.name)"
	out: resource: cloudflare_zero_trust_access_policy: (in.name): {
		if in.#forEach != _|_ {
			#forEach: in.#forEach
		}
		if in.#import != _|_ {
			#import: in.#import
		}
		account_id: in.accountId
		name:       in.displayName
		decision:   "allow"
		include:    [{login_method: id: in.loginMethodId}]
		if in.emailDomain != _|_ {
			require: [{email_domain: domain: in.emailDomain}]
		}
		if in.approval != _|_ {
			session_duration:  "24h"
			approval_required: true
			approval_groups: [{
				approvals_needed: 1
				email_addresses:  in.approval.approvers
			}]
			purpose_justification_required: true
			purpose_justification_prompt:   in.approval.prompt
		}
	}
}

#AccessApplication: {
	in: {
		#forEach?:           T.#ForEach
		displayName:         string & !=""
		displayName:         _ | *name
		#import?:            string
		name:                string & !=""
		accountId:           string & !=""
		domain:              string & !=""
		identityProviderIds: #AccessIDs
		policyIds:           #AccessIDs
	}
	ref: "cloudflare_zero_trust_access_application.\(in.name)"
	out: resource: cloudflare_zero_trust_access_application: (in.name): {
		if in.#forEach != _|_ {
			#forEach: in.#forEach
		}
		if in.#import != _|_ {
			#import: in.#import
		}
		account_id:   in.accountId
		name:         in.displayName
		type:         "self_hosted"
		domain:       in.domain
		destinations: [{type: "public", uri: in.domain}]
		allowed_idps: in.identityProviderIds
		if (in.policyIds & string) != _|_ {
			let ids = strings.TrimSuffix(strings.TrimPrefix(in.policyIds, "${"), "}")
			policies: "${[for i, id in (\(ids)) : {id = id, precedence = i + 1}]}"
		}
		if (in.policyIds & string) == _|_ {
			policies: [for i, id in in.policyIds {
				"id":       id
				precedence: i + 1
			}]
		}
	}
}
