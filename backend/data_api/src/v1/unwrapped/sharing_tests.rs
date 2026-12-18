use super::*;
use axum::http::Method;
use sqlx::postgres::PgPoolOptions;

const ORIGIN: &str = "https://recap.example";
const SHARES: &str = "/9002/me/shares";

fn app(pool: PgPool) -> Router {
    router::public_routes()
        .merge(router::sharing_routes(
            crate::browser::Origin::parse(ORIGIN).unwrap(),
        ))
        .with_state(Db { pool })
}

fn write(path: &str, method: Method, body: Value) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(path)
        .header(header::ORIGIN, ORIGIN)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

#[tokio::test]
async fn require_auth_and_exact_origin_before_writes() {
    let app = app(PgPool::connect_lazy("postgres://localhost/unused").unwrap());
    let body = json!({"fields":["activeDays"]});
    send(
        &app,
        write(SHARES, Method::POST, body.clone()),
        None,
        StatusCode::UNAUTHORIZED,
    )
    .await;
    for origin in [None, Some("https://recap.example.attacker.invalid")] {
        let mut req = write(SHARES, Method::POST, body.clone());
        req.headers_mut().remove(header::ORIGIN);
        if let Some(value) = origin {
            req.headers_mut()
                .insert(header::ORIGIN, value.parse().unwrap());
        }
        send(&app, req, Some(1), StatusCode::FORBIDDEN).await;
    }
    assert!(crate::browser::Origin::parse("http://recap.example").is_none());
    assert!(crate::browser::Origin::parse("https://recap.example/path").is_none());
    assert!(crate::browser::Origin::parse("http://localhost:3000").is_some());
    assert!(
        serde_json::from_value::<crate::v1::unwrapped::models::Selection>(
            json!({"fields":["cid"]})
        )
        .is_err()
    );
}

// One connection, one transaction, no committed publications or share links.
// All HTTP requests use the same uncommitted fixtures.
async fn fixture() -> anyhow::Result<PgPool> {
    let url = std::env::var("VNAS_STATS__POSTGRES__CONNECTION_STRING")?;
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("BEGIN").execute(conn).await?;
                Ok(())
            })
        })
        .connect(&url)
        .await?;
    if !sqlx::query_scalar::<_, bool>("SELECT to_regclass('unwrapped.share_links') IS NOT NULL")
        .fetch_one(&pool)
        .await?
    {
        sqlx::raw_sql(include_str!(
            "../../../../shared/migrations/20261216010000_create_unwrapped_share_links.sql"
        ))
        .execute(&pool)
        .await?;
    }
    sqlx::raw_sql(r#"
            WITH r AS (
                INSERT INTO unwrapped.reports
                    (year,start_time,cutoff,latest_observation,calculation_version,schema_version,quality,position_artcc_map,validated_at)
                SELECT 9002,'9002-01-01 00:00Z',
                    CASE WHEN v='original' THEN '9002-12-16 12:00Z'::timestamptz ELSE '9003-01-01 00:00Z' END,
                    '9003-01-01 00:00Z',v,3,'{}','{}',now()
                FROM (VALUES ('original'),('correction')) tags(v)
                RETURNING report_id,year,validated_at,calculation_version
            ), c AS (
                INSERT INTO unwrapped.controller_stats(report_id,cid,payload)
                SELECT report_id,42,CASE WHEN calculation_version='original' THEN
                '{"activity":{"totalSeconds":7200,"activeDays":3,"topCallsigns":[{"callsign":"OAK_CTR","seconds":100,"futureSecret":"secret"}]},
                 "firstAt":"secret","biggestCrew":{"artccId":"ZOA","count":6,"matchedArtccPeak":true,"sessionStart":"secret","timeline":"secret"},
                 "comparisons":{"totalSeconds":{"percentile":71,"futureSecret":"secret"}}}'::jsonb
                ELSE '{"activity":{"totalSeconds":3600,"newField":"secret"}}'::jsonb END FROM r
            )
            INSERT INTO unwrapped.publications(year,report_id,validated_at)
            SELECT year,report_id,validated_at FROM r WHERE calculation_version='original';
        "#).execute(&pool).await?;
    Ok(pool)
}

#[tokio::test]
#[ignore = "requires a migrated PostgreSQL development database"]
async fn share_lifecycle_follows_publication_and_limits_disclosure() -> anyhow::Result<()> {
    let pool = fixture().await?;
    let app = app(pool.clone());
    let fields = json!({"fields":["biggestCrew","topCallsigns","timePercentile"]});
    let owner = Some(42);
    let published = get(&app, "/9002/me", owner, StatusCode::OK).await;
    assert_eq!(published["stats"]["activity"]["activeDays"], 3);
    get(&app, "/9002/me", Some(43), StatusCode::NOT_FOUND).await;
    send(
        &app,
        write(SHARES, Method::POST, fields.clone()),
        Some(43),
        StatusCode::CONFLICT,
    )
    .await;
    send(
        &app,
        write(SHARES, Method::POST, json!({"fields":[]})),
        owner,
        StatusCode::BAD_REQUEST,
    )
    .await;
    send(
        &app,
        write(
            SHARES,
            Method::POST,
            json!({"fields":["totalSeconds"],"expiresAt":"2000-01-01T00:00:00Z"}),
        ),
        owner,
        StatusCode::BAD_REQUEST,
    )
    .await;
    let preview = send(
        &app,
        write(&format!("{SHARES}/preview"), Method::POST, fields.clone()),
        owner,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        preview,
        json!({"year":9002,"cutoff":"9002-12-16T12:00:00Z","stats":{"biggestCrew":{"artccId":"ZOA","count":6,"matchedArtccPeak":true},
        "topCallsigns":[{"callsign":"OAK_CTR","seconds":100.0}],"timePercentile":71}})
    );
    let created = send(
        &app,
        write(SHARES, Method::POST, fields.clone()),
        owner,
        StatusCode::CREATED,
    )
    .await;
    let url = created["url"].as_str().unwrap();
    let path = url.strip_prefix(&format!("{ORIGIN}/unwrapped")).unwrap();
    let id = created["link"]["id"].as_str().unwrap();
    let manage = format!("{SHARES}/{id}");
    let hash: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM unwrapped.share_links WHERE year=9002 AND cid=42 AND revoked_at IS NULL").fetch_one(&pool).await?;
    use sha2::{Digest, Sha256};
    assert!(hash == Sha256::digest(path.rsplit('/').next().unwrap().as_bytes()).to_vec());
    assert_eq!(get(&app, path, None, StatusCode::OK).await, preview);
    let wrong = get(
        &app,
        &path.replace("9002", "9003"),
        None,
        StatusCode::NOT_FOUND,
    )
    .await;
    assert_eq!(
        wrong,
        get(&app, "/9002/share/unknown", None, StatusCode::NOT_FOUND).await
    );
    let list = get(&app, SHARES, owner, StatusCode::OK).await;
    assert_eq!(list, json!([created["link"]]));
    assert!(!list.to_string().contains("hash"));
    assert!(!list.to_string().contains(path.rsplit('/').next().unwrap()));
    assert_eq!(get(&app, SHARES, Some(43), StatusCode::OK).await, json!([]));
    for method in [Method::DELETE, Method::PATCH] {
        send(
            &app,
            write(&manage, method, fields.clone()),
            Some(43),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    send(
        &app,
        write(SHARES, Method::POST, fields.clone()),
        owner,
        StatusCode::CONFLICT,
    )
    .await;
    send(
        &app,
        write(
            SHARES,
            Method::POST,
            json!({"fields":["activeDays"],"replaceId":Uuid::nil()}),
        ),
        owner,
        StatusCode::CONFLICT,
    )
    .await;
    let time = json!({"fields":["totalSeconds"]});
    send(
        &app,
        write(&manage, Method::PATCH, time.clone()),
        owner,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        get(&app, path, None, StatusCode::OK).await,
        json!({"year":9002,"cutoff":"9002-12-16T12:00:00Z","stats":{"totalSeconds":7200}})
    );
    let replacement = send(
        &app,
        write(
            SHARES,
            Method::POST,
            json!({"fields":["totalSeconds"],"replaceId":id}),
        ),
        owner,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(wrong, get(&app, path, None, StatusCode::NOT_FOUND).await);
    let path2 = replacement["url"]
        .as_str()
        .unwrap()
        .strip_prefix(&format!("{ORIGIN}/unwrapped"))
        .unwrap();
    sqlx::query("UPDATE unwrapped.publications p SET report_id=r.report_id,validated_at=r.validated_at FROM unwrapped.reports r
        WHERE p.year=9002 AND r.year=p.year AND r.calculation_version='correction'").execute(&pool).await?;
    assert_eq!(
        get(&app, path2, None, StatusCode::OK).await,
        json!({"year":9002,"cutoff":"9003-01-01T00:00:00Z","stats":{"totalSeconds":3600}})
    );
    sqlx::query("UPDATE unwrapped.share_links SET expires_at=now() WHERE year=9002 AND cid=42 AND revoked_at IS NULL").execute(&pool).await?;
    assert_eq!(wrong, get(&app, path2, None, StatusCode::NOT_FOUND).await);
    let reissued = send(
        &app,
        write(SHARES, Method::POST, time),
        owner,
        StatusCode::CREATED,
    )
    .await;
    let path3 = reissued["url"]
        .as_str()
        .unwrap()
        .strip_prefix(&format!("{ORIGIN}/unwrapped"))
        .unwrap();
    let last = format!("{SHARES}/{}", reissued["link"]["id"].as_str().unwrap());
    send(
        &app,
        write(&last, Method::DELETE, Value::Null),
        owner,
        StatusCode::NO_CONTENT,
    )
    .await;
    assert_eq!(wrong, get(&app, path3, None, StatusCode::NOT_FOUND).await);
    sqlx::raw_sql("ROLLBACK").execute(&pool).await?;
    pool.close().await;
    Ok(())
}
