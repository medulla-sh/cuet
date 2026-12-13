@if(test)

package cloudflare

#ZoneTests: {
	"defaults-and-action-normalization": {
		input: #Zone & {
			in: {
				#imports: {
					zone:           "zone-id"
					customFirewall: "ruleset-id"
				}
				name:      "oakmont-health"
				zone:      "oakmont.health"
				accountId: "account-id"
				customFirewallRules: [{
					ref:         "restrict-console"
					description: "Restrict console ingress"
					expression:  #"http.host eq "app.dev.oakmont.health" and ip.src ne 192.0.2.1"#
					action:      "managed-challenge"
				}]
			}
		}

		let ruleset = input.out.resource.cloudflare_ruleset["oakmont-health-custom-firewall"]

		assert: input.out.resource.cloudflare_zone["oakmont-health"].#import == "zone-id"
		assert: input.refs.zone == "cloudflare_zone.oakmont-health"
		assert: ruleset.#import == "ruleset-id"
		assert: ruleset.zone_id == "${cloudflare_zone.oakmont-health.id}"
		assert: ruleset.description == "Custom firewall rules for oakmont.health"
		assert: ruleset.kind == "zone"
		assert: ruleset.phase == "http_request_firewall_custom"
		assert: ruleset.rules[0].action == "managed_challenge"
		assert: ruleset.rules[0].enabled == true
		assert: input.refs.customFirewall == "cloudflare_ruleset.oakmont-health-custom-firewall"
	}

	"zone-without-ruleset": {
		input: #Zone & {
			in: {
				name:      "oakmont-health"
				zone:      "oakmont.health"
				accountId: "account-id"
			}
		}

		assert: input.out.resource.cloudflare_ruleset == _|_
		assert: input.refs.customFirewall == _|_
		assert: input.refs.alwaysUseHttps == _|_
		assert: input.out.resource.cloudflare_zone_setting["oakmont-health-always-use-https"] == _|_
		assert: input.out.resource.cloudflare_zone_setting["oakmont-health-min-tls-version"].value == "1.2"
	}

	"https-redirect-and-import": {
		input: #Zone & {
			in: {
				name:           "example-com"
				zone:           "example.com"
				accountId:      "account-id"
				alwaysUseHttps: "on"
				#imports: alwaysUseHttps: "zone-id/always_use_https"
			}
		}

		let setting = input.out.resource.cloudflare_zone_setting["example-com-always-use-https"]
		assert: setting.zone_id == "${cloudflare_zone.example-com.id}"
		assert: setting.setting_id == "always_use_https"
		assert: setting.value == "on"
		assert: setting.#import == "zone-id/always_use_https"
		assert: input.refs.alwaysUseHttps == "cloudflare_zone_setting.example-com-always-use-https"
	}

	"tls-version-override-and-import": {
		input: #Zone & {
			in: {
				name:          "example-com"
				zone:          "example.com"
				accountId:     "account-id"
				minTlsVersion: "1.3"
				#imports: minTlsVersion: "zone-id/min_tls_version"
			}
		}

		let setting = input.out.resource.cloudflare_zone_setting["example-com-min-tls-version"]
		assert: setting.zone_id == "${cloudflare_zone.example-com.id}"
		assert: setting.setting_id == "min_tls_version"
		assert: setting.value == "1.3"
		assert: setting.#import == "zone-id/min_tls_version"
		assert: input.refs.minTlsVersion == "cloudflare_zone_setting.example-com-min-tls-version"
	}

	"duplicate-rule-ref-rejected": {
		input: {
			name:      "oakmont-health"
			zone:      "oakmont.health"
			accountId: "account-id"
			customFirewallRules: [{
				ref:         "restrict-console"
				description: "First rule"
				expression:  "true"
				action:      "block"
			}, {
				ref:         "restrict-console"
				description: "Second rule"
				expression:  "true"
				action:      "log"
			}]
		}

		assert: (#Zone & {in: input}) == _|_
	}
}

zoneResult: [for _, test in #ZoneTests {test.assert & true}]

standaloneFirewallResult: {
	let firewall = #ZoneCustomFirewall & {
		in: {
			name:     "example-com-custom-firewall"
			zone:     "example.com"
			zoneId:   "${data.terraform_remote_state.dns.outputs.zone_id}"
			rules:    "${values(local.rules)}"
			#history: [{module: "infra/cloudflare/dns"}]
		}
	}
	let ruleset = firewall.out.resource.cloudflare_ruleset["example-com-custom-firewall"]

	noZoneResource:     (firewall.out.resource.cloudflare_zone == _|_) & true
	rulesPassthrough:   ruleset.rules & "${values(local.rules)}"
	historyPassthrough: ruleset.#history & [{module: "infra/cloudflare/dns"}]
}
