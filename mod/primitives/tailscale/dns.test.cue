@if(test)

package tailscale

dnsResults: {
	let config = #DnsConfig & {
		in: {
			#import:     "dns_configuration"
			name:        "example"
			magicDNS:    true
			nameservers: [{address: "192.0.2.1"}, {address: "2001:db8::1", useWithExitNode: true}]
			searchPaths: ["internal.example"]
			splitDNS: [{
				domain:      "internal.example"
				nameservers: [{address: "192.0.2.2", useWithExitNode: true}]
			}]
		}
	}
	let block = config.out.resource.tailscale_dns_configuration.example
	importID:        (block.#import == config.in.#import) & true
	defaultOverride: (block.override_local_dns == false) & true
	globalResolvers: (block.nameservers == [
		{address: "192.0.2.1", use_with_exit_node: false},
		{address: "2001:db8::1", use_with_exit_node: true},
	]) & true
	searchPaths: (block.search_paths == config.in.searchPaths) & true
	splitResolvers: (block.split_dns == [{
		domain:      "internal.example"
		nameservers: [{address: "192.0.2.2", use_with_exit_node: true}]
	}]) & true
	rejectEmptyOverride: ((#DnsConfig & {
		in: {
			overrideLocalDNS: true
			nameservers:      []
		}
	}).in.nameservers == _|_) & true
}
