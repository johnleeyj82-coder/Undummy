//! 스캔 코드에 파일을 바꾸는 호출이 들어오면 실패한다.
#[test]
fn no_write_calls() {
    let banned = ["remove_file", "remove_dir", "fs::rename", "fs::write", "fs::copy", "File::create", "create_dir", "OpenOptions",
        "set_permissions", "set_len", "fs::hard_link", "DeleteFile", "MoveFile", "SHFileOperation", "SHEmptyRecycleBin", "set_value", "delete_value",
        "delete_subkey", "create_subkey", "KEY_WRITE", "KEY_ALL_ACCESS", "Command::new"];
    let mut read = 0;
    let dir = |d| std::fs::read_dir(format!("{}/{d}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    // 파일 찾기는 자기 색인 폴더 하나만 만든다.
    for f in dir("src").chain(dir("../find/src")) {
        let p = f.unwrap().path();
        let s = std::fs::read_to_string(&p).unwrap();
        let s = s.split("#[cfg(test)]\nmod tests").next().unwrap();
        read += 1;
        for b in banned {
            let own = usize::from(*b == *"create_dir" && p.ends_with("find/src/lib.rs"));
            assert_eq!(s.matches(b).count(), own, "{}: {b}", p.display());
        }
    }
    assert!(read >= 13);
}
