//! 문서에서 글자를 꺼낸다. 파일은 읽기만 한다.

use std::io::{Cursor, Read, Seek};
use std::path::Path;
use std::time::Duration;

/// 파일 하나에서 기억할 글자 수.
const LIMIT: usize = 60_000;
/// 이보다 큰 문서는 내용을 읽지 않는다.
pub const BIGGEST: u64 = 60 << 20;

pub const READABLE: &[&str] = &["pdf", "docx", "pptx", "xlsx", "hwpx", "hwp", "txt", "md", "csv"];

/// 읽을 수 없거나 글자가 없으면 None.
pub fn extract(path: &Path, ext: &str) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    let ext = ext.to_string();
    // 잘못 만들어진 파일이 해석기를 멈추게 해도 앱은 계속 동작한다.
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
        let r = std::panic::catch_unwind(|| read(&bytes, &ext)).ok().flatten();
        let _ = tx.send(r);
    }).ok()?;
    let t = tidy(&rx.recv_timeout(Duration::from_secs(20)).ok()??);
    (t.chars().filter(|c| c.is_alphanumeric()).count() >= 2).then_some(t)
}

fn read(bytes: &[u8], ext: &str) -> Option<String> {
    match ext {
        "pdf" => pdf_extract::extract_text_from_mem(bytes).ok().filter(|t| !garbled(t)),
        "docx" => office(bytes, |n| n == "word/document.xml" || n.starts_with("word/header") || n.starts_with("word/footnotes")),
        "pptx" => office(bytes, |n| n.starts_with("ppt/slides/slide") || n.starts_with("ppt/notesSlides/")),
        "xlsx" => office(bytes, |n| n == "xl/sharedStrings.xml" || n == "xl/workbook.xml"),
        "hwpx" => office(bytes, |n| n.starts_with("Contents/section")),
        "hwp" => hwp(bytes),
        _ => Some(plain(bytes)),
    }
}

/// 글꼴 정보가 없는 PDF는 엉뚱한 글자가 나온다. 틀린 글자로 색인하지 않는다.
fn garbled(t: &str) -> bool {
    let (mut bad, mut all) = (0, 0);
    for c in t.chars().filter(|c| !c.is_whitespace()).take(4000) {
        all += 1;
        bad += usize::from(c == '\u{fffd}' || c.is_control() || ('\u{e000}'..='\u{f8ff}').contains(&c));
    }
    bad * 5 > all
}

fn plain(b: &[u8]) -> String {
    let b = &b[..b.len().min(LIMIT * 4)];
    if let Some((e, skip)) = encoding_rs::Encoding::for_bom(b) {
        return e.decode_without_bom_handling(&b[skip..]).0.into_owned();
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.into(),
        // 잘라 읽어서 마지막 글자만 깨진 UTF-8
        Err(e) if e.valid_up_to() + 4 > b.len() => String::from_utf8_lossy(&b[..e.valid_up_to()]).into_owned(),
        Err(_) => encoding_rs::EUC_KR.decode(b).0.into_owned(),
    }
}

fn office(bytes: &[u8], want: impl Fn(&str) -> bool) -> Option<String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut names: Vec<String> = z.file_names().filter_map(|n| Some(n.ok()?.into_owned())).filter(|n| want(n)).collect();
    names.sort_by_key(|n| (n.len(), n.clone()));
    let mut out = String::new();
    for n in names {
        let mut x = String::new();
        // 압축을 풀면 아주 커지는 파일도 정한 만큼만 읽는다.
        if z.by_name(&n).ok()?.take(40 << 20).read_to_string(&mut x).is_ok() {
            strip(&x, &mut out);
        }
        if out.len() > LIMIT * 4 {
            break;
        }
    }
    Some(out)
}

/// 태그를 지운다. 문단과 칸의 끝에는 빈칸을 넣고, 글자 서식 태그는 낱말을 끊지 않는다.
fn strip(x: &str, out: &mut String) {
    for piece in x.split('<').skip(1) {
        let Some((tag, text)) = piece.split_once('>') else { continue };
        let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap_or("");
        if matches!(name.rsplit(':').next(), Some("p" | "tab" | "br" | "si" | "tc" | "lineBreak" | "sheet")) {
            out.push(' ');
        }
        if name == "sheet" {
            out.push_str(tag.split("name=\"").nth(1).and_then(|n| n.split('"').next()).unwrap_or(""));
        }
        if text.contains('&') {
            out.push_str(&text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"));
        } else {
            out.push_str(text);
        }
    }
}

/// 한글 5.0 문서. 본문 문단의 글자만 읽는다.
fn hwp(bytes: &[u8]) -> Option<String> {
    let mut f = cfb::CompoundFile::open(Cursor::new(bytes)).ok()?;
    let mut head = vec![];
    f.open_stream("/FileHeader").ok()?.read_to_end(&mut head).ok()?;
    let flags = u32::from_le_bytes(head.get(36..40)?.try_into().ok()?);
    if flags & 2 != 0 {
        return None; // 암호가 걸린 문서
    }
    let mut out = String::new();
    for i in 0..256 {
        let Ok(s) = f.open_stream(format!("/BodyText/Section{i}")) else { break };
        let data = section(s, flags & 1 != 0)?;
        records(&data, &mut out);
        if out.len() > LIMIT * 4 {
            break;
        }
    }
    Some(out)
}

fn section<R: Read + Seek>(mut s: cfb::Stream<R>, packed: bool) -> Option<Vec<u8>> {
    let mut v = vec![];
    if packed {
        flate2::read::DeflateDecoder::new(s).take(40 << 20).read_to_end(&mut v).ok()?;
    } else {
        s.read_to_end(&mut v).ok()?;
    }
    Some(v)
}

fn records(d: &[u8], out: &mut String) {
    const PARA_TEXT: u32 = 67;
    let mut i = 0;
    while let Some(h) = d.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())) {
        i += 4;
        let mut len = (h >> 20) as usize;
        if len == 0xfff {
            let Some(b) = d.get(i..i + 4) else { return };
            len = u32::from_le_bytes(b.try_into().unwrap()) as usize;
            i += 4;
        }
        let Some(body) = i.checked_add(len).and_then(|e| d.get(i..e)) else { return };
        i += len;
        if h & 0x3ff != PARA_TEXT {
            continue;
        }
        let u: Vec<u16> = body.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let (mut k, mut run) = (0, vec![]);
        while k < u.len() {
            match u[k] {
                0 | 10 | 13 | 24..=31 => { run.push(32); k += 1 }
                // 표나 그림 같은 개체 표시는 여덟 칸을 차지한다.
                1..=23 => { run.push(32); k += 8 }
                c => { run.push(c); k += 1 }
            }
        }
        out.push_str(&String::from_utf16_lossy(&run));
        out.push(' ');
    }
}

/// 빈칸을 하나로 줄이고 앞부분만 남긴다.
pub fn tidy(t: &str) -> String {
    let mut out = String::with_capacity(t.len().min(LIMIT * 3));
    let mut n = 0;
    for w in t.split(|c: char| c.is_whitespace() || c.is_control() || c == '\u{fffd}').filter(|w| !w.is_empty()) {
        if n > 0 {
            out.push(' ');
        }
        out.push_str(w);
        n += w.chars().count() + 1;
        if n > LIMIT {
            break;
        }
    }
    out
}

/// 글자 인식은 한글을 한 글자씩 띄워 돌려준다. 한글 사이의 빈칸을 없앤다.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn join_hangul(t: &str) -> String {
    let c: Vec<char> = t.chars().collect();
    let ko = |i: usize| c.get(i).is_some_and(|c| ('가'..='힣').contains(c));
    c.iter().enumerate().filter(|(i, x)| !(**x == ' ' && *i > 0 && ko(i - 1) && ko(i + 1))).map(|(_, x)| *x).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zipped(files: &[(&str, &str)]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        for (n, t) in files {
            z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(t.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn office_files() {
        let d = zipped(&[("word/document.xml", "<w:document><w:p><w:r><w:t>임대차 계</w:t></w:r><w:r><w:t>약서 A&amp;B</w:t></w:r></w:p><w:p><w:t>보증금</w:t></w:p></w:document>"), ("word/styles.xml", "<x>무시</x>")]);
        assert_eq!(tidy(&read(&d, "docx").unwrap()), "임대차 계약서 A&B 보증금");
        let x = zipped(&[("xl/sharedStrings.xml", "<sst><si><t>식비</t></si><si><t>교통비</t></si></sst>"), ("xl/workbook.xml", r#"<workbook><sheets><sheet name="12월" sheetId="1"/></sheets></workbook>"#)]);
        assert_eq!(tidy(&read(&x, "xlsx").unwrap()), "12월 식비 교통비");
        let h = zipped(&[("Contents/section0.xml", "<hs:sec><hp:p><hp:run><hp:t>가정통신문</hp:t></hp:run></hp:p></hs:sec>")]);
        assert_eq!(tidy(&read(&h, "hwpx").unwrap()), "가정통신문");
        assert!(read(b"broken", "docx").is_none());
    }

    #[test]
    fn hwp_paragraphs() {
        // "근로" 다음에 표 같은 개체 표시(2번, 여덟 칸)가 있고 "계약서"가 이어진다.
        let mut u: Vec<u16> = "근로".encode_utf16().collect();
        u.extend([2, 0, 0, 0, 0, 0, 0, 2]);
        u.extend("계약서\r".encode_utf16());
        let text: Vec<u8> = u.into_iter().flat_map(u16::to_le_bytes).collect();
        let mut rec = (67u32 | (text.len() as u32) << 20).to_le_bytes().to_vec();
        rec.extend(&text);
        let mut z = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::default());
        z.write_all(&rec).unwrap();
        let mut f = cfb::CompoundFile::create(Cursor::new(vec![])).unwrap();
        let mut head = vec![0u8; 256];
        head[36] = 1;
        f.create_stream("/FileHeader").unwrap().write_all(&head).unwrap();
        f.create_storage("/BodyText").unwrap();
        f.create_stream("/BodyText/Section0").unwrap().write_all(&z.finish().unwrap()).unwrap();
        assert_eq!(tidy(&read(&f.into_inner().into_inner(), "hwp").unwrap()), "근로 계약서");
    }

    #[test]
    fn korean_text_files() {
        assert_eq!(plain("안녕".as_bytes()), "안녕");
        assert_eq!(plain(&encoding_rs::EUC_KR.encode("안녕하세요").0), "안녕하세요");
        assert_eq!(plain(&[0xff, 0xfe, 0x48, 0xc5]), "안");
        assert_eq!(join_hangul("계 약 서 No 12 제 출"), "계약서 No 12 제출");
        assert!(garbled("\u{fffd}\u{fffd}ab") && !garbled("계약서"));
    }

    #[test]
    fn a_broken_pdf_does_not_stop_the_app() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("a.pdf");
        std::fs::write(&p, b"%PDF-1.7\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\ntrailer<</Root 1 0 R>>").unwrap();
        assert_eq!(extract(&p, "pdf"), None);
    }
}
