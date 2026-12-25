//! The library part `network`: serving pages and asking for them, with
//! visitors and sites that do it right, slowly or wrong.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use flowt_tests::root;

/// Builds a program of these tests. Each test has a folder of its own.
fn build(test: &str, source: &str, sanitizer: Option<&str>) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("network-{test}"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut command = Command::new(flowt_tests::flowt());
    command.arg("build").arg(root().join(source));
    if let Some(sanitizer) = sanitizer {
        command.env("FLOWT_SANITIZE", sanitizer);
    }
    let built = command.current_dir(&folder).output().unwrap();
    let errors = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "{errors}");
    folder.join(Path::new(source).file_stem().unwrap())
}

/// A port that nothing uses at the moment. It is below those that systems give to connections,
/// so none of the many connections here can take it before the server does.
fn free_port() -> u16 {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    loop {
        let step = NEXT.fetch_add(1, Ordering::Relaxed) + std::process::id() * 97;
        let port = 20_000 + (step % 12_000) as u16;
        if TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

unsafe extern "C" {
    fn signal(signal: i32, action: usize) -> usize;
    fn setrlimit(resource: i32, limit: *const [u64; 2]) -> i32;
}

/// How many files and connections this program can have open. Those that it starts get the
/// same limit. Nothing happens if the system doesn't allow so many.
fn allow_files(count: u64, most: u64) {
    let resource = if cfg!(target_os = "macos") { 8 } else { 7 };
    // SAFETY: both numbers are there as long as the call takes.
    unsafe { setrlimit(resource, &[count, most]) };
}

/// A server that runs until the end of its test.
struct Site {
    child: Child,
    port: u16,
    /// What it writes, and its errors. Something has to read them all the time,
    /// because a program waits when nobody does.
    written: [Option<JoinHandle<String>>; 2],
}

fn read_along(mut from: impl Read + Send + 'static) -> Option<JoinHandle<String>> {
    Some(std::thread::spawn(move || {
        let mut text = String::new();
        from.read_to_string(&mut text).unwrap();
        text
    }))
}

impl Site {
    fn start(program: &Path) -> Site {
        Site::start_at(program, free_port())
    }

    fn start_at(program: &Path, port: u16) -> Site {
        Site::start_all(program, port, &[])
    }

    /// With more words after its address.
    fn start_with(program: &Path, words: &[&str]) -> Site {
        Site::start_all(program, free_port(), words)
    }

    fn start_all(program: &Path, port: u16, words: &[&str]) -> Site {
        let mut command = Command::new(program);
        command.arg(format!("127.0.0.1:{port}")).args(words);
        Site::start_command(command, port)
    }

    fn start_command(mut command: Command, port: u16) -> Site {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        // A shell that starts the tests in the background has them ignore Ctrl+C, and so would
        // the program.
        let hears_everything = || {
            // SAFETY: this only says that the usual thing happens after SIGINT, which is 2.
            unsafe { signal(2, 0) };
            Ok(())
        };
        // SAFETY: what is above can be done between starting a program and running it.
        let mut child = unsafe { command.pre_exec(hears_everything) }
            .spawn()
            .unwrap();
        let start = Instant::now();
        while TcpStream::connect(("127.0.0.1", port)).is_err() {
            if let Some(status) = child.try_wait().unwrap() {
                panic!("the server ended: {status}");
            }
            assert!(start.elapsed() < Duration::from_secs(20), "it never starts");
            std::thread::sleep(Duration::from_millis(20));
        }
        let output = read_along(child.stdout.take().unwrap());
        let errors = read_along(child.stderr.take().unwrap());
        let written = [output, errors];
        Site {
            child,
            port,
            written,
        }
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(20)))
            .unwrap();
        stream
    }

    /// Sends this and reads until the server ends the connection.
    fn send(&self, request: &[u8]) -> String {
        let mut stream = self.connect();
        // The server may refuse before it has read everything.
        let _ = stream.write_all(request);
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        String::from_utf8(answer).unwrap()
    }

    fn get(&self, path: &str) -> String {
        self.send(format!("GET {path} HTTP/1.1\r\nHost: a\r\nConnection: close\r\n\r\n").as_bytes())
    }

    /// Ends the server, and gives what it wrote.
    fn stop(mut self) -> (String, String) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
        let [output, errors] = (self.written.each_mut()).map(|part| part.take().unwrap());
        (output.join().unwrap(), errors.join().unwrap())
    }
}

impl Drop for Site {
    fn drop(&mut self) {
        // Whether the server had ended by itself says most about what went wrong.
        let ended = self.child.try_wait();
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::thread::panicking() {
            let [output, errors] = (self.written.each_mut()).map(|part| part.take());
            let read = |part: Option<std::thread::JoinHandle<String>>| {
                part.and_then(|part| part.join().ok()).unwrap_or_default()
            };
            eprintln!("the server before it was stopped: {ended:?}");
            eprintln!("it wrote:\n{}\nand:\n{}", read(output), read(errors));
        }
    }
}

fn body(answer: &str) -> &str {
    answer.split_once("\r\n\r\n").expect("it has a head").1
}

/// Reads one answer from a connection that stays open.
fn read_answer(stream: &mut BufReader<TcpStream>) -> (String, String) {
    let mut head = String::new();
    while !head.ends_with("\r\n\r\n") {
        assert!(stream.read_line(&mut head).unwrap() > 0, "it ended: {head}");
    }
    let length = head
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .map_or(0, |length| length.parse().unwrap());
    let mut body = vec![0; length];
    stream.read_exact(&mut body).unwrap();
    (head, String::from_utf8(body).unwrap())
}

/// Everything a visitor of the farm can do, right or wrong.
fn visit_farm(test: &str, sanitizer: Option<&str>) {
    let site = Site::start(&build(test, "examples/web/farm_site.flowt", sanitizer));
    let front = site.get("/");
    assert!(front.starts_with("HTTP/1.1 200 OK\r\n"), "{front}");
    assert!(front.contains("Content-Type: text/html; charset=utf-8\r\n"));
    assert!(front.contains("Connection: close\r\n"));
    assert!(body(&front).contains("<li>Bella, a cow</li>"), "{front}");

    let form = "name=Zo%C3%A9+%3Cb%3E&kind=goat";
    let head = "POST /animals HTTP/1.1\r\nHost: a\r\nConnection: close\r\n";
    let request = format!("{head}Content-Length: {}\r\n\r\n{form}", form.len());
    let answer = site.send(request.as_bytes());
    assert!(answer.starts_with("HTTP/1.1 303 See Other\r\nLocation: /\r\n"));
    let front = site.get("/");
    // What people type can't become part of the page.
    assert!(front.contains("<li>Zoé &lt;b&gt;, a goat</li>"), "{front}");
    assert!(
        site.get("/nowhere")
            .starts_with("HTTP/1.1 404 Not Found\r\n")
    );
    let empty = format!("{head}Content-Length: 5\r\n\r\nname=");
    assert!(site.send(empty.as_bytes()).starts_with("HTTP/1.1 400 "));

    // One connection can ask for several pages, also without waiting.
    let stream = site.connect();
    let mut answers = BufReader::new(stream.try_clone().unwrap());
    let mut stream = stream;
    let page = |path: &str| format!("GET {path} HTTP/1.1\r\nHost: a\r\n\r\n");
    stream.write_all(page("/").as_bytes()).unwrap();
    let (head, _) = read_answer(&mut answers);
    assert!(!head.contains("Connection: close"), "{head}");
    let both = page("/a") + &page("/b");
    stream.write_all(both.as_bytes()).unwrap();
    assert!(read_answer(&mut answers).1.contains("/a"));
    assert!(read_answer(&mut answers).1.contains("/b"));
    // A request that comes in small parts.
    for part in page("/slowly").as_bytes().chunks(7) {
        stream.write_all(part).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(read_answer(&mut answers).1.contains("/slowly"));

    // Only the head, for HEAD.
    let head = site.send(b"HEAD / HTTP/1.1\r\nConnection: close\r\n\r\n");
    assert!(head.contains("Content-Length: ") && body(&head).is_empty());
    // An old visitor doesn't know that connections can stay open.
    let old = site.send(b"GET / HTTP/1.0\r\n\r\n");
    assert!(old.contains("Connection: close\r\n"), "{old}");

    for (request, status) in [
        (&b"GET / HTTP/1.1\r\nX: \xff\r\n\r\n"[..], "400"),
        (
            b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n",
            "411",
        ),
        (
            b"POST / HTTP/1.1\r\nContent-Length: 999999999\r\n\r\n",
            "413",
        ),
        (b"POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n", "400"),
        (b"POST / HTTP/1.1\r\nContent-Length: five\r\n\r\n", "400"),
        (
            b"POST / HTTP/1.1\r\nContent-Length: 99999999999999999999999\r\n\r\n",
            "413",
        ),
        (b"POST / HTTP/1.1\r\nContent-Length: \r\n\r\n", "400"),
        // Another program in front of this one could read these in another way,
        // and then one request could hide a second one.
        (b"POST / HTTP/1.1\r\nContent-Length : 4\r\n\r\nabcd", "400"),
        (
            b"POST / HTTP/1.1\r\nContent-Length: 0\r\nContent-Length: 4\r\n\r\nabcd",
            "400",
        ),
        (b"GET / HTTP/1.1\r\nX: a\r\n b\r\n\r\n", "400"),
        (b"GET / HTTP/1.1\r\nno colon\r\n\r\n", "400"),
        (b"GET / HTTP/1.1\r\nX: a\rY: b\r\n\r\n", "400"),
        (b"GET / HTTP/1.1\r\nX: a\nY: b\r\n\r\n", "400"),
        (b"GET hens HTTP/1.1\r\n\r\n", "400"),
        (b"GET  / HTTP/1.1\r\n\r\n", "400"),
        (b"GET / / HTTP/1.1\r\n\r\n", "400"),
        (b"GET / HTTP/2.0\r\n\r\n", "400"),
        (b"GET\t/ HTTP/1.1\r\n\r\n", "400"),
    ] {
        let answer = site.send(request);
        let shown = String::from_utf8_lossy(request);
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status} ")),
            "{shown}: {answer}"
        );
    }
    // Somebody who sends a film that is too large gets to read why, after all of it.
    let mut stream = site.connect();
    stream
        .write_all(b"POST / HTTP/1.1\r\nContent-Length: 40000000\r\n\r\n")
        .unwrap();
    let part = vec![7; 1 << 20];
    for _ in 0..38 {
        stream.write_all(&part).unwrap();
    }
    let mut answer = String::new();
    stream.shutdown(std::net::Shutdown::Write).unwrap();
    stream.read_to_string(&mut answer).unwrap();
    assert!(answer.starts_with("HTTP/1.1 413 "), "{answer}");
    assert!(
        answer.ends_with("This is too large. Up to 16 MB can be sent at once.\n"),
        "{answer}"
    );
    // The whole address, which is how it is asked through another computer.
    let whole = site.send(b"GET http://a:80/nowhere HTTP/1.1\r\nConnection: close\r\n\r\n");
    assert!(
        whole.contains("/nowhere") && !whole.contains("http"),
        "{whole}"
    );
    let long = format!("GET / HTTP/1.1\r\nX: {}", "a".repeat(100 << 10));
    assert!(site.send(long.as_bytes()).starts_with("HTTP/1.1 431 "));
    // What isn't a request at all.
    for request in [
        &b"\r\n\r\n"[..],
        b"\r\n\r\n\r\n\r\n",
        b"hello\r\n\r\n",
        b" \r\n\r\n",
        b"GET\r\n\r\n",
    ] {
        site.send(request);
    }
    // Visitors who leave in the middle, or stay without a word.
    drop(site.connect());
    site.connect().write_all(b"GET / HT").unwrap();
    site.connect().write_all(page("/").as_bytes()).unwrap();
    let _silent: Vec<TcpStream> = (0..20).map(|_| site.connect()).collect();
    assert!(site.get("/").contains("Bella"));

    let (output, errors) = site.stop();
    assert!(output.contains("POST /animals\n"), "{output}");
    assert_eq!(errors, "");
}

#[test]
fn the_farm_site_works() {
    visit_farm("farm", None);
}

#[test]
fn the_farm_site_works_with_checked_memory() {
    visit_farm("farm-memory", Some("1"));
}

#[test]
fn the_farm_site_works_with_checked_threads() {
    visit_farm("farm-threads", Some("threads"));
}

/// Many visitors at once, whose requests are answered at the same time.
fn visit_parallel(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/parallel_site.flowt", sanitizer);
    let site = Site::start(&program);
    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..12 {
            scope.spawn(|| assert!(site.get("/slow").contains("hello /slow")));
        }
    });
    let took = start.elapsed();
    assert!(
        took < Duration::from_secs(4),
        "12 half seconds took {took:?}"
    );

    std::thread::scope(|scope| {
        for visitor in 0..8 {
            let site = &site;
            scope.spawn(move || {
                for round in 0..20 {
                    let words = format!("{visitor}-{round}-é").repeat(200);
                    let request = format!(
                        "POST /echo HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{words}",
                        words.len()
                    );
                    assert_eq!(body(&site.send(request.as_bytes())), words);
                }
            });
        }
    });

    let request = "GET /a%20b%2Fc%zz?x=1&y=%C3%A9+z&&w&bad=%ff HTTP/1.1\r\nX-TEST:  yes \r\nConnection: close\r\n\r\n";
    let answer = site.send(request.as_bytes());
    assert_eq!(body(&answer), "hello /a b/c%zz|x=1|y=é z|w=|bad=%ff|yes");
    assert!(site.get("/wrong").starts_with("HTTP/1.1 500 "));
    // A line break in a header can't start another one.
    let answer = site.get("/header");
    assert!(answer.contains("X-Name: aX-Other: b\r\n"), "{answer}");

    let (output, errors) = site.stop();
    assert_eq!(output.matches("GET /slow\n").count(), 12, "{output}");
    assert_eq!(errors, "");
}

#[test]
fn several_visitors_are_answered_at_once() {
    visit_parallel("parallel", None);
}

#[test]
fn several_visitors_with_checked_memory() {
    visit_parallel("parallel-memory", Some("1"));
}

#[test]
fn several_visitors_with_checked_threads() {
    visit_parallel("parallel-threads", Some("threads"));
}

/// How much memory a program has, in kilobytes, where the system says so.
fn memory_of(child: &Child) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{}/status", child.id())).ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    line.trim().strip_suffix(" kB")?.parse().ok()
}

const WENT_WRONG: &str = "Something went wrong here.";

/// Answers that stop with an error, and what is left of what they changed.
fn stop_some_answers(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/stopping_site.flowt", sanitizer);
    let site = Site::start(&program);
    let before = "1 Moo! Bella2 Bella:Ann+Bella";
    let paths = ["/item", "/taken", "/divide", "/deep", "/rounds", "/large"];
    for path in paths {
        // The checker for threads can't follow endless recursion in any program.
        if path == "/deep" && sanitizer == Some("threads") {
            continue;
        }
        let answer = site.get(path);
        assert!(answer.starts_with("HTTP/1.1 500 "), "{path}: {answer}");
        assert_eq!(body(&answer), WENT_WRONG, "{path}");
        // Nothing of it is left.
        assert_eq!(body(&site.get("/")), before, "{path}");
    }
    // The others change things as always, also on the same connection.
    let after = "2 Moo!! Bella2 /hen2 Bella:Ann+Bella /hen:Ann+/hen";
    assert_eq!(body(&site.get("/hen")), after);
    let stream = site.connect();
    let mut answers = BufReader::new(stream.try_clone().unwrap());
    let mut stream = stream;
    for (path, expected) in [("/item", WENT_WRONG), ("/", after), ("/rounds", WENT_WRONG)] {
        let request = format!("GET {path} HTTP/1.1\r\nHost: a\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        assert_eq!(read_answer(&mut answers).1, expected, "{path}");
    }

    // What they had taken goes back. One of these takes more than a megabyte.
    if sanitizer.is_none()
        && let Some(start) = memory_of(&site.child)
    {
        for _ in 0..200 {
            assert_eq!(body(&site.get("/large")), WENT_WRONG);
            assert_eq!(body(&site.get("/rounds")), WENT_WRONG);
        }
        let end = memory_of(&site.child).unwrap();
        assert!(end < start + (50 << 10), "from {start} to {end} kB");
    }
    assert_eq!(body(&site.get("/")), after);

    let (_, errors) = site.stop();
    assert!(errors.starts_with("E0906 "), "{errors}");
    let note = "\nThis happened while answering \"GET /item\". That visitor got an error page, and the site goes on.\n";
    assert!(errors.contains(note), "{errors}");
    assert!(errors.contains("while answering \"GET /rounds\""));
}

#[test]
fn an_answer_that_stops_changes_nothing() {
    stop_some_answers("stopping", None);
}

#[test]
fn an_answer_that_stops_with_checked_memory() {
    stop_some_answers("stopping-memory", Some("1"));
}

#[test]
fn an_answer_that_stops_with_checked_threads() {
    stop_some_answers("stopping-threads", Some("threads"));
}

/// Visitors whose answers stop, beside others whose answers don't.
fn stop_beside_others(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/stopping_parallel.flowt", sanitizer);
    let site = Site::start(&program);
    std::thread::scope(|scope| {
        for visitor in 0..12 {
            let site = &site;
            scope.spawn(move || {
                for _ in 0..15 {
                    // 1 is in the list, 0 can't divide, and 5 isn't there.
                    let (path, expected) = match visitor % 3 {
                        0 => ("/a-1", "100 1"),
                        1 => ("/a-0", WENT_WRONG),
                        _ => ("/a-5", WENT_WRONG),
                    };
                    assert_eq!(body(&site.get(path)), expected);
                }
            });
        }
    });
    let (output, errors) = site.stop();
    assert_eq!(
        output.lines().filter(|line| *line == "/a-0 starts").count(),
        60
    );
    // The lines about one answer stay together.
    assert_eq!(errors.matches("so the program stopped.").count(), 120);
    let both = "\nThis happened while answering \"GET /a-5\". That visitor got an error page, and the site goes on.\n";
    assert_eq!(errors.matches(both).count(), 60, "{errors}");
}

#[test]
fn an_answer_that_stops_leaves_the_others_alone() {
    stop_beside_others("beside", None);
}

#[test]
fn an_answer_that_stops_beside_others_with_checked_memory() {
    stop_beside_others("beside-memory", Some("1"));
}

#[test]
fn an_answer_that_stops_beside_others_with_checked_threads() {
    stop_beside_others("beside-threads", Some("threads"));
}

/// Many visitors who look at the same large tables.
fn share_tables(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/sharing_site.flowt", sanitizer);
    let site = Site::start(&program);
    // One after the other, these would take 3.6 seconds.
    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..12 {
            scope.spawn(|| assert_eq!(body(&site.get("/slow")), "200001"));
        }
    });
    let took = start.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?} for 12 visitors");
    std::thread::scope(|scope| {
        for visitor in 0..12 {
            let site = &site;
            scope.spawn(move || {
                for number in 0..10 {
                    let number = visitor * 1000 + number;
                    let answer = site.get(&format!("/{number}"));
                    assert_eq!(body(&answer), (number * number).to_string());
                }
                // One that stops leaves the others alone.
                assert_eq!(body(&site.get("/200001")), WENT_WRONG);
                assert_eq!(body(&site.get("/last")), "40000000000");
                assert_eq!(body(&site.get("/ten")), "100");
            });
        }
    });
    let (_, errors) = site.stop();
    assert_eq!(
        errors.matches("while answering \"GET /200001\"").count(),
        12
    );
}

#[test]
fn answers_can_share_tables() {
    share_tables("sharing", None);
}

#[test]
fn answers_can_share_tables_with_checked_memory() {
    share_tables("sharing-memory", Some("1"));
}

#[test]
fn answers_can_share_tables_with_checked_threads() {
    share_tables("sharing-threads", Some("threads"));
}

/// The one in the spec always has the same address, so its text gets another.
/// A site as the spec has it, but at another port.
fn from_spec(test: &str, program: &str) -> Site {
    let source = std::fs::read_to_string(root().join("tests/network").join(program)).unwrap();
    let port = free_port();
    let pages = root().join("tests/network/pages");
    let source = source
        .replace("localhost:8080", &format!("localhost:{port}"))
        .replace("\"pages/", &format!("\"{}/", pages.display()));
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("network-{test}"));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join(program);
    std::fs::write(&path, source).unwrap();
    Site::start_at(&build(test, path.to_str().unwrap(), None), port)
}

#[test]
fn the_example_in_the_spec_works() {
    let site = from_spec("hello", "hello_site.flowt");
    assert_eq!(body(&site.get("/")), "<h1>Hello</h1>");
    let missing = site.get("/other");
    assert!(missing.starts_with("HTTP/1.1 404 "), "{missing}");
    assert_eq!(body(&missing), "There is no such page.");
}

#[test]
fn the_page_in_the_spec_works() {
    let page = std::fs::read_to_string(root().join("tests/network/pages/hens.html")).unwrap();
    let spec = std::fs::read_to_string(root().join("SPEC.md")).unwrap();
    assert!(
        spec.contains(&format!("```html\n{page}```")),
        "the spec has another page"
    );
    let site = from_spec("hens", "hens_site.flowt");
    assert_eq!(
        body(&site.get("/")),
        "<h1>Our hens</h1>\n\n  <li class=\"brown\">Bella: 3 eggs</li>\n\n"
    );
}

#[test]
fn the_counter_in_the_spec_works() {
    let site = from_spec("counter", "shared_counter.flowt");
    for (path, number) in [("/", 1), ("/", 2), ("/hens", 1), ("/", 3)] {
        let page = format!("You are visitor number {number} of this page.");
        assert_eq!(body(&site.get(path)), page);
    }
}

#[test]
fn an_address_that_is_taken_is_a_failure() {
    let program = build("taken", "tests/network/parallel_site.flowt", None);
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap().to_string();
    for (address, reason) in [
        (address.as_str(), "Another program already uses "),
        ("nonsense", "nonsense isn't an address."),
        ("127.0.0.1:99999", "127.0.0.1:99999 isn't an address."),
        ("127.0.0.1:", "127.0.0.1: isn't an address."),
        (":80", ":80 isn't an address."),
    ] {
        let output = Command::new(&program).arg(address).output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{address}: {errors}");
        assert!(errors.contains(reason), "{address}: {errors}");
    }
}

/// A site that gives these answers, one to each visitor, and then ends the
/// connection.
fn answer_with(answers: Vec<Vec<u8>>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for answer in answers {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                request.read_line(&mut head).unwrap();
            }
            assert!(head.starts_with("GET /page?a=1 HTTP/1.1\r\n"), "{head}");
            assert!(
                head.contains(&format!("Host: 127.0.0.1:{port}\r\n")),
                "{head}"
            );
            stream.write_all(&answer).unwrap();
        }
    });
    port
}

fn fetch_everything(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/visitor.flowt", sanitizer);
    let chunks = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\nC;x=1\r\n wörld, bye\r\n0\r\n\r\n";
    let cases: [(&[u8], &str); 12] = [
        (
            b"HTTP/1.1 200 OK\r\nX-Kind: a  \r\nContent-Length: 5\r\n\r\nhello and more",
            "200 a hello",
        ),
        (
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n",
            "404 - ",
        ),
        (
            b"HTTP/1.0 200 OK\r\n\r\nuntil the end",
            "200 - until the end",
        ),
        (chunks.as_bytes(), "200 - hello wörld, bye"),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\n\r\nshort",
            "failed: {site} stopped before its answer was complete.",
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhel",
            "failed: {site} stopped before its answer was complete.",
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nffffffffffffffffff\r\nhel",
            "failed: {site} stopped before its answer was complete.",
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 99999999999\r\n\r\n",
            "failed: What {site} sends is too large.",
        ),
        (
            b"HTTP/1.1 200 OK\r\n\r\n\xff\xfe",
            "failed: What {address} sent isn't text. fetch_bytes can get it.",
        ),
        (
            b"",
            "failed: {site} stopped before its answer was complete.",
        ),
        (
            b"hello\r\n\r\n",
            "failed: What {address} answered isn't a web page.",
        ),
        (
            b"\r\n\r\n",
            "failed: What {address} answered isn't a web page.",
        ),
    ];
    let port = answer_with(cases.iter().map(|(answer, _)| answer.to_vec()).collect());
    let site = format!("127.0.0.1:{port}");
    let address = format!("http://{site}/page?a=1");
    let mut expected: Vec<String> = cases
        .iter()
        .map(|(_, line)| line.replace("{site}", &site).replace("{address}", &address))
        .collect();
    let mut addresses = vec![address; cases.len()];
    let nobody = free_port();
    for (address, line) in [
        (
            format!("http://127.0.0.1:{nobody}"),
            format!("failed: 127.0.0.1:{nobody} doesn't answer."),
        ),
        (
            format!("https://127.0.0.1:{nobody}"),
            format!("failed: 127.0.0.1:{nobody} doesn't answer."),
        ),
        (
            "127.0.0.1".into(),
            "failed: 127.0.0.1 doesn't start with http:// or https://.".into(),
        ),
        (
            "ftp://127.0.0.1".into(),
            "failed: ftp://127.0.0.1 doesn't start with http:// or https://.".into(),
        ),
        (
            "http://127.0.0.1/a b".into(),
            "failed: An address can't have spaces in it. Write %20 instead.".into(),
        ),
    ] {
        addresses.push(address);
        expected.push(line);
    }
    let output = Command::new(program).args(&addresses).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    let shown = String::from_utf8_lossy(&output.stdout);
    assert_eq!(shown.lines().collect::<Vec<_>>(), expected);
}

#[test]
fn fetch_reads_every_kind_of_answer() {
    fetch_everything("fetch", None);
}

#[test]
fn fetch_with_checked_memory() {
    fetch_everything("fetch-memory", Some("1"));
}

/// Reads one request from a visitor: its head and its body.
fn read_request(stream: &TcpStream) -> String {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut request = String::new();
    while !request.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut request).unwrap() > 0, "{request}");
    }
    let length = (request.lines())
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .map_or(0, |length| length.parse().unwrap());
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    request + std::str::from_utf8(&body).unwrap()
}

/// A site that answers each visitor with the next of these, and then gives what
/// they asked for. "{site}" in an answer is its own address.
fn listen_to(answers: &[&[u8]]) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let site = listener.local_addr().unwrap().to_string();
    let answers: Vec<Vec<u8>> = answers.iter().map(|answer| answer.to_vec()).collect();
    let requests = std::thread::spawn(move || {
        let answer_one = |answer: &Vec<u8>| {
            let (mut stream, _) = listener.accept().unwrap();
            let request = read_request(&stream);
            stream.write_all(answer).unwrap();
            request
        };
        answers.iter().map(answer_one).collect()
    });
    (site, requests)
}

/// Runs a program, and gives the lines that it prints.
fn lines_of(program: &Path, arguments: &[String]) -> Vec<String> {
    let output = Command::new(program).args(arguments).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    let shown = String::from_utf8(output.stdout).unwrap();
    shown.lines().map(String::from).collect()
}

const ANSWERS: [&[u8]; 8] = [
    b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\nok",
    b"HTTP/1.1 204 No Content\r\n\r\n",
    b"HTTP/1.1 200 OK\r\nContent-Length: 500\r\n\r\n",
    b"HTTP/1.1 302 Found\r\nLocation: /new\r\nContent-Length: 0\r\n\r\n",
    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
    b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\n\x00\xff\r\n",
    b"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\n\r\nno",
    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n",
];

/// What the program prints for those.
fn shown_for(address: &str) -> Vec<String> {
    let not_a_method =
        "failed: The method of a request is one word in capital letters, such as \"POST\".";
    let lines = [
        "201 - ok",
        "204 - ",
        "200 - ",
        "302 /new ",
        "200 - ",
        "[0, 255, 13, 10]",
        &format!("failed: {address}/missing answered with the status 404."),
        "[]",
        not_a_method,
        not_a_method,
        not_a_method,
    ];
    lines.map(String::from).to_vec()
}

fn send_requests(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/asking.flowt", sanitizer);
    let (site, requests) = listen_to(&ANSWERS);
    let address = format!("http://{site}");
    let shown = lines_of(&program, std::slice::from_ref(&address));
    assert_eq!(shown, shown_for(&address));
    let start = |line: &str, agent: &str| {
        format!("{line} HTTP/1.1\r\nHost: {site}\r\n{agent}Accept: */*\r\n")
    };
    let flowt = "User-Agent: flowt\r\n";
    let end = "Connection: close\r\n\r\n";
    let expected = [
        start("POST /hens?a=1", flowt)
            + "Content-Type: application/json\r\nX-Empty: \r\nContent-Length: 16\r\n"
            + end
            + "{\"name\": \"Zoë\"}",
        start("DELETE /hens/3", flowt) + end,
        start("HEAD /head", flowt) + end,
        start("PUT /?b", flowt) + "Content-Length: 0\r\n" + end,
        start("GET /breaks", "") + "X-A: 1X-B: 2\r\nUser-Agent: hen\r\n" + end,
        start("GET /picture", flowt) + end,
        start("GET /missing", flowt) + end,
        start("GET /empty", flowt) + end,
    ];
    assert_eq!(requests.join().unwrap(), expected);
}

#[test]
fn requests_go_out_as_they_should() {
    send_requests("asking", None);
}

#[test]
fn requests_with_checked_memory() {
    send_requests("asking-memory", Some("1"));
}

/// Where a message ends is for Flowt alone to say. Two lengths would let someone
/// hide a second message in it.
#[test]
fn an_answer_has_one_length() {
    let site = Site::start(&build(
        "own-headers",
        "tests/network/own_headers.flowt",
        None,
    ));
    let answer = site.get("/");
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    assert_eq!(body, "hello");
    let head = head.to_lowercase();
    assert_eq!(head.matches("content-length").count(), 1, "{head}");
    assert!(head.contains("content-length: 5"), "{head}");
    assert!(!head.contains("transfer-encoding"), "{head}");
    assert_eq!(head.matches("connection").count(), 1, "{head}");
    assert!(head.contains("x-kind: own"), "{head}");
}

/// The end of each way that a page can have moved.
#[test]
fn fetch_goes_where_a_page_has_moved() {
    let program = build("moved", "tests/network/visitor.flowt", None);
    let moved = |to: &str| {
        let head = format!("HTTP/1.1 301 Moved\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n");
        head.into_bytes()
    };
    let end = b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\n\r\nhere".to_vec();
    for (from, to, wanted) in [
        ("/a/b?c=1", "/d?e", "/d?e"),
        ("/a/b?c=1/2", "d", "/a/d"),
        ("/a/b/", "d/", "/a/b/d/"),
        ("/a/b?c=1", "?e=2", "/a/b?e=2"),
        ("", "d", "/d"),
        ("/a", "/b#part", "/b"),
        ("/farm/old", "../new", "/new"),
        ("/a/b/c/d", "../../e/./f?g=../h", "/a/e/f?g=../h"),
        ("/a/b", "/../../c/..", "/"),
        ("/a/b/c", ".", "/a/b/"),
    ] {
        let (site, requests) = listen_to(&[&moved(to), &end]);
        let shown = lines_of(&program, &[format!("http://{site}{from}")]);
        assert_eq!(shown, ["200 - here"], "{from} {to}");
        let second = requests.join().unwrap().remove(1);
        let start = format!("GET {wanted} HTTP/1.1\r\n");
        assert!(second.starts_with(&start), "{from} {to}: {second}");
    }
    // To another site, with and without "http:".
    for kind in ["http:", ""] {
        let (other, _) = listen_to(&[&end]);
        let (site, _) = listen_to(&[&moved(&format!("{kind}//{other}/x"))]);
        let shown = lines_of(&program, &[format!("http://{site}/")]);
        assert_eq!(shown, ["200 - here"]);
    }
    let again = moved("/again");
    let (site, requests) = listen_to(&[again.as_slice(); 10]);
    let address = format!("http://{site}/");
    let shown = lines_of(&program, std::slice::from_ref(&address));
    let expected = format!("failed: {address} only leads from one address to the next.");
    assert_eq!(shown, [expected]);
    assert_eq!(requests.join().unwrap().len(), 10);
}

/// A site with `https://`, which is the program `openssl` with a certificate of
/// its own. It answers one visitor, and gives what they asked for. Somebody who
/// only looks whether it is there comes first.
fn listen_safely(folder: &Path, answer: &[u8]) -> (String, JoinHandle<String>) {
    let port = free_port();
    let mut child = Command::new("openssl")
        .args(["s_server", "-quiet", "-naccept", "2", "-accept"])
        .arg(port.to_string())
        .args(["-cert", "site.pem", "-key", "site.key"])
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("this test needs the program openssl");
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed() < Duration::from_secs(20), "it never starts");
        std::thread::sleep(Duration::from_millis(20));
    }
    let answer = answer.to_vec();
    let request = std::thread::spawn(move || {
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let mut request = String::new();
        while !request.ends_with("\r\n\r\n") {
            if reader.read_line(&mut request).unwrap() == 0 {
                // Nobody trusted this site.
                child.wait().unwrap();
                return request;
            }
        }
        let length = (request.lines())
            .find_map(|line| line.strip_prefix("Content-Length: "))
            .map_or(0, |length| length.parse().unwrap());
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        child.stdin.take().unwrap().write_all(&answer).unwrap();
        child.wait().unwrap();
        request + std::str::from_utf8(&body).unwrap()
    });
    (format!("https://localhost:{port}"), request)
}

fn make_certificate(folder: &Path) {
    let settings = "[req]\ndistinguished_name=name\nx509_extensions=site\nprompt=no\n\
                    [name]\nCN=localhost\n[site]\nsubjectAltName=DNS:localhost\n\
                    basicConstraints=critical,CA:TRUE\n";
    std::fs::write(folder.join("settings"), settings).unwrap();
    let made = Command::new("openssl")
        .args([
            "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2",
        ])
        .args([
            "-config", "settings", "-keyout", "site.key", "-out", "site.pem",
        ])
        .current_dir(folder)
        .output()
        .expect("this test needs the program openssl");
    let errors = String::from_utf8_lossy(&made.stderr);
    assert!(made.status.success(), "{errors}");
}

fn ask_safely(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/safely.flowt", sanitizer);
    let folder = program.parent().unwrap();
    make_certificate(folder);
    let run = |answer: &[u8], arguments: &[&str], trusts: bool| {
        let (site, request) = listen_safely(folder, answer);
        let mut command = Command::new(&program);
        command.arg(&site).args(arguments);
        if trusts {
            command.env("FLOWT_CERTIFICATES", folder.join("site.pem"));
        }
        // The certificate is for this name, and nothing in between may help.
        command.env("no_proxy", "localhost");
        let output = command.output().unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stderr), "");
        let shown = String::from_utf8(output.stdout).unwrap();
        (shown, request.join().unwrap().replace(&site[8..], "SITE"))
    };
    let answer = b"HTTP/1.1 200 OK\r\nX-Kind: a\r\nContent-Length: 6\r\n\r\nh\xc3\xa9llo";
    let (shown, request) = run(answer, &["GET", "/a?b=1#c", ""], true);
    assert_eq!(shown, "200 a héllo\n");
    assert!(
        request.starts_with("GET /a?b=1 HTTP/1.1\r\nHost: SITE\r\n"),
        "{request}"
    );
    assert!(request.contains("\r\nX-Empty:"), "{request}");
    assert!(request.contains("\r\nX-Full: b c\r\n"), "{request}");

    let (shown, request) = run(answer, &["POST", "/", "Zoë"], true);
    assert_eq!(shown, "200 a héllo\n");
    assert!(request.starts_with("POST / HTTP/1.1\r\n"), "{request}");
    assert!(
        request.ends_with("\r\nContent-Length: 4\r\n\r\nZoë"),
        "{request}"
    );
    assert!(!request.contains("Content-Type"), "{request}");
    assert!(!request.contains("Expect"), "{request}");

    // Nobody says that this certificate is right.
    let (shown, request) = run(answer, &["GET", "/", ""], false);
    let end = " can't prove that it is the real one. Its certificate isn't right.\n";
    assert!(
        shown.starts_with("failed: localhost:") && shown.ends_with(end),
        "{shown}"
    );
    assert_eq!(request, "");

    // A page that has moved to where anyone can listen.
    let away = b"HTTP/1.1 302 Found\r\nLocation: http://localhost/x\r\nContent-Length: 0\r\n\r\n";
    let (shown, _) = run(away, &["fetch", "/", ""], true);
    let end = " leads to http://localhost/x, which isn't safe any more.\n";
    assert!(shown.ends_with(end), "{shown}");
}

#[test]
fn https_works_and_checks_who_answers() {
    ask_safely("safely", None);
}

#[test]
fn https_with_checked_memory() {
    ask_safely("safely-memory", Some("1"));
}

fn talk(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/connections.flowt", sanitizer);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let site = listener.local_addr().unwrap().to_string();
    let other = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut got = vec![0; "LIST hens\n".len()];
        stream.read_exact(&mut got).unwrap();
        // In pieces, with both kinds of line ends, and two lines at once.
        for piece in ["Bel", "la\r\nRo", "sa\n\nEND\n"] {
            stream.write_all(piece.as_bytes()).unwrap();
            std::thread::sleep(Duration::from_millis(50));
        }
        let mut more = vec![0; 6];
        stream.read_exact(&mut more).unwrap();
        got.extend(more);
        stream.write_all(b"\x00\xff\n\n\xff\nlast").unwrap();
        drop(stream);
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(b"12345678").unwrap();
        got
    });
    let output = Command::new(program).arg(&site).output().unwrap();
    let shown = String::from_utf8(output.stdout).unwrap();
    let expected = [
        "Bella",
        "Rosa",
        "",
        "[0, 255, 10, 10]",
        "[]",
        &format!("failed: What {site} sent isn't text."),
        "last",
        "true",
        &format!("failed: {site} ended the connection."),
        "false",
        "failed: This connection is closed.",
        "false",
        "failed: This connection is closed.",
        "failed: This connection is closed.",
        "true",
        &format!("failed: {site} ended the connection."),
    ];
    assert_eq!(shown.lines().collect::<Vec<_>>(), expected);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(
        errors.lines().last() == Some("done") && !errors.contains("Sanitizer"),
        "{errors}"
    );
    assert_eq!(other.join().unwrap(), b"LIST hens\nab\n\x00\xff\n");
}

#[test]
fn a_program_can_talk_to_another() {
    talk("connections", None);
}

#[test]
fn a_program_can_talk_to_another_with_checked_memory() {
    talk("connections-memory", Some("1"));
}

/// Everything after the head of an answer, which may not be text.
fn bytes_at(site: &Site, path: &str) -> (String, Vec<u8>) {
    bytes_with(site, "GET", path, "")
}

/// The headers are whole lines.
fn bytes_with(site: &Site, method: &str, path: &str, headers: &str) -> (String, Vec<u8>) {
    let mut stream = site.connect();
    let request =
        format!("{method} {path} HTTP/1.1\r\nHost: a\r\n{headers}Connection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    let end = answer
        .windows(4)
        .position(|part| part == b"\r\n\r\n")
        .unwrap()
        + 4;
    let body = answer.split_off(end);
    (String::from_utf8(answer).unwrap(), body)
}

fn show_pictures(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/picture_site.flowt", sanitizer);
    // It looks for its pages beside itself.
    let pages = program.parent().unwrap().join("pages");
    for (from, to) in [
        ("hen.PNG", "hen.PNG"),
        ("deep/style.css", "deep/style.css"),
        (".secret/key.txt", ".secret/key.txt"),
    ] {
        std::fs::create_dir_all(pages.join(to).parent().unwrap()).unwrap();
        std::fs::copy(
            root().join("tests/network/pages").join(from),
            pages.join(to),
        )
        .unwrap();
    }
    std::fs::write(program.parent().unwrap().join("outside.txt"), "no").unwrap();
    let site = Site::start(&program);
    let (head, body) = bytes_at(&site, "/made");
    assert!(
        head.contains("\r\nContent-Type: image/x-test\r\nContent-Length: 5\r\n"),
        "{head}"
    );
    assert_eq!(body, b"\x00\xff\r\n\x00");
    let (head, body) = bytes_at(&site, "/hen.PNG");
    assert!(
        head.starts_with("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\n"),
        "{head}"
    );
    assert_eq!(body, b"\x89PNG\x00\xff\n");
    // Browsers ask for a film in parts, and iPhones play it only like that.
    let film: Vec<u8> = (0..300_000_u32).map(|n| (n * n % 251) as u8).collect();
    std::fs::write(pages.join("film.mp4"), &film).unwrap();
    std::fs::write(pages.join("empty.txt"), "").unwrap();
    // A file that just changed can do so again within the same second.
    let (head, body) = bytes_at(&site, "/film.mp4");
    assert!(!head.contains("ETag"), "{head}");
    assert_eq!(body, film);
    let old = std::time::SystemTime::now() - Duration::from_secs(60);
    let file = std::fs::File::options()
        .write(true)
        .open(pages.join("film.mp4"));
    file.unwrap().set_modified(old).unwrap();
    let (head, body) = bytes_at(&site, "/film.mp4");
    assert_eq!(body, film);
    assert!(head.contains("\r\nAccept-Ranges: bytes\r\n"), "{head}");
    let mark = head.lines().find_map(|line| line.strip_prefix("ETag: "));
    let mark = mark.expect("the file has a mark").to_string();
    for (asked, status, range, part) in [
        ("0-99", 206, "0-99/300000", &film[..100]),
        ("0-0", 206, "0-0/300000", &film[..1]),
        ("299990-", 206, "299990-299999/300000", &film[299_990..]),
        ("-10", 206, "299990-299999/300000", &film[299_990..]),
        (
            "100000-400000",
            206,
            "100000-299999/300000",
            &film[100_000..],
        ),
        ("-400000", 206, "0-299999/300000", &film[..]),
        ("300000-", 416, "*/300000", &[]),
        ("-0", 416, "*/300000", &[]),
        // What makes no sense, and several parts at once, get all of it.
        ("5-2", 200, "", &film[..]),
        ("0-1,5-6", 200, "", &film[..]),
        ("hen", 200, "", &film[..]),
        ("99999999999999999999-", 200, "", &film[..]),
    ] {
        let extra = format!("Range: bytes={asked}\r\n");
        let (head, body) = bytes_with(&site, "GET", "/film.mp4", &extra);
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status} ")),
            "{asked}: {head}"
        );
        let said = head
            .lines()
            .find_map(|line| line.strip_prefix("Content-Range: bytes "));
        assert_eq!(said.unwrap_or(""), range, "{asked}");
        assert!(body == part, "{asked}: {} bytes", body.len());
    }
    for (method, extra, status, length) in [
        ("GET", format!("If-None-Match: {mark}"), 304, 0),
        ("HEAD", format!("If-None-Match: W/\"1\", {mark}"), 304, 0),
        ("GET", "If-None-Match: \"1-2\"".to_string(), 200, film.len()),
        (
            "GET",
            format!("If-Range: {mark}\r\nRange: bytes=1-3"),
            206,
            3,
        ),
        // The parts of two files would make no film.
        (
            "GET",
            "If-Range: \"1-2\"\r\nRange: bytes=1-3".to_string(),
            200,
            film.len(),
        ),
        ("HEAD", "Accept: */*".to_string(), 200, 0),
    ] {
        let (head, body) = bytes_with(&site, method, "/film.mp4", &format!("{extra}\r\n"));
        assert!(
            head.starts_with(&format!("HTTP/1.1 {status} ")),
            "{extra}: {head}"
        );
        assert_eq!(body.len(), length, "{method} {extra}");
    }
    let (head, body) = bytes_with(&site, "GET", "/empty.txt", "Range: bytes=0-5\r\n");
    assert!(head.starts_with("HTTP/1.1 200 "), "{head}");
    assert!(body.is_empty());
    // The page of a folder.
    std::fs::create_dir_all(pages.join("a barn")).unwrap();
    std::fs::write(pages.join("a barn/index.html"), "<p>barn</p>").unwrap();
    assert_eq!(bytes_at(&site, "/a%20barn/").1, b"<p>barn</p>");
    let (head, _) = bytes_at(&site, "/a%20barn");
    assert!(head.starts_with("HTTP/1.1 303 "), "{head}");
    assert!(head.contains("\r\nLocation: ./a%20barn/\r\n"), "{head}");
    let (head, body) = bytes_at(&site, "/deep/style.css");
    assert!(
        head.contains("Content-Type: text/css; charset=utf-8\r\n"),
        "{head}"
    );
    assert_eq!(body, b"body { color: teal }\n");
    for path in [
        "/",
        "/deep",
        "/deep/",
        "/none.png",
        "/../outside.txt",
        "/deep/../../outside.txt",
        "/%2e%2e/outside.txt",
        "/..%2foutside.txt",
        "//../outside.txt",
        "/.secret/key.txt",
        "/%2esecret/key.txt",
        "/hen.PNG%00.css",
    ] {
        let (head, body) = bytes_at(&site, path);
        assert!(head.starts_with("HTTP/1.1 404 "), "{path}: {head}");
        assert_eq!(body, b"There is no such page.", "{path}");
    }
    let (_, errors) = site.stop();
    assert_eq!(errors, "");
}

#[test]
fn a_site_can_have_pictures() {
    show_pictures("pictures", None);
}

#[test]
fn a_site_can_have_pictures_with_checked_memory() {
    show_pictures("pictures-memory", Some("1"));
}

/// The example in the spec talks to a database, or here to a program that knows
/// the same word.
#[test]
fn the_connection_in_the_spec_works() {
    let source = std::fs::read_to_string(root().join("tests/network/database.flowt")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("network-database");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("asks.flowt");
    std::fs::write(&path, source.replace("localhost:6379", &address)).unwrap();
    let program = build("database", path.to_str().unwrap(), None);
    let other = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        reader.read_line(&mut line).unwrap();
        stream.write_all(b"+PONG\r\n").unwrap();
        line
    });
    assert_eq!(lines_of(&program, &[]), ["+PONG"]);
    assert_eq!(other.join().unwrap(), "PING\n");
}

/// A form with files, the way browsers send it.
fn form_with(parts: &[(&str, &[u8])], mark: &str) -> Vec<u8> {
    let mut body = Vec::new();
    for (head, data) in parts {
        body.extend(format!("--{mark}\r\n{head}\r\n\r\n").as_bytes());
        body.extend(*data);
        body.extend(b"\r\n");
    }
    body.extend(format!("--{mark}--\r\n").as_bytes());
    body
}

fn post(site: &Site, path: &str, headers: &str, body: &[u8]) -> String {
    let head = format!(
        "POST {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    site.send(&[head.as_bytes(), body].concat())
}

fn take_forms(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/upload_site.flowt", sanitizer);
    let folder = program.parent().unwrap().to_path_buf();
    let _ = std::fs::remove_file(folder.join("site.key"));
    let site = Site::start(&program);

    // Browsers write these names as they are.
    let png = b"\x89PNG\r\n\x1a\n\x00\x00\r\n--mark\x00\r\n-\xff\r\n\r\n";
    let sent = form_with(
        &[
            (
                "Content-Disposition: form-data; name=\"title\"",
                "Zo\u{eb}'s \"hen\"\r\nand more".as_bytes(),
            ),
            (
                "Content-Disposition: form-data; name=\"photo\"; filename=\"my %22best%22 hen.png\"\r\nContent-Type: image/png",
                png,
            ),
            (
                "content-disposition: form-data; name=\"photo\"; filename=\"..\\..\\/etc/.secret.PNG\"\r\ncontent-type: image/png",
                png,
            ),
            (
                "Content-Disposition: form-data; name=\"page\"; filename=\"evil.png\"\r\nContent-Type: image/png",
                b"<script>alert(1)</script>",
            ),
            (
                "Content-Disposition: form-data; name=\"wrong\"; filename=\"hen.html\"\r\nContent-Type: image/png",
                png,
            ),
            (
                "Content-Disposition: form-data; name=\"none\"; filename=\"\"\r\nContent-Type: application/octet-stream",
                b"",
            ),
            (
                "Content-Disposition: form-data; name=\"empty\"; filename=\"empty.txt\"\r\nContent-Type: text/plain",
                b"",
            ),
            ("Content-Disposition: form-data; name=\"last\"", b""),
        ],
        "mark2",
    );
    let kind = "Content-Type: multipart/form-data; boundary=mark2\r\n";
    let answer = post(&site, "/form", kind, &sent);
    let size = sent.len();
    assert_eq!(
        body(&answer),
        format!(
            "bytes {size}
title = [\"Zo\u{eb}'s \\\"hen\\\"\\r\\nand more\"]
last = [\"\"]
photo: [\"my \\\"best\\\" hen.png\"] image/png 27 73c2861c true
photo: [\"secret.PNG\"] image/png 27 73c2861c true
page: [\"evil.png\"] image/png 25 5c140d35 false
wrong: [\"hen.html\"] image/png 27 73c2861c false
empty: [\"empty.txt\"] text/plain 0 e3b0c442 false
"
        )
    );

    // Every part of it, and with a byte gone, is only a form with less in it.
    for end in (0..size).step_by(7) {
        let answer = post(&site, "/form", kind, &sent[..end]);
        assert!(answer.starts_with("HTTP/1.1 200 "), "{end}: {answer}");
        let mut less = sent.clone();
        less.remove(end);
        let answer = post(&site, "/form", kind, &less);
        assert!(answer.starts_with("HTTP/1.1 200 "), "{end}: {answer}");
    }
    for kind in [
        "multipart/form-data",
        "multipart/form-data; boundary=",
        "multipart/form-data; boundary=\"\"",
    ] {
        let answer = post(&site, "/form", &format!("Content-Type: {kind}\r\n"), &sent);
        assert_eq!(
            body(&answer).lines().next(),
            Some(format!("bytes {size}").as_str()),
            "{kind}"
        );
    }
    // An ordinary form, and bytes that aren't a form.
    let answer = post(&site, "/form", "", b"a=1+2&b=%C3%A9");
    assert_eq!(body(&answer), "body 14\na = [\"1 2\"]\nb = [\"\u{e9}\"]\n");
    let answer = post(&site, "/form", "", b"\xff\x00\xfe");
    assert_eq!(body(&answer), "bytes 3\n");

    // Several with the same name, as from boxes to tick.
    let answer = post(&site, "/days", "", b"day=Mon&day=Tue+1&x=1&day=");
    assert_eq!(body(&answer), "[\"Mon\", \"Tue 1\", \"\"] []");
    let day = "Content-Disposition: form-data; name=\"day\"";
    let sent_days = form_with(&[(day, b"Mon"), (day, b"Tue")], "mark2");
    let answer = post(&site, "/days", kind, &sent_days);
    assert_eq!(body(&answer), "[\"Mon\", \"Tue\"] []");

    // curl does it like a browser. The picture is larger than what comes at once.
    let large: Vec<u8> = (0..3_000_000_u32)
        .map(|at| ((at * at) >> 7) as u8)
        .collect();
    std::fs::write(folder.join("large.bin"), &large).unwrap();
    let output = Command::new("curl")
        .args(["-sS", "-F", "name=Henry", "-F", "file=@large.bin;type=x/y"])
        .arg(format!("http://127.0.0.1:{}/form", site.port))
        .current_dir(&folder)
        .output()
        .unwrap();
    let shown = String::from_utf8(output.stdout).unwrap();
    assert!(
        shown.contains("\nname = [\"Henry\"]\nfile: [\"large.bin\"] x/y 3000000 "),
        "{shown}"
    );

    // Cookies.
    let kept = site.send(b"GET /keep HTTP/1.1\r\nConnection: close\r\n\r\n");
    assert!(kept.contains("\r\nSet-Cookie: colour=dark%20red%3B%20and%20%22more%22%0D%0AX%3A%20y; Path=/; SameSite=Lax; Max-Age=34560000; HttpOnly\r\n"), "{kept}");
    assert!(
        kept.contains("\r\nSet-Cookie: tab=1%2B1; Path=/; SameSite=Lax\r\n"),
        "{kept}"
    );
    let kept =
        site.send(b"GET /keep HTTP/1.1\r\nX-Forwarded-Proto: https\r\nConnection: close\r\n\r\n");
    assert!(
        kept.contains("; HttpOnly; Secure\r\n") && kept.contains("SameSite=Lax; Secure\r\n"),
        "{kept}"
    );
    let shown = site.send(b"GET /cookies HTTP/1.1\r\nCookie: colour=dark%20red%3B; tab=1%2B1;x=a+b; ; =; y; colour=second\r\nConnection: close\r\n\r\n");
    assert_eq!(
        body(&shown),
        "colour = [\"dark red;\"]\ntab = [\"1+1\"]\nx = [\"a+b\"]\n = [\"\"]\n"
    );

    // Signing in.
    let me = |cookie: &str| {
        let request = format!("GET /me HTTP/1.1\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n");
        site.send(request.as_bytes())
    };
    assert!(me("a=b").starts_with("HTTP/1.1 401 "));
    for wrong in [
        "name=Alex&password=Hen",
        "name=Zoe&password=hen",
        "name=Alex",
        "",
    ] {
        let answer = post(&site, "/login", "", wrong.as_bytes());
        assert!(answer.starts_with("HTTP/1.1 403 "), "{wrong}: {answer}");
        assert!(!answer.contains("Set-Cookie"), "{answer}");
    }
    let answer = post(&site, "/login", "", b"name=Alex&password=hen");
    assert!(answer.starts_with("HTTP/1.1 303 "), "{answer}");
    let cookie = answer
        .split("Set-Cookie: ")
        .nth(1)
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_string();
    assert!(me(&cookie).ends_with("Hello Alex"));
    // A form from another site isn't from Alex, and the ones from this site are.
    for (from, status) in [
        ("same-origin", "200"),
        ("none", "200"),
        ("same-site", "401"),
        ("cross-site", "401"),
    ] {
        let more = format!("Cookie: {cookie}\r\nSec-Fetch-Site: {from}\r\n");
        let answer = post(&site, "/me", &more, b"");
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status} ")),
            "{from}: {answer}"
        );
    }
    assert!(me(&cookie.replace("416c6578", "5a6f65")).starts_with("HTTP/1.1 401 "));
    let answer = site.send(b"GET /logout HTTP/1.1\r\nConnection: close\r\n\r\n");
    assert!(
        answer.contains("Set-Cookie: signed_in=; Path=/; SameSite=Lax; Max-Age=0; HttpOnly\r\n"),
        "{answer}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let rights = std::fs::metadata(folder.join("site.key"))
            .unwrap()
            .permissions();
        assert_eq!(rights.mode() & 0o777, 0o600);
    }
    drop(site);
    // The key stays, so whoever was signed in still is.
    let site = Site::start(&program);
    let request = format!("GET /me HTTP/1.1\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n");
    assert!(site.send(request.as_bytes()).ends_with("Hello Alex"));
}

#[test]
fn a_site_takes_files_and_knows_who_is_signed_in() {
    take_forms("forms", None);
}

#[test]
fn a_site_takes_files_with_checked_memory() {
    take_forms("forms_memory", Some("1"));
}

#[test]
fn the_login_in_the_spec_works() {
    let source = std::fs::read_to_string(root().join("tests/network/login_site.flowt")).unwrap();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("network-login");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    let port = free_port();
    let source = source
        .replace("localhost:8080", &format!("localhost:{port}"))
        .replace(
            "\"site.key\"",
            &format!("\"{}/site.key\"", folder.display()),
        );
    let path = folder.join("login.flowt");
    std::fs::write(&path, source).unwrap();
    let site = Site::start_at(&build("login", path.to_str().unwrap(), None), port);
    assert!(site.get("/").contains("<form method='post'"));
    // After ten tries even the right one has to wait, but not for somebody else.
    for path in ["203.0.113.7", "2001:db8::7", "2001:db8:0:0:9::1"] {
        let from = format!("X-Forwarded-For: {path}\r\n");
        let tries = if path.ends_with("::1") { 0 } else { 10 };
        for _ in 0..tries {
            let wrong = post(&site, "/login", &from, b"password=corn");
            assert!(wrong.starts_with("HTTP/1.1 403 "), "{path}: {wrong}");
        }
        let late = post(&site, "/login", &from, b"password=corn+and+oats");
        assert!(late.starts_with("HTTP/1.1 429 "), "{path}: {late}");
    }
    let wrong = post(&site, "/login", "", b"password=corn");
    assert!(wrong.starts_with("HTTP/1.1 403 "), "{wrong}");
    let right = post(&site, "/login", "", b"password=corn+and+oats");
    assert!(right.starts_with("HTTP/1.1 303 "), "{right}");
    let cookie = right.split("Set-Cookie: ").nth(1).unwrap();
    let cookie = cookie.split(';').next().unwrap();
    let request = format!("GET / HTTP/1.1\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n");
    let page = site.send(request.as_bytes());
    assert_eq!(body(&page), "<h1>Hello Alex</h1>");
}

/// Tells a program to end, as Docker and the system do.
fn tell_to_end(site: &Site, signal: &str) {
    let done = Command::new("kill")
        .args([signal, &site.child.id().to_string()])
        .status();
    assert!(done.unwrap().success());
}

fn end_well(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/ending_site.flowt", sanitizer);
    for (way, signal) in [("many", "-TERM"), ("many", "-INT"), ("one", "-TERM")] {
        let mut site = Site::start_with(&program, &[way]);
        assert_eq!(body(&site.get("/")), "hello");
        // Somebody who only sits there, one who has started to ask, and one who waits.
        let idle = site.connect();
        let mut slow = site.connect();
        slow.write_all(b"GET /late HTTP/1.1\r\nHost: a\r\n")
            .unwrap();
        let mut waits = site.connect();
        waits
            .write_all(b"GET /takes_a_second HTTP/1.1\r\nHost: a\r\n\r\n")
            .unwrap();
        std::thread::sleep(Duration::from_millis(400));
        tell_to_end(&site, signal);
        let start = Instant::now();
        std::thread::sleep(Duration::from_millis(200));
        slow.write_all(b"\r\n").unwrap();
        let mut answer = String::new();
        waits.read_to_string(&mut answer).unwrap();
        assert!(
            answer.ends_with("\r\nConnection: close\r\n\r\nready"),
            "{answer}"
        );
        let mut answer = String::new();
        slow.read_to_string(&mut answer).unwrap();
        assert!(answer.ends_with("\r\n\r\nlate"), "{answer}");
        assert_eq!((&idle).read(&mut [0; 8]).unwrap(), 0);
        let status = site.child.wait().unwrap();
        assert!(
            start.elapsed() < Duration::from_secs(7),
            "{way}: it takes too long"
        );
        assert!(TcpStream::connect(("127.0.0.1", site.port)).is_err());
        assert_eq!(status.code(), Some(0), "{way} {signal}");
        let [output, errors] = (site.written.each_mut()).map(|part| part.take().unwrap());
        let output = output.join().unwrap();
        assert!(output.ends_with("The farm is closed.\n"), "{output}");
        assert_eq!(errors.join().unwrap(), "");
    }
}

#[test]
fn a_site_that_should_end_answers_first() {
    end_well("ending", None);
}

#[test]
fn a_site_that_ends_with_checked_memory() {
    end_well("ending-memory", Some("1"));
}

#[test]
fn a_site_that_ends_with_checked_threads() {
    end_well("ending-threads", Some("threads"));
}

/// An answer without an end can't hold up a program that should end, and a second signal
/// ends it right away.
#[test]
fn a_site_that_should_end_waits_only_so_long() {
    let program = build("ending-late", "tests/network/ending_site.flowt", None);
    for signals in [1, 2] {
        let mut site = Site::start_with(&program, &["many"]);
        let mut waits = site.connect();
        waits
            .write_all(b"GET /forever HTTP/1.1\r\nHost: a\r\n\r\n")
            .unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let start = Instant::now();
        for _ in 0..signals {
            tell_to_end(&site, "-TERM");
            std::thread::sleep(Duration::from_millis(300));
        }
        let status = site.child.wait().unwrap();
        let took = start.elapsed().as_secs();
        let errors = site.written[1].take().unwrap().join().unwrap();
        if signals == 1 {
            assert_eq!(status.code(), Some(143));
            assert!((7..10).contains(&took), "{took}");
            assert_eq!(
                errors,
                "The program was told to end, and some answers took longer than 8 seconds. \
                 Those visitors got none.\n"
            );
        } else {
            assert_eq!(status.code(), None, "the second one is the end");
            assert!(took < 2, "{took}");
        }
    }
}

/// A visitor who stops in the middle of a request, or doesn't take the answer, can't keep the
/// program from going on after its last answer, where it may save what it has.
#[test]
fn a_visitor_alone_cannot_hold_up_the_end() {
    let program = build("ending-half", "tests/network/ending_site.flowt", None);
    std::thread::scope(|threads| {
        for (way, words) in [
            ("many", "GET / HTTP/1.1\r\nHo"),
            (
                "one",
                "POST / HTTP/1.1\r\nHost: a\r\nContent-Length: 50\r\n\r\nabc",
            ),
            ("many", "GET /large HTTP/1.1\r\nHost: a\r\n\r\n"),
            ("one", "GET /large HTTP/1.1\r\nHost: a\r\n\r\n"),
        ] {
            let program = &program;
            threads.spawn(move || {
                let mut site = Site::start_with(program, &[way]);
                let mut visitor = site.connect();
                visitor.write_all(words.as_bytes()).unwrap();
                std::thread::sleep(Duration::from_millis(500));
                let start = Instant::now();
                tell_to_end(&site, "-TERM");
                let status = site.child.wait().unwrap();
                assert_eq!(status.code(), Some(0), "{way}: {words}");
                assert!(start.elapsed() < Duration::from_secs(8), "{way}: {words}");
                let [output, errors] = (site.written.each_mut()).map(|part| part.take().unwrap());
                let output = output.join().unwrap();
                assert!(output.ends_with("The farm is closed.\n"), "{output}");
                assert_eq!(errors.join().unwrap(), "");
                drop(visitor);
            });
        }
    });
}

/// A site in a round of a parallel loop has threads of its own, so that other work can go on
/// beside it, and it ends as others do.
fn work_beside(test: &str, sanitizer: Option<&str>) {
    let source = std::fs::read_to_string(root().join("tests/network/beside_site.flowt")).unwrap();
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("network-{test}"));
    std::fs::create_dir_all(&folder).unwrap();
    let port = free_port();
    let source = source
        .replace("localhost:8080", &format!("localhost:{port}"))
        .replace(
            "    return plain_page",
            "    if request.path is \"/slow\", pause_seconds 0.5\n    return plain_page",
        );
    let path = folder.join("beside.flowt");
    std::fs::write(&path, source).unwrap();
    let mut site = Site::start_at(&build(test, path.to_str().unwrap(), sanitizer), port);
    let start = Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..12 {
            scope.spawn(|| assert!(site.get("/slow").contains(" eggs so far")));
        }
    });
    let took = start.elapsed();
    assert!(took < Duration::from_secs(4), "it took {took:?}");
    let eggs = |answer: &str| -> i64 { body(answer).split(' ').next().unwrap().parse().unwrap() };
    let first = eggs(&site.get("/"));
    std::thread::sleep(Duration::from_secs(1));
    let second = eggs(&site.get("/"));
    assert!(second > first, "{first} {second}");
    tell_to_end(&site, "-TERM");
    assert_eq!(site.child.wait().unwrap().code(), Some(0));
    let [output, errors] = (site.written.each_mut()).map(|part| part.take().unwrap());
    let output = output.join().unwrap();
    assert!(
        output.starts_with("There were ") && output.ends_with(" eggs.\n"),
        "{output}"
    );
    assert_eq!(errors.join().unwrap(), "");
}

#[test]
fn work_goes_on_beside_a_site() {
    work_beside("beside", None);
}

#[test]
fn work_beside_a_site_with_checked_threads() {
    work_beside("beside-threads", Some("threads"));
}

/// The tests with very many visitors take turns, because all of these are connections of this
/// one program.
fn crowd() -> MutexGuard<'static, ()> {
    static CROWD: Mutex<()> = Mutex::new(());
    allow_files(4096, 4096);
    CROWD.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// Somebody who comes in and says nothing yet. A Mac lets only 128 wait at its door and turns
/// the others away, so they come again.
fn sit_down(site: &Site) -> TcpStream {
    let start = Instant::now();
    loop {
        if let Ok(stream) = TcpStream::connect(("127.0.0.1", site.port)) {
            return stream;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "nobody opens");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Nobody can keep the others out by taking all the places.
fn sit_there(test: &str, sanitizer: Option<&str>) {
    let _turn = crowd();
    let site = Site::start(&build(test, "tests/network/ending_site.flowt", sanitizer));
    let mut busy = site.connect();
    busy.write_all(b"GET /takes_a_second HTTP/1.1\r\nHost: a\r\n\r\n")
        .unwrap();
    let mut sitting = Vec::new();
    for at in 0..700 {
        let mut stream = sit_down(&site);
        if at % 2 == 0 {
            // It has started, and never goes on.
            let _ = stream.write_all(b"GET / HT");
        }
        sitting.push(stream);
    }
    // The last ones are still at the door.
    std::thread::sleep(Duration::from_secs(1));
    for _ in 0..20 {
        assert_eq!(body(&site.get("/")), "hello");
    }
    // Whoever is being answered keeps the place.
    let answer = read_answer(&mut BufReader::new(busy)).1;
    assert_eq!(answer, "ready");
    // The ones who came first had to go.
    let _ = sitting[0].set_read_timeout(Some(Duration::from_secs(20)));
    assert!(sitting[0].read(&mut [0; 8]).unwrap_or(0) == 0);
    drop(sitting);
    let (_, errors) = site.stop();
    assert_eq!(errors, "");
}

#[test]
fn many_who_only_sit_there_keep_nobody_out() {
    sit_there("sitting", None);
}

#[test]
fn many_who_only_sit_there_with_checked_memory() {
    sit_there("sitting-memory", Some("1"));
}

#[test]
fn many_who_only_sit_there_with_checked_threads() {
    sit_there("sitting-threads", Some("threads"));
}

/// Whoever asks gets an answer, also if they are many more than there are places. Only those
/// who say nothing have to make room.
fn ask_at_once(test: &str, sanitizer: Option<&str>) {
    let _turn = crowd();
    let site = Site::start(&build(test, "tests/network/ending_site.flowt", sanitizer));
    for _ in 0..3 {
        let asking: Vec<TcpStream> = (0..1500)
            .map(|at| {
                // On a Mac in waves, because it turns away whoever doesn't fit at its door.
                if cfg!(target_os = "macos") && at % 60 == 59 {
                    std::thread::sleep(Duration::from_millis(50));
                }
                let mut stream = sit_down(&site);
                let _ = stream.write_all(b"GET / HTTP/1.1\r\nHost: a\r\n\r\n");
                stream
            })
            .collect();
        let mut without = Vec::new();
        for (at, stream) in asking.into_iter().enumerate() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
            let mut line = String::new();
            let got = BufReader::new(stream).read_line(&mut line);
            // There the door can still be full, and then they come again, as browsers do.
            let turned_away = got
                .as_ref()
                .is_err_and(|error| error.kind() == ErrorKind::ConnectionReset);
            if cfg!(target_os = "macos") && turned_away {
                line = site.get("/");
            }
            if !line.contains(" 200 ") {
                without.push((at, got.map_err(|error| error.kind()), line));
            }
        }
        let some = &without[..without.len().min(5)];
        assert!(
            without.is_empty(),
            "{} got no answer: {some:?}",
            without.len()
        );
    }
}

#[test]
fn everybody_who_asks_is_answered() {
    ask_at_once("asking-at-once", None);
}

#[test]
fn everybody_who_asks_is_answered_with_checked_memory() {
    ask_at_once("asking-at-once-memory", Some("1"));
}

#[test]
fn everybody_who_asks_is_answered_with_checked_threads() {
    ask_at_once("asking-at-once-threads", Some("threads"));
}

/// The same where a program can only have few connections open, as on many Macs.
#[test]
fn a_site_with_few_places_works_too() {
    let _turn = crowd();
    let program = build("few", "tests/network/ending_site.flowt", None);
    let port = free_port();
    let mut command = Command::new(program);
    command.arg(format!("127.0.0.1:{port}"));
    let few = || {
        allow_files(100, 100);
        Ok(())
    };
    // SAFETY: this only sets a limit between starting the program and running it.
    unsafe { command.pre_exec(few) };
    let site = Site::start_command(command, port);
    let sitting: Vec<TcpStream> = (0..300).map(|_| sit_down(&site)).collect();
    std::thread::sleep(Duration::from_secs(1));
    for _ in 0..5 {
        let start = Instant::now();
        assert_eq!(body(&site.get("/")), "hello");
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "it takes too long"
        );
    }
    drop(sitting);
}

#[test]
fn a_request_says_who_asks() {
    let site = Site::start(&build("visitor", "tests/network/ending_site.flowt", None));
    let asked = |headers: &str| {
        let (_, body) = bytes_with(&site, "GET", "/visitor", headers);
        String::from_utf8(body).unwrap()
    };
    assert_eq!(asked(""), "127.0.0.1");
    // A program in front of the site says it, and what comes before that can be made up.
    assert_eq!(asked("X-Forwarded-For: 203.0.113.7\r\n"), "203.0.113.7");
    assert_eq!(
        asked("X-Forwarded-For: 1.1.1.1, 2001:db8::7\r\n"),
        "2001:db8::7"
    );
    assert_eq!(
        asked("X-Forwarded-For: 1.1.1.1\r\nX-Forwarded-For: 203.0.113.7\r\n"),
        "203.0.113.7"
    );
    assert_eq!(asked("X-Forwarded-For: <b>hen</b>\r\n"), "127.0.0.1");
    assert_eq!(asked("X-Forwarded-For: \r\n"), "127.0.0.1");
}

/// Answers that change the same thing, and some of them stop while they do or after it.
fn change_together(test: &str, sanitizer: Option<&str>) {
    let site = Site::start(&build(test, "tests/network/changing_site.flowt", sanitizer));
    let see = || body(&site.get("/see")).to_string();
    assert_eq!(body(&site.get("/add-hen")), "hen 1");
    let one = "Room(notes: [\"first\", \"note hen\"], count: [\"hen\": 1]) 0";
    assert_eq!(see(), one);
    // Nothing is left of a change that stops in the middle, or that wants to begin again.
    for path in ["/inside-cow", "/inside-hen", "/again"] {
        assert_eq!(body(&site.get(path)), WENT_WRONG, "{path}");
        assert_eq!(see(), one, "{path}");
    }
    // What was changed before an answer stops stays, and its memory too.
    for n in 1..=20 {
        assert_eq!(body(&site.get("/after-cow")), WENT_WRONG);
        assert_eq!(body(&site.get("/bothinside")), WENT_WRONG);
        let page = see();
        assert!(page.contains(&format!("\"cow\": {n}]) {n}")), "{page}");
        assert_eq!(page.matches("note cow").count(), n);
        assert!(!page.contains("note both"), "{page}");
    }
    assert_eq!(body(&site.get("/both")), "done");
    assert!(see().ends_with("\"both\": 1]) 21"), "{}", see());
    std::thread::scope(|scope| {
        for at in 0..12 {
            let site = &site;
            scope.spawn(move || {
                for _ in 0..25 {
                    let path = ["/add-pig", "/inside-pig", "/add-pig", "/bothinside"][at % 4];
                    site.get(path);
                }
            });
        }
    });
    let page = see();
    assert!(page.ends_with("\"pig\": 150]) 96"), "{page}");
    assert_eq!(page.matches("note pig").count(), 150);
    if sanitizer.is_none()
        && let Some(start) = memory_of(&site.child)
    {
        for _ in 0..1000 {
            site.get("/inside-hen");
            site.get("/see");
        }
        let end = memory_of(&site.child).unwrap();
        assert!(end < start + (20 << 10), "from {start} to {end} kB");
    }
    // With a normal end the checker also looks for memory that nobody freed.
    tell_to_end(&site, "-TERM");
    let mut site = site;
    assert_eq!(site.child.wait().unwrap().code(), Some(0));
    let [_, errors] = (site.written.each_mut()).map(|part| part.take().unwrap());
    let errors = errors.join().unwrap();
    assert!(!errors.contains("Sanitizer"), "{errors}");
}

#[test]
fn answers_can_change_something_together() {
    change_together("changing", None);
}

#[test]
fn answers_change_together_with_checked_memory() {
    change_together("changing-memory", Some("1"));
}

#[test]
fn answers_change_together_with_checked_threads() {
    change_together("changing-threads", Some("threads"));
}

/// Two programs in Flowt, one of which asks the other one.
fn ask_each_other(test: &str, sanitizer: Option<&str>) {
    let site = Site::start(&build(test, "tests/network/echo_site.flowt", sanitizer));
    let program = build(test, "tests/network/asking_bytes.flowt", sanitizer);
    let shown = lines_of(&program, &[format!("http://127.0.0.1:{}", site.port)]);
    assert_eq!(
        shown,
        [
            "200 application/json {\"method\": \"POST\", \"kind\": \"image/png\", \"count\": 4} [nothing]",
            "200 - PUT text/plain Zoë [nothing]",
            "200 - GET - [nothing]",
            "200 -  [[255, 0, 10]]",
            "404 text/plain; charset=utf-8 no [nothing]",
            "name=Zo%C3%AB%20%26%20co&age=4",
            "200 - Zoë & co is 4 [nothing]",
            "failed: hen doesn't start with http:// or https://.",
        ]
    );
}

#[test]
fn bytes_go_out_and_come_back() {
    ask_each_other("echo", None);
}

#[test]
fn bytes_go_out_and_come_back_with_checked_memory() {
    ask_each_other("echo-memory", Some("1"));
}

/// Something like a server for emails. It takes this many connections, and gives what each of
/// them said.
fn take_mail(connections: usize) -> (u16, JoinHandle<Vec<Vec<String>>>) {
    let listener = TcpListener::bind("0.0.0.0:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let said = std::thread::spawn(move || {
        let talk = |_| {
            let (mut stream, _) = listener.accept().unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            stream.write_all(b"220 hello\r\n").unwrap();
            let mut heard = Vec::new();
            let mut in_email = false;
            while let Some(Ok(line)) = lines.next() {
                heard.push(line.clone());
                let answer = match line.split(' ').next().unwrap() {
                    "." if in_email => {
                        in_email = false;
                        if heard.iter().any(|line| line == "Buy corn!") {
                            "554-5.7.1 no\r\n554 5.7.1 That looks like spam."
                        } else {
                            "250 taken"
                        }
                    }
                    _ if in_email => continue,
                    "EHLO" => "250-hello\r\n250 AUTH PLAIN",
                    "AUTH" => "334 ",
                    // The name and the password, with a 0 before each.
                    "AGZhcm0AY29ybiAmIG9hdHM=" => "235 welcome",
                    _ if heard.len() > 1 && heard[heard.len() - 2] == "AUTH PLAIN" => "535 wrong",
                    "RCPT" if line.contains("<no@") => "550 5.1.1 nobody here",
                    "DATA" => {
                        in_email = true;
                        "354 go on"
                    }
                    "QUIT" => "221 bye",
                    _ => "250 fine",
                };
                if stream
                    .write_all(format!("{answer}\r\n").as_bytes())
                    .is_err()
                {
                    break;
                }
            }
            heard
        };
        (0..connections).map(talk).collect()
    });
    (port, said)
}

fn send_mail(test: &str, sanitizer: Option<&str>) {
    let program = build(test, "tests/network/mailing.flowt", sanitizer);
    // Only on Linux all addresses with 127 at the start are this computer. Flowt knows two
    // names for it, so the third one counts as another computer.
    let elsewhere = cfg!(target_os = "linux");
    let (port, said) = take_mail(5 + usize::from(elsewhere));
    let mut arguments = vec![format!("localhost:{port}")];
    if elsewhere {
        arguments.push(format!("127.0.0.2:{port}"));
    }
    let shown = lines_of(&program, &arguments);
    let not_an_address = |line: &str| format!("failed: \"{line}\" isn't the address of an email.");
    let not_a_server = |host: &str| {
        format!(
            "failed: {host} isn't a server for emails. It has to look like \"smtp.farm.ca:587\"."
        )
    };
    let mut expected = vec![
        "sent".to_string(),
        format!(
            "failed: localhost:{port} doesn't take emails for no@example.com: 550 5.1.1 nobody \
             here."
        ),
        format!("failed: localhost:{port} doesn't take this name and password."),
        format!("failed: localhost:{port} didn't take the email: 554 5.7.1 That looks like spam."),
        "sent".to_string(),
        not_an_address("henry"),
        not_an_address("a@b@c"),
        not_an_address("a b@c"),
        not_an_address("a@c RCPT TO:<x@y>"),
        not_an_address("<a@c"),
        not_an_address(""),
        not_an_address("zoë@farm.ca"),
        not_an_address("a@c>, b@c"),
        not_an_address("Bo <b@c> x"),
        "failed: This email has nobody to go to.".to_string(),
        not_an_address("farm"),
        not_a_server(""),
        not_a_server("a b"),
        "failed: localhost:1 doesn't answer.".to_string(),
        not_a_server("x/y:25"),
        not_a_server("localhost:hen"),
        not_a_server("user@host:25"),
    ];
    if elsewhere {
        expected.push(format!(
            "failed: 127.0.0.2:{port} has no safe connection, so the email wasn't sent. It would \
             go over the network for all to read."
        ));
    }
    assert_eq!(shown, expected);
    let said = said.join().unwrap();
    let first = said[0].join("\n");
    let start = "EHLO farm.ca\nAUTH PLAIN\nAGZhcm0AY29ybiAmIG9hdHM=\nMAIL FROM:<farm@farm.ca>";
    assert!(first.starts_with(start), "{first}");
    for receiver in ["henry", "bo", "secret"] {
        assert!(first.contains(&format!("\nRCPT TO:<{receiver}@example.com>\n")));
    }
    let (_, email) = first.split_once("\nDATA\n").unwrap();
    assert!(email.starts_with("From: \"Farm\" <farm@farm.ca>\nTo: \"Henry\" <henry@example.com>,\n <bo@example.com>\nSubject: Eggs\nDate: "), "{email}");
    assert!(!email.contains("secret"), "the others can see it: {email}");
    // A line with only a dot would end the email, so it gets another one on its way.
    assert!(email.ends_with("\n\n..\nTwelve.\n...\n.\nQUIT"), "{email}");
    // A name can have a "<" in it.
    let heart = said[4].join("\n");
    assert!(heart.contains("\nRCPT TO:<bo@example.com>\n"), "{heart}");
    assert!(
        heart.contains("\nTo: \"Bo <3\" <bo@example.com>\n"),
        "{heart}"
    );
    if elsewhere {
        let last = said[5].join("\n");
        assert!(!last.contains("AUTH") && !last.contains("MAIL"), "{last}");
    }
}

#[test]
fn the_email_in_the_spec_goes_out() {
    let (port, said) = take_mail(1);
    let source = std::fs::read_to_string(root().join("tests/network/eggs_email.flowt")).unwrap();
    let source = source.replace("smtp.farm.ca:587", &format!("localhost:{port}"));
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("network-eggs");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("eggs.flowt");
    std::fs::write(&path, source).unwrap();
    let mut program = Command::new(build("eggs", path.to_str().unwrap(), None));
    let without = program.env_remove("MAIL_PASSWORD").output().unwrap();
    assert_eq!(
        String::from_utf8_lossy(&without.stderr),
        "Set MAIL_PASSWORD first.\n"
    );
    // This one isn't the right password for the server in the test.
    let output = program.env("MAIL_PASSWORD", "corn").output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        errors.contains("doesn't take this name and password."),
        "{errors}"
    );
    assert!(said.join().unwrap()[0].contains(&"AGZhcm1AZmFybS5jYQBjb3Ju".to_string()));
}

#[test]
fn emails_go_out() {
    send_mail("mail", None);
}

#[test]
fn emails_with_checked_memory() {
    send_mail("mail-memory", Some("1"));
}

/// The guest book in the examples, as a visitor and as its owner.
#[test]
fn the_guest_book_works() {
    let program = build("guests", "examples/guest_book/guest_book.flowt", None);
    let folder = program.parent().unwrap();
    for part in ["pages", "public"] {
        std::fs::create_dir_all(folder.join(part)).unwrap();
        for entry in std::fs::read_dir(root().join("examples/guest_book").join(part)).unwrap() {
            let path = entry.unwrap().path();
            std::fs::copy(&path, folder.join(part).join(path.file_name().unwrap())).unwrap();
        }
    }
    let _ = std::fs::remove_dir_all(folder.join("data"));
    let start = || {
        let port = free_port();
        let mut command = Command::new(&program);
        command
            .args(["--address", &format!("127.0.0.1:{port}"), "--data"])
            .arg(folder.join("data"))
            .env("GUEST_BOOK_PASSWORD", "corn and oats");
        Site::start_command(command, port)
    };
    let mut site = start();
    assert!(site.get("/").contains("Nobody has written anything yet."));
    for (form, status) in [
        ("name=&words=a", 400),
        (&*format!("name={}&words=a", "n".repeat(61)), 400),
        ("name=<b>Bo</b>&words=Hello%0A\"you\"&id=7&day=1", 303),
    ] {
        let answer = post(&site, "/write", "", form.as_bytes());
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status} ")),
            "{form}: {answer}"
        );
    }
    let page = site.get("/");
    assert!(
        page.contains("<p class=\"words\">Hello\n&quot;you&quot;</p>"),
        "{page}"
    );
    assert!(page.contains("&lt;b&gt;Bo&lt;/b&gt;, 20"), "{page}");
    assert!(!page.contains("Take out"), "{page}");
    assert!(post(&site, "/out", "", b"id=1").starts_with("HTTP/1.1 403 "));
    assert!(post(&site, "/owner", "", b"password=corn").starts_with("HTTP/1.1 403 "));
    let right = post(&site, "/owner", "", b"password=corn+and+oats");
    let cookie = right.split("Set-Cookie: ").nth(1).unwrap();
    let cookie = format!("Cookie: {}\r\n", cookie.split(';').next().unwrap());
    // Everything stays when the program starts again, also who is signed in.
    tell_to_end(&site, "-TERM");
    assert_eq!(site.child.wait().unwrap().code(), Some(0));
    drop(site);
    let site = start();
    let (_, page) = bytes_with(&site, "GET", "/", &cookie);
    assert!(String::from_utf8(page).unwrap().contains("Take out"));
    assert!(post(&site, "/out", &cookie, b"id=1").starts_with("HTTP/1.1 303 "));
    assert!(site.get("/").contains("Nobody has written anything yet."));
    assert!(site.get("/style.css").contains("text/css"));
    for path in ["/data/site.key", "/../data/site.key", "/guest_book"] {
        assert!(site.get(path).starts_with("HTTP/1.1 404 "), "{path}");
    }
    let (_, errors) = site.stop();
    assert_eq!(errors, "");
}
