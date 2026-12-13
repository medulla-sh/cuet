package cloudflare

import (
	"list"
	T "github.com/medulla-sh/cuet"
)

#ZoneCustomFirewallRule: {
	ref:         string
	description: string
	expression:  string
	action:      "block" | "challenge" | "js-challenge" | "managed-challenge" | "log"
	enabled:     bool
	enabled:     _ | *true
}

#ZoneCustomFirewall: {
	in: {
		#import?:  string
		#history?: [...T.#TerraformResourceHistoryEntry]
		name:      string & !=""
		zoneId:    string & !=""
		zone:      string & !=""
		// Use a Terraform expression when rules are driven by Terraform inputs.
		rules: [...#ZoneCustomFirewallRule] | (string & =~#"(?s)^\$\{.+\}$"#)
	}

	ref: "cloudflare_ruleset.\(in.name)"
	out: T.#TerraformInput & {
		resource: cloudflare_ruleset: (in.name): {
			if in.#import != _|_ {
				#import: in.#import
			}
			if in.#history != _|_ {
				#history: in.#history
			}
			zone_id:     in.zoneId
			name:        in.name
			description: "Custom firewall rules for \(in.zone)"
			kind:        "zone"
			phase:       "http_request_firewall_custom"
			if (in.rules & string) != _|_ {
				rules: in.rules
			}
			if (in.rules & [...#ZoneCustomFirewallRule]) != _|_ {
				let refs = {for rule in in.rules {(rule.ref): true}}
				if len(refs) != len(in.rules) {
					_|_("custom firewall rule refs must be unique")
				}
				rules: [for rule in in.rules {
					ref:         rule.ref
					description: rule.description
					expression:  rule.expression
					action: [
						if rule.action == "js-challenge" {"js_challenge"},
						if rule.action == "managed-challenge" {"managed_challenge"},
						if rule.action != "js-challenge" && rule.action != "managed-challenge" {rule.action},
					][0]
					enabled: rule.enabled
				}]
			}
		}
	}
}

#Zone: {
	in: {
		#imports: {
			zone?:           string
			customFirewall?: string
			minTlsVersion?:  string
			alwaysUseHttps?: string
		}

		name: string

		zone: string

		accountId: string

		type: "full" | "partial"
		type: _ | *"full"

		minTlsVersion: "1.0" | "1.1" | "1.2" | "1.3"
		minTlsVersion: _ | *"1.2"

		alwaysUseHttps?: "on" | "off"

		customFirewallRules: [...#ZoneCustomFirewallRule]

		let customFirewallRuleRefs = {
			for rule in customFirewallRules {
				(rule.ref): true
			}
		}
		if len(customFirewallRuleRefs) != len(customFirewallRules) {
			_|_("custom firewall rule refs must be unique")
		}
	}

	let firewall = #ZoneCustomFirewall & {
		"in": {
			name:   "\(in.name)-custom-firewall"
			zone:   in.zone
			zoneId: "${\(refs.zone).id}"
			rules:  in.customFirewallRules
			if in.#imports.customFirewall != _|_ {
				#import: in.#imports.customFirewall
			}
		}
	}

	refs: {
		zone:          "cloudflare_zone.\(in.name)"
		minTlsVersion: "cloudflare_zone_setting.\(in.name)-min-tls-version"
		if in.alwaysUseHttps != _|_ {
			alwaysUseHttps: "cloudflare_zone_setting.\(in.name)-always-use-https"
		}
		if len(in.customFirewallRules) > 0 {
			customFirewall: firewall.ref
		}
	}

	out: T.#TerraformInput & {
		resource: cloudflare_zone: (in.name): {
			if in.#imports.zone != _|_ {
				#import: in.#imports.zone
			}

			name: in.zone
			type: in.type

			account: id: in.accountId
		}

		if len(in.customFirewallRules) > 0 {
			firewall.out
		}

		resource: cloudflare_zone_setting: "\(in.name)-min-tls-version": {
			if in.#imports.minTlsVersion != _|_ {
				#import: in.#imports.minTlsVersion
			}
			zone_id:    "${\(refs.zone).id}"
			setting_id: "min_tls_version"
			value:      in.minTlsVersion
		}

		if in.alwaysUseHttps != _|_ {
			resource: cloudflare_zone_setting: "\(in.name)-always-use-https": {
				if in.#imports.alwaysUseHttps != _|_ {
					#import: in.#imports.alwaysUseHttps
				}
				zone_id:    "${\(refs.zone).id}"
				setting_id: "always_use_https"
				value:      in.alwaysUseHttps
			}
		}
	}
}

#DnsRecord: {
	in: {
		#import?: string

		name: string

		zoneId: string

		dnsName: string

		type:  string
		value: string

		ttl: int & >=1
		ttl: _ | *300

		priority?: int

		proxied: bool
		proxied: _ | *false

		if !list.Contains(["A", "AAAA", "CNAME"], type) {
			proxied: false
		}

		if proxied {
			ttl: 1
		}
	}

	ref: "cloudflare_dns_record.\(in.name)"

	out: {
		resource: cloudflare_dns_record: (in.name): {
			if in.#import != _|_ {
				#import: in.#import
			}

			zone_id: in.zoneId
			name:    in.dnsName
			type:    in.type
			content: in.value
			ttl:     in.ttl
			proxied: in.proxied

			if in.priority != _|_ {
				priority: in.priority
			}
		}
	}
}
