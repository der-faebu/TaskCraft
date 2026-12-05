//! A project exported from one TaskCraft and imported into another: workflow, fields, sprints,
//! releases, issues with their history, comments, time, files, links, private issues — and the
//! texts' mentions, issue references and images pointing to what was imported.

mod common;

use common::*;
use reqwest::Method;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};

async fn settle(c: &reqwest::Client, app: &TestApp, id: &str) -> Value {
    for _ in 0..300 {
        let j = get(c, app.url(&format!("/admin/backup-imports/{id}"))).await;
        if !matches!(j["status"].as_str(), Some("checking" | "running")) {
            return j;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    panic!("the import doesn't finish");
}

fn find<'a>(list: &'a Value, key: &str, name: &str) -> &'a Value {
    list.as_array().unwrap().iter().find(|x| x[key] == name).unwrap_or_else(|| panic!("no {name} in {list}"))
}

#[tokio::test]
async fn a_project_moves_to_another_taskcraft() {
    // ---- the source ----
    let a = spawn().await;
    let c = a.setup(false).await;
    let (_max, max_id) = a.user(&c, "Max Member", "max@example.com", "member").await;
    post(&c, a.url("/projects"), json!({"key": "WEB", "name": "Website", "template": "scrum"})).await;
    post(&c, a.url("/projects/WEB/fields"), json!({"name": "Customer tier", "kind": "select", "options": [{"label": "Gold"}, {"label": "Silver"}]})).await;
    let tier = find(&get(&c, a.url("/projects/WEB")).await["fields"], "name", "Customer tier").clone();
    let gold = find(&tier["options"], "label", "Gold")["id"].clone();
    let level = post(&c, a.url("/projects/WEB/security-levels"), json!({"name": "Staff", "minRole": "member"})).await;
    let release = post(&c, a.url("/projects/WEB/versions"), json!({"name": "2.0"})).await;
    let part = post(&c, a.url("/projects/WEB/components"), json!({"name": "Checkout"})).await;
    let sprint = post(&c, a.url("/projects/WEB/sprints"), json!({"name": "Sprint 7"})).await;
    let p = get(&c, a.url("/projects/WEB")).await;
    let done = find(&p["statuses"], "category", "done")["id"].clone();
    let sub = p["types"].as_array().unwrap().iter().find(|t| t["level"] == -1).unwrap()["id"].clone();

    post(&c, a.url("/issues"), json!({"projectKey": "WEB", "title": "Login fails", "priority": "none"})).await;
    let mut custom = serde_json::Map::new();
    custom.insert(tier["id"].as_str().unwrap().into(), gold);
    post(
        &c,
        a.url("/issues"),
        json!({"projectKey": "WEB", "title": "Pay by card", "priority": "high", "assigneeId": max_id, "labels": ["payments"], "custom": custom,
               "versionIds": [release["id"]], "componentIds": [part["id"]], "sprintId": sprint["id"], "storyPoints": 5}),
    )
    .await;
    post(&c, a.url("/issues"), json!({"projectKey": "WEB", "title": "Hidden plans", "securityLevelId": level["id"]})).await;
    post(&c, a.url("/issues"), json!({"projectKey": "WEB", "title": "Find the cause", "typeId": sub, "parentKey": "WEB-2"})).await;
    patch(&c, a.url("/issues/WEB-1"), json!({"statusId": done})).await;
    post(&c, a.url("/issues/WEB-3/links"), json!({"kind": "blocks", "target": "WEB-1"})).await;
    post(&c, a.url("/issues/WEB-2/comments"), json!({"markdown": "Card payments go live next week"})).await;
    post(&c, a.url("/issues/WEB-2/comments"), json!({"markdown": "internal note", "visibility": "members"})).await;
    post(&c, a.url("/issues/WEB-2/worklogs"), json!({"time": "2h", "note": "first try"})).await;
    let form = Form::new().part("file", Part::bytes(b"card terminal manual".to_vec()).file_name("manual.txt"));
    let files: Value = c.post(a.url("/issues/WEB-2/attachments")).multipart(form).send().await.unwrap().json().await.unwrap();
    let file_id = files[0]["id"].as_str().unwrap();
    // a description with a mention, a reference to another issue and the attached image
    let description = json!({"type": "doc", "content": [
        {"type": "paragraph", "content": [
            {"type": "text", "text": "Like "},
            {"type": "mention", "attrs": {"id": "WEB-1", "label": "WEB-1", "mentionSuggestionChar": "#"}},
            {"type": "text", "text": ", ask "},
            {"type": "mention", "attrs": {"id": max_id, "label": "Max Member", "mentionSuggestionChar": "@"}}
        ]},
        {"type": "image", "attrs": {"src": format!("/api/attachments/{file_id}"), "alt": "manual"}}
    ]});
    patch(&c, a.url("/issues/WEB-2"), json!({"description": description})).await;

    // test management travels along: a case that covers an issue, a plan, a run with a result
    post(
        &c,
        a.url("/projects/WEB/tests"),
        json!({"title": "Card payment", "steps": [{"action": "Pay", "expected": "A receipt"}], "labels": ["smoke"], "issues": ["WEB-2"]}),
    )
    .await;
    let plan = post(&c, a.url("/projects/WEB/test-plans"), json!({"name": "Regression", "caseIds": ["WEB-T1"]})).await;
    let run = post(&c, a.url("/projects/WEB/test-runs"), json!({"planId": plan["id"], "environment": "Staging"})).await;
    let rc = get(&c, a.url(&format!("/test-runs/{}", run["id"].as_str().unwrap()))).await["cases"][0]["id"].as_str().unwrap().to_string();
    assert_eq!(send(&c, Method::PUT, a.url(&format!("/test-run-cases/{rc}")), json!({"result": "passed"})).await.0, 200);

    // only workspace admins export (private issues, restricted comments, e-mail addresses)
    let (member, _) = a.user(&c, "Mia", "mia@example.com", "member").await;
    assert_eq!(member.get(a.url("/projects/WEB/export")).send().await.unwrap().status(), 403);
    let r = c.get(a.url("/projects/WEB/export")).send().await.unwrap();
    assert_eq!(r.status(), 200);
    assert!(r.headers()["content-disposition"].to_str().unwrap().contains("WEB-"), "{:?}", r.headers());
    let zip = r.bytes().await.unwrap().to_vec();
    assert_eq!(&zip[..4], b"PK\x03\x04");

    // ---- the target: another TaskCraft, where the owner has the same address ----
    let b = spawn().await;
    let o = b.setup(false).await;
    let upload = |body: Vec<u8>| {
        o.post(b.url("/admin/backup-imports")).query(&[("name", "WEB.taskcraft.zip")]).header("content-type", "application/zip").body(body).send()
    };
    let job: Value = upload(zip.clone()).await.unwrap().json().await.unwrap();
    let id = job["id"].as_str().unwrap().to_string();
    let job = settle(&o, &b, &id).await;
    assert_eq!(job["status"], "checked", "{job}");
    assert_eq!(job["source"], "taskcraft");
    let web = find(&job["summary"]["projects"], "key", "WEB");
    assert_eq!(web["issues"], 4, "{web}");
    assert_eq!(web["attachments"], 1);
    let (st, body) =
        send(&o, Method::POST, b.url(&format!("/admin/backup-imports/{id}/run")), json!({"projects": {"WEB": {"action": "new", "key": "SITE"}}})).await;
    assert_eq!(st, 202, "{body}");
    let job = settle(&o, &b, &id).await;
    assert_eq!(job["status"], "done", "{job}");

    let pay = get(&o, b.url("/issues/SITE-2")).await;
    assert_eq!(pay["title"], "Pay by card");
    let tests = get(&o, b.url("/issues/SITE-2/tests")).await;
    assert_eq!((tests["tests"][0]["key"].as_str(), tests["tests"][0]["lastResult"].as_str()), (Some("SITE-T1"), Some("passed")), "{tests}");
    assert_eq!(get(&o, b.url("/projects/SITE/test-plans")).await["plans"][0]["caseCount"], 1);
    let runs = get(&o, b.url("/projects/SITE/test-runs")).await;
    assert_eq!((runs[0]["environment"].as_str(), runs[0]["counts"]["passed"].as_i64()), (Some("Staging"), Some(1)));
    assert_eq!(get(&o, b.url("/issues/WEB-2")).await["key"], "SITE-2", "the old key works");
    assert_eq!(pay["priority"], "high");
    assert_eq!(get(&o, b.url("/issues/SITE-1")).await["priority"], "none");
    assert_eq!(get(&o, b.url("/issues/SITE-1")).await["status"]["category"], "done");
    assert_eq!(pay["labels"], json!(["payments"]));
    assert_eq!(pay["storyPoints"], 5.0);
    assert_eq!(pay["sprint"]["name"], "Sprint 7");
    assert_eq!(pay["assignee"]["name"], "Max Member");
    let max_here: String = sqlx::query_scalar("SELECT id::text FROM users WHERE email = 'max@example.com'").fetch_one(&b.state.db).await.unwrap();
    assert_eq!(pay["assignee"]["id"], max_here.as_str(), "people by e-mail (invited here)");
    assert_eq!(pay["versions"][0]["name"], "2.0");
    assert_eq!(pay["components"][0]["name"], "Checkout");
    let target = get(&o, b.url("/projects/SITE")).await;
    let tier_here = find(&target["fields"], "name", "Customer tier");
    let gold_here = find(&tier_here["options"], "label", "Gold")["id"].clone();
    assert_eq!(pay["custom"][tier_here["id"].as_str().unwrap()], gold_here);
    // texts: the mention, the reference and the image point to what's here now
    let d = pay["description"].to_string();
    assert!(d.contains("\"SITE-1\""), "{d}");
    assert!(d.contains(&max_here), "{d}");
    let file_here = pay["attachments"][0]["id"].as_str().unwrap().to_string();
    assert!(d.contains(&format!("/api/attachments/{file_here}")), "{d}");
    let bytes = o.get(b.url(&format!("/attachments/{file_here}"))).send().await.unwrap().bytes().await.unwrap();
    assert_eq!(&bytes[..], b"card terminal manual");
    // comments (the restricted one stays restricted), time, links, sub-tasks, private issues
    let comments = get(&o, b.url("/issues/SITE-2/comments")).await;
    let comments = comments.as_array().unwrap();
    assert_eq!(comments.len(), 2);
    assert!(comments.iter().any(|c| c["visibility"] == "members"), "{comments:?}");
    let logs = get(&o, b.url("/issues/SITE-2/worklogs")).await;
    assert_eq!(logs.as_array().unwrap().len(), 1);
    assert_eq!(logs[0]["minutes"], 120);
    let blocked = get(&o, b.url("/issues/SITE-1")).await;
    assert!(blocked["links"].to_string().contains("SITE-3"), "{}", blocked["links"]);
    assert_eq!(get(&o, b.url("/issues/SITE-4")).await["parent"]["key"], "SITE-2");
    assert_eq!(get(&o, b.url("/issues/SITE-3")).await["security"]["name"], "Staff");
    // the history the reports replay came along
    let status_changes: i64 = sqlx::query_scalar("SELECT count(*) FROM issue_events WHERE field = 'status'").fetch_one(&b.state.db).await.unwrap();
    assert!(status_changes >= 1);

    // the same export again: what's there already is skipped
    let zip_again = zip.clone();
    let job: Value = upload(zip).await.unwrap().json().await.unwrap();
    let id = job["id"].as_str().unwrap().to_string();
    let job = settle(&o, &b, &id).await;
    assert_eq!(find(&job["summary"]["projects"], "key", "WEB")["imported"], 4, "{job}");

    // back into the workspace it came from: the check says it would be a copy
    let r = c.post(a.url("/admin/backup-imports")).header("content-type", "application/zip").body(zip_again).send().await.unwrap();
    let job: Value = r.json().await.unwrap();
    let job = settle(&c, &a, job["id"].as_str().unwrap()).await;
    assert!(job["summary"]["warnings"].to_string().contains("export-from-here"), "{job}");
}

fn names(list: &Value) -> Vec<String> {
    list.as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect()
}

/// A project with a workflow, types and fields of its own (and none of its issues using them).
async fn configured(c: &reqwest::Client, app: &TestApp) -> Value {
    post(c, app.url("/projects"), json!({"key": "OPS", "name": "Operations", "template": "kanban"})).await;
    post(c, app.url("/projects/OPS/statuses"), json!({"name": "Waiting for vendor", "category": "in_progress"})).await;
    post(c, app.url("/projects/OPS/types"), json!({"name": "Incident", "level": 0})).await;
    post(c, app.url("/projects/OPS/fields"), json!({"name": "Site", "kind": "select", "options": [{"label": "Zurich"}, {"label": "Bern"}]})).await;
    post(c, app.url("/projects/OPS/versions"), json!({"name": "Q1"})).await;
    post(c, app.url("/projects/OPS/components"), json!({"name": "Network"})).await;
    let p = get(c, app.url("/projects/OPS")).await;
    let todo = find(&p["statuses"], "name", "Backlog")["id"].clone();
    let waiting = find(&p["statuses"], "name", "Waiting for vendor")["id"].clone();
    let (st, body) = send(
        c,
        Method::PUT,
        app.url("/projects/OPS/transitions"),
        json!({"workflow": "restricted", "transitions": [{"from": todo, "to": waiting}, {"from": waiting, "to": todo}]}),
    )
    .await;
    assert_eq!(st, 204, "{body}");
    patch(c, app.url("/projects/OPS"), json!({"settings": {"estimation": "hours"}})).await;
    post(c, app.url("/issues"), json!({"projectKey": "OPS", "title": "Router down"})).await;
    post(c, app.url("/issues/OPS-1/comments"), json!({"markdown": "Called the vendor"})).await;
    get(c, app.url("/projects/OPS")).await
}

fn same_config(a: &Value, b: &Value) {
    assert_eq!(names(&a["statuses"]), names(&b["statuses"]), "the workflow in its order");
    let mut ta = names(&a["types"]);
    let mut tb = names(&b["types"]);
    ta.sort();
    tb.sort();
    assert_eq!(ta, tb);
    assert!(names(&b["fields"]).contains(&"Site".to_string()), "{}", b["fields"]);
    let options: Vec<&str> = find(&b["fields"], "name", "Site")["options"].as_array().unwrap().iter().filter_map(|o| o["label"].as_str()).collect();
    assert_eq!(options, ["Zurich", "Bern"]);
    assert_eq!(b["transitions"].as_array().unwrap().len(), a["transitions"].as_array().unwrap().len(), "{}", b["transitions"]);
    assert_eq!(b["settings"]["workflow"], "restricted");
    assert_eq!(b["settings"]["estimation"], "hours");
}

#[tokio::test]
async fn a_project_is_cloned_with_or_without_its_issues() {
    let a = spawn().await;
    let c = a.setup(false).await;
    let ops = configured(&c, &a).await;

    // only project admins clone
    let (member, _) = a.user(&c, "Mia", "mia@example.com", "member").await;
    let (st, _) = send(&member, Method::POST, a.url("/projects/OPS/clone"), json!({"key": "OPS2", "name": "Copy"})).await;
    assert!(st == 403 || st == 404, "{st}");
    let (st, _) = send(&c, Method::POST, a.url("/projects/OPS/clone"), json!({"key": "OPS", "name": "Copy"})).await;
    assert_eq!(st, 409, "the key is taken");

    // the configuration only
    let (st, body) = send(&c, Method::POST, a.url("/projects/OPS/clone"), json!({"key": "TPL", "name": "Ops template"})).await;
    assert_eq!(st, 201, "{body}");
    assert_eq!(body["issues"], 0);
    let tpl = get(&c, a.url("/projects/TPL")).await;
    assert_eq!(tpl["name"], "Ops template");
    same_config(&ops, &tpl);
    assert_eq!(names(&tpl["versions"]), ["Q1"]);
    assert_eq!(names(&tpl["components"]), ["Network"]);
    let issues: i64 =
        sqlx::query_scalar("SELECT count(*) FROM issues i JOIN projects p ON p.id = i.project_id WHERE p.key = 'TPL'").fetch_one(&a.state.db).await.unwrap();
    assert_eq!(issues, 0);

    // with the issues: copies, the originals untouched
    let (st, body) = send(&c, Method::POST, a.url("/projects/OPS/clone"), json!({"key": "COPY", "name": "Ops copy", "issues": true})).await;
    assert_eq!(st, 201, "{body}");
    assert_eq!(body["issues"], 1);
    same_config(&ops, &get(&c, a.url("/projects/COPY")).await);
    let copy = get(&c, a.url("/issues/COPY-1")).await;
    assert_eq!(copy["title"], "Router down");
    assert_eq!(get(&c, a.url("/issues/COPY-1/comments")).await.as_array().unwrap().len(), 1);
    assert_eq!(get(&c, a.url("/issues/OPS-1")).await["key"], "OPS-1", "the original keeps its key");
    let people: i64 = sqlx::query_scalar("SELECT count(*) FROM users").fetch_one(&a.state.db).await.unwrap();
    assert_eq!(people, 2, "nobody new");
}

#[tokio::test]
async fn an_empty_export_brings_its_workflow() {
    let a = spawn().await;
    let c = a.setup(false).await;
    configured(&c, &a).await;
    send(&c, Method::DELETE, a.url("/issues/OPS-1"), json!({})).await;
    let ops = get(&c, a.url("/projects/OPS")).await;
    let zip = c.get(a.url("/projects/OPS/export")).send().await.unwrap().bytes().await.unwrap().to_vec();

    let b = spawn().await;
    let o = b.setup(false).await;
    let job: Value = o.post(b.url("/admin/backup-imports")).header("content-type", "application/zip").body(zip).send().await.unwrap().json().await.unwrap();
    let id = job["id"].as_str().unwrap().to_string();
    assert_eq!(settle(&o, &b, &id).await["status"], "checked");
    let (st, body) =
        send(&o, Method::POST, b.url(&format!("/admin/backup-imports/{id}/run")), json!({"projects": {"OPS": {"action": "new", "key": "OPS"}}})).await;
    assert_eq!(st, 202, "{body}");
    assert_eq!(settle(&o, &b, &id).await["status"], "done");
    same_config(&ops, &get(&o, b.url("/projects/OPS")).await);
}
