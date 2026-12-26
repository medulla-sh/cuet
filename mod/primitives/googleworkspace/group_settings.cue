package googleworkspace

import T "github.com/medulla-sh/cuet"

#GroupSettings: {
	in: {
		name:                      string & !=""
		email:                     string & !=""
		whoCanPostMessage:         "ANYONE_CAN_POST" | "ALL_IN_DOMAIN_CAN_POST" | "ALL_MEMBERS_CAN_POST" | "ALL_MANAGERS_CAN_POST" | "ALL_OWNERS_CAN_POST" | "NONE_CAN_POST"
		whoCanJoin?:               "INVITED_CAN_JOIN" | "CAN_REQUEST_TO_JOIN" | "ALL_IN_DOMAIN_CAN_JOIN" | "ANYONE_CAN_JOIN"
		whoCanViewGroup?:          "ANYONE_CAN_VIEW" | "ALL_IN_DOMAIN_CAN_VIEW" | "ALL_MEMBERS_CAN_VIEW" | "ALL_MANAGERS_CAN_VIEW" | "ALL_OWNERS_CAN_VIEW"
		whoCanViewMembership?:     "ALL_IN_DOMAIN_CAN_VIEW" | "ALL_MEMBERS_CAN_VIEW" | "ALL_MANAGERS_CAN_VIEW" | "ALL_OWNERS_CAN_VIEW"
		whoCanDiscoverGroup?:      "ANYONE_CAN_DISCOVER" | "ALL_IN_DOMAIN_CAN_DISCOVER" | "ALL_MEMBERS_CAN_DISCOVER"
		allowExternalMembers?:     bool
		enableCollaborativeInbox?: bool
		isArchived?:               bool
		messageModerationLevel?:   "MODERATE_ALL_MESSAGES" | "MODERATE_NON_MEMBERS" | "MODERATE_NEW_MEMBERS" | "MODERATE_NONE"
		spamModerationLevel?:      "ALLOW" | "MODERATE" | "SILENTLY_MODERATE" | "REJECT"
		primaryLanguage?:          string
		whoCanAssistContent?:      "ALL_MEMBERS" | "OWNERS_AND_MANAGERS" | "MANAGERS_ONLY" | "OWNERS_ONLY" | "NONE"
		whoCanModerateContent?:    "ALL_MEMBERS" | "OWNERS_AND_MANAGERS" | "OWNERS_ONLY" | "NONE"
		whoCanModerateMembers?:    "ALL_MEMBERS" | "OWNERS_AND_MANAGERS" | "OWNERS_ONLY" | "NONE"
	}

	ref: "googleworkspace_group_settings.\(in.name)"
	out: T.#TerraformInput & {
		resource: googleworkspace_group_settings: (in.name): {
			email:                in.email
			who_can_post_message: in.whoCanPostMessage
			// Google requires archive-only mode to reject all posts.
			if in.whoCanPostMessage == "NONE_CAN_POST" {
				archive_only: true
			}
			if in.whoCanJoin != _|_ {who_can_join: in.whoCanJoin}
			if in.whoCanViewGroup != _|_ {who_can_view_group: in.whoCanViewGroup}
			if in.whoCanViewMembership != _|_ {who_can_view_membership: in.whoCanViewMembership}
			if in.whoCanDiscoverGroup != _|_ {who_can_discover_group: in.whoCanDiscoverGroup}
			if in.allowExternalMembers != _|_ {allow_external_members: in.allowExternalMembers}
			if in.enableCollaborativeInbox != _|_ {enable_collaborative_inbox: in.enableCollaborativeInbox}
			if in.isArchived != _|_ {is_archived: in.isArchived}
			if in.messageModerationLevel != _|_ {message_moderation_level: in.messageModerationLevel}
			if in.spamModerationLevel != _|_ {spam_moderation_level: in.spamModerationLevel}
			if in.primaryLanguage != _|_ {primary_language: in.primaryLanguage}
			if in.whoCanAssistContent != _|_ {who_can_assist_content: in.whoCanAssistContent}
			if in.whoCanModerateContent != _|_ {who_can_moderate_content: in.whoCanModerateContent}
			if in.whoCanModerateMembers != _|_ {who_can_moderate_members: in.whoCanModerateMembers}
		}
	}
}
