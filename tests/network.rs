//! The library part `network`: serving pages and asking for them, with
//! visitors and sites that do it right, slowly or wrong.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Builds a program of these tests. Each test has a folder of its own.
fn build(test: &str, source: &str, sanitizer: Option<&str>) -> PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("network-{test}"));
    std::fs::create_dir_all(&folder).unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_flowt"));
    command.arg("build").arg(root().join(source));
    if let Some(sanitizer) = sanitizer {
        command.env("FLOWT_SANITIZE", sanitizer);
    }
    let built = command.current_dir(&folder).output().unwrap();
    let errors = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "{errors}");
    folder.join(Path::new(source).file_stem().unwrap())
}

/// A port that nothing uses at the moment.
fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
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
        let mut child = Command::new(program)
            .arg(format!("127.0.0.1:{port}"))
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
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
        let _ = self.child.kill();
        let _ = self.child.wait();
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
        (b"POST / HTTP/1.1\r\nContent-Length: -1\r\n\r\n", "413"),
        (
            b"POST / HTTP/1.1\r\nContent-Length: 99999999999999999999999\r\n\r\n",
            "413",
        ),
        (b"POST / HTTP/1.1\r\nContent-Length: \r\n\r\n", "413"),
    ] {
        let answer = site.send(request);
        let shown = String::from_utf8_lossy(request);
        assert!(
            answer.starts_with(&format!("HTTP/1.1 {status} ")),
            "{shown}: {answer}"
        );
    }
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
    let start = Instant::now();
    std::thread::scope(|scope| {
        for visitor in 0..12 {
            let site = &site;
            scope.spawn(move || {
                assert_eq!(body(&site.get("/slow")), "200001");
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
    let took = start.elapsed();
    assert!(took < Duration::from_secs(3), "{took:?} for 12 visitors");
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
#[test]
fn the_example_in_the_spec_works() {
    let source = std::fs::read_to_string(root().join("tests/network/hello_site.flowt")).unwrap();
    let port = free_port();
    let source = source.replace("localhost:8080", &format!("localhost:{port}"));
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("network-hello");
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("hello.flowt");
    std::fs::write(&path, source).unwrap();
    let site = Site::start_at(&build("hello", path.to_str().unwrap(), None), port);
    assert_eq!(body(&site.get("/")), "<h1>Hello</h1>");
    let missing = site.get("/other");
    assert!(missing.starts_with("HTTP/1.1 404 "), "{missing}");
    assert_eq!(body(&missing), "There is no such page.");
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
            "failed: What {site} sent isn't text.",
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
            "https://127.0.0.1".into(),
            "failed: Flowt can only open http:// addresses so far, not https://127.0.0.1.".into(),
        ),
        (
            "127.0.0.1".into(),
            "failed: 127.0.0.1 doesn't start with http://.".into(),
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
