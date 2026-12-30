@if(test)

package tls

let key = #PrivateKey & {in: {name: "host", algorithm: "ED25519"}}
privateKeyResult: [
	(key.ref == "tls_private_key.host") & true,
	(key.out.resource.tls_private_key.host == {algorithm: "ED25519"}) & true,
]
