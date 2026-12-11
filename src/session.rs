use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use grammers_session::types::{ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState};
use grammers_session::{BoxFuture, Session, SessionData};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct PersistedSession {
    home_dc: i32,
    dc_options: Vec<DcOption>,
    peer_infos: Vec<PeerInfo>,
    updates_state: UpdatesState,
}

impl From<&SessionData> for PersistedSession {
    fn from(d: &SessionData) -> Self {
        Self {
            home_dc: d.home_dc,
            dc_options: d.dc_options.values().cloned().collect(),
            peer_infos: d.peer_infos.values().cloned().collect(),
            updates_state: d.updates_state.clone(),
        }
    }
}

impl From<PersistedSession> for SessionData {
    fn from(p: PersistedSession) -> Self {
        Self {
            home_dc: p.home_dc,
            dc_options: p.dc_options.into_iter().map(|o| (o.id, o)).collect(),
            peer_infos: p.peer_infos.into_iter().map(|i| (i.id(), i)).collect(),
            updates_state: p.updates_state,
        }
    }
}

pub struct JsonFileSession {
    path: PathBuf,
    data: Mutex<SessionData>,
}

#[derive(Debug)]
pub enum FileSessionError {
    Poisoned,
    Io(String),
}

impl std::error::Error for FileSessionError {}

impl fmt::Display for FileSessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Poisoned => write!(f, "session mutex poisoned"),
            Self::Io(e) => write!(f, "session I/O error: {e}"),
        }
    }
}

impl JsonFileSession {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, FileSessionError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| FileSessionError::Io(e.to_string()))?;
        }

        let data = if path.exists() {
            let raw = fs::read(&path).map_err(|e| FileSessionError::Io(e.to_string()))?;
            if raw.is_empty() {
                SessionData::default()
            } else {
                let persisted: PersistedSession = serde_json::from_slice(&raw)
                    .map_err(|e| FileSessionError::Io(e.to_string()))?;
                SessionData::from(persisted)
            }
        } else {
            SessionData::default()
        };

        Ok(Self {
            path,
            data: Mutex::new(data),
        })
    }

    pub fn save(&self) -> Result<(), FileSessionError> {
        let guard = self.lock()?;
        let persisted = PersistedSession::from(&*guard);
        let bytes =
            serde_json::to_vec(&persisted).map_err(|e| FileSessionError::Io(e.to_string()))?;
        drop(guard);

        let tmp_path = self.path.with_extension("json.tmp");
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp_path)
            .map_err(|e| FileSessionError::Io(e.to_string()))?;
        file.write_all(&bytes)
            .map_err(|e| FileSessionError::Io(e.to_string()))?;
        file.sync_all()
            .map_err(|e| FileSessionError::Io(e.to_string()))?;
        fs::rename(&tmp_path, &self.path).map_err(|e| FileSessionError::Io(e.to_string()))?;
        Ok(())
    }

    fn lock(&self) -> Result<MutexGuard<'_, SessionData>, FileSessionError> {
        self.data.lock().map_err(|_| FileSessionError::Poisoned)
    }
}

impl Session for JsonFileSession {
    type Error = FileSessionError;

    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self.lock()?.home_dc)
    }

    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            self.lock()?.home_dc = dc_id;
            self.save()
        })
    }

    fn dc_option(&self, dc_id: i32) -> Result<Option<DcOption>, Self::Error> {
        Ok(self.lock()?.dc_options.get(&dc_id).cloned())
    }

    fn set_dc_option(&self, dc_option: &DcOption) -> BoxFuture<'_, Result<(), Self::Error>> {
        let dc_option = dc_option.clone();
        Box::pin(async move {
            self.lock()?
                .dc_options
                .insert(dc_option.id, dc_option.clone());
            self.save()
        })
    }

    fn peer(&self, peer: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move { Ok(self.lock()?.peer_infos.get(&peer).cloned()) })
    }

    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            self.lock()?
                .peer_infos
                .entry(peer.id())
                .or_insert_with(|| peer.clone())
                .extend_info(&peer);
            Ok(())
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move { Ok(self.lock()?.updates_state.clone()) })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            let mut data = self.lock()?;
            match update {
                UpdateState::All(updates_state) => {
                    data.updates_state = updates_state;
                }
                UpdateState::Primary { pts, date, seq } => {
                    data.updates_state.pts = pts;
                    data.updates_state.date = date;
                    data.updates_state.seq = seq;
                }
                UpdateState::Secondary { qts } => {
                    data.updates_state.qts = qts;
                }
                UpdateState::Channel { id, pts } => {
                    data.updates_state.channels.retain(|c| c.id != id);
                    data.updates_state.channels.push(ChannelState { id, pts });
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn roundtrip_and_0600_permissions() {
        let dir = std::env::temp_dir().join(format!("tg_gui_sess_test_{}", std::process::id()));
        let path = dir.join("session.json");
        let _ = fs::remove_dir_all(&dir);

        let sess = JsonFileSession::open(&path).expect("open new session");
        sess.lock().unwrap().home_dc = 2;
        sess.save().expect("save session");

        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let reloaded = JsonFileSession::open(&path).expect("reload session");
        assert_eq!(reloaded.home_dc_id().unwrap(), 2);

        let _ = fs::remove_dir_all(&dir);
    }
}
