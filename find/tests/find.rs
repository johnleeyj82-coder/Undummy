use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use undummy_core::env::Env;
use undummy_find::{Finder, Settings};

struct Fx { _tmp: tempfile::TempDir, env: Env, data: PathBuf, finder: Finder }

fn fx() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let env = Env::at(&tmp.path().join("disk"), "me");
    for d in [env.downloads.clone(), env.home.join("Documents"), env.home.join("Pictures")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let data = tmp.path().join("data");
    Fx { finder: Finder::new(env.clone(), &data), _tmp: tmp, env, data }
}

impl Fx {
    fn put(&self, dir: &Path, name: &str, body: &[u8], days_ago: u64) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, body).unwrap();
        std::fs::File::options().write(true).open(&p).unwrap().set_modified(SystemTime::now() - Duration::from_secs(days_ago * 86_400)).unwrap();
        p
    }
    fn run(&self, set: Settings) {
        assert!(self.finder.start(set));
        for _ in 0..600 {
            if !self.finder.status().running {
                let s = self.finder.status();
                assert!(s.error.is_none(), "{:?}", s.error);
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("끝나지 않음");
    }
    fn names(&self, q: &str) -> Vec<String> {
        self.finder.search(q, &[]).unwrap().hits.into_iter().map(|h| h.name).collect()
    }
}

fn read_all() -> Settings {
    Settings { contents: true, ..Settings::default() }
}

#[test]
fn finds_by_name_date_kind_and_content() {
    let f = fx();
    let docs = f.env.home.join("Documents");
    f.put(&f.env.downloads, "임대차계약서_최종.pdf", b"x", 40);
    f.put(&docs, "메모.txt", "보증금은 오천만 원, Lease 시작일 3월".as_bytes(), 3);
    f.put(&docs, "Contract-2024.txt", b"hello", 3);
    // 맥에서 온 이름(자모 분리)
    f.put(&f.env.home.join("Pictures").join("제주도 여행"), "IMG_1.jpg", b"x", 10);
    f.put(&docs, "\u{1100}\u{1167}\u{11AF}\u{1109}\u{1161}\u{11AB}.txt", b"x", 1);
    f.put(&docs.join("node_modules"), "계약서.txt", b"x", 1);

    f.run(Settings::default());
    assert_eq!(f.names("계약서"), ["임대차계약서_최종.pdf", "Contract-2024.txt"]);
    assert_eq!(f.names("계약서 PDF"), ["임대차계약서_최종.pdf"]);
    assert_eq!(f.names("제주도에서 찍은 사진"), ["IMG_1.jpg"]);
    assert_eq!(f.names("결산"), ["결산.txt".to_string()].map(|_| "\u{1100}\u{1167}\u{11AF}\u{1109}\u{1161}\u{11AB}.txt"));
    assert!(f.names("보증금").is_empty(), "허락 없이 내용을 읽음");

    f.run(read_all());
    let r = f.finder.search("보증금", &[]).unwrap();
    assert_eq!(r.hits.len(), 1);
    assert_eq!(r.hits[0].why, ["내용에 '보증금'"]);
    assert!(r.hits[0].snippet.as_deref().unwrap().contains("보증금은 오천만"));
    assert_eq!(f.names("lease"), ["메모.txt"]);
    assert_eq!(f.finder.search("계약서", &[]).unwrap().hits[1].why, ["이름에 'contract'(계약서와 같은 뜻)"]);

    // 날짜 조건을 빼면 다시 나온다.
    assert!(f.finder.search("10년 전 메모", &[]).unwrap().hits.is_empty());
    assert_eq!(f.finder.search("10년 전 메모", &["date".into()]).unwrap().hits.len(), 1);

    // 내용 읽기를 끄면 읽어 둔 내용도 지운다.
    f.run(Settings::default());
    assert!(f.names("보증금").is_empty());
}

#[test]
fn follows_changes_and_remembers_settings() {
    let f = fx();
    let docs = f.env.home.join("Documents");
    let a = f.put(&docs, "a.txt", "사과".as_bytes(), 5);
    let b = f.put(&docs, "b.txt", "포도".as_bytes(), 5);
    f.run(read_all());
    assert_eq!(f.names("사과"), ["a.txt"]);
    std::fs::write(&a, "바나나 우유").unwrap();
    std::fs::remove_file(&b).unwrap();
    f.run(read_all());
    assert!(f.names("사과").is_empty() && f.names("포도").is_empty());
    assert_eq!(f.names("바나나"), ["a.txt"]);

    let again = Finder::new(f.env.clone(), &f.data);
    let s = again.status();
    assert!(s.ready && s.settings.contents && s.files == 1);
    again.forget().unwrap();
    assert!(!again.status().ready && again.search("바나나", &[]).unwrap().hits.is_empty());
    assert!(a.exists());
}

#[test]
fn words_with_symbols_are_plain_text() {
    let f = fx();
    f.put(&f.env.downloads, "100%_할인'쿠폰.txt", b"x", 1);
    f.run(Settings::default());
    for q in ["100%_할인", "할인'쿠폰", "%", "'; drop table files; --"] {
        f.finder.search(q, &[]).unwrap();
    }
    assert_eq!(f.names("100%_할인").len(), 1);
    assert!(f.names("100x할인").is_empty());
}

/// Windows의 글자 인식과 미리보기 그림.
#[cfg(windows)]
#[test]
fn reads_text_in_pictures() {
    let f = fx();
    let p = f.put(&f.env.home.join("Pictures"), "scan.png", include_bytes!("invoice.png"), 1);
    f.run(Settings { ocr: true, contents: true, extra: vec![] });
    println!("OCR {}", f.finder.status().ocr_available);
    if f.finder.status().ocr_available {
        assert_eq!(f.names("invoice"), ["scan.png"]);
    }
    let id = f.finder.search("scan", &[]).unwrap().hits[0].id;
    let png = f.finder.thumbnail(id, 256);
    println!("미리보기 {:?}", png.as_ref().map(Vec::len));
    assert!(png.is_some_and(|b| b.starts_with(b"\x89PNG")));
    assert!(p.exists());
}
