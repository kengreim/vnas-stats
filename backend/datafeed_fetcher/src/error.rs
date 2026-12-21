use thiserror::Error;

#[derive(Error, Debug)]
pub enum FetchError {
    #[error(transparent)]
    Reqwest(#[from] reqwest::Error),
    #[error(transparent)]
    Deserialize(#[from] serde_json::Error),
    #[error(transparent)]
    TimestampDeserialize(#[from] chrono::format::ParseError),
    #[error("unable to find or parse updatedAt field in JSON")]
    MissingUpdatedAt,
}

#[derive(Debug, Error)]
pub enum EnqueueError {
    #[error("R2 recovery is armed, configure VNAS_R2_ROLE=primary")]
    RecoveryEnabled,
    #[error("database error: {0}")]
    Db(#[from] sqlx::Error),
    #[error("datafeed fetch error: {0}")]
    Fetch(#[from] FetchError),
}

#[derive(Debug, Error)]
pub enum MainError {
    #[error(transparent)]
    Recovery(anyhow::Error),
    #[error(transparent)]
    Init(#[from] shared::error::InitializationError),
    #[error(transparent)]
    Enqueue(#[from] EnqueueError),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Join(#[from] tokio::task::JoinError),
}
