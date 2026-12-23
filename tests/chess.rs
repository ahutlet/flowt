//! `examples/chess`: the rules against known numbers, the evaluation, and the
//! questions that its page asks.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// Each of these programs counts its own mistakes in its last line.
fn finds_nothing_wrong(name: &str) {
    let output = Command::new(env!("CARGO_BIN_EXE_flowt"))
        .arg("run")
        .arg(format!("examples/chess/tests/{name}.flowt"))
        .current_dir(root())
        .output()
        .unwrap();
    let shown = String::from_utf8_lossy(&output.stdout);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    let last = shown.lines().last().unwrap_or_default();
    assert!(last.ends_with(", 0 wrong."), "{shown}");
}

/// Counts 12 million sequences of moves in five positions.
#[test]
fn every_legal_move_is_found() {
    finds_nothing_wrong("perft");
}

#[test]
fn games_end_when_they_should() {
    finds_nothing_wrong("endings");
}

#[test]
fn the_evaluation_is_fair_to_both_sides() {
    finds_nothing_wrong("evaluation");
}

/// Ends the server when the test is over, however it ends.
struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_page_and_its_questions_are_answered() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("chess");
    std::fs::create_dir_all(&folder).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_flowt"))
        .arg("build")
        .arg(root().join("examples/chess/chess.flowt"))
        .current_dir(&folder)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "{errors}");
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = free.local_addr().unwrap().to_string();
    drop(free);
    let child = Command::new(folder.join("chess"))
        .arg(&address)
        .current_dir(root())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let _server = Server(child);
    let send = |request: String| {
        let mut stream = (0..200)
            .find_map(|_| {
                let stream = TcpStream::connect(&address).ok();
                if stream.is_none() {
                    std::thread::sleep(Duration::from_millis(50));
                }
                stream
            })
            .expect("it starts");
        stream.write_all(request.as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    };
    let get = |path: &str| send(format!("GET {path} HTTP/1.1\r\nConnection: close\r\n\r\n"));
    let ask = |path: &str, form: &str| {
        let length = form.len();
        send(format!(
            "POST {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{form}"
        ))
    };

    assert!(get("/").contains("<script src=\"chess.js\">"));
    assert!(get("/pieces/white_knight.svg").contains("Content-Type: image/svg+xml"));
    assert!(get("/../chess.flowt").starts_with("HTTP/1.1 404 "));

    // Scholar's mate, up to its last move and then with it.
    let line = "moves=e2e4+e7e5+d1h5+b8c6+f1c4+g8f6";
    let game = ask("/game", line);
    assert!(
        game.contains("\"h5f7\"") && game.contains("\"ending\": null"),
        "{game}"
    );
    assert!(ask("/move", &format!("{line}&level=6")).contains("\"move\": \"h5f7\""));
    let game = ask("/game", &format!("{line}+h5f7"));
    assert!(game.contains("\"written\": \"Qxf7#\""), "{game}");
    assert!(
        game.contains("\"winner\": \"white\", \"reason\": \"Checkmate\""),
        "{game}"
    );
    assert!(ask("/look", line).contains("\"name\": \"King safety\""));

    // It checks everything that comes from outside.
    for (path, form) in [
        ("/game", "moves=e2e5"),
        ("/game", "moves=hello"),
        ("/move", "moves=e2e4&level=9"),
        ("/move", "moves=e2e4"),
    ] {
        let answer = ask(path, form);
        assert!(
            answer.starts_with("HTTP/1.1 400 "),
            "{path} {form}: {answer}"
        );
        assert!(answer.contains("\"problem\":"), "{answer}");
    }
}
