//! One local writer and one ordered uploader per source. The filename
//! determines the remote key on every retry, including after a lost ACK.
use crate::{
    feed::{Source, checksum},
    poll::Poll,
};
use anyhow::{Context, Result, ensure};
use chrono::{DateTime, Utc};
use object_store::{ObjectStore, path::Path as ObjectPath};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct Pending {
    path: PathBuf,
    pub key: String,
    pub size: u64,
    pub started: DateTime<Utc>,
    digest: String,
}

impl Pending {
    fn from_file(source: Source, path: PathBuf) -> Result<Self> {
        let file = path
            .file_name()
            .and_then(|s| s.to_str())
            .context("invalid spool name")?;
        let stem = file
            .strip_suffix(".json.zst")
            .context("invalid spool suffix")?;
        let (micros, rest) = stem.split_once('-').context("invalid spool timestamp")?;
        let started =
            DateTime::from_timestamp_micros(micros.parse()?).context("invalid spool date")?;
        let (id, digest) = rest.rsplit_once('-').context("missing spool checksum")?;
        uuid::Uuid::parse_str(id)?;
        ensure!(
            digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid checksum"
        );
        let key = format!(
            "snapshots/v1/{}/{}/{}",
            source.name(),
            started.format("%Y/%m/%d/%H"),
            file
        );
        let size = path.metadata()?.len();
        Ok(Self {
            digest: digest.to_owned(),
            path,
            key,
            size,
            started,
        })
    }

    pub async fn upload(&self, store: &dyn ObjectStore) -> Result<()> {
        let bytes = tokio::fs::read(&self.path).await?;
        ensure!(checksum(&bytes) == self.digest, "corrupt local snapshot");
        let key = ObjectPath::from(self.key.as_str());
        // Never propagate SDK messages to logs: a remote error can contain
        // signed request details. The archive key contains no pilot identity.
        store
            .put(&key, bytes.into())
            .await
            .map_err(|_| anyhow::anyhow!("R2 PUT failed"))?;
        let meta = store
            .head(&key)
            .await
            .map_err(|_| anyhow::anyhow!("R2 HEAD failed"))?;
        ensure!(meta.size == self.size, "R2 size mismatch");
        tokio::fs::remove_file(&self.path).await?;
        Ok(())
    }
}

pub struct Spool {
    dir: PathBuf,
    _lock: File,
}

impl Spool {
    pub fn open(root: &Path, source: Source) -> Result<(Self, Vec<Pending>)> {
        let dir = root.join(source.name());
        fs::create_dir_all(&dir)?;
        let lock = File::create(dir.join(".lock"))?;
        lock.try_lock().context("pilot spool already in use")?;
        let mut files = vec![];
        for entry in fs::read_dir(&dir)? {
            let path = entry?.path();
            if path.extension().is_some_and(|x| x == "zst") {
                files.push(Pending::from_file(source, path)?);
            }
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok((Self { dir, _lock: lock }, files))
    }

    pub fn save(&self, poll: &Poll) -> Result<Pending> {
        let bytes = zstd::encode_all(serde_json::to_vec(poll)?.as_slice(), 3)?;
        let path = self.dir.join(format!(
            "{}-{}-{}.json.zst",
            poll.started.timestamp_micros(),
            poll.id,
            checksum(&bytes)
        ));
        let tmp = self.dir.join(".writing");
        let mut file = File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        fs::rename(tmp, &path)?;
        File::open(&self.dir)?.sync_all()?;
        Pending::from_file(poll.source, path)
    }
}
