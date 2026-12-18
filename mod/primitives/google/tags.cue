package google

import (
	"encoding/hex"
	T "github.com/medulla-sh/cuet"
)

_#Tags: {[string & !=""]: string & !=""}

// Maps key and value short names to tagValues/... resource names or expressions.
_#TagValues: {[string]: {[string]: string & !=""}}

_#TagBindings: {
	in: {
		target:    string
		parent:    string
		tags:      _#Tags
		tagValues: _#TagValues
	}
	out: {
		for key, value in in.tags {
			(#TagBinding & {
				"in": {
					// Keep arbitrary tag keys distinct from the target's Terraform label.
					name:     "tag-\(hex.Encode(key))-\(in.target)"
					parent:   "//cloudresourcemanager.googleapis.com/\(in.parent)"
					tagValue: in.tagValues[key][value]
				}
			}).out
		}
	}
}

#TagKey: {
	in: {
		name:      string & !=""
		parent:    string & !=""
		shortName: string & !=""
		shortName: _ | *name
	}
	ref: "google_tags_tag_key.\(in.name)"
	out: T.#TerraformInput & {
		resource: google_tags_tag_key: (in.name): {
			parent:     in.parent
			short_name: in.shortName
		}
	}
}

#TagValue: {
	in: {
		name:      string & !=""
		parent:    string & !=""
		shortName: string & !=""
		shortName: _ | *name
	}
	ref: "google_tags_tag_value.\(in.name)"
	out: T.#TerraformInput & {
		resource: google_tags_tag_value: (in.name): {
			parent:     in.parent
			short_name: in.shortName
		}
	}
}

#TagBinding: {
	in: {
		name:     string & !=""
		parent:   string & !=""
		tagValue: string & !=""
	}
	ref: "google_tags_tag_binding.\(in.name)"
	out: T.#TerraformInput & {
		resource: google_tags_tag_binding: (in.name): {
			parent:    in.parent
			tag_value: in.tagValue
		}
	}
}
