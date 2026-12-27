//! 정리 기록 파일. 이 컴퓨터에만 저장한다.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Waiting,
    Sent,
    Restored,
    /// 휴지통을 비웠거나 직접 꺼내서 복원할 수 없음.
    Gone,
    Skipped,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub size: u64,
    pub files: u64,
    pub title: String,
    pub state: State,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Record {
    pub id: u64,
    pub at: i64,
    pub ended: i64,
    pub drive: String,
    pub items: Vec<Entry>,
}

pub struct History {
    file: PathBuf,
}

impl History {
    pub fn new(file: PathBuf) -> History {
        History { file }
    }

    /// 최근 기록부터.
    pub fn load(&self) -> Vec<Record> {
        std::fs::read(&self.file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn next_id(&self) -> u64 {
        self.load().iter().map(|r| r.id).max().unwrap_or(0) + 1
    }

    pub fn save(&self, rec: &Record) -> Result<(), String> {
        let fail = |_| "정리 기록을 저장할 수 없어 멈췄습니다.".to_string();
        // 읽을 수 없게 된 기록 파일은 덮어쓰지 않고 옆에 남겨 둔다.
        if self.file.exists() && std::fs::read(&self.file).ok().and_then(|b| serde_json::from_slice::<Vec<Record>>(&b).ok()).is_none() {
            std::fs::rename(&self.file, self.file.with_extension("broken.json")).map_err(fail)?;
        }
        let mut all = self.load();
        all.retain(|r| r.id != rec.id);
        if !(rec.ended != 0 && rec.items.is_empty()) {
            all.insert(0, rec.clone());
        }
        all.sort_by(|a, b| b.id.cmp(&a.id));
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d).map_err(fail)?;
        }
        let tmp = self.file.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(&all).map_err(|_| "정리 기록을 저장할 수 없어 멈췄습니다.".to_string())?).map_err(fail)?;
        std::fs::rename(&tmp, &self.file).map_err(fail)
    }
}
