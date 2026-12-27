//! "작년 여름에 받은 계약서 PDF" 같은 문장을 조건으로 바꾼다. 외부 서비스를 쓰지 않는다.

use chrono::{Datelike, Days, Months, NaiveDate};
use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum What {
    Word,
    Kind,
    Date,
    Folder,
    Size,
}

/// 화면에 보여 주고 하나씩 뺄 수 있는 조건.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Chip {
    pub id: String,
    pub what: What,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub chips: Vec<Chip>,
    /// 단어마다 같은 뜻으로 찾을 말들. 첫 번째가 입력한 말.
    pub words: Vec<Vec<String>>,
    pub exts: Vec<&'static str>,
    pub kind: Option<String>,
    /// [시작, 끝)
    pub dates: Option<(NaiveDate, NaiveDate)>,
    pub when: Option<String>,
    pub folder: Option<&'static str>,
    pub min: Option<u64>,
    pub max: Option<u64>,
}

pub const IMAGES: &[&str] = &["jpg", "jpeg", "png", "gif", "bmp", "webp", "heic", "tif", "tiff"];
const VIDEOS: &[&str] = &["mp4", "mov", "avi", "mkv", "wmv", "webm", "m4v", "flv", "ts"];
const DOCS: &[&str] = &["pdf", "doc", "docx", "hwp", "hwpx", "ppt", "pptx", "xls", "xlsx", "txt", "md", "rtf", "csv", "odt"];

/// (말, 표시 이름, 확장자). 앞에 있는 것부터 찾으므로 긴 말을 먼저 둔다.
const KINDS: &[(&[&str], &str, &[&str])] = &[
    (&["한글 파일", "한글파일", "한글 문서", "한글문서", "hwp", "hwpx"], "한글 문서", &["hwp", "hwpx"]),
    (&["pdf"], "PDF", &["pdf"]),
    (&["엑셀", "스프레드시트", "excel", "xlsx"], "엑셀", &["xls", "xlsx", "xlsm", "csv"]),
    (&["파워포인트", "피피티", "powerpoint", "pptx", "ppt"], "파워포인트", &["ppt", "pptx"]),
    (&["워드 파일", "워드파일", "워드 문서", "워드문서", "워드", "docx"], "워드", &["doc", "docx"]),
    (&["동영상", "비디오", "영상"], "영상", VIDEOS),
    (&["이미지", "사진"], "사진", IMAGES),
    (&["음악", "노래", "음원", "녹음"], "소리", &["mp3", "flac", "wav", "m4a", "aac", "ogg", "wma"]),
    (&["압축 파일", "압축파일", "zip"], "압축 파일", &["zip", "7z", "rar", "egg", "alz", "tar", "gz"]),
    (&["설치 파일", "설치파일"], "설치 파일", &["exe", "msi", "msix"]),
    (&["텍스트 파일", "텍스트파일", "메모장"], "텍스트", &["txt", "md"]),
    (&["문서"], "문서", DOCS),
];

const FOLDERS: &[(&[&str], &str, &str)] = &[
    (&["다운로드 폴더", "다운로드폴더", "다운로드"], "다운로드 폴더", "downloads"),
    (&["바탕화면", "바탕 화면"], "바탕 화면", "desktop"),
    (&["원드라이브", "onedrive"], "OneDrive", "onedrive"),
];

/// 같은 뜻으로 함께 찾는 말.
const SAME: &[&[&str]] = &[
    &["계약서", "contract", "agreement"],
    &["영수증", "receipt"],
    &["청구서", "invoice"],
    &["견적서", "견적", "quotation", "estimate"],
    &["이력서", "resume", "curriculum"],
    &["자기소개서", "자소서"],
    &["보고서", "레포트", "리포트", "report"],
    &["여권", "passport"],
    &["신분증", "주민등록증", "운전면허"],
    &["증명서", "certificate"],
    &["스크린샷", "캡처", "캡쳐", "screenshot", "capture"],
    &["회의록", "minutes"],
    &["발표", "presentation"],
    &["일정", "schedule"],
    &["과제", "assignment", "homework"],
    &["가계부", "budget"],
    &["티켓", "ticket"],
    &["배경화면", "wallpaper"],
];

/// 뜻이 없어 찾지 않는 말.
const SKIP: &[&str] = &[
    "받은", "받았던", "저장한", "저장했던", "찍은", "찍었던", "만든", "만들었던", "작성한", "작성했던", "쓴", "썼던", "수정한", "고친", "보낸", "올린", "다운받은", "내려받은",
    "다운로드한", "캡처한", "캡쳐한", "녹음한", "파일", "파일들", "자료", "찾아줘", "찾아", "찾기", "보여줘", "어디", "있는", "있던", "들어있는", "들어", "들어간", "적힌", "나온", "나오는", "관련", "관련된",
    "대한", "내", "나의", "그", "이", "저", "좀", "것", "거", "무렵", "쯤", "때", "사이", "정도", "에", "에서", "안에", "속", "폴더", "예전", "옛날", "내용", "이름", "제목",
    "인", "된", "한", "큰", "작은",
];

const TAILS: &[&str] = &[
    "이라는", "라는", "에서는", "에서", "으로", "이랑", "에게", "한테", "부터", "까지", "처럼", "하고", "라고", "은", "는", "이", "가", "을", "를", "에", "로", "의", "와", "과", "랑", "도", "만",
];

/// 받침 같은 조사를 뗀다. 앞에 두 글자 이상 남을 때만 뗀다.
fn stem(w: &str) -> &str {
    TAILS.iter().find_map(|t| w.strip_suffix(t).filter(|s| s.chars().count() >= 2 && s.chars().all(|c| !c.is_ascii()))).unwrap_or(w)
}

fn day(y: i32, m: u32, d: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(y, m, d)
}

fn month_after(d: NaiveDate, n: u32) -> NaiveDate {
    d.checked_add_months(Months::new(n)).unwrap_or(d)
}

type Range = (NaiveDate, NaiveDate);

/// 글에서 날짜 표현을 찾아 떼어낸다.
fn dates(text: &mut String, today: NaiveDate) -> Option<(String, Range)> {
    let mut said: Vec<String> = vec![];
    let tomorrow = today + Days::new(1);
    let year = |y: i32| Some((day(y, 1, 1)?, day(y + 1, 1, 1)?));
    let this_month = day(today.year(), today.month(), 1)?;
    let monday = today - Days::new(today.weekday().num_days_from_monday().into());

    // 하루나 한 주처럼 그 자체로 끝나는 표현
    let whole: [(&[&str], Range); 10] = [
        (&["그저께", "그제", "엊그제"], (today - Days::new(2), today - Days::new(1))),
        (&["어제"], (today - Days::new(1), today)),
        (&["오늘"], (today, tomorrow)),
        (&["지지난주", "저저번 주", "지지난 주"], (monday - Days::new(14), monday - Days::new(7))),
        (&["지난주", "지난 주", "저번주", "저번 주"], (monday - Days::new(7), monday)),
        (&["이번주", "이번 주", "금주"], (monday, tomorrow)),
        (&["지지난달", "지지난 달", "저저번 달"], (this_month - Months::new(2), this_month - Months::new(1))),
        (&["지난달", "지난 달", "저번달", "저번 달"], (this_month - Months::new(1), this_month)),
        (&["이번달", "이번 달", "이달"], (this_month, tomorrow)),
        (&["최근", "요즘", "얼마 전", "얼마전"], (today - Days::new(30), tomorrow)),
    ];
    for (names, range) in whole {
        if let Some(n) = names.iter().find(|n| starts_word(text, n)) {
            cut(text, n);
            return Some((n.to_string(), range));
        }
    }
    // N일/주/달/개월 전
    if let Some((n, unit, raw)) = ago(text) {
        cut(text, &raw);
        // 사람이 말하는 "3개월 전"은 정확한 날이 아니므로 앞뒤로 조금 넓힌다.
        let r = match unit {
            "일" => (today - Days::new(n), today - Days::new(n) + Days::new(1)),
            "주" => (monday - Days::new(7 * n), monday - Days::new(7 * n) + Days::new(7)),
            "년" => year(today.year() - n as i32)?,
            _ => (this_month - Months::new(n as u32), month_after(this_month - Months::new(n as u32), 1)),
        };
        if unit != "년" {
            return Some((raw, r));
        }
        said.push(raw);
        return finish(text, said, Some(r.0.year()), today);
    }

    let mut y = None;
    for (names, n) in [(&["재작년"][..], 2), (&["작년", "지난해", "전년도"][..], 1), (&["올해", "금년"][..], 0)] {
        if let Some(w) = names.iter().find(|w| starts_word(text, w)) {
            cut(text, w);
            said.push(w.to_string());
            y = Some(today.year() - n);
            break;
        }
    }
    if y.is_none() {
        if let Some((n, raw)) = number_before(text, "년").filter(|(n, _)| (1990..2100).contains(n) || (0..100).contains(n)) {
            cut(text, &raw);
            let full = if n < 100 { 2000 + n } else { n };
            said.push(format!("{full}년"));
            y = Some(full);
        }
    }
    finish(text, said, y, today)
}

/// 연도 안의 달, 계절, 반기, 날짜.
fn finish(text: &mut String, mut said: Vec<String>, y: Option<i32>, today: NaiveDate) -> Option<(String, Range)> {
    // 연도가 없으면 오늘 이전에서 가장 가까운 때로 본다.
    let recent = |make: &dyn Fn(i32) -> Option<Range>| match y {
        Some(y) => make(y),
        None => make(today.year()).filter(|r| r.0 <= today).or_else(|| make(today.year() - 1)),
    };
    if let Some((m, raw)) = number_before(text, "월").filter(|(m, _)| (1..=12).contains(m)) {
        cut(text, &raw);
        said.push(format!("{m}월"));
        if let Some((d, raw)) = number_before(text, "일").filter(|(d, _)| (1..=31).contains(d)) {
            cut(text, &raw);
            said.push(format!("{d}일"));
            let r = recent(&|y| day(y, m as u32, d as u32).map(|a| (a, a + Days::new(1))))?;
            return Some((said.join(" "), r));
        }
        let part = [("초", 0, 10), ("말", 20, 31)].into_iter().find(|(w, ..)| text.split(' ').any(|t| t.strip_prefix(w).is_some_and(|r| r.is_empty() || r == "에")));
        if let Some((w, ..)) = part {
            cut(text, w);
            said.push(w.into());
        }
        let r = recent(&|y| {
            let (a, end) = (day(y, m as u32, 1)?, month_after(day(y, m as u32, 1)?, 1));
            Some(part.map_or((a, end), |(_, from, to)| (a + Days::new(from), end.min(a + Days::new(to)))))
        })?;
        return Some((said.join(" "), r));
    }
    for (names, m, len) in [(&["봄"][..], 3, 3), (&["여름"][..], 6, 3), (&["가을"][..], 9, 3), (&["겨울"][..], 12, 3), (&["상반기"][..], 1, 6), (&["하반기"][..], 7, 6), (&["연초", "년초"][..], 1, 2), (&["연말", "년말"][..], 11, 2)] {
        let Some(w) = names.iter().find(|w| starts_word(text, w) && word_is(text, w)) else { continue };
        cut(text, w);
        said.push(w.to_string());
        let r = recent(&|y| day(y, m, 1).map(|a| (a, month_after(a, len))))?;
        return Some((said.join(" "), r));
    }
    let y = y?;
    Some((said.join(" "), (day(y, 1, 1)?, day(y + 1, 1, 1)?)))
}

/// 낱말의 앞부분에 나오는지. "해오늘"처럼 중간에 걸린 것은 뺀다.
fn starts_word(text: &str, w: &str) -> bool {
    text.find(w).is_some_and(|i| i == 0 || text[..i].ends_with(' '))
}

/// "봄이엔터"처럼 다른 말의 일부가 아닌지 본다.
fn word_is(text: &str, w: &str) -> bool {
    text.split_whitespace().any(|t| t == w || TAILS.iter().any(|x| t.strip_suffix(x) == Some(w)) || t.strip_prefix(w).is_some_and(|r| ["방학", "휴가", "학기", "쯤", "무렵"].iter().any(|x| r.starts_with(x))))
}

/// 표현과 바로 붙은 조사를 지운다.
fn cut(text: &mut String, w: &str) {
    let Some(i) = text.find(w) else { return };
    let rest = &text[i + w.len()..];
    let end = rest.find(' ').unwrap_or(rest.len());
    let tail = &rest[..end];
    let drop = if tail.is_empty() || TAILS.contains(&tail) || ["쯤", "쯤에", "무렵", "달", "인"].contains(&tail) { end } else { 0 };
    let after = rest[drop..].to_string();
    *text = format!("{} {}", &text[..i], after).split_whitespace().collect::<Vec<_>>().join(" ");
}

fn number_before(text: &str, unit: &str) -> Option<(i32, String)> {
    for (i, _) in text.match_indices(unit) {
        let head = text[..i].trim_end();
        let digits: String = head.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect();
        if let Ok(n) = digits.parse() {
            let start = head.len() - digits.len();
            return Some((n, text[start..i + unit.len()].to_string()));
        }
    }
    None
}

fn ago(text: &str) -> Option<(u64, &'static str, String)> {
    let i = text.find(" 전")?;
    let head = &text[..i];
    let units: [(&str, &'static str); 6] = [("개월", "달"), ("달", "달"), ("주일", "주"), ("주", "주"), ("일", "일"), ("년", "년")];
    for (u, unit) in units {
        let Some(h) = head.strip_suffix(u) else { continue };
        let h = h.trim_end();
        let word = h.rsplit(' ').next()?;
        let n = word.parse().ok().or_else(|| {
            [("일", 1), ("한", 1), ("두", 2), ("세", 3), ("네", 4), ("몇", 3)].iter().find(|(w, _)| *w == word).map(|x| x.1)
        })?;
        if n > 1200 {
            return None;
        }
        return Some((n, unit, text[h.len() - word.len()..i + " 전".len()].to_string()));
    }
    None
}

/// "100MB 이상" 같은 크기.
fn sizes(text: &mut String) -> Option<(String, Option<u64>, Option<u64>)> {
    for (unit, by) in [("gb", 1u64 << 30), ("기가", 1 << 30), ("mb", 1 << 20), ("메가", 1 << 20)] {
        let Some((n, raw)) = number_before(text, unit) else { continue };
        let i = text.find(&raw)? + raw.len();
        let tail = text[i..].trim_start_matches("바이트").trim_start();
        let (word, low) = [("이상", true), ("넘는", true), ("보다 큰", true), ("이하", false), ("보다 작은", false), ("미만", false)].into_iter().find(|(w, _)| tail.starts_with(w))?;
        let end = text.len() - tail.len() + word.len();
        let start = text.find(&raw)?;
        let label = format!("{n}{} {}", if by == 1 << 30 { "GB" } else { "MB" }, if low { "이상" } else { "이하" });
        *text = format!("{} {}", &text[..start], text[end..].trim_start_matches("의")).split_whitespace().collect::<Vec<_>>().join(" ");
        let b = n as u64 * by;
        return Some((label, low.then_some(b), (!low).then_some(b)));
    }
    None
}

/// `off`에 든 조건은 쓰지 않는다. 뺀 조건의 말을 다시 낱말로 찾지도 않는다.
pub fn parse(text: &str, today: NaiveDate, off: &[String]) -> Query {
    let mut q = Query::default();
    let mut t = crate::norm(text).split_whitespace().collect::<Vec<_>>().join(" ");
    t = t.trim_end_matches(['?', '.', '!']).to_string();
    let chip = |q: &mut Query, what: What, id: String, label: String| {
        if off.contains(&id) {
            return false;
        }
        q.chips.push(Chip { id, what, label });
        true
    };

    // 따옴표로 묶은 말은 그대로 찾는다.
    let mut quoted = vec![];
    while let Some(a) = t.find('"') {
        let Some(b) = t[a + 1..].find('"').map(|b| a + 1 + b) else { break };
        quoted.push(t[a + 1..b].trim().to_string());
        t = format!("{} {}", &t[..a], &t[b + 1..]);
    }

    if let Some((label, min, max)) = sizes(&mut t) {
        if chip(&mut q, What::Size, "size".into(), label) {
            (q.min, q.max) = (min, max);
        }
    }
    if let Some((label, r)) = dates(&mut t, today) {
        let last = r.1 - Days::new(1);
        let span = if r.0 == last { r.0.format("%Y.%-m.%-d").to_string() } else { format!("{} ~ {}", r.0.format("%Y.%-m.%-d"), last.format("%Y.%-m.%-d")) };
        if chip(&mut q, What::Date, "date".into(), format!("{label} ({span})")) {
            q.dates = Some(r);
            q.when = Some(label);
        }
    }
    for (names, label, key) in FOLDERS {
        if let Some(n) = names.iter().find(|n| starts_word(&t, n) && !t.contains(&format!("{n}한"))) {
            cut(&mut t, n);
            if chip(&mut q, What::Folder, "folder".into(), label.to_string()) {
                q.folder = Some(key);
            }
            break;
        }
    }
    // 종류는 하나만 고른다. "계약서 문서 PDF"면 더 좁은 PDF.
    for (names, label, exts) in KINDS {
        let Some(n) = names.iter().find(|n| {
            t.split_whitespace().any(|w| w == **n || stem(w) == **n || w.trim_start_matches('.') == **n) || (n.contains(' ') && t.contains(**n))
        }) else { continue };
        cut(&mut t, n);
        if q.kind.is_none() && !off.iter().any(|o| o == "kind") && chip(&mut q, What::Kind, "kind".into(), label.to_string()) {
            q.kind = Some(label.to_string());
            q.exts = exts.to_vec();
        }
    }
    let words = quoted.into_iter().chain(t.split_whitespace().filter(|w| !SKIP.contains(w)).map(|w| stem(w).to_string()));
    for w in words {
        let w = w.trim_matches([',', '\'', '(', ')']).to_string();
        if w.is_empty() || SKIP.contains(&w.as_str()) || q.words.iter().any(|x| x[0] == w) || !chip(&mut q, What::Word, format!("w:{w}"), w.clone()) {
            continue;
        }
        let mut all = vec![w.clone()];
        for s in SAME.iter().filter(|s| s.contains(&w.as_str())) {
            all.extend(s.iter().filter(|x| **x != w).map(|x| x.to_string()));
        }
        q.words.push(all);
    }
    q
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(t: &str) -> Query {
        parse(t, NaiveDate::from_ymd_opt(2026, 12, 27).unwrap(), &[])
    }
    fn range(t: &str) -> String {
        p(t).dates.map_or("없음".into(), |(a, b)| format!("{a} {}", b - Days::new(1)))
    }
    fn words(q: &Query) -> Vec<&str> {
        q.words.iter().map(|w| w[0].as_str()).collect()
    }

    #[test]
    fn the_example_sentence() {
        let q = p("작년 여름에 받은 계약서 PDF");
        assert_eq!(q.dates.unwrap(), (NaiveDate::from_ymd_opt(2025, 6, 1).unwrap(), NaiveDate::from_ymd_opt(2025, 9, 1).unwrap()));
        assert_eq!((q.kind.as_deref(), q.exts.clone(), words(&q)), (Some("PDF"), vec!["pdf"], vec!["계약서"]));
        assert!(q.words[0].contains(&"contract".to_string()));
        assert_eq!(q.chips.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(), ["작년 여름 (2025.6.1 ~ 2025.8.31)", "PDF", "계약서"]);
    }

    #[test]
    fn date_words() {
        for (t, want) in [
            ("오늘 받은 사진", "2026-12-27 2026-12-27"),
            ("어제 저장한 파일", "2026-12-26 2026-12-26"),
            ("지난주 회의록", "2026-12-14 2026-12-20"),
            ("이번 주에 만든 문서", "2026-12-21 2026-12-27"),
            ("지난달 영수증", "2026-11-01 2026-11-30"),
            ("3월에 찍은 사진", "2026-03-01 2026-03-31"),
            ("작년 12월 25일 사진", "2025-12-25 2025-12-25"),
            ("2024년 보고서", "2024-01-01 2024-12-31"),
            ("23년 상반기 매출", "2023-01-01 2023-06-30"),
            ("재작년 가을 제주도", "2024-09-01 2024-11-30"),
            ("2년 전 겨울 스키장", "2024-12-01 2025-02-28"),
            ("3개월 전에 쓴 글", "2026-09-01 2026-09-30"),
            ("두 달 전 캡처", "2026-10-01 2026-10-31"),
            ("일주일 전 엑셀", "2026-12-14 2026-12-20"),
            ("올해 5월 초 견적서", "2026-05-01 2026-05-10"),
            ("봄이엔터 계약서", "없음"),
            ("회의 자료", "없음"),
        ] {
            assert_eq!(range(t), want, "{t}");
        }
    }

    #[test]
    fn kinds_words_and_sizes() {
        let q = p("제주도에서 찍은 사진");
        assert_eq!((q.kind.as_deref(), words(&q)), (Some("사진"), vec!["제주도"]));
        let q = p("바탕화면에 있는 이력서 한글 파일 찾아줘");
        assert_eq!((q.folder, q.kind.as_deref(), words(&q)), (Some("desktop"), Some("한글 문서"), vec!["이력서"]));
        let q = p("100MB 이상 동영상");
        assert_eq!((q.min, q.max, q.kind.as_deref(), words(&q)), (Some(100 << 20), None, Some("영상"), vec![]));
        let q = p("\"작년 결산\" 엑셀");
        assert_eq!((words(&q), q.dates), (vec!["작년 결산"], None));
        // 두 글자 낱말의 끝 글자는 조사로 보지 않는다.
        assert_eq!(words(&p("논의 강의 사과")), ["논의", "강의", "사과"]);
        assert!(p("").chips.is_empty());
    }

    #[test]
    fn removed_conditions_are_ignored() {
        let q = parse("작년 계약서 PDF", NaiveDate::from_ymd_opt(2026, 12, 27).unwrap(), &["date".into(), "kind".into()]);
        assert_eq!((q.dates, q.exts.len(), words(&q)), (None, 0, vec!["계약서"]));
    }
}
