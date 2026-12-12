@if(test)

package google

#ArtifactRegistryTests: {
	"cleanup conditions and retained versions": {
		repository: #ArtifactRegistry & {
			in: {
				name:     "cache"
				location: "us-west1"
				cleanupPolicies: [{
					id:        "expire"
					action:    "DELETE"
					condition: {tagState: "ANY", olderThan: "1209600s"}
				}, {
					id:        "protected"
					action:    "KEEP"
					condition: {tagState: "TAGGED", tagPrefixes: ["stable"]}
				}, {
					id:                 "latest"
					action:             "KEEP"
					mostRecentVersions: {keepCount: 2, packageNamePrefixes: ["service"]}
				}]
			}
		}
		assert: repository.out.resource.google_artifact_registry_repository.cache.cleanup_policies == [{
			id: "expire", action: "DELETE", condition: {tag_state: "ANY", older_than: "1209600s"}
		}, {
			id: "protected", action: "KEEP", condition: {tag_state: "TAGGED", tag_prefixes: ["stable"]}
		}, {
			id: "latest", action: "KEEP", most_recent_versions: {keep_count: 2, package_name_prefixes: ["service"]}
		}]
	}
	"reject deleting most recent versions": {
		assert: (#ArtifactRegistry & {
			in: cleanupPolicies: [{
				id: "invalid", action: "DELETE", mostRecentVersions: keepCount: 1
			}]
		}) == _|_
	}
	"reject competing cleanup selectors": {
		assert: (#ArtifactRegistry & {
			in: cleanupPolicies: [{
				id: "invalid", action: "KEEP", condition: tagState: "TAGGED", mostRecentVersions: keepCount: 1
			}]
		}) == _|_
	}
	"Docker remote repository": {
		repository: #ArtifactRegistry & {
			in: {
				name:        "docker-hub"
				location:    "us-west1"
				description: "Docker Hub cache"
				remoteConfig: {
					description:      "Docker Hub upstream"
					publicRepository: "DOCKER_HUB"
				}
			}
		}

		assert: repository.out.resource.google_artifact_registry_repository["docker-hub"] == {
			repository_id: "docker-hub"
			location:      "us-west1"
			format:        "DOCKER"
			description:   "Docker Hub cache"
			mode:          "REMOTE_REPOSITORY"
			remote_repository_config: {
				description: "Docker Hub upstream"
				docker_repository: public_repository: "DOCKER_HUB"
			}
		}
	}
	"reject mixed repository modes": {
		repository: {
			in: {
				name:     "mixed"
				location: "us-west1"
				dockerConfig: immutableTags:    true
				remoteConfig: publicRepository: "DOCKER_HUB"
			}
		}

		assert: (#ArtifactRegistry & repository) == _|_
	}
}

artifactRegistryResult: [for _, test in #ArtifactRegistryTests {test.assert & true}]
