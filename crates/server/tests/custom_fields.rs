//! Custom fields of the whole workspace, sharing a project's field with all projects, and custom
//! field values in CSV / Excel exports.

mod common;

use common::*;
use reqwest::Method;
use serde_json::{Value, json};

fn field<'a>(project: &'a Value, name: &str) -> &'a Value {
    project["fields"].as_array().unwrap().iter().find(|f| f["name"] == name).unwrap_or_else(|| panic!("no field {name} in {project}"))
}

#[tokio::test]
async fn workspace_fields_are_shared_merged_and_exported() {
    let app = spawn().await;
    let admin = app.setup(false).await;
    for (key, name) in [("ONE", "One"), ("TWO", "Two"), ("THR", "Three")] {
        post(&admin, app.url("/projects"), json!({"key": key, "name": name, "template": "kanban"})).await;
    }
    let (mia, mia_id) = app.user(&admin, "Mia Member", "mia@example.com", "member").await;
    send(&admin, Method::PUT, app.url("/projects/ONE/members"), json!([{"subjectType": "user", "subjectId": mia_id, "role": "admin"}])).await;

    // a field of all projects: workspace admins only
    let body = json!({"name": "Customer", "kind": "text", "shared": true});
    assert_eq!(send(&mia, Method::POST, app.url("/projects/ONE/fields"), body.clone()).await.0, 403);
    let (st, created) = send(&admin, Method::POST, app.url("/projects/ONE/fields"), body).await;
    assert_eq!(st, 201, "{created}");
    let customer = created["id"].as_str().unwrap().to_string();
    for key in ["ONE", "TWO", "THR"] {
        let p = get(&admin, app.url(&format!("/projects/{key}"))).await;
        assert_eq!(field(&p, "Customer")["shared"], true);
        assert_eq!(field(&p, "Customer")["id"], customer.as_str());
    }
    // no project field may take its name, and a project admin can't change it
    let (st, _) = send(&admin, Method::POST, app.url("/projects/TWO/fields"), json!({"name": "customer", "kind": "text"})).await;
    assert_eq!(st, 400);
    assert_eq!(send(&mia, Method::PATCH, app.url(&format!("/fields/{customer}")), json!({"description": "x"})).await.0, 403);

    // the same project field (a choice) in two projects, with partly the same options
    let opts = |labels: &[&str]| json!(labels.iter().map(|l| json!({"label": l})).collect::<Vec<_>>());
    let (_, a) =
        send(&admin, Method::POST, app.url("/projects/ONE/fields"), json!({"name": "Module", "kind": "select", "options": opts(&["Billing", "Login"])})).await;
    let (_, b) =
        send(&admin, Method::POST, app.url("/projects/TWO/fields"), json!({"name": "module", "kind": "select", "options": opts(&["login", "Reports"])})).await;
    let (a, b) = (a["id"].as_str().unwrap().to_string(), b["id"].as_str().unwrap().to_string());
    let option = |key: &str, id: &str, label: &str| {
        let (c, url, id, label) = (admin.clone(), app.url(&format!("/projects/{key}")), id.to_string(), label.to_string());
        async move {
            let p: Value = c.get(url).send().await.unwrap().json().await.unwrap();
            let f = p["fields"].as_array().unwrap().iter().find(|f| f["id"] == id.as_str()).unwrap().clone();
            f["options"].as_array().unwrap().iter().find(|o| o["label"].as_str().unwrap().eq_ignore_ascii_case(&label)).unwrap()["id"]
                .as_str()
                .unwrap()
                .to_string()
        }
    };
    let issue = |key: &str, title: &str, custom: Value| {
        let (c, url) = (admin.clone(), app.url("/issues"));
        let (key, title) = (key.to_string(), title.to_string());
        async move {
            let k = post(&c, url.clone(), json!({"projectKey": key, "title": title})).await["key"].as_str().unwrap().to_string();
            let (st, v) = send(&c, Method::PATCH, format!("{url}/{k}"), json!({"custom": custom})).await;
            assert_eq!(st, 200, "{v}");
            k
        }
    };
    issue("ONE", "Invoice wrong", json!({customer.as_str(): "Acme", a.as_str(): option("ONE", &a, "Billing").await})).await;
    issue("TWO", "Cannot log in", json!({customer.as_str(): "Globex", b.as_str(): option("TWO", &b, "Login").await})).await;
    issue("TWO", "Slow report", json!({b.as_str(): option("TWO", &b, "Reports").await})).await;

    // TWO's service desk form shows its field
    let (st, v) =
        send(&admin, Method::PUT, app.url("/projects/TWO/portal"), json!({"form": {"enabled": true, "title": "Help", "custom": [{"id": b.as_str()}]}})).await;
    assert!(st < 300, "{st} {v}");

    // sharing ONE's field takes TWO's along: one field, values kept, options merged by label
    assert_eq!(send(&mia, Method::POST, app.url(&format!("/fields/{a}/share")), json!({})).await.0, 403);
    let (st, r) = send(&admin, Method::POST, app.url(&format!("/fields/{a}/share")), json!({})).await;
    assert_eq!((st, r["merged"].as_i64()), (200, Some(1)), "{r}");
    let three = get(&admin, app.url("/projects/THR")).await;
    let module = field(&three, "Module");
    assert_eq!((module["id"].as_str(), module["shared"].as_bool()), (Some(a.as_str()), Some(true)));
    let labels: Vec<&str> = module["options"].as_array().unwrap().iter().map(|o| o["label"].as_str().unwrap()).collect();
    assert_eq!(labels, ["Billing", "Login", "Reports"]);
    let two = get(&admin, app.url("/projects/TWO")).await;
    assert_eq!(two["fields"].as_array().unwrap().iter().filter(|f| f["name"].as_str().unwrap().eq_ignore_ascii_case("module")).count(), 1);

    let form = get(&admin, app.url("/projects/TWO")).await;
    assert_eq!(form["settings"]["portal"]["form"]["custom"][0]["id"], a.as_str(), "the form shows the shared field: {}", form["settings"]);

    let titles = |q: &str| {
        let (c, url, q) = (admin.clone(), app.url("/search"), q.to_string());
        async move {
            let v: Value = c.get(url).query(&[("q", q.as_str())]).send().await.unwrap().json().await.unwrap();
            let mut t: Vec<String> = v["issues"].as_array().unwrap_or_else(|| panic!("{v}")).iter().map(|i| i["title"].as_str().unwrap().to_string()).collect();
            t.sort();
            t
        }
    };
    assert_eq!(titles("Module = Login").await, ["Cannot log in"]);
    assert_eq!(titles("Module in (Billing, Reports)").await, ["Invoice wrong", "Slow report"]);
    assert_eq!(titles(r#"Customer ~ "Acme""#).await, ["Invoice wrong"]);

    // exports: a column per field, values by label
    let csv = admin.get(app.url("/search.csv")).query(&[("q", "project in (ONE, TWO) order by key")]).send().await.unwrap().text().await.unwrap();
    let mut rows = csv::Reader::from_reader(csv.as_bytes());
    let headers: Vec<String> = rows.headers().unwrap().iter().map(str::to_string).collect();
    let col = |n: &str| headers.iter().position(|h| h == n).unwrap_or_else(|| panic!("no column {n} in {headers:?}"));
    let (ci, cc, cm) = (col("Title"), col("Customer"), col("Module"));
    let mut got: Vec<(String, String, String)> =
        rows.records().map(|r| r.unwrap()).map(|r| (r[ci].to_string(), r[cc].to_string(), r[cm].to_string())).collect();
    got.sort();
    assert_eq!(
        got,
        [
            ("Cannot log in".into(), "Globex".into(), "Login".into()),
            ("Invoice wrong".into(), "Acme".into(), "Billing".into()),
            ("Slow report".into(), String::new(), "Reports".into())
        ]
    );
    let res = admin.get(app.url("/search.xlsx")).query(&[("q", "project in (ONE, TWO)")]).send().await.unwrap();
    assert_eq!(res.status(), 200);

    // deleting the shared field removes its values everywhere
    assert_eq!(send(&admin, Method::DELETE, app.url(&format!("/fields/{customer}")), json!({})).await.0, 204);
    let csv = admin.get(app.url("/search.csv")).query(&[("q", "project in (ONE, TWO)")]).send().await.unwrap().text().await.unwrap();
    assert!(!csv.lines().next().unwrap().contains("Customer"), "{csv}");
    assert!(get(&admin, app.url("/projects/THR")).await["fields"].as_array().unwrap().iter().all(|f| f["name"] != "Customer"));
}
