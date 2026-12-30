package tls

import T "github.com/medulla-sh/cuet"

// The private key is stored in Terraform state.
#PrivateKey: {
	in: {
		name:      string & !=""
		algorithm: "ED25519"
	}

	ref: "tls_private_key.\(in.name)"

	out: T.#TerraformInput & {
		resource: tls_private_key: (in.name): {
			algorithm: in.algorithm
		}
	}
}
