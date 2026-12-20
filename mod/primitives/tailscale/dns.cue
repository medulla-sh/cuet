package tailscale

import (
	"net"
	T "github.com/medulla-sh/cuet"
)

#DnsNameserver: ns={
	address:         string & net.IP
	useWithExitNode: bool
	useWithExitNode: _ | *false

	#block: {
		address:            ns.address
		use_with_exit_node: ns.useWithExitNode
	}
}

// Manages the complete tailnet DNS configuration, including split DNS.
#DnsConfig: {
	in: {
		#import?: string
		name:     string

		magicDNS:         bool
		overrideLocalDNS: bool
		overrideLocalDNS: _ | *false
		nameservers:      [...#DnsNameserver]
		searchPaths:      [...string]
		splitDNS: [...{
			domain:      string & !=""
			nameservers: [#DnsNameserver, ...#DnsNameserver]
		}]
		if overrideLocalDNS {
			nameservers: [#DnsNameserver, ...#DnsNameserver]
		}
	}

	ref: "tailscale_dns_configuration.\(in.name)"
	out: T.#TerraformInput & {
		resource: tailscale_dns_configuration: (in.name): {
			if in.#import != _|_ {
				#import: in.#import
			}
			magic_dns:          in.magicDNS
			override_local_dns: in.overrideLocalDNS
			search_paths:       in.searchPaths
			nameservers:        [for ns in in.nameservers {ns.#block}]
			split_dns: [for route in in.splitDNS {
				domain:      route.domain
				nameservers: [for ns in route.nameservers {ns.#block}]
			}]
		}
	}
}
