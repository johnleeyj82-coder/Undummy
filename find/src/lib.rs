//! 설명으로 파일 찾기. 색인은 이 컴퓨터의 앱 폴더에만 저장하고 밖으로 보내지 않는다.

mod query;
mod text;
#[cfg(windows)]
mod win;

pub use query::{parse, Chip, Query, What};

use chrono::{Local, NaiveDate, TimeZone};
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use undummy_core::env::Env;
use undummy_core::fsx;

/// 한 번에 보여 주는 결과 수.
const SHOWN: usize = 60;
const TEXT_DONE: i64 = 1;
const OCR_DONE: i64 = 2;

/// 맥에서 온 파일 이름은 자음과 모음이 나뉘어 있어 하나로 합친다.
pub(crate) fn norm(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.nfc().collect::<String>().to_lowercase()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// 문서 내용도 읽는다.
    pub contents: bool,
    /// 사진과 스캔한 문서의 글자도 읽는다.
    pub ocr: bool,
    /// 사용자가 추가한 폴더.
    pub extra: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub running: bool,
    /// 이름 색인이 끝나 검색할 수 있다.
    pub ready: bool,
    pub files: u64,
    pub read: u64,
    pub to_read: u64,
    pub path: String,
    pub indexed_at: Option<i64>,
    pub settings: Settings,
    pub folders: Vec<String>,
    pub ocr_available: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Hit {
    pub id: i64,
    pub name: String,
    pub path: String,
    pub ext: String,
    pub size: u64,
    pub date: i64,
    pub cloud: bool,
    /// 모든 낱말이 맞았는지.
    pub all: bool,
    pub why: Vec<String>,
    pub snippet: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Found {
    pub chips: Vec<Chip>,
    pub hits: Vec<Hit>,
    pub total: u64,
}

struct Shared {
    status: Mutex<Status>,
    stop: AtomicBool,
}

pub struct Finder {
    env: Env,
    file: PathBuf,
    shared: Arc<Shared>,
}

type Res<T> = Result<T, String>;
fn db_error(_: rusqlite::Error) -> String {
    "색인 파일을 읽거나 쓸 수 없습니다.".into()
}

fn open(file: &Path) -> Res<Connection> {
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|_| "색인 파일을 만들 수 없습니다.")?;
    }
    let make = || -> rusqlite::Result<Connection> {
        let c = Connection::open(file)?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.pragma_update(None, "synchronous", "NORMAL")?;
        c.pragma_update(None, "secure_delete", "ON")?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS files(id INTEGER PRIMARY KEY, path TEXT UNIQUE NOT NULL, name TEXT NOT NULL, name_n TEXT NOT NULL, dir_n TEXT NOT NULL,
               ext TEXT NOT NULL, size INTEGER NOT NULL, created INTEGER NOT NULL, modified INTEGER NOT NULL, cloud INTEGER NOT NULL, seen INTEGER NOT NULL,
               done INTEGER NOT NULL DEFAULT 0, text TEXT);
             CREATE INDEX IF NOT EXISTS by_ext ON files(ext);
             CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);")?;
        Ok(c)
    };
    make().map_err(db_error)
}

fn meta(c: &Connection, key: &str) -> Option<String> {
    c.query_row("SELECT value FROM meta WHERE key=?", [key], |r| r.get(0)).optional().ok().flatten()
}

fn set_meta(c: &Connection, key: &str, value: &str) -> Res<()> {
    c.execute("INSERT INTO meta VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [key, value]).map(|_| ()).map_err(db_error)
}

/// 색인에 넣지 않는 폴더. 사용자가 만든 파일이 아니다.
fn boring(name: &str) -> bool {
    name.starts_with('.') || name.starts_with('$') || matches!(name.to_ascii_lowercase().as_str(), "node_modules" | "appdata" | "__pycache__" | "system volume information")
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Finder {
    pub fn new(env: Env, data: &Path) -> Finder {
        let file = data.join("find.db");
        let mut status = Status { ocr_available: ocr_available(), ..Status::default() };
        if file.exists() {
            if let Ok(c) = open(&file) {
                status.settings = Settings {
                    contents: meta(&c, "contents").as_deref() == Some("1"),
                    ocr: meta(&c, "ocr").as_deref() == Some("1"),
                    extra: meta(&c, "extra").map(|e| e.split('\n').filter(|x| !x.is_empty()).map(Into::into).collect()).unwrap_or_default(),
                };
                status.indexed_at = meta(&c, "at").and_then(|a| a.parse().ok());
                status.ready = status.indexed_at.is_some();
                status.files = c.query_row("SELECT count(*) FROM files", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as u64;
            }
        }
        let f = Finder { env, file, shared: Arc::new(Shared { status: Mutex::new(status), stop: AtomicBool::default() }) };
        let roots = f.roots(&[]);
        f.shared.status.lock().unwrap().folders = roots.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        f
    }

    /// 기본 개인 폴더와 사용자가 추가한 폴더. 다른 폴더 안에 든 것은 한 번만 센다.
    fn roots(&self, extra: &[String]) -> Vec<PathBuf> {
        let e = &self.env;
        let mut all: Vec<PathBuf> = ["Desktop", "Documents", "Pictures", "Videos", "Music"].iter().map(|n| e.home.join(n)).collect();
        all.insert(0, e.downloads.clone());
        all.extend(e.one_drive.iter().cloned());
        all.extend(extra.iter().map(PathBuf::from));
        all.retain(|p| p.is_dir());
        let mut out: Vec<PathBuf> = vec![];
        for p in &all {
            let inside = all.iter().any(|q| q != p && p.starts_with(q)) || out.contains(p);
            if !inside {
                out.push(p.clone());
            }
        }
        out
    }

    pub fn status(&self) -> Status {
        self.shared.status.lock().unwrap().clone()
    }

    pub fn stop(&self) {
        self.shared.stop.store(true, Relaxed);
    }

    /// 색인을 만들거나 바뀐 파일만 고친다. 이미 진행 중이면 false.
    pub fn start(&self, settings: Settings) -> bool {
        let roots = self.roots(&settings.extra);
        {
            let mut s = self.shared.status.lock().unwrap();
            if s.running {
                return false;
            }
            *s = Status {
                running: true, ready: s.ready, files: s.files, indexed_at: s.indexed_at, ocr_available: s.ocr_available, settings: settings.clone(),
                folders: roots.iter().map(|p| p.to_string_lossy().into_owned()).collect(), ..Status::default()
            };
        }
        self.shared.stop.store(false, Relaxed);
        let (shared, file) = (self.shared.clone(), self.file.clone());
        std::thread::spawn(move || {
            #[cfg(windows)]
            win::background();
            let r = index(&shared, &file, &roots, &settings);
            let mut s = shared.status.lock().unwrap();
            s.running = false;
            s.path.clear();
            s.error = r.err();
        });
        true
    }

    /// 색인을 모두 지운다. 사용자 파일은 건드리지 않는다.
    pub fn forget(&self) -> Res<()> {
        let mut s = self.shared.status.lock().unwrap();
        if s.running {
            return Err("파일을 읽는 중입니다. 멈춘 뒤에 다시 시도하십시오.".into());
        }
        let c = open(&self.file)?;
        c.execute_batch("DELETE FROM files; DELETE FROM meta; VACUUM; PRAGMA wal_checkpoint(TRUNCATE);").map_err(db_error)?;
        *s = Status { ocr_available: s.ocr_available, folders: self.roots(&[]).iter().map(|p| p.to_string_lossy().into_owned()).collect(), ..Status::default() };
        Ok(())
    }

    pub fn search(&self, text: &str, off: &[String]) -> Res<Found> {
        self.search_at(text, off, Local::now().date_naive())
    }

    pub fn search_at(&self, text: &str, off: &[String], today: NaiveDate) -> Res<Found> {
        let q = parse(text, today, off);
        if q.chips.is_empty() {
            return Ok(Found { chips: vec![], hits: vec![], total: 0 });
        }
        let c = open(&self.file)?;
        find(&c, &q, &self.env).map_err(db_error).map(|(hits, total)| Found { chips: q.chips, hits, total })
    }

    /// 색인에 있는 파일의 경로.
    pub fn path(&self, id: i64) -> Option<PathBuf> {
        open(&self.file).ok()?.query_row("SELECT path FROM files WHERE id=?", [id], |r| r.get::<_, String>(0)).ok().map(Into::into)
    }

    /// 읽어 둔 내용의 앞부분.
    pub fn preview(&self, id: i64) -> Option<String> {
        open(&self.file).ok()?.query_row("SELECT substr(text,1,1200) FROM files WHERE id=?", [id], |r| r.get(0)).ok().flatten()
    }

    /// 탐색기에 나오는 것과 같은 작은 그림(PNG). 클라우드에만 있는 파일은 내려받지 않는다.
    pub fn thumbnail(&self, id: i64, side: i32) -> Option<Vec<u8>> {
        let path = self.path(id)?;
        if fsx::one(&path).ok()?.cloud_only {
            return None;
        }
        #[cfg(windows)]
        return win::thumbnail(&path, side);
        #[cfg(not(windows))]
        { let _ = side; None }
    }
}

#[cfg(windows)]
fn ocr_available() -> bool {
    win::ocr_available()
}
#[cfg(not(windows))]
fn ocr_available() -> bool {
    false
}
#[cfg(not(windows))]
fn ocr(_: &Path, _: &str) -> Option<String> {
    None
}
#[cfg(windows)]
use win::ocr;

fn index(sh: &Shared, file: &Path, roots: &[PathBuf], set: &Settings) -> Res<()> {
    let mut c = open(file)?;
    set_meta(&c, "contents", if set.contents { "1" } else { "0" })?;
    set_meta(&c, "ocr", if set.ocr { "1" } else { "0" })?;
    set_meta(&c, "extra", &set.extra.join("\n"))?;
    // 읽지 않기로 한 내용은 색인에서도 지운다.
    if !set.contents {
        c.execute("UPDATE files SET text=NULL, done=0 WHERE done&1 AND NOT done&2", []).map_err(db_error)?;
    }
    if !set.ocr {
        c.execute("UPDATE files SET text=NULL, done=0 WHERE done&2", []).map_err(db_error)?;
    }

    let run: i64 = c.query_row("SELECT coalesce(max(seen),0)+1 FROM files", [], |r| r.get(0)).map_err(db_error)?;
    let at = now();
    let (mut files, mut todo) = (0u64, roots.to_vec());
    let mut denied: Vec<PathBuf> = vec![];
    while !todo.is_empty() {
        let tx = c.transaction().map_err(db_error)?;
        let begun = Instant::now();
        // 검색이 오래 기다리지 않게 1초마다 저장한다.
        while let Some(dir) = todo.pop() {
            if sh.stop.load(Relaxed) {
                return tx.commit().map_err(db_error);
            }
            let Ok(list) = fsx::list(&dir) else {
                denied.push(dir);
                continue;
            };
            let dir_n = norm(&dir.to_string_lossy());
            for e in list {
                if e.link || (e.hidden && e.name.starts_with('.')) {
                    continue;
                }
                let path = dir.join(&e.name);
                if e.dir {
                    if !boring(&e.name) {
                        todo.push(path);
                    }
                    continue;
                }
                if e.hidden || e.name.starts_with("~$") {
                    continue;
                }
                files += 1;
                let ext = path.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                let modified = e.modified.unwrap_or(0);
                tx.prepare_cached(
                    "INSERT INTO files(path,name,name_n,dir_n,ext,size,created,modified,cloud,seen) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)
                     ON CONFLICT(path) DO UPDATE SET seen=?10, cloud=?9, created=?7,
                       text=CASE WHEN size=?6 AND modified=?8 THEN text END, done=CASE WHEN size=?6 AND modified=?8 THEN done ELSE 0 END, size=?6, modified=?8")
                    .and_then(|mut s| s.execute(params![path.to_string_lossy(), e.name, norm(&e.name), dir_n, ext, e.size as i64, e.created.unwrap_or(modified), modified, e.cloud_only, run]))
                    .map_err(db_error)?;
            }
            if begun.elapsed().as_millis() > 1000 {
                break;
            }
        }
        tx.commit().map_err(db_error)?;
        let mut s = sh.status.lock().unwrap();
        s.files = files;
        s.path = todo.last().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    }
    // 못 읽은 폴더의 옛 기록은 남겨 둔다.
    for d in denied {
        let like = format!("{}%", norm(&d.to_string_lossy()).replace('!', "!!").replace('%', "!%").replace('_', "!_"));
        c.execute("UPDATE files SET seen=? WHERE dir_n LIKE ? ESCAPE '!'", params![run, like]).map_err(db_error)?;
    }
    c.execute("DELETE FROM files WHERE seen<>?", [run]).map_err(db_error)?;
    set_meta(&c, "at", &at.to_string())?;
    {
        let mut s = sh.status.lock().unwrap();
        s.ready = true;
        s.indexed_at = Some(at);
    }
    read_contents(sh, &c, set)
}

fn read_contents(sh: &Shared, c: &Connection, set: &Settings) -> Res<()> {
    let list = |exts: &[&str]| exts.iter().map(|e| format!("'{e}'")).collect::<Vec<_>>().join(",");
    let mut wants = vec![];
    if set.contents {
        wants.push(format!("(ext IN ({}) AND NOT done&{TEXT_DONE})", list(text::READABLE)));
    }
    if set.ocr {
        // 글자를 꺼내지 못한 PDF는 스캔한 문서일 수 있다. 아이콘처럼 작은 그림은 뺀다.
        wants.push(format!("(NOT done&{OCR_DONE} AND ((ext IN ({}) AND size>20000) OR (ext='pdf' AND text IS NULL)))", list(query::IMAGES)));
    }
    if wants.is_empty() {
        return Ok(());
    }
    // 문서를 먼저, 그 안에서는 최근 파일부터 읽는다.
    let sql = format!("SELECT id,path,ext FROM files WHERE cloud=0 AND size>0 AND size<={} AND ({}) ORDER BY ext IN ({}) DESC, modified DESC", text::BIGGEST, wants.join(" OR "), list(text::READABLE));
    let rows: Vec<(i64, String, String)> = c.prepare(&sql).and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()).map_err(db_error)?;
    sh.status.lock().unwrap().to_read = rows.len() as u64;
    for (n, (id, path, ext)) in rows.into_iter().enumerate() {
        if sh.stop.load(Relaxed) {
            break;
        }
        {
            let mut s = sh.status.lock().unwrap();
            s.read = n as u64;
            s.path = path.clone();
        }
        let p = Path::new(&path);
        let (mut done, mut got) = (0, None);
        if set.contents && text::READABLE.contains(&ext.as_str()) {
            got = text::extract(p, &ext);
            done |= TEXT_DONE;
        }
        if got.is_none() && set.ocr && (ext == "pdf" || query::IMAGES.contains(&ext.as_str())) {
            got = ocr(p, &ext).map(|t| text::tidy(&text::join_hangul(&t))).filter(|t| t.len() > 1);
            done |= OCR_DONE;
        }
        use unicode_normalization::UnicodeNormalization;
        let got: Option<String> = got.map(|t| t.nfc().collect());
        c.execute("UPDATE files SET text=?, done=done|? WHERE id=?", params![got, done, id]).map_err(db_error)?;
    }
    let mut s = sh.status.lock().unwrap();
    s.read = if sh.stop.load(Relaxed) { s.read } else { s.to_read };
    Ok(())
}

fn find(c: &Connection, q: &Query, env: &Env) -> rusqlite::Result<(Vec<Hit>, u64)> {
    let mut args: Vec<Value> = vec![];
    // 낱말마다 이름, 폴더, 내용 중 어디에서 맞았는지 비트로 적는다.
    let mut cols = vec![];
    for w in &q.words {
        args.push(w[0].clone().into()); // 입력한 말 그대로인 이름을 앞에 둔다.
        let mut any = |col: &str| {
            w.iter().map(|x| { args.push(x.clone().into()); format!("instr({col},?)>0") }).collect::<Vec<_>>().join(" OR ")
        };
        let named = any("name_n");
        cols.push(format!("((instr(name_n,?)>0)*8 + ({named})*4 + ({})*2 + ({}))", any("coalesce(lower(text),'')"), any("dir_n")));
    }
    let mut conds = vec!["1".to_string()];
    if !q.exts.is_empty() {
        conds.push(format!("ext IN ({})", q.exts.iter().map(|e| format!("'{e}'")).collect::<Vec<_>>().join(",")));
    }
    let edge = |d: NaiveDate| Local.from_local_datetime(&d.into()).earliest().map_or(0, |t| t.timestamp());
    let range = q.dates.map(|(a, b)| (edge(a), edge(b)));
    if let Some((a, b)) = range {
        conds.push(format!("((created>={a} AND created<{b}) OR (modified>={a} AND modified<{b}))"));
    }
    if let Some(m) = q.min {
        conds.push(format!("size>={m}"));
    }
    if let Some(m) = q.max {
        conds.push(format!("size<={m}"));
    }
    if let Some(f) = q.folder {
        let dirs = match f {
            "downloads" => vec![env.downloads.clone()],
            "desktop" => std::iter::once(env.home.join("Desktop")).chain(env.one_drive.iter().flat_map(|o| [o.join("Desktop"), o.join("바탕 화면")])).collect(),
            _ => env.one_drive.clone(),
        };
        let one: Vec<String> = dirs.iter().map(|d| { args.push(norm(&d.to_string_lossy()).into()); "instr(dir_n,?)=1".to_string() }).collect();
        conds.push(if one.is_empty() { "0".into() } else { format!("({})", one.join(" OR ")) });
    }
    let n = cols.len();
    let names: Vec<String> = (0..n).map(|i| format!("m{i}")).collect();
    let inner = format!("SELECT *{} FROM files WHERE {}", cols.iter().zip(&names).map(|(c, n)| format!(", {c} AS {n}")).collect::<String>(), conds.join(" AND "));
    let count = if n == 0 { "0".into() } else { names.iter().map(|m| format!("({m}>0)")).collect::<Vec<_>>().join("+") };
    let score = if n == 0 { "0".into() } else { names.join("+") };
    let filter = if n == 0 { "1".into() } else { format!("{count}>0") };
    let sql = format!(
        "SELECT id,name,path,ext,size,created,modified,cloud,{count},{},count(*) OVER () {} FROM ({inner}) WHERE {filter} ORDER BY {count} DESC, {score} DESC, max(created,modified) DESC LIMIT {SHOWN}",
        if n == 0 { "NULL" } else { "text" }, names.iter().map(|m| format!(",{m}")).collect::<String>());
    let mut total = 0;
    let mut s = c.prepare(&sql)?;
    let hits = s.query_map(params_from_iter(args), |r| {
        let (name, path): (String, String) = (r.get(1)?, r.get(2)?);
        let (created, modified): (i64, i64) = (r.get(5)?, r.get(6)?);
        let text: Option<String> = r.get(9)?;
        total = r.get::<_, i64>(10)? as u64;
        let (mut why, mut snippet) = (vec![], None);
        let (name_n, dir_n) = (norm(&name), norm(&path));
        for (i, w) in q.words.iter().enumerate() {
            let m: i64 = r.get(11 + i)?;
            let said = |hay: &str| w.iter().find(|x| hay.contains(x.as_str())).map(|x| if *x == w[0] { format!("'{x}'") } else { format!("'{x}'({}와 같은 뜻)", w[0]).replace("와 같은 뜻", if ends_with_consonant(&w[0]) { "과 같은 뜻" } else { "와 같은 뜻" }) });
            if m & 4 != 0 {
                why.extend(said(&name_n).map(|x| format!("이름에 {x}")));
            }
            if m & 2 != 0 {
                let low = text.as_deref().unwrap_or("").to_lowercase();
                why.extend(said(&low).map(|x| format!("내용에 {x}")));
                snippet = snippet.or_else(|| around(text.as_deref()?, w));
            }
            if m == 1 {
                why.extend(said(&dir_n).map(|x| format!("폴더 이름에 {x}")));
            }
        }
        let mut date = modified;
        if let Some((a, b)) = range {
            let (at, how) = if (a..b).contains(&created) { (created, "저장") } else { (modified, "수정") };
            date = at;
            why.push(format!("{}에 {how}({})", Local.timestamp_opt(at, 0).earliest().map_or(String::new(), |t| t.format("%Y.%-m.%-d").to_string()), q.when.as_deref().unwrap_or("")));
        }
        if why.is_empty() {
            why.extend(q.kind.as_ref().map(|k| format!("종류가 {k}")));
        }
        Ok(Hit { id: r.get(0)?, name, path, ext: r.get(3)?, size: r.get::<_, i64>(4)? as u64, date, cloud: r.get(7)?, all: r.get::<_, i64>(8)? as usize == n, why, snippet })
    })?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok((hits, total))
}

fn ends_with_consonant(w: &str) -> bool {
    w.chars().last().is_some_and(|c| ('가'..='힣').contains(&c) && (c as u32 - 0xAC00) % 28 != 0)
}

/// 맞은 말의 앞뒤 글.
fn around(text: &str, words: &[String]) -> Option<String> {
    let c: Vec<char> = text.chars().collect();
    let low: Vec<char> = c.iter().map(|x| x.to_lowercase().next().unwrap_or(*x)).collect();
    let (at, len) = words.iter().find_map(|w| {
        let w: Vec<char> = w.chars().collect();
        low.windows(w.len()).position(|x| x == w).map(|i| (i, w.len()))
    })?;
    let (a, b) = (at.saturating_sub(36), (at + len + 60).min(c.len()));
    Some(format!("{}{}{}", if a > 0 { "…" } else { "" }, c[a..b].iter().collect::<String>().trim(), if b < c.len() { "…" } else { "" }))
}
