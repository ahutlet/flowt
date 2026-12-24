//! Databases with several users at once: visitors of a site, some of whose
//! answers stop in the middle of a change, and two programs with one file.

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use flowt_tests::root;

/// An empty folder for one test.
fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("database-{name}"));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).unwrap();
    // The system shows open files this way.
    path.canonicalize().unwrap()
}

fn build(folder: &Path, source: &Path, sanitizer: Option<&str>) -> PathBuf {
    let mut command = Command::new(flowt_tests::flowt());
    command.arg("build").arg(source).current_dir(folder);
    if let Some(sanitizer) = sanitizer {
        command.env("FLOWT_SANITIZE", sanitizer);
    }
    let built = command.output().unwrap();
    let errors = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "{errors}");
    folder.join(source.file_stem().unwrap())
}

struct Site(Child, u16);

impl Drop for Site {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Site {
    fn start(program: &Path, file: &Path) -> Site {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let errors = fs::File::create(file.with_extension("errors")).unwrap();
        let mut child = Command::new(program)
            .arg(format!("127.0.0.1:{port}"))
            .arg(file)
            .stdout(Stdio::null())
            .stderr(errors)
            .spawn()
            .unwrap();
        let start = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            assert!(child.try_wait().unwrap().is_none(), "the site ended");
            assert!(start.elapsed() < Duration::from_secs(20), "it never starts");
            std::thread::sleep(Duration::from_millis(20));
        }
        Site(child, port)
    }

    /// The status and the body of an answer.
    fn get(&self, path: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.1)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .unwrap();
        let request = format!("GET {path} HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").expect("it has a head");
        (head[9..12].parse().unwrap(), body.to_string())
    }
}

/// Each visit gets the next number. If two changes ever got into each other, or
/// a half one stayed, a number would be missing or there twice.
fn visit_at_once(name: &str, sanitizer: Option<&str>) {
    let folder = folder(name);
    let program = build(
        &folder,
        &root().join("tests/database/site.flowt"),
        sanitizer,
    );
    let file = folder.join("visits.db");
    let site = Site::start(&program, &file);
    let own = format!("?file={}", file.display());
    let (visitors, rounds) = (8, 6);
    std::thread::scope(|scope| {
        for _ in 0..visitors {
            scope.spawn(|| {
                for _ in 0..rounds {
                    assert_eq!(site.get("/shared"), (200, "noted".into()));
                    assert_eq!(site.get(&format!("/own{own}")), (200, "noted".into()));
                    // These two never finish what they began.
                    assert_eq!(site.get(&format!("/stop{own}")).0, 500);
                    assert_eq!(site.get("/forget"), (200, "noted".into()));
                }
            });
        }
    });
    let expected: Vec<usize> = (0..visitors * rounds * 2).collect();
    assert_eq!(site.get("/count"), (200, format!("{expected:?}")));
    // Everything that the answers opened is closed again.
    #[cfg(target_os = "linux")]
    {
        let open = fs::read_dir(format!("/proc/{}/fd", site.0.id())).unwrap();
        let open = open.filter(|link| {
            let target = fs::read_link(link.as_ref().unwrap().path());
            target.is_ok_and(|target| target.starts_with(&file))
        });
        assert_eq!(open.count(), 1);
    }
    drop(site);
    let errors = fs::read_to_string(file.with_extension("errors")).unwrap();
    assert_eq!(
        errors.matches("E0906").count(),
        visitors * rounds,
        "{errors}"
    );
    assert!(!errors.contains("Sanitizer"), "{errors}");
}

#[test]
fn visitors_share_a_database() {
    visit_at_once("site", None);
}

#[test]
fn visitors_share_a_database_with_checked_memory() {
    visit_at_once("site-memory", Some("1"));
}

#[test]
fn visitors_share_a_database_with_checked_threads() {
    visit_at_once("site-threads", Some("threads"));
}

const COUNTING: &str = r#"use database
use input

farm = open_database at "count.db" otherwise fail
run_sql "create table if not exists numbers (number integer unique)" in farm otherwise fail
for turn in 1 to 200
    run_sql "insert into numbers select coalesce(max(number), 0) + 1 from numbers" in farm otherwise fail
if count of arguments > 0
    number = 0
    read_rows "select max(number) from numbers" in farm into changing number otherwise fail
    print number
"#;

/// Two programs wait for each other. One that is ended in the middle leaves the
/// file whole.
#[test]
fn programs_share_a_file() {
    let folder = folder("programs");
    let source = folder.join("counting.flowt");
    fs::write(&source, COUNTING).unwrap();
    let program = build(&folder, &source, None);
    let start = || {
        let mut command = Command::new(&program);
        command.current_dir(&folder).spawn().unwrap()
    };
    let mut running = [start(), start(), start()];
    for child in &mut running {
        assert!(child.wait().unwrap().success());
    }
    let mut ended = start();
    std::thread::sleep(Duration::from_millis(30));
    ended.kill().unwrap();
    ended.wait().unwrap();
    let last = Command::new(&program)
        .arg("show")
        .current_dir(&folder)
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&last.stderr), "");
    let shown = String::from_utf8(last.stdout).unwrap();
    let number: i64 = shown.trim().parse().unwrap();
    assert!((800..=1000).contains(&number), "{number}");
}

#[test]
fn a_file_that_is_no_database_stays_as_it_is() {
    let folder = folder("damaged");
    fs::write(folder.join("count.db"), "This is a letter.\n".repeat(100)).unwrap();
    fs::write(folder.join("counting.flowt"), COUNTING).unwrap();
    let output = Command::new(flowt_tests::flowt())
        .args(["run", "counting.flowt"])
        .current_dir(&folder)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    let reason = "The database count.db can't be opened: file is not a database.";
    assert!(errors.contains(reason), "{errors}");
    let after = fs::read_to_string(folder.join("count.db")).unwrap();
    assert_eq!(after, "This is a letter.\n".repeat(100));
}

/// SQLite is built once, also when two programs want it at the same moment. The
/// next one finds it there.
#[test]
fn sqlite_is_built_once() {
    let folder = folder("once");
    fs::write(folder.join("counting.flowt"), COUNTING).unwrap();
    let start = |output: &str| {
        fs::create_dir_all(folder.join(output)).unwrap();
        Command::new(flowt_tests::flowt())
            .args(["build", "../counting.flowt"])
            .env("FLOWT_CACHE", folder.join("kept"))
            .current_dir(folder.join(output))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let finish = |child: Child| {
        let output = child.wait_with_output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr).into_owned();
        assert!(output.status.success(), "{errors}");
        errors.matches("Building SQLite").count()
    };
    let both = [start("one"), start("two")];
    let built: usize = both.map(finish).iter().sum();
    assert_eq!(built, 1);
    assert_eq!(finish(start("three")), 0);
    let kept = fs::read_dir(folder.join("kept")).unwrap();
    let names = kept.map(|entry| entry.unwrap().file_name().into_string().unwrap());
    let ours: Vec<String> = names.filter(|name| name.starts_with("sqlite")).collect();
    assert_eq!(ours.len(), 1, "{ours:?}");
}
