use axum::extract::FromRef;
use oauth2::{
    Client, EndpointNotSet, EndpointSet, StandardRevocableToken,
    basic::{
        BasicErrorResponse, BasicRevocationErrorResponse, BasicTokenIntrospectionResponse,
        BasicTokenResponse,
    },
};
use shared::vatsim::OauthEnvironment;
use shared::vnas::datafeed::{DatafeedRoot, VnasEnvironment, datafeed_url};
use sqlx::{Pool, Postgres};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub type OauthClient = Client<
    BasicErrorResponse,
    BasicTokenResponse,
    BasicTokenIntrospectionResponse,
    StandardRevocableToken,
    BasicRevocationErrorResponse,
    EndpointSet,    // AuthUrl
    EndpointNotSet, // DeviceAuthUrl
    EndpointNotSet, // IntrospectionUrl
    EndpointNotSet, // RevocationUrl
    EndpointSet,    // TokenUrl
>;

#[derive(Clone, FromRef)]
pub struct AppState {
    pub db: Db,
    pub oauth: Oauth,
    pub http_clients: HttpClients,
    pub live_datafeed_cache: DatafeedCache,
}

#[derive(Clone)]
pub struct Db {
    pub pool: Pool<Postgres>,
}

#[derive(Clone)]
pub struct HttpClients {
    pub standard: reqwest::Client,
    pub no_redirect: reqwest::Client,
}

#[derive(Clone)]
pub struct Oauth {
    pub client: Arc<OauthClient>,
    pub environment: OauthEnvironment,
    pub frontend_login_success_url: String,
}

const LIVE_DATAFEED_CACHE_TTL: Duration = Duration::from_secs(15);

#[derive(Clone)]
struct CachedDatafeed {
    fetched_at: Instant,
    data: DatafeedRoot,
}

#[derive(Clone)]
pub struct DatafeedCache {
    inner: Arc<Mutex<Option<CachedDatafeed>>>,
}

impl DatafeedCache {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(None)),
        }
    }

    pub async fn get_or_fetch(&self, client: &reqwest::Client) -> Result<DatafeedRoot, reqwest::Error> {
        let mut guard = self.inner.lock().await;

        if let Some(cached) = guard.as_ref() {
            if cached.fetched_at.elapsed() < LIVE_DATAFEED_CACHE_TTL {
                return Ok(cached.data.clone());
            }
        }

        let fresh = client
            .get(datafeed_url(VnasEnvironment::Live))
            .send()
            .await?
            .error_for_status()?
            .json::<DatafeedRoot>()
            .await?;

        *guard = Some(CachedDatafeed {
            fetched_at: Instant::now(),
            data: fresh.clone(),
        });

        Ok(fresh)
    }
}
