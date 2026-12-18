@if(test)

package google

let assignments = {
	tags: {environment: "prod", team: "ops"}
	tagValues: {
		environment: {dev: "tagValues/1", prod: "tagValues/2"}
		team: ops: "tagValues/3"
	}
}
let taggedFolder = #Folder & {
	in: {
		assignments
		name:   "shared"
		parent: "organizations/123"
	}
}
let taggedProject = #Project & {
	in: {
		assignments
		name:     "shared"
		folderId: "${\(taggedFolder.ref).folder_id}"
	}
}
let combined = {taggedFolder.out, taggedProject.out}
let bindings = [for _, b in combined.resource.google_tags_tag_binding {b}]
let invalid = #Folder & {
	in: {
		name:   "example"
		parent: "folders/1"
		tags: team: "unknown"
		tagValues: assignments.tagValues
	}
}

tagBindingResult: [
	len(bindings) & 4,
	for parent in ["${\(taggedFolder.ref).name}", "projects/${\(taggedProject.refs.project).number}"]
	for key, value in assignments.tags {
		len([for b in bindings
		if b.parent == "//cloudresourcemanager.googleapis.com/\(parent)"
		if b.tag_value == assignments.tagValues[key][value] {b}]) & 1
	},
	for _, b in invalid.out.resource.google_tags_tag_binding {
		(b.tag_value == _|_) & true
	},
]
