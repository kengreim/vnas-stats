use super::{models::Highlight, router};
use crate::{
    state::Db,
    v1::session::{self, AuthUser},
};
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode, header},
};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use tower::ServiceExt;
use tower_sessions::{MemoryStore, Session};
use uuid::Uuid;

async fn send(
    app: &Router,
    request: Request<Body>,
    cid: Option<u32>,
    expected: StatusCode,
) -> Value {
    let session = Session::new(None, Arc::new(MemoryStore::default()), None);
    if let Some(cid) = cid {
        session::insert_user(&session, AuthUser { cid })
            .await
            .unwrap();
    }
    let mut request = request;
    let private = ["/me", "/preview/", "/share/"]
        .iter()
        .any(|s| request.uri().path().contains(s));
    request.extensions_mut().insert(session);
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), expected);
    if private {
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
    }
    let bytes = to_bytes(response.into_body(), 4_000_000).await.unwrap();
    if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

async fn get(app: &Router, path: &str, cid: Option<u32>, expected: StatusCode) -> Value {
    send(
        app,
        Request::get(path).body(Body::empty()).unwrap(),
        cid,
        expected,
    )
    .await
}

#[tokio::test]
async fn anonymous_personal_requests_stop_before_any_db_access() {
    let pool = PgPool::connect_lazy("postgres://localhost/unused").unwrap();
    let app = router().with_state(Db { pool });
    get(&app, "/2026/me?cid=123", None, StatusCode::UNAUTHORIZED).await;
}

#[test]
fn highlight_handles_short_visits_ties_and_missing_mapping() {
    let mut stats = json!({"activity":{"activeDays":1}});
    assert_eq!(Highlight::select(&stats), Highlight::ShortVisit);
    stats["activity"]["activeDays"] = json!(2);
    assert_eq!(Highlight::select(&stats), Highlight::Activity);
    stats["biggestCrew"] = json!({"count":1, "matchedArtccPeak":true});
    assert_eq!(Highlight::select(&stats), Highlight::Solo);
    stats["biggestCrew"]["count"] = json!(5);
    assert_eq!(Highlight::select(&stats), Highlight::ArtccPeak);
    stats["biggestCrew"]["matchedArtccPeak"] = json!(false);
    assert_eq!(Highlight::select(&stats), Highlight::BiggestCrew);
}

#[tokio::test]
#[ignore = "requires an unpublished Unwrapped development snapshot"]
async fn preview_is_pinned_and_sessions_are_isolated() -> anyhow::Result<()> {
    let pool = PgPool::connect(&std::env::var("VNAS_STATS__POSTGRES__CONNECTION_STRING")?).await?;
    let (id, year): (Uuid, i32) = sqlx::query_as(
        "SELECT report_id,year FROM unwrapped.reports r WHERE validated_at IS NULL
         AND NOT EXISTS (SELECT 1 FROM unwrapped.publications p WHERE p.year=r.year)
         ORDER BY generated_at DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await?;
    let rows: Vec<(i32, Value)> = sqlx::query_as(
        "SELECT cid,payload FROM unwrapped.controller_stats WHERE report_id=$1
         ORDER BY (payload#>>'{activity,totalSeconds}')::numeric DESC,cid LIMIT 2",
    )
    .bind(id)
    .fetch_all(&pool)
    .await?;
    let app = Router::new()
        .nest(
            "/v1/unwrapped",
            router::public_routes().nest("/preview", router::preview(id)),
        )
        .with_state(Db { pool: pool.clone() });
    let base = "/v1/unwrapped";
    let years = get(&app, &format!("{base}/years"), None, StatusCode::OK).await;
    assert!(
        years
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["year"] != year)
    );
    for route in ["artccs", "vnas", "artccs/ZOA", "me"] {
        get(
            &app,
            &format!("{base}/{year}/{route}?reportId={id}"),
            Some(rows[0].0 as u32),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    let preview = format!("{base}/preview/{year}");
    get(
        &app,
        &format!("{base}/preview/{}/vnas", year + 1),
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
    let directory = get(&app, &format!("{preview}/artccs"), None, StatusCode::OK).await;
    assert_eq!(directory["report"]["preview"], true);
    let first = directory["artccs"][0]["id"].as_str().unwrap();
    let area = get(
        &app,
        &format!("{preview}/artccs/{first}"),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(area["id"], first);
    assert!(area["stats"]["controllerCount"].is_number());
    get(
        &app,
        &format!("{preview}/artccs/unknown"),
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
    let network = get(&app, &format!("{preview}/vnas"), None, StatusCode::OK).await;
    assert_eq!(network["report"]["reportId"], id.to_string());
    assert_eq!(
        network["artccs"].as_array().unwrap().len(),
        directory["artccs"].as_array().unwrap().len()
    );
    let parts = network["artccs"].as_array().unwrap();
    if parts.iter().all(|a| a["totalSeconds"].is_number()) {
        let total = parts
            .iter()
            .map(|a| a["totalSeconds"].as_f64().unwrap())
            .sum::<f64>()
            + network["unattributedSeconds"].as_f64().unwrap();
        assert!(
            (total
                - network["stats"]["activity"]["totalSeconds"]
                    .as_f64()
                    .unwrap())
            .abs()
                < 0.001
        );
        let peak = parts
            .iter()
            .map(|a| a["controllersAtNetworkPeak"].as_i64().unwrap())
            .sum::<i64>()
            + network["unattributedAtNetworkPeak"].as_i64().unwrap();
        assert_eq!(network["stats"]["peak"]["count"], peak);
    }
    for result in [&area, &network] {
        let text = result.to_string();
        for key in [
            "\"cid\"",
            "\"sessionStart\"",
            "\"firstCallsign\"",
            "\"firstAt\"",
            "\"biggestCrew\"",
        ] {
            assert!(!text.contains(key));
        }
    }
    for (cid, expected) in &rows {
        let mine = get(
            &app,
            &format!("{preview}/me?cid={}", rows[1].0),
            Some(*cid as u32),
            StatusCode::OK,
        )
        .await;
        assert!(mine["stats"] == *expected);
        let local = super::db::reports::local_activity(&pool, id, *cid).await?;
        assert!(mine["artccs"] == serde_json::to_value(local)?);
    }
    get(
        &app,
        &format!("{preview}/me"),
        None,
        StatusCode::UNAUTHORIZED,
    )
    .await;
    let missing = get(
        &app,
        &format!("{preview}/me"),
        Some(0),
        StatusCode::NOT_FOUND,
    )
    .await;
    assert_eq!(
        missing["message"],
        "no eligible controlling time for this year"
    );
    Ok(())
}

#[path = "sharing_tests.rs"]
mod sharing;
