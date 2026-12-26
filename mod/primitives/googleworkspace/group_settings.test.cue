@if(test)

package googleworkspace

let group = #GroupSettings & {
	in: {
		name:  "team"
		email: "${google_cloud_identity_group.team.group_key[0].id}"
	}
}

let closedGroup = group & {in: whoCanPostMessage: "NONE_CAN_POST"}
let inbox = group & {
	in: {
		whoCanPostMessage:        "ALL_MEMBERS_CAN_POST"
		enableCollaborativeInbox: true
		allowExternalMembers:     false
		whoCanModerateContent:    "OWNERS_AND_MANAGERS"
		whoCanModerateMembers:    "OWNERS_ONLY"
	}
}
let settings = inbox.out.resource.googleworkspace_group_settings.team

groupSettingsResult: [
	(closedGroup.out.resource.googleworkspace_group_settings.team.archive_only == true) & true,
	(settings.archive_only == _|_) & true,
	(settings.email == inbox.in.email) & true,
	(settings.who_can_post_message == inbox.in.whoCanPostMessage) & true,
	(settings.enable_collaborative_inbox == true) & true,
	(settings.allow_external_members == false) & true,
	(settings.who_can_moderate_members == "OWNERS_ONLY") & true,
	(settings.who_can_moderate_content == "OWNERS_AND_MANAGERS") & true,
	(closedGroup.out.resource.googleworkspace_group_settings.team.who_can_moderate_members == _|_) & true,
	(closedGroup.out.resource.googleworkspace_group_settings.team.allow_external_members == _|_) & true,
]
