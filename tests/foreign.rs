//! Flowt functions in a C program, and what goes wrong with C libraries.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn folder(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("foreign-{name}"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn flowt(arguments: &[&str], folder: &Path) -> Output {
    Command::new(common::flowt())
        .args(arguments)
        .current_dir(folder)
        .output()
        .unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_c_program_can_use_a_library_in_flowt() {
    let folder = folder("barn");
    let source = root().join("tests/foreign/barn.flowt");
    let built = flowt(&["build", "--library", source.to_str().unwrap()], &folder);
    assert!(built.status.success(), "{}", text(&built.stderr));
    let header = std::fs::read_to_string(folder.join("barn.h")).unwrap();
    // It says what C can't use, and nothing about what isn't public.
    assert!(header.contains("barn_total"), "{header}");
    assert!(header.contains("barn_checked"), "{header}");
    assert!(!header.contains("hidden"), "{header}");
    assert!(header.contains("barn_small(int64_t int_)"), "{header}");

    let library = format!("-L{}", folder.display());
    let path = format!("-Wl,-rpath,{}", folder.display());
    let built = Command::new("clang")
        .args(["-std=c11", "-Wall", "-Wextra", "-Wpedantic", "-Werror"])
        .arg("-I")
        .arg(&folder)
        .arg(root().join("tests/foreign/use_barn.c"))
        .args([&library, "-lbarn", &path, "-o"])
        .arg(folder.join("use_barn"))
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", text(&built.stderr));
    let ran = Command::new(folder.join("use_barn")).output().unwrap();
    let expected = "65442\n-128\n0 1\nÉTÉ! hen\n9\n5\n3 4.5 0 8\n5\n0\n168\n4\n";
    assert_eq!(text(&ran.stdout), expected, "{}", text(&ran.stderr));
    assert!(ran.status.success());

    // What stops a Flowt program also stops a C program that uses one.
    let stopped = Command::new(folder.join("use_barn"))
        .arg("stop")
        .output()
        .unwrap();
    assert_eq!(text(&stopped.stdout), expected);
    assert_eq!(stopped.status.code(), Some(2));
    assert!(text(&stopped.stderr).starts_with("E0902 "));
}

#[test]
fn a_library_can_only_have_definitions() {
    let folder = folder("acts");
    std::fs::write(
        folder.join("acts.flowt"),
        "public to a returns Int\n    return 1\nprint a\n",
    )
    .unwrap();
    let built = flowt(&["build", "--library", "acts.flowt"], &folder);
    assert_eq!(built.status.code(), Some(1));
    assert!(text(&built.stderr).starts_with("E0139 acts.flowt line 3\n"));
    std::fs::write(
        folder.join("empty.flowt"),
        "to a returns Int\n    return 1\n",
    )
    .unwrap();
    let built = flowt(&["build", "--library", "empty.flowt"], &folder);
    assert_eq!(built.status.code(), Some(1));
    let errors = text(&built.stderr);
    assert!(
        errors.contains("no public function that C can call"),
        "{errors}"
    );
}

#[test]
fn a_missing_library_is_explained() {
    let folder = folder("missing");
    std::fs::write(
        folder.join("a.flowt"),
        "foreign \"no_such_library\"\n    to work\nunsafe\n    work\n",
    )
    .unwrap();
    let ran = flowt(&["run", "a.flowt"], &folder);
    assert_eq!(ran.status.code(), Some(1));
    let errors = text(&ran.stderr);
    assert!(errors.contains("together with the C code"), "{errors}");
    assert!(errors.contains("no_such_library"), "{errors}");
}

/// The game with a window. It plays by itself, without a screen.
#[test]
fn the_egg_catcher_plays() {
    let game = root().join("examples/egg_catcher/egg_catcher.flowt");
    let game = game.to_str().unwrap();
    let checked = flowt(&["check", game], root());
    assert!(checked.status.success(), "{}", text(&checked.stderr));
    // Few computers for tests have SDL3.
    let folder = folder("game");
    std::fs::write(folder.join("empty.c"), "int main(void) { return 0; }\n").unwrap();
    let has_sdl = Command::new("clang")
        .args(["empty.c", "-lSDL3", "-o", "empty"])
        .current_dir(&folder)
        .output()
        .unwrap();
    if !has_sdl.status.success() {
        println!("SDL3 isn't installed, so the game was only checked.");
        return;
    }
    let built = flowt(&["build", game], &folder);
    assert!(built.status.success(), "{}", text(&built.stderr));
    let ran = Command::new(folder.join("egg_catcher"))
        .arg("demo")
        .env("SDL_VIDEO_DRIVER", "dummy")
        .env("SDL_RENDER_DRIVER", "software")
        .output()
        .unwrap();
    assert_eq!(text(&ran.stderr), "");
    assert_eq!(text(&ran.stdout), "Your best score was 37.\n");
}
