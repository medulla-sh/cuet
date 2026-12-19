@if(test)

package cuet

import "encoding/json"

forEachResults: {
	let blocks = (_#RenderTerraformInput & {
		in: resource: example_item: {
			repeated: {
				#forEach:   "${local.items}"
				#dependsOn: ["example_source.items"]
				name:       "${each.key}"
			}
			single: name: "one"
		}
	}).out.resource.example_item
	rendered: (json.Unmarshal(json.Marshal(blocks)) == {
		repeated: {
			for_each:   "${local.items}"
			depends_on: ["example_source.items"]
			name:       "${each.key}"
		}
		single: name: "one"
	}) & true
	rejectScalarImport: ((#TerraformInput & {
		resource: example_item: repeated: {
			#forEach: "${local.items}"
			#import:  "one"
		}
	}).resource.example_item.repeated == _|_) & true
}
