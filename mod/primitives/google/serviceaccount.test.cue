@if(test)

package google

let workspaceToken = #ServiceAccountAccessToken & {
	in: {
		name:                 "workspace"
		targetServiceAccount: "${data.terraform_remote_state.internal.outputs.service_account_email}"
		scopes:               ["https://www.googleapis.com/auth/apps.groups.settings"]
	}
}

serviceAccountAccessTokenResult: {
	ref: (workspaceToken.ref == "ephemeral.google_service_account_access_token.workspace") & true
	token: (workspaceToken.out.ephemeral.google_service_account_access_token.workspace == {
		target_service_account: "${data.terraform_remote_state.internal.outputs.service_account_email}"
		scopes:                 ["https://www.googleapis.com/auth/apps.groups.settings"]
	}) & true
}
