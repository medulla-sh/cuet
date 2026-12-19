package cuet

#TerraformResourceHistoryEntry: string | {
	module?: string
	env?:    string
	name?:   string
}

#TerraformResourceIdentity: {
	module: string
	env:    string
	name:   string
}

#HistoricalProvider: {
	source: string
	alias:  string
	alias:  _ | *""
}

#HistoricalResource: {
	#HistoricalProvider
	address: string
}

#TerraformData: [string]: [string]: {
	#dependsOn?: [...string]
	...
}

#TerraformAssert: {
	condition:     bool | string
	error_message: string
}

#TerraformCheck: {
	data?:  #TerraformData
	assert: [...#TerraformAssert]
	assert: [_, ...]
}

// Prefer CUE comprehensions. Reserve #forEach for collections whose keys
// become known only during Terraform planning.
#ForEach: =~#"(?s)^\$\{.+\}$"#

#TerraformInput: {
	#module: string
	#backendConfigs: [string]: [string]: {...}
	#backendConfigs:      _ | *{}
	#envName:             string
	#env:                 _
	#historicalResources: [...#HistoricalResource]
	#historicalResources: _ | *[]
	#provider?:           string
	#providerAlias?:      string
	#import?:             string
	#history?:            [...string]

	resource?: [string]: [string]: {
		#history?:   [...#TerraformResourceHistoryEntry]
		#dependsOn?: [...string]
		#forEach?:   #ForEach
		if #forEach != _|_ {
			// Scalar imports address a single instance without a key.
			#import?: _|_
		}
		...
	}

	data?: #TerraformData
	ephemeral?: [string]: [string]: {
		#dependsOn?: [...string]
		...
	}

	variable?: [string]: {
		type?:        string
		default?:     _
		description?: string
		sensitive?:   bool
	}

	output?: [string]: {
		value:        _
		description?: string
		sensitive?:   bool
	}

	locals?: [string]: _
	check?: [string]:  #TerraformCheck
}

#TerraformOutput: {
	#crossStateTransitions: [...{
		resourceType: string
		from:         #TerraformResourceIdentity
		to:           #TerraformResourceIdentity
	}]
	#crossStateTransitions: _ | *[]

	terraform?: {
		required_version?: string
		required_providers?: [string]: {
			source?:  string
			version?: string
		}
		backend?: [string]: {...}
	}

	provider?: [string]: [...{...}]

	resource?: [string]: [string]: {...}

	data?: [string]: [string]:      {...}
	ephemeral?: [string]: [string]: {...}

	variable?: [string]: {
		type?:        string
		default?:     _
		description?: string
		sensitive?:   bool
	}

	output?: [string]: {
		value:        _
		description?: string
		sensitive?:   bool
	}

	locals?: [string]: _
	check?: [string]:  #TerraformCheck

	import?: [...{
		to: string
		id: string
	}]

	moved?: [...{
		from: string
		to:   string
	}]
}
