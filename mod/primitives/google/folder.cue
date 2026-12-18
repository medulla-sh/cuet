package google

import (
	"encoding/hex"

	T "github.com/medulla-sh/cuet"
)

#Folder: {
	in: {
		#import?:    string
		#dependsOn?: [...string]

		name:        string
		displayName: string
		displayName: _ | *name
		// Accept resource names and Terraform expressions for nested folders.
		parent:    string & !=""
		tags:      _#Tags
		tagValues: _#TagValues

		deletionProtection: bool
		deletionProtection: _ | *true
	}

	ref: "google_folder.\(in.name)"
	out: T.#TerraformInput & {
		(_#TagBindings & {
			"in": {
				target:    "folder-\(in.name)"
				parent:    "${\(ref).name}"
				tags:      in.tags
				tagValues: in.tagValues
			}
		}).out
		resource: google_folder: (in.name): {
			if in.#import != _|_ {
				#import: in.#import
			}
			if in.#dependsOn != _|_ {
				#dependsOn: in.#dependsOn
			}
			display_name:        in.displayName
			parent:              in.parent
			deletion_protection: in.deletionProtection
		}
	}
}

// Nest folders under children and set tags on each node. Use _ or {} for
// an untagged leaf. Refs use slash-separated paths relative to the parent.
#Folders: {
	in: {
		parent:    string & !=""
		tree:      _#FolderTree
		tagValues: _#TagValues
	}

	let rendered = _#RenderFolders & {
		"in": {
			parent:      in.parent
			tree:        in.tree
			tagValues:   in.tagValues
			pathPrefix:  ""
			labelPrefix: "folder-"
		}
	}
	refs: rendered.refs
	out:  T.#TerraformInput & rendered.out
}

_#FolderTree: {
	[string & !="" & !~"/"]: {
		tags:     _#Tags
		children: _#FolderTree
	}
}

_#RenderFolders: {
	in: {
		parent:      string
		tree:        _#FolderTree
		tagValues:   _#TagValues
		pathPrefix:  string
		labelPrefix: string
	}

	let nodes = {
		for display, subtree in in.tree {
			// Reserve "--" for path boundaries and "_" for escaped names.
			let plain = display =~ "^[A-Za-z0-9]+(-[A-Za-z0-9]+)*$"
			let segment = [
				if plain {display},
				if !plain {"x_\(hex.Encode(display))"},
			][0]
			let path = in.pathPrefix + display
			let label = in.labelPrefix + segment
			let folder = #Folder & {
				"in": {
					name:        label
					displayName: display
					parent:      in.parent
					tags:        subtree.tags
					tagValues:   in.tagValues
				}
			}
			(display): {
				refs: (path): folder.ref
				out: folder.out
				let children = _#RenderFolders & {
					"in": {
						parent:      "${\(folder.ref).name}"
						tree:        subtree.children
						tagValues:   in.tagValues
						pathPrefix:  "\(path)/"
						labelPrefix: "\(label)--"
					}
				}
				refs: children.refs
				out:  children.out
			}
		}
	}
	refs: {
		for _, node in nodes {node.refs}
	}
	out: {
		for _, node in nodes {node.out}
	}
}
