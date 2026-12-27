use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Drive {
    pub root: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub system: bool,
}

/// 화면에 색, 아이콘, 글자로 함께 표시하는 등급.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Grade {
    Safe,
    Check,
    Keep,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub path: String,
    pub size: u64,
    /// 마지막으로 바뀌거나 만들어진 시각(유닉스 초). 모르면 None.
    pub changed: Option<i64>,
    /// 같은 내용끼리 묶는 번호. 중복 파일에만 있다.
    pub group: Option<u32>,
    /// 중복 묶음에서 남겨 두는 원본.
    pub keep: bool,
    pub cloud: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: String,
    pub grade: Grade,
    pub icon: &'static str,
    pub title: String,
    pub what: String,
    pub why: String,
    pub effect: String,
    pub size: u64,
    pub count: u64,
    /// 확보 가능한 용량에 더할지. 대용량 파일처럼 불필요하다고 볼 수 없는 것은 false.
    pub counted: bool,
    /// 규칙으로 짐작한 결과라 틀릴 수 있음.
    pub guess: bool,
    pub items: Vec<Item>,
}

/// 홈 화면의 가구 하나.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Zone {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub dust: u64,
    pub locked: bool,
    pub path: Option<String>,
    pub note: String,
    #[serde(skip)]
    pub paths: Vec<std::path::PathBuf>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub drive: Drive,
    pub zones: Vec<Zone>,
    pub findings: Vec<Finding>,
    pub safe: u64,
    pub check: u64,
    pub files: u64,
    pub bytes: u64,
    /// 권한이 없어 열지 못한 폴더 수.
    pub denied: u64,
    pub elapsed_ms: u64,
    pub compare_skipped: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirRow {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub files: u64,
    pub dir: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirView {
    pub path: String,
    pub parent: Option<String>,
    pub size: u64,
    pub rows: Vec<DirRow>,
    /// 목록에 따로 보이지 않는 작은 항목의 합.
    pub rest: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StageState {
    Wait,
    Run,
    Done,
    Skip,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    pub id: &'static str,
    pub title: &'static str,
    /// count 또는 bytes
    pub unit: &'static str,
    pub state: StageState,
    pub done: u64,
    pub total: u64,
    pub pct: f64,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// idle | scan | done
    pub phase: &'static str,
    pub pct: f64,
    pub stages: Vec<Stage>,
    pub files: u64,
    pub bytes: u64,
    pub path: String,
    pub elapsed_ms: u64,
    pub cancelled: bool,
    pub error: Option<String>,
}
