use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
};
use zuse_doc::SessionCommandEntry;
use zuse_protocol::automation::*;

pub const MAX_RECORDS: usize = 2000;
pub const RETENTION_MS: i64 = 7 * 24 * 60 * 60 * 1000;
const MAX_BYTES: usize = 8 * 1024 * 1024;
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct State {
    pub definitions: BTreeMap<String, Automation>,
    pub cursors: BTreeMap<String, Vec<Option<i64>>>,
    pub runs: Vec<StoredRun>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct StoredRun {
    pub view: AutomationRun,
    pub config: AutomationConfig,
    pub event: AutomationDispatch,
    pub command: Option<SessionCommandEntry>,
    pub journal_seq: u64,
}
pub struct Store {
    path: PathBuf,
    state: Mutex<State>,
}
impl Store {
    pub fn open(root: &Path) -> Result<Self, String> {
        std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let path = root.join("automations-v1.json");
        let state = match std::fs::File::open(&path) {
            Ok(file) => {
                let mut bytes = Vec::new();
                file.take(MAX_BYTES as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                if bytes.len() > MAX_BYTES {
                    return Err("Automation store exceeds capacity".into());
                }
                serde_json::from_slice(&bytes)
                    .map_err(|e| format!("Cannot read automation store: {e}"))?
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(e.to_string()),
        };
        Ok(Self {
            path,
            state: Mutex::new(state),
        })
    }
    pub fn read(&self) -> State {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    pub fn update<T>(&self, f: impl FnOnce(&mut State) -> Result<T, String>) -> Result<T, String> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut next = state.clone();
        next.runs.retain(|r| {
            !r.view.status.terminal()
                || r.view
                    .finished_at
                    .is_none_or(|at| at >= crate::now_ms() - RETENTION_MS)
        });
        let value = f(&mut next)?;
        if next.definitions.len() > 100 || next.runs.len() > MAX_RECORDS {
            return Err("Automation capacity reached; retry after retained receipts expire".into());
        }
        let bytes = serde_json::to_vec(&next).map_err(|e| e.to_string())?;
        if bytes.len() > MAX_BYTES {
            return Err("Automation store exceeds capacity".into());
        }
        let parent = self.path.parent().unwrap();
        let mut tmp = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
        tmp.write_all(&bytes)
            .and_then(|_| tmp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        tmp.persist(&self.path).map_err(|e| e.to_string())?;
        // Rename has already changed the visible file. Keep memory aligned
        // even if syncing the directory reports an uncertain durable commit.
        *state = next;
        #[cfg(unix)]
        std::fs::File::open(parent)
            .and_then(|f| f.sync_all())
            .map_err(|e| e.to_string())?;
        Ok(value)
    }
}
