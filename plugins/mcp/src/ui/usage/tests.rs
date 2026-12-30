use super::*;
use tempfile::tempdir;

fn scan(root: &Path) -> Scan {
    let mut s = Scan::new(MAX_ENTRIES, MAX_TIME);
    s.measure(root, || false).unwrap();
    s
}

#[test]
fn counts_only_evidence_entries_across_runs_and_never_modifies_files() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let evidence = root.join("evidence");
    assert!(Scan::new(100, MAX_TIME).measure(root, || false).is_err());
    fs::create_dir(&evidence).unwrap();
    fs::write(root.join("access-token"), b"outside").unwrap();
    fs::write(root.join("upload-source"), b"outside too").unwrap();
    let empty = scan(root);
    assert_eq!((empty.files, empty.bytes, empty.partial), (0, 0, false));
    let files = [
        ("old/upload/metadata.json", "meta"),
        ("new/exec/output.jsonl", "hello"),
        ("new/download/partial.tmp", "bytes"),
        ("new/staging", "x"),
        ("orphan", "y"),
    ];
    for (name, body) in files {
        let path = evidence.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    fs::hard_link(evidence.join("orphan"), evidence.join("hard")).unwrap();
    let length = 8 * 1024 * 1024;
    fs::File::create(evidence.join("new/download/sparse"))
        .unwrap()
        .set_len(length)
        .unwrap();
    let result = scan(root);
    assert_eq!(
        (result.files, result.bytes, result.partial),
        (7, length + 17, false)
    );
    for (name, body) in files {
        assert_eq!(fs::read_to_string(evidence.join(name)).unwrap(), body);
    }
    fs::create_dir(evidence.join("new/download/extra")).unwrap();
    fs::write(evidence.join("new/download/extra/not-counted"), b"other").unwrap();
    let result = scan(root);
    assert_eq!(
        (result.files, result.bytes, result.partial),
        (7, length + 17, true)
    );
}

#[test]
fn stop_on_cancel_and_report_incomplete_totals() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let evidence = root.join("evidence");
    fs::create_dir(&evidence).unwrap();
    for name in ["a", "b", "c"] {
        fs::write(evidence.join(name), b"x").unwrap();
    }
    let mut s = Scan::new(2, MAX_TIME);
    s.measure(root, || false).unwrap();
    assert_eq!((s.files, s.bytes, s.partial), (2, 2, true));
    let mut s = Scan::new(10, Duration::ZERO);
    s.measure(root, || false).unwrap();
    assert_eq!((s.files, s.bytes, s.partial), (0, 0, true));
    let mut s = Scan::new(10, MAX_TIME);
    assert_eq!(
        s.measure(root, || true).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
    s.add(u64::MAX);
    s.add(1);
    assert_eq!((s.files, s.bytes, s.partial), (1, u64::MAX, true));
}

#[test]
fn directory_removed_during_a_scan_is_partial_and_the_next_read_is_fresh() {
    let tmp = tempdir().unwrap();
    let evidence = tmp.path().join("evidence");
    let run = evidence.join("run");
    fs::create_dir_all(&run).unwrap();
    let calls = std::cell::Cell::new(0);
    let mut s = Scan::new(10, MAX_TIME);
    s.measure(tmp.path(), || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            fs::remove_dir(&run).unwrap();
            fs::write(evidence.join("added"), b"new").unwrap();
        }
        false
    })
    .unwrap();
    assert!(s.partial);
    let fresh = scan(tmp.path());
    assert_eq!((fresh.files, fresh.bytes, fresh.partial), (1, 3, false));
}

#[cfg(unix)]
#[test]
fn links_sockets_and_inaccessible_subtrees_are_not_followed() {
    use std::os::unix::{
        fs::{symlink, PermissionsExt},
        net::UnixListener,
    };
    let tmp = tempdir().unwrap();
    let root = tmp.path();
    let evidence = root.join("evidence");
    let outside = root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("test"), b"outside").unwrap();
    symlink(&outside, &evidence).unwrap();
    assert!(Scan::new(100, MAX_TIME).measure(root, || false).is_err());
    fs::remove_file(&evidence).unwrap();
    fs::create_dir_all(evidence.join("run")).unwrap();
    symlink(&outside, evidence.join("run/link")).unwrap();
    symlink(outside.join("test"), evidence.join("file")).unwrap();
    symlink(&evidence, evidence.join("cycle")).unwrap();
    let _socket = UnixListener::bind(evidence.join("socket")).unwrap();
    let s = scan(root);
    assert_eq!((s.files, s.bytes, s.partial), (0, 0, true));
    let restricted = evidence.join("run/private");
    fs::create_dir(&restricted).unwrap();
    fs::write(restricted.join("test"), b"x").unwrap();
    fs::set_permissions(&restricted, fs::Permissions::from_mode(0)).unwrap();
    let denied = fs::read_dir(&restricted).is_err();
    let result = scan(root);
    fs::set_permissions(&restricted, fs::Permissions::from_mode(0o700)).unwrap();
    if denied {
        assert!(result.partial && result.files == 0);
    }
}
