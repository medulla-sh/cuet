package google

import (
	T "github.com/medulla-sh/cuet"
)

#ArtifactRegistryMultiRegion: "us" | "europe" | "asia"
#ArtifactRegistryLocation:    #Region | #ArtifactRegistryMultiRegion

#ArtifactRegistryFormat:
	"DOCKER" |
		"MAVEN" |
		"NPM" |
		"APT" |
		"YUM" |
		"GO" |
		"KFP"

#ArtifactRegistry: {
	in: {
		#import?: string

		name: string

		repositoryId: string
		repositoryId: _ | *name

		location: #ArtifactRegistryLocation

		format: #ArtifactRegistryFormat
		format: _ | *"DOCKER"

		description?: string

		cleanupPolicies: [...{
			id: string & !=""
			({
				action:              "DELETE" | "KEEP"
				mostRecentVersions?: _|_
				condition: {
					tagState?:            "TAGGED" | "UNTAGGED" | "ANY"
					tagPrefixes?:         [...string]
					versionNamePrefixes?: [...string]
					packageNamePrefixes?: [...string]
					olderThan?:           string
					newerThan?:           string
				}
			} | {
				action:     "KEEP"
				condition?: _|_
				mostRecentVersions: {
					packageNamePrefixes?: [...string]
					keepCount:            int & >0
				}
			})
		}]
		cleanupPolicies: _ | *[]

		iam: [string]: {
			#import?: string

			role:   string
			member: string
		}

		*{} | {
			format: "DOCKER"
			dockerConfig: {
				immutableTags: bool
			}
		} | {
			format: "DOCKER"
			remoteConfig: {
				description?:     string
				publicRepository: "DOCKER_HUB"
			}
		}
	}

	ref: "google_artifact_registry_repository.\(in.name)"
	out: T.#TerraformInput & {
		resource: google_artifact_registry_repository: (in.name): {
			if in.#import != _|_ {
				#import: in.#import
			}

			repository_id: in.repositoryId
			location:      in.location
			format:        in.format

			if in.description != _|_ {
				description: in.description
			}

			if len(in.cleanupPolicies) > 0 {
				cleanup_policies: [for policy in in.cleanupPolicies {
					id:     policy.id
					action: policy.action
					if policy.condition != _|_ {
						let c = policy.condition
						condition: {
							if c.tagState != _|_ {tag_state: c.tagState}
							if c.tagPrefixes != _|_ {tag_prefixes: c.tagPrefixes}
							if c.versionNamePrefixes != _|_ {version_name_prefixes: c.versionNamePrefixes}
							if c.packageNamePrefixes != _|_ {package_name_prefixes: c.packageNamePrefixes}
							if c.olderThan != _|_ {older_than: c.olderThan}
							if c.newerThan != _|_ {newer_than: c.newerThan}
						}
					}
					if policy.mostRecentVersions != _|_ {
						let recent = policy.mostRecentVersions
						most_recent_versions: {
							keep_count: recent.keepCount
							if recent.packageNamePrefixes != _|_ {
								package_name_prefixes: recent.packageNamePrefixes
							}
						}
					}
				}]
			}

			if in.dockerConfig != _|_ {
				docker_config: {
					immutable_tags: in.dockerConfig.immutableTags
				}
			}

			if in.remoteConfig != _|_ {
				mode: "REMOTE_REPOSITORY"
				remote_repository_config: {
					if in.remoteConfig.description != _|_ {
						description: in.remoteConfig.description
					}
					docker_repository: public_repository: in.remoteConfig.publicRepository
				}
			}
		}

		for bindingName, binding in in.iam {
			let resourceName = "\(in.name)-\(bindingName)"
			resource: google_artifact_registry_repository_iam_member: (resourceName): {
				if binding.#import != _|_ {
					#import: binding.#import
				}

				project:    "${\(ref).project}"
				location:   "${\(ref).location}"
				repository: "${\(ref).repository_id}"
				role:       binding.role
				member:     binding.member
			}
		}
	}
}
