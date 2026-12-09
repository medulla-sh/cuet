@if(test)

package external

#DataTests: {
	"minimal": {
		input: #Data & {
			in: {
				name:    "hosts"
				program: ["bash", "../../hosts.sh"]
			}
		}

		assert: (input.ref == "data.external.hosts") & (input.out.data.external.hosts == {
			program: ["bash", "../../hosts.sh"]
		})
	}

	"with-working-dir-and-query": {
		input: #Data & {
			in: {
				name:       "catalog"
				program:    ["python3", "catalog.py"]
				workingDir: "../.."
				query: env: "dev"
			}
		}

		assert: input.out.data.external.catalog == {
			program:     ["python3", "catalog.py"]
			working_dir: "../.."
			query: env: "dev"
		}
	}
}

dataResult: [for _, test in #DataTests {test.assert & true}]
