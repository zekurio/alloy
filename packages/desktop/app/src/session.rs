//! Session tokens from desktop sign-in, one per server, in a file only the
//! user can read. The token is the `alloy_session` cookie value; it never
//! reaches logs.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const FILE: &str = "sessions.json";

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredSession {
    pub token: String,
    /// Seconds since the Unix epoch.
    pub expires_at: i64,
}

impl std::fmt::Debug for StoredSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredSession")
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

impl StoredSession {
    pub fn expired(&self) -> bool {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_secs() as i64)
            .unwrap_or(0);
        self.expires_at <= now
    }
}

pub struct SessionStore {
    path: PathBuf,
}

impl SessionStore {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(FILE),
        }
    }

    pub fn get(&self, origin: &str) -> Option<StoredSession> {
        self.read()
            .remove(origin)
            .filter(|session| !session.expired())
    }

    pub fn put(&self, origin: &str, session: StoredSession) {
        let mut sessions = self.read();
        sessions.insert(origin.to_owned(), session);
        self.write(&sessions);
    }

    pub fn remove(&self, origin: &str) {
        let mut sessions = self.read();
        if sessions.remove(origin).is_some() {
            self.write(&sessions);
        }
    }

    fn read(&self) -> BTreeMap<String, StoredSession> {
        fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write(&self, sessions: &BTreeMap<String, StoredSession>) {
        let result = (|| -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                fs::create_dir_all(dir)?;
            }
            let temporary = self.path.with_extension("json.tmp");
            let mut options = fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&temporary)?;
            file.write_all(&serde_json::to_vec(sessions)?)?;
            file.sync_all()?;
            fs::rename(&temporary, &self.path)
        })();
        if let Err(error) = result {
            log::warn!("Could not save the session: {error}");
        }
    }
}
