package external

import T "github.com/medulla-sh/cuet"

// #Data declares a hashicorp/external data source that runs an external
// program and exposes its JSON map output via `ref`.
#Data: {
	in: {
		name:        string
		program:     [string, ...string]
		workingDir?: string
		query:       {[string]: string}
	}

	ref: "data.external.\(in.name)"

	out: T.#TerraformInput & {
		data: external: (in.name): {
			program: in.program

			if in.workingDir != _|_ {
				working_dir: in.workingDir
			}

			if len(in.query) > 0 {
				query: in.query
			}
		}
	}
}
