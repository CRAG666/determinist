use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use det::stamp::{write, write_later};
use tempfile::tempdir;

const STAMPED: [&str; 3] = ["src/files.rs", "src/seeding.rs", "src/copies.rs"];
const PAUSE_LITERALS: [&str; 3] = [
    "from_millis(5)",
    "from_micros(5000)",
    "from_nanos(5_000_000)",
];

fn whole_second(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).unwrap().as_secs()
}

fn set_modified(path: &Path, second: u64) {
    let time = UNIX_EPOCH + Duration::from_secs(second);
    fs::File::open(path).unwrap().set_modified(time).unwrap();
}

fn modified(path: &Path) -> u64 {
    whole_second(fs::metadata(path).unwrap().modified().unwrap())
}

fn source(relative: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)).unwrap()
}

fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(rust_files(&path));
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
    found
}

#[test]
fn b3201_writes_the_text_whether_or_not_the_file_existed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.txt");
    write(&path, "first\n").unwrap();
    write(&path, "new\n").unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
}

#[test]
fn b3202_returns_in_a_later_second_and_waits_at_most_about_a_second() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.txt");
    fs::write(&path, "old\n").unwrap();
    let before = whole_second(SystemTime::now());
    set_modified(&path, before);
    let started = Instant::now();
    write(&path, "new\n").unwrap();
    assert!(modified(&path) > before);
    assert!(started.elapsed() < Duration::from_millis(1500));
}

#[test]
fn b3203_does_not_sleep_a_second_when_the_file_is_in_an_earlier_second() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.txt");
    fs::write(&path, "old\n").unwrap();
    set_modified(&path, whole_second(SystemTime::now()) - 1);
    let started = Instant::now();
    write(&path, "new\n").unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[test]
fn write_later_first_writes_only_once_the_clock_is_past_the_modification_second() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("a.txt");
    fs::write(&path, "old\n").unwrap();
    let before = whole_second(SystemTime::now());
    set_modified(&path, before);
    let mut first_write = None;
    write_later(&path, || {
        first_write.get_or_insert_with(|| whole_second(SystemTime::now()));
        fs::write(&path, "new\n")
    })
    .unwrap();
    assert_eq!(first_write, Some(before + 1));
}

#[test]
fn b3204_stamped_modules_write_through_stamp_and_keep_no_clock_code() {
    for file in STAMPED {
        let text = source(file);
        assert!(text.contains("stamp::write"), "{file}");
        assert!(!text.contains(".modified()"), "{file} reads a time");
        assert!(!text.contains("sleep("), "{file} sleeps");
        assert!(!text.contains("from_millis"), "{file} holds a duration");
    }
}

#[test]
fn b3205_only_the_constants_file_holds_the_length_of_the_pause() {
    let files = rust_files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"));
    assert!(files.iter().any(|path| path.ends_with("src/constants.rs")));
    for file in files
        .iter()
        .filter(|path| !path.ends_with("src/constants.rs"))
    {
        let text = fs::read_to_string(file).unwrap();
        for literal in PAUSE_LITERALS {
            assert!(
                !text.contains(literal),
                "{} holds the pause",
                file.display()
            );
        }
    }
}
