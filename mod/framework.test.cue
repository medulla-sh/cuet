@if(test)

package cuet

let resourceMove = _#GenerateMoves & {
	in: {
		#module:  "infra/gcp/access"
		#envName: "global"
		resource: google_organization_iam_member: admin: {
			#history: [{module: "infra/gcp"}]
		}
	}
}

crossStateMoveResult: (resourceMove.crossStateTransitions == [{
	resourceType: "google_organization_iam_member"
	from:         {module: "infra/gcp", env: "global", name: "admin"}
	to:           {module: "infra/gcp/access", env: "global", name: "admin"}
}]) & true

let membershipCheck = {
	"declared-memberships": assert: [{
		condition:     "${length(local.unmanaged_memberships) == 0}"
		error_message: "Review undeclared memberships."
	}]
}
let renderedCheck = _#RenderTerraformInput & {
	in: {
		check: membershipCheck
	}
}

checkRenderingResult: (renderedCheck.out.check == membershipCheck) & true

let checkProviders = _#GenerateProviders & {
	providerRegistry: google: {
		requiredProvider: {
			source:  "hashicorp/google"
			version: ">=7"
		}
		aliases: directory: provider: project: "directory-project"
	}
	in: check: membership: {
		data: google_cloud_identity_group_memberships: existing: {
			#providerAlias: "directory"
			group:          "groups/0123456789"
		}
		assert: [{
			condition:     "${length(data.google_cloud_identity_group_memberships.existing.memberships) == 0}"
			error_message: "Review group membership."
		}]
	}
}

checkProviderResult: [
	(checkProviders.out.terraform.required_providers.google.source == "hashicorp/google") & true,
	(checkProviders.out.provider.google == [{alias: "directory", project: "directory-project"}]) & true,
]
