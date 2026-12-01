@if(test)

package google

#OrgIamTests: {
	"custom-role-defaults": {
		input: #OrgIamCustomRole & {
			in: {
				name:        "VantaScanner"
				description: "Reads organization resources"
				permissions: ["resourcemanager.projects.list"]
			}
		}
		input: out: #envName: "global"

		assert: input.ref == "google_organization_iam_custom_role.VantaScanner"
		assert: input.out.data == {google_project_ancestry: global: {}}
		assert: input.out.resource.google_organization_iam_custom_role.VantaScanner == {
			org_id:      "${data.google_project_ancestry.global.org_id}"
			role_id:     "VantaScanner"
			title:       "VantaScanner"
			description: "Reads organization resources"
			permissions: ["resourcemanager.projects.list"]
		}
	}

	"explicit-org": {
		input: #OrgIamCustomRole & {
			in: {
				name:        "Reader"
				orgId:       "123456789"
				permissions: ["resourcemanager.projects.get"]
			}
		}

		assert: input.out.resource.google_organization_iam_custom_role.Reader.org_id == "123456789"
		assert: input.out.data == _|_
	}

	"member-defaults": {
		input: #OrgIamMember & {
			in: {
				role:   "roles/viewer"
				member: "user:test@example.com"
			}
		}
		input: out: #envName: "global"

		assert: input.ref == "google_organization_iam_member.roles-viewer-user-test-example-com"
		assert: input.out.data == {google_project_ancestry: global: {}}
		assert: input.out.resource.google_organization_iam_member[input.in.name].org_id == "${data.google_project_ancestry.global.org_id}"
	}

	"member-explicit-org": {
		input: #OrgIamMember & {
			in: {
				orgId:  "123456789"
				role:   "roles/viewer"
				member: "user:test@example.com"
			}
		}

		assert: input.out.resource.google_organization_iam_member[input.in.name].org_id == "123456789"
		assert: input.out.data == _|_
	}
}

orgIamResult: [for _, test in #OrgIamTests {test.assert & true}]

#FolderIamMemberTests: {
	"folder-reference": {
		input: #FolderIamMember & {
			"in": {
				name:   "dev-reader"
				folder: "${google_folder.dev.name}"
				role:   "roles/logging.viewer"
				member: "group:operators@example.com"
			}
		}

		assert: input.ref == "google_folder_iam_member.dev-reader"
		assert: input.out.resource.google_folder_iam_member["dev-reader"] == {
			folder: "${google_folder.dev.name}"
			role:   "roles/logging.viewer"
			member: "group:operators@example.com"
		}
	}

	"import": {
		input: #FolderIamMember & {
			"in": {
				#import: "folders/123 roles/logging.viewer group:operators@example.com"
				name:    "dev-reader"
				folder:  "folders/123"
				role:    "roles/logging.viewer"
				member:  "group:operators@example.com"
			}
		}

		assert: input.out.resource.google_folder_iam_member["dev-reader"].#import == input.in.#import
	}
}

folderIamMemberResult: [for _, test in #FolderIamMemberTests {test.assert & true}]

#IamMemberTests: {
	"current-environment": {
		input: #IamMember & {
			"in": {
				name:   "reader"
				role:   "roles/artifactregistry.reader"
				member: "user:test@example.com"
			}
		}
		input: out: #envName: "internal"

		assert: input.out.data.google_project.internal == {}
		assert: input.out.resource.google_project_iam_member.reader.project == "${data.google_project.internal.project_id}"
	}

	"id-only": {
		input: #IamMember & {
			"in": {
				name: "reader"
				project: id: "oakmont-internal"
				role:   "roles/artifactregistry.reader"
				member: "user:test@example.com"
			}
		}

		assert: input.out.data.google_project["oakmont-internal"].project_id == "oakmont-internal"
		assert: input.out.resource.google_project_iam_member.reader.project == "${data.google_project.oakmont-internal.project_id}"
	}

	"name-and-id": {
		input: #IamMember & {
			"in": {
				name: "reader"
				project: {
					name: "internal"
					id:   "oakmont-internal"
				}
				role:   "roles/artifactregistry.reader"
				member: "user:test@example.com"
			}
		}

		assert: input.out.data.google_project.internal.project_id == "oakmont-internal"
		assert: input.out.resource.google_project_iam_member.reader.project == "${data.google_project.internal.project_id}"
	}
}

result: [for _, test in #IamMemberTests {test.assert & true}]

#BucketIamMemberTests: {
	"import": {
		input: #BucketIamMember & {
			"in": {
				#import: "b/oakmont-tf-dev roles/storage.objectViewer serviceAccount:deployment-publisher@example.iam.gserviceaccount.com"
				name:    "state-reader"
				bucket:  "oakmont-tf-dev"
				role:    "roles/storage.objectViewer"
				member:  "serviceAccount:deployment-publisher@example.iam.gserviceaccount.com"
			}
		}

		assert: input.out.resource.google_storage_bucket_iam_member["state-reader"].#import == "b/oakmont-tf-dev roles/storage.objectViewer serviceAccount:deployment-publisher@example.iam.gserviceaccount.com"
	}
}

bucketIamMemberResult: [for _, test in #BucketIamMemberTests {test.assert & true}]
