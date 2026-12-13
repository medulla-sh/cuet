@if(test)

package google

#NetworkTests: {
	"private-service-access": {
		input: #Network & {
			in: {
				#import: {
					network: "projects/example/global/networks/dev"
					privateServiceAccess: "google-services": {
						address: "projects/example/global/addresses/google-services"
					}
				}
				name: "dev"
				privateServiceAccess: "google-services": {
					cidr: "10.250.0.0/16"
				}
			}
		}

		assert: input.out.resource.google_compute_network.dev.#import == "projects/example/global/networks/dev"
		assert: input.out.resource.google_compute_global_address["google-services"] == {
			#import:       "projects/example/global/addresses/google-services"
			name:          "google-services"
			purpose:       "VPC_PEERING"
			address_type:  "INTERNAL"
			address:       "10.250.0.0"
			prefix_length: 16
			network:       "${google_compute_network.dev.id}"
		}
		assert: input.out.resource.google_service_networking_connection["google-services"] == {
			network:                 "${google_compute_network.dev.id}"
			service:                 "servicenetworking.googleapis.com"
			reserved_peering_ranges: ["${google_compute_global_address.google-services.name}"]
		}
		assert: input.refs.privateServiceAccess["google-services"] == {
			address:    "google_compute_global_address.google-services"
			connection: "google_service_networking_connection.google-services"
		}
	}

	"extend-private-service-access": {
		let original = #Network & {
			in: {
				name: "prod"
				privateServiceAccess: services: cidr: "10.252.0.0/24"
			}
		}
		let extended = #Network & {
			in: {
				name: "prod"
				#import: privateServiceAccess: services: addresses: extra: "projects/example/global/addresses/extra"
				privateServiceAccess: services: ranges: {
					services: "10.252.0.0/24"
					extra:    "10.252.1.0/24"
				}
			}
		}
		let resources = extended.out.resource
		assert: original.out.resource.google_compute_global_address.services == resources.google_compute_global_address.services
		assert: original.refs.privateServiceAccess.services.connection == extended.refs.privateServiceAccess.services.connection
		assert: original.refs.privateServiceAccess.services.address == extended.refs.privateServiceAccess.services.addresses.services
		assert: resources.google_compute_global_address.extra.#import == "projects/example/global/addresses/extra"
		assert: resources.google_compute_global_address.extra.address == "10.252.1.0"
		assert: len(resources.google_service_networking_connection) == 1
		assert: resources.google_service_networking_connection.services.reserved_peering_ranges == [
			"${google_compute_global_address.extra.name}",
			"${google_compute_global_address.services.name}",
		]
	}

	"private-service-access-imports": {
		let single = {cidr: "10.0.0.0/24"}
		let named = {ranges: services: "10.0.0.0/24"}
		for invalid in [
			{config: named, imports: {address: "primary", addresses: services: "secondary"}},
			{config: named, imports: address: "primary"},
			{config: single, imports: addresses: services: "primary"},
			{config: named, imports: addresses: missing: "secondary"},
		] {
			assert: (#Network & {
				in: {
					name: "prod"
					privateServiceAccess: services: invalid.config
					#import: privateServiceAccess: services: invalid.imports
				}
			}) == _|_
		}
		assert: (#Network & {
			in: {
				name: "prod"
				#import: privateServiceAccess: missing: address: "primary"
			}
		}) == _|_
		for config in [single, named] {
			let network = #Network & {
				in: {
					name: "prod"
					privateServiceAccess: services: config
					#import: privateServiceAccess: services: connection: "existing"
				}
			}
			assert: network.out.resource.google_service_networking_connection.services.#import == "existing"
		}
	}

	"reject-invalid-private-service-ranges": {
		for config in [
			{ranges: {}},
			{cidr: "10.0.0.0/24", ranges: {extra: "10.1.0.0/24"}},
			{ranges: {first: "10.0.1.0/24", second: "10.0.0.0/16"}},
		] {
			assert: (#Network & {in: {name: "prod", privateServiceAccess: services: config}}) == _|_
		}
		assert: (#Network & {
			in: {
				name: "prod"
				privateServiceAccess: services: ranges: {first: "10.0.0.0/24", second: "10.1.0.0/24"}
				subnets: k8s: {region: "us-central1", primaryRange: "nodes", cidrs: nodes: "10.1.0.0/22"}
			}
		}) == _|_
	}

	"non-overlapping-ranges": {
		input: #Network & {
			in: {
				name: "dev"
				privateServiceAccess: "google-services": {
					cidr: "10.250.0.0/16"
				}
				subnets: k8s: {
					region:       "us-west1"
					primaryRange: "nodes"
					cidrs: nodes: "10.100.0.0/22"
				}
			}
		}

		assert: input.out.resource.google_compute_global_address["google-services"].address == "10.250.0.0"
	}

	"private-connectivity": {
		input: #Network & {
			in: {
				name: "internal"
				subnets: k8s: {
					region:       "us-west1"
					primaryRange: "nodes"
					cidrs: nodes: "10.200.0.0/22"
				}
				peerings: "internal-to-dev": {
					peerNetwork: "projects/example/global/networks/dev"
				}
				internalAddresses: "us-west1": "step-ca": {
					subnet: "k8s"
				}
				firewallRules: "allow-dev-to-step-ca": {
					direction:    "ingress"
					sourceRanges: ["10.100.0.0/22", "10.100.64.0/18"]
					destinationAddresses: [{
						region: "us-west1"
						name:   "step-ca"
					}]
					protocols: tcp: port: 9000
				}
			}
		}

		assert: input.out.resource.google_compute_network_peering["internal-to-dev"] == {
			name:                 "internal-to-dev"
			network:              "${google_compute_network.internal.id}"
			peer_network:         "projects/example/global/networks/dev"
			import_custom_routes: false
			export_custom_routes: false
		}
		assert: input.out.resource.google_compute_address["us-west1__step-ca"] == {
			name:         "step-ca"
			region:       "us-west1"
			address_type: "INTERNAL"
			subnetwork:   "${google_compute_subnetwork.k8s.id}"
		}
		assert: input.out.resource.google_compute_network_firewall_policy.internal == {
			name: "internal-firewall"
		}
		assert: input.out.resource.google_compute_network_firewall_policy_association.internal == {
			name:              "internal-firewall"
			attachment_target: "${google_compute_network.internal.id}"
			firewall_policy:   "${google_compute_network_firewall_policy.internal.id}"
		}
		assert: input.out.resource.google_compute_network_firewall_policy_rule["allow-dev-to-step-ca"] == {
			firewall_policy: "${google_compute_network_firewall_policy.internal.name}"
			rule_name:       "allow-dev-to-step-ca"
			action:          "allow"
			direction:       "INGRESS"
			priority:        1000
			enable_logging:  true
			match: {
				src_ip_ranges:  ["10.100.0.0/22", "10.100.64.0/18"]
				dest_ip_ranges: ["${google_compute_address.us-west1__step-ca.address}/32"]
				layer4_configs: [{ip_protocol: "tcp", ports: ["9000"]}]
			}
		}
		assert: input.refs.internalAddresses["us-west1"]["step-ca"] == "google_compute_address.us-west1__step-ca"
		assert: input.refs.firewallPolicy == "google_compute_network_firewall_policy.internal"
		assert: input.refs.firewallRules["allow-dev-to-step-ca"] == "google_compute_network_firewall_policy_rule.allow-dev-to-step-ca"
	}

	"unknown-firewall-address-rejected": {
		input: {
			name: "internal"
			firewallRules: ca: {
				direction:    "ingress"
				sourceRanges: ["10.100.0.0/22"]
				destinationAddresses: [{
					region: "us-west1"
					name:   "missing"
				}]
				protocols: tcp: port: 9000
			}
		}

		assert: (#Network & {in: input}) == _|_
	}

	"egress-firewall": {
		input: #Network & {
			in: {
				name: "internal"
				firewallRules: "deny-internal-to-dev": {
					direction:         "egress"
					action:            "deny"
					destinationRanges: ["10.100.0.0/22", "10.100.16.0/22", "10.100.64.0/18"]
					protocols: {
						all:  {}
						icmp: {}
					}
				}
			}
		}

		let firewall = input.out.resource.google_compute_network_firewall_policy_rule["deny-internal-to-dev"]

		assert: firewall.action == "deny"
		assert: firewall.direction == "EGRESS"
		assert: firewall.match.dest_ip_ranges == ["10.100.0.0/22", "10.100.16.0/22", "10.100.64.0/18"]
		assert: firewall.match.layer4_configs == [{ip_protocol: "all"}, {ip_protocol: "icmp"}]
	}

	"duplicate-firewall-priority-rejected": {
		input: {
			name: "internal"
			firewallRules: {
				"first-rule": {
					direction:    "ingress"
					priority:     800
					sourceRanges: ["10.100.0.0/22"]
					protocols: all: {}
				}
				"second-rule": {
					direction:    "ingress"
					priority:     800
					sourceRanges: ["10.200.0.0/22"]
					protocols: all: {}
				}
			}
		}

		assert: (#Network & {in: input}) == _|_
	}

	"unknown-protocol-rejected": {
		input: {
			name: "internal"
			firewallRules: ingress: {
				direction:    "ingress"
				sourceRanges: ["10.100.0.0/22"]
				protocols: gre: {}
			}
		}

		assert: (#Network & {in: input}) == _|_
	}

	"empty-protocols-rejected": {
		input: {
			name: "internal"
			firewallRules: ingress: {
				direction:    "ingress"
				sourceRanges: ["10.100.0.0/22"]
				protocols:    {}
			}
		}

		assert: (#Network & {in: input}) == _|_
	}

	"cross-region-address-rejected": {
		input: {
			name: "internal"
			subnets: k8s: {
				region:       "us-west1"
				primaryRange: "nodes"
				cidrs: nodes: "10.200.0.0/22"
			}
			internalAddresses: "us-east1": ca: subnet: "k8s"
		}

		assert: (#Network & {in: input}) == _|_
	}

	"source-based-rule": {
		input: #Network & {
			in: {
				name: "internal"
				subnets: k8s: {
					region:       "us-west1"
					primaryRange: "nodes"
					cidrs: nodes: "10.200.0.0/22"
				}
				publicNats: "us-west1": "internal-us-west1": {
					#history: {
						router: ["internal-us-west1"]
						nat:    ["internal-us-west1"]
					}
					subnets: k8s: {}
					addresses: {
						"internal-default":   {}
						"internal-connector": {}
					}
					defaultAddresses: ["internal-default"]
					rules: [{
						ruleNumber:      100
						match:           "inIpRange(source.ip, '10.200.128.0/24')"
						activeAddresses: ["internal-connector"]
					}]
				}
			}
		}

		let resourceName = "us-west1__internal-us-west1"
		let natResource = input.out.resource.google_compute_router_nat[resourceName]

		assert: natResource.#history == ["internal-us-west1"]
		assert: input.out.resource.google_compute_router[resourceName].#history == ["internal-us-west1"]
		assert: natResource.nat_ip_allocate_option == "MANUAL_ONLY"
		assert: natResource.nat_ips == [
			"${google_compute_address.us-west1__internal-us-west1__internal-default.self_link}",
		]
		assert: natResource.subnetwork[0].source_ip_ranges_to_nat == ["ALL_IP_RANGES"]
		assert: natResource.rules == [{
			rule_number: 100
			match:       "inIpRange(source.ip, '10.200.128.0/24')"
			action: source_nat_active_ips: [
				"${google_compute_address.us-west1__internal-us-west1__internal-connector.self_link}",
			]
		}]
		assert: natResource.enable_endpoint_independent_mapping == false
		assert: input.out.resource.google_compute_address["\(resourceName)__internal-connector"].lifecycle.create_before_destroy == true
		assert: natResource.log_config == {
			enable: true
			filter: "ERRORS_ONLY"
		}
		assert: input.refs.publicNats["us-west1"]["internal-us-west1"].nat == "google_compute_router_nat.\(resourceName)"
	}

	"region-and-name-identity": {
		input: #Network & {
			in: {
				name: "global"
				subnets: {
					west: {
						region:       "us-west1"
						primaryRange: "primary"
						cidrs: primary: "10.0.0.0/24"
					}
					east: {
						region:       "us-east1"
						primaryRange: "primary"
						cidrs: primary: "10.0.1.0/24"
					}
				}
				publicNats: {
					"us-west1": default: subnets: west: {}
					"us-east1": default: subnets: east: {}
				}
			}
		}

		assert: input.refs.publicNats["us-west1"].default.nat == "google_compute_router_nat.us-west1__default"
		assert: input.refs.publicNats["us-east1"].default.nat == "google_compute_router_nat.us-east1__default"
	}

	"duplicate-subnet-rejected": {
		input: {
			name: "internal"
			subnets: k8s: {
				region:       "us-west1"
				primaryRange: "primary"
				cidrs: primary: "10.0.0.0/24"
			}
			publicNats: "us-west1": {
				first: subnets: k8s:  {}
				second: subnets: k8s: {}
			}
		}

		assert: (#Network & {in: input}) == _|_
	}

	"invalid-secondary-range-rejected": {
		input: {
			name: "internal"
			subnets: k8s: {
				region:       "us-west1"
				primaryRange: "primary"
				cidrs: primary: "10.0.0.0/24"
			}
			publicNats: "us-west1": default: subnets: k8s: {
				sourceIpRanges:      ["list-of-secondary-ip-ranges"]
				secondaryRangeNames: ["missing"]
			}
		}

		assert: (#Network & {in: input}) == _|_
	}

	"dynamic-port-allocation-boundaries": {
		input: #Network & {
			in: {
				name: "internal"
				subnets: k8s: {
					region:       "us-west1"
					primaryRange: "primary"
					cidrs: primary: "10.0.0.0/24"
				}
				publicNats: "us-west1": default: {
					subnets: k8s: {}
					minPortsPerVm:               32
					enableDynamicPortAllocation: true
					maxPortsPerVm:               65536
				}
			}
		}

		let nat = input.out.resource.google_compute_router_nat["us-west1__default"]

		assert: nat.min_ports_per_vm == 32
		assert: nat.max_ports_per_vm == 65536
	}

	"non-power-port-counts-rejected": {
		input: {
			name: "internal"
			subnets: k8s: {
				region:       "us-west1"
				primaryRange: "primary"
				cidrs: primary: "10.0.0.0/24"
			}
			publicNats: "us-west1": default: {
				subnets: k8s: {}
				minPortsPerVm:               64
				enableDynamicPortAllocation: true
				maxPortsPerVm:               96
			}
		}

		assert: (#Network & {in: input}) == _|_
	}
}

networkResult: [
	for _, test in #NetworkTests {test.assert & true},
]
