@if(test)

package tailscale

import "encoding/json"

serviceResults: {
	let single = (#Service & {in: {name: "review", ports: ["tcp:443"]}}).out.resource.tailscale_service.review
	defaultHostname: (single.name == "svc:review") & true
	noIteration:     (single.#forEach == _|_) & true

	let repeated = (#Service & {
		in: {
			#forEach: "${local.services}"
			name:     "gateway"
			hostname: "${each.key}"
			ports:    ["tcp:${each.value.port}"]
		}
	}).out.resource.tailscale_service.gateway
	collection: (repeated.#forEach == "${local.services}") & true
	hostname:   (repeated.name == "svc:${each.key}") & true
}

aclResults: {
	let policyFile = {grants: [{src: ["tag:client"], dst: ["svc:review"]}]}
	let typed = (#Acl & {in: {name: "example", policy: policyFile}}).out.resource.tailscale_acl.example
	typedPolicy: (json.Unmarshal(typed.acl) == policyFile) & true
	let dynamic = (#Acl & {in: {name: "example", policy: "${local.policy}"}}).out.resource.tailscale_acl.example
	encodedOnce: (dynamic.acl == "${local.policy}") & true
}
