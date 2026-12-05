@if(test)

package google

let job = #CloudRunJob & {
	in: {
		name:           "example"
		project:        "test-project"
		location:       "us-central1"
		image:          "example/image"
		serviceAccount: "runtime@test-project.iam.gserviceaccount.com"
		secretEnv:      [{name: "TOKEN", secret: "sync-token"}]
		invokers: scheduler: "serviceAccount:scheduler@test-project.iam.gserviceaccount.com"
	}
}

let hourlySchedule = #CloudScheduleJob & {
	in: {
		resourceName: "example-hourly"
		project:      job.in.project
		location:     job.in.location
		schedule:     "0 * * * *"
		http: {
			uri:                 job.runURI
			oauthServiceAccount: "scheduler@test-project.iam.gserviceaccount.com"
		}
		#dependsOn: [job.refs.invokers.scheduler]
	}
}

let tokenEnv = job.out.resource.google_cloud_run_v2_job.example.template.template.containers[0].env[0]
let invoker = job.out.resource.google_cloud_run_v2_job_iam_member["example-scheduler"]
let trigger = hourlySchedule.out.resource.google_cloud_scheduler_job["example-hourly"]

cloudRunJobResults: [
	(job.in.resourceName == "example") & true,
	(trigger.name == "example-hourly") & true,
	(tokenEnv.value_source.secret_key_ref == {secret: "sync-token", version: "latest"}) & true,
	(invoker.name == "${google_cloud_run_v2_job.example.name}") & true,
	(invoker.member == "serviceAccount:\(trigger.http_target.oauth_token.service_account_email)") & true,
	(trigger.#dependsOn == ["google_cloud_run_v2_job_iam_member.example-scheduler"]) & true,
	(trigger.http_target.uri == "https://run.googleapis.com/v2/projects/test-project/locations/us-central1/jobs/${google_cloud_run_v2_job.example.name}:run") & true,
	(trigger.http_target.http_method == "POST") & true,
]

let renamedJob = job & {in: resourceName: "example_state"}
let renamedSchedule = hourlySchedule & {in: name: "example-timer"}

jobNamingResults: [
	(renamedJob.refs.job == "google_cloud_run_v2_job.example_state") & true,
	(renamedJob.out.resource.google_cloud_run_v2_job.example_state.name == "example") & true,
	(renamedSchedule.ref == "google_cloud_scheduler_job.example-hourly") & true,
	(renamedSchedule.out.resource.google_cloud_scheduler_job["example-hourly"].name == "example-timer") & true,
]

cronScheduleResults: [
	((_#CronSchedule & "*/2 0-12/2 1,15 JAN,MAR MON-FRI") == "*/2 0-12/2 1,15 JAN,MAR MON-FRI") & true,
	((_#CronSchedule & "60 * * * *") == _|_) & true,
	((_#CronSchedule & "0 24 * * *") == _|_) & true,
	((_#CronSchedule & "0 * * *") == _|_) & true,
	((_#CronSchedule & "*/0 * * * *") == _|_) & true,
]

let publicSchedule = #CloudScheduleJob & {
	in: {
		name:     "public-check"
		project:  "test-project"
		location: "us-central1"
		schedule: "0 12 * * MON"
		http:     {uri: "https://example.com/status", method: "GET"}
	}
}
let publicTarget = publicSchedule.out.resource.google_cloud_scheduler_job["public-check"].http_target

cloudScheduleHTTPResults: [
	(publicSchedule.in.resourceName == "public-check") & true,
	(publicTarget.http_method == "GET") & true,
	(publicTarget.oauth_token == _|_) & true,
	((#CloudScheduleJob.in.http & {uri: "tcp://example.com", method: "GET"}) == _|_) & true,
	((#CloudScheduleJob.in.http & {uri: "https://example.com", method: "INVALID"}) == _|_) & true,
]
