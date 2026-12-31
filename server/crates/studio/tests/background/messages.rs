//! A message to a job that works is read although the server dies.

use super::agents::text;
use super::goals::*;
use super::*;

/// "tea 12345".
const TEA: &str = "dGVhIDEyMzQ1";

/// The prompts that the job's engines got.
fn prompts(office: &Office) -> Vec<String> {
    let log = std::fs::read_to_string(office.desk.home.path().join("prompts")).unwrap_or_default();
    log.lines()
        .filter(|line| line.contains("Issue: a"))
        .map(str::to_owned)
        .collect()
}

/// A goal whose one job is at work, and the id of that job.
async fn working(steps: Vec<Value>) -> (Office, String, String) {
    let office = office(json!({ "Kai": [steps] }), json!({})).await;
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let goal = office.started(jobs, json!({})).await;
    office.until_wrote(&goal, "a", "working;").await;
    let job = id(job(&office.read(&goal).await, "a").expect("job"));
    (office, goal, job)
}

async fn say(office: &Office, job: &str, body: Value) {
    made(&office.desk, &format!("/issues/{job}/comments"), body).await;
}

/// The job went on once with what was said, and the turn that was told it finished the task.
async fn read_once(office: &Office, goal: &str, job: &str, words: &str) {
    let now = office.at_rest(goal).await;
    assert_eq!(
        (&now["status"], statuses(&now), &now["issues"][0]["attempt"]),
        (&json!("review"), vec!["done"], &json!(2)),
        "{now}"
    );
    let told = prompts(office);
    assert_eq!(told.len(), 2, "{told:?}");
    assert!(
        !told[0].contains(words) && told[1].contains(words),
        "{told:?}"
    );
    let notes = office.desk.get(&format!("/issues/{job}/comments")).await;
    assert!(notes["items"][0]["read_at"].is_string(), "{notes}");
}

#[tokio::test]
async fn a_message_that_waits_over_a_crash_is_read_once() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = home.path().join("gate");
    let steps = vec![text("working;"), wait_for(&gate), report(json!({}))];
    let (mut office, goal, job) = working(steps).await;
    say(&office, &job, json!({"body":"Also this"})).await;
    office.desk.crash().await;
    open(&gate);
    office.desk.back().await;
    read_once(&office, &goal, &job, "- user: Also this").await;
}

#[tokio::test]
async fn files_that_wait_over_a_crash_are_there_and_read_once() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = home.path().join("gate");
    let steps = vec![text("working;"), wait_for(&gate), report(json!({}))];
    let (mut office, goal, job) = working(steps).await;
    let file = json!({"name":"tea.txt","kind":"file","files":[{"path":"tea.txt","data":TEA}]});
    say(&office, &job, json!({ "attachments": [file] })).await;
    office.desk.crash().await;
    open(&gate);
    office.desk.back().await;
    read_once(&office, &goal, &job, "(files: tea.txt in 0/)").await;
    assert!(prompts(&office)[1].contains("tea 12345"));
}

#[tokio::test]
async fn a_stop_that_was_asked_for_before_a_crash_goes_on_with_the_message() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = home.path().join("gate");
    // The engine does not look up while it waits, so its answer to the stop reaches the next server.
    let steps = vec![
        text("working;"),
        wait_for(&gate),
        json!({"stop":"cancelled"}),
    ];
    let (mut office, goal, job) = working(steps).await;
    // The end of the stopped turn takes long to save, so the server dies before it is saved.
    office.slow("NEW.kind='issue' AND json_extract(NEW.data,'$.status')='todo'");
    say(&office, &job, json!({"body":"Stop that","interrupt":true})).await;
    office.desk.crash().await;
    let open_turns = "SELECT count(*) FROM messages WHERE json_extract(data,'$.state')='streaming'";
    assert_eq!(office.query(open_turns), "1", "the end was not saved");
    sql(office.desk.home.path(), "DROP TRIGGER slow");
    let turns = json!({"Kai":[[report(json!({}))]]});
    std::fs::write(
        office.desk.home.path().join("turns.json"),
        turns.to_string(),
    )
    .expect("turns");
    office.desk.back().await;
    open(&gate);
    read_once(&office, &goal, &job, "- user: Stop that").await;
}
