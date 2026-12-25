//! `flowt add` and what belongs to it (SPEC.md section 29). The libraries are
//! in folders with git here, in place of a site on the network.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A folder for one test: `site` has the libraries, and `farm` a program.
struct Place {
    folder: PathBuf,
}

/// How a command ended, and what it said.
struct Said {
    status: Option<i32>,
    output: String,
    errors: String,
}

fn git(folder: &Path, words: &[&str]) {
    let output = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(words)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .current_dir(folder)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "git {words:?}: {errors}");
}

impl Place {
    fn new(name: &str) -> Place {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("add")
            .join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(folder.join("site")).unwrap();
        fs::create_dir_all(folder.join("farm")).unwrap();
        Place { folder }
    }

    fn library(&self, address: &str) -> PathBuf {
        self.folder.join("site").join(address)
    }

    /// Gives a library these files, and then this version.
    fn publish(&self, address: &str, version: &str, files: &[(&str, &str)]) {
        let folder = self.library(address);
        if !folder.exists() {
            fs::create_dir_all(&folder).unwrap();
            git(&folder, &["init", "-q", "-b", "main"]);
        }
        for (name, page) in files {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, page).unwrap();
        }
        self.tag(address, version);
    }

    /// Gives a library this version, with the files as they are.
    fn tag(&self, address: &str, version: &str) {
        let folder = self.library(address);
        git(&folder, &["add", "-A"]);
        git(&folder, &["commit", "-q", "--allow-empty", "-m", version]);
        git(&folder, &["tag", &format!("v{version}")]);
    }

    fn command(&self, words: &[&str]) -> Command {
        let mut command = Command::new(flowt_tests::flowt());
        command
            .args(words)
            .env(
                "FLOWT_ADD_FROM",
                format!("file://{}/", self.folder.join("site").display()),
            )
            .current_dir(self.folder.join("farm"));
        command
    }

    fn flowt(&self, words: &[&str]) -> Said {
        self.answering(words, "")
    }

    fn answering(&self, words: &[&str], answer: &str) -> Said {
        let mut child = self
            .command(words)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(answer.as_bytes());
        let output = child.wait_with_output().unwrap();
        Said {
            status: output.status.code(),
            output: String::from_utf8(output.stdout).unwrap(),
            errors: String::from_utf8(output.stderr).unwrap(),
        }
    }

    fn farm(&self, path: &str) -> PathBuf {
        self.folder.join("farm").join(path)
    }

    fn read(&self, path: &str) -> String {
        fs::read_to_string(self.farm(path)).unwrap()
    }

    /// Adds something that has to work.
    fn add(&self, words: &[&str]) -> String {
        let said = self.flowt(&[&["add", "--yes"], words].concat());
        assert_eq!(said.status, Some(0), "{}{}", said.output, said.errors);
        said.output
    }

    /// Does something that has to fail, and leaves the libraries as they were.
    fn refused(&self, words: &[&str], reason: &str) {
        let before = self.everything();
        let said = self.flowt(words);
        assert_eq!(said.status, Some(1), "{words:?}: {}", said.output);
        assert_eq!(said.errors, format!("{reason}\n"), "{words:?}");
        assert_eq!(self.everything(), before, "{words:?}");
    }

    /// Adds a library to another one, in the folder of its author.
    fn needs(&self, address: &str, words: &[&str]) {
        let mut command = self.command(&[&["add", "--yes"], words].concat());
        let output = command.current_dir(self.library(address)).output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
    }

    /// Every file under the program's folder, with what is in it.
    fn everything(&self) -> Vec<(PathBuf, Vec<u8>)> {
        fn look(folder: &Path, found: &mut Vec<(PathBuf, Vec<u8>)>) {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    look(&path, found);
                } else {
                    let page = fs::read(&path).unwrap();
                    found.push((path, page));
                }
            }
        }
        let mut found = Vec::new();
        look(&self.folder.join("farm"), &mut found);
        found.sort();
        found
    }
}

const CHARTS: &str = "github.com/someone/charts";
const COLOURS: &str = "github.com/someone/colours";

const COLOURS_FLOWT: &str = "public to red returns Text\n    return \"#f00\"\n";
const CHARTS_FLOWT: &str = r#"# Draws bars.
use colours
use files

public to bar of size: Int returns Text
    return "<b style='color:{red}'>{size}</b>"

public to save_bar of size: Int to path: Text returns nothing or fails
    save (bar of size) to path otherwise fail
"#;
const CHARTS_ABOUT: &str = "# Charts\n\nDraws charts as pictures for web pages.\nMore about it.\n";

/// Charts, which need colours.
fn two_libraries(name: &str) -> Place {
    let place = Place::new(name);
    place.publish(COLOURS, "1.0.3", &[("colours.flowt", COLOURS_FLOWT)]);
    place.publish(
        CHARTS,
        "1.9.0",
        &[("charts.flowt", "public constant old = 1\n")],
    );
    // What it needs is added to a library the same way as to a program.
    place.needs(CHARTS, &[COLOURS]);
    let files = [
        ("charts.flowt", CHARTS_FLOWT),
        ("README.md", CHARTS_ABOUT),
        ("LICENSE", "MIT\n"),
        ("notes/plan.txt", "not for programs"),
    ];
    // 1.10 comes after 1.9.
    place.publish(CHARTS, "1.10.0", &files);
    place
}

#[test]
fn a_library_is_added_with_what_it_needs() {
    let place = two_libraries("needs");
    let said = place.answering(&["add", CHARTS], "yes\n");
    assert_eq!(said.errors, "");
    assert_eq!(said.status, Some(0));
    assert_eq!(
        said.output,
        "charts 1.10.0, from github.com/someone/charts
  Its author says: Draws charts as pictures for web pages.
  9 lines of Flowt, no C, nothing unsafe
  It uses files. It doesn't use the network, email, databases or other programs.
  It needs colours 1.0.3, from github.com/someone/colours

colours 1.0.3, from github.com/someone/colours
  2 lines of Flowt, no C, nothing unsafe
  It doesn't use files, the network, email, databases or other programs.

Add both to this program? (yes or no) Added charts 1.10.0 and colours 1.0.3. A program that says \"use charts\" can use it now.\n"
    );
    let mut names: Vec<String> = place
        .everything()
        .iter()
        .map(|(path, _)| {
            path.strip_prefix(place.farm(""))
                .unwrap()
                .display()
                .to_string()
        })
        .collect();
    names.sort();
    assert_eq!(
        names,
        [
            "libraries/charts/LICENSE",
            "libraries/charts/README.md",
            "libraries/charts/charts.flowt",
            "libraries/colours/colours.flowt",
            "libraries/list.txt",
        ]
    );
    let list = place.read("libraries/list.txt");
    let lines: Vec<&str> = list
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();
    assert_eq!(lines[0], "charts 1.10.0 from github.com/someone/charts");
    assert!(lines[1].starts_with("    fingerprint "), "{list}");
    assert_eq!(lines[1].len(), "    fingerprint ".len() + 64);
    assert_eq!(lines[2], "    needs colours 1.0.3");
    assert_eq!(lines[3], "colours 1.0.3 from github.com/someone/colours");

    fs::write(place.farm("farm.flowt"), "use charts\n\nprint bar of 3\n").unwrap();
    let said = place.flowt(&["run", "farm.flowt"]);
    assert_eq!(
        said.output, "<b style='color:#f00'>3</b>\n",
        "{}",
        said.errors
    );
    let said = place.flowt(&["add"]);
    assert_eq!(said.output, "Both libraries are as they were added.\n");
    assert_eq!(said.status, Some(0));
    // Again changes nothing.
    let before = place.everything();
    assert_eq!(place.add(&[CHARTS]), "charts 1.10.0 is here already.\n");
    assert_eq!(place.everything(), before);
}

#[test]
fn nothing_is_added_without_a_yes() {
    let place = two_libraries("no");
    for answer in ["no\n", "", "\n", "maybe\n"] {
        let said = place.answering(&["add", CHARTS], answer);
        assert_eq!(said.status, Some(1), "{answer:?}");
        assert!(
            said.errors.starts_with("Nothing was added."),
            "{}",
            said.errors
        );
        assert!(place.everything().is_empty());
    }
}

#[test]
fn what_a_library_can_do_comes_from_its_code() {
    let place = Place::new("abilities");
    let files = [
        (
            "sockets.flowt",
            "use network\nuse \"parts/helper.flowt\"\n\npublic to page_at address: Text returns Text\n    answer = fetch from address otherwise return \"{helped 1}\"\n    return answer.body\n",
        ),
        (
            "parts/helper.flowt",
            "foreign \"helper.c\"\n    to helped_in_c n: Int returns Int as helped\n\npublic to helped n: Int returns Int\n    unsafe\n        return helped_in_c n\n",
        ),
        (
            "parts/helper.c",
            "#include <stdint.h>\nint64_t helped(int64_t n) {\n    return n + 1;\n}\n",
        ),
        ("README.md", "Uses nothing at all, I promise.\n"),
    ];
    place.publish("example.org/tools/sockets", "0.1.0", &files);
    let said = place.add(&["example.org/tools/sockets"]);
    assert!(
        said.starts_with(
            "sockets 0.1.0, from example.org/tools/sockets
  Its author says: Uses nothing at all, I promise.
  12 lines of Flowt, 4 lines of C, 1 file with unsafe code
  C can do anything, also with files and the network, and Flowt can't check it.
"
        ),
        "{said}"
    );
    fs::write(
        place.farm("farm.flowt"),
        "use sockets\n\nprint page_at \"http://127.0.0.1:1/\"\n",
    )
    .unwrap();
    let said = place.flowt(&["run", "farm.flowt"]);
    assert_eq!(said.output, "2\n", "{}", said.errors);
}

/// A library that starts other programs could do anything with them.
#[test]
fn starting_programs_is_said() {
    let place = Place::new("starting");
    let page = "use programs\n\npublic to listing returns Text\n    done = run_program \"ls\" with [] otherwise return problem\n    return copy of done.output\n";
    place.publish(
        "example.org/tools/listed",
        "1.0.0",
        &[("listed.flowt", page)],
    );
    let said = place.add(&["example.org/tools/listed"]);
    assert!(
        said.contains(
            "  It uses other programs. It doesn't use files, the network, email or databases.
  Other programs can do anything, also with files and the network.
"
        ),
        "{said}"
    );
}

#[test]
fn a_changed_library_is_noticed() {
    let place = two_libraries("changed");
    place.add(&[CHARTS]);
    let path = place.farm("libraries/colours/colours.flowt");
    fs::write(&path, COLOURS_FLOWT.replace("f00", "0f0")).unwrap();
    let said = place.flowt(&["add"]);
    assert_eq!(said.status, Some(1));
    assert_eq!(
        said.errors,
        "colours isn't as it was added. Somebody changed, added or deleted a file in libraries/colours.\n"
    );
    // An update would lose what was changed.
    place.publish(COLOURS, "1.1.0", &[]);
    place.refused(
        &["update", "--yes", "colours"],
        "colours isn't as it was added, and this would lose what was changed in libraries/colours. To go on without that, remove it first.",
    );
    fs::write(&path, COLOURS_FLOWT).unwrap();
    assert_eq!(place.flowt(&["add"]).status, Some(0));
    fs::write(place.farm("libraries/colours/more.flowt"), "").unwrap();
    assert_eq!(place.flowt(&["add"]).status, Some(1));
}

#[test]
fn one_version_of_each_library() {
    let place = two_libraries("versions");
    place.publish(COLOURS, "1.2.0", &[]);
    let paint = "github.com/other/paint";
    let page = "use colours\n\npublic to painted returns Text\n    return red\n";
    place.publish(paint, "1.0.0", &[("paint.flowt", page)]);
    place.needs(paint, &[COLOURS, "1.2.0"]);
    place.tag(paint, "1.0.1");
    place.add(&[CHARTS]);
    assert!(
        place
            .read("libraries/list.txt")
            .contains("\ncolours 1.0.3 from")
    );
    // The newer one can be used in place of the older one.
    let said = place.add(&[paint]);
    assert!(
        said.contains("Added paint 1.0.1 and changed colours from 1.0.3 to 1.2.0."),
        "{said}"
    );
    assert!(
        place
            .read("libraries/list.txt")
            .contains("\ncolours 1.2.0 from")
    );
    assert_eq!(place.flowt(&["add"]).status, Some(0));

    place.publish(COLOURS, "2.0.0", &[]);
    let glaze = "github.com/other/glaze";
    place.publish(
        glaze,
        "1.0.0",
        &[("glaze.flowt", &page.replace("painted", "glazed"))],
    );
    place.needs(glaze, &[COLOURS]);
    place.tag(glaze, "3.0.0");
    place.refused(
        &["add", "--yes", glaze],
        "glaze needs colours 2.0.0, and paint needs colours 1.2.0. The first number says that those don't fit together, and a program has one version of each library. So nothing was added.",
    );
    place.refused(
        &["update", "--yes", "colours"],
        "charts needs colours 1.0.3, and this would be 2.0.0: the first number says that those don't fit together. So nothing was added.",
    );
    place.refused(
        &["add", "--yes", COLOURS, "1.0.3"],
        "paint needs colours 1.2.0, and this would be 1.0.3: that is older. So nothing was added.",
    );
}

/// A version can be moved to other files in git. Then the fingerprint that the
/// author of another library had for it doesn't fit any more.
#[test]
fn a_version_that_became_something_else_is_noticed() {
    let place = two_libraries("moved");
    let folder = place.library(COLOURS);
    fs::write(
        folder.join("colours.flowt"),
        COLOURS_FLOWT.replace("f00", "00f"),
    )
    .unwrap();
    git(&folder, &["commit", "-qam", "other files"]);
    git(&folder, &["tag", "-f", "v1.0.3"]);
    place.refused(
        &["add", "--yes", CHARTS],
        "colours 1.0.3 isn't what charts was made with. Its files changed, although the version stayed the same. So nothing was added.",
    );
}

#[test]
fn libraries_are_updated_and_removed() {
    let place = two_libraries("update");
    place.add(&[CHARTS, "1.9.0"]);
    assert_eq!(
        place.read("libraries/charts/charts.flowt"),
        "public constant old = 1\n"
    );
    let said = place.flowt(&["update", "--yes", "charts"]);
    assert_eq!(said.status, Some(0), "{}", said.errors);
    assert!(
        said.output.starts_with("charts 1.10.0, from github.com/someone/charts\n  In place of 1.9.0, which didn't use files.\n"),
        "{}",
        said.output
    );
    // The files that only the old one had are gone.
    let with_extra = format!("use \"extra.flowt\"\n{CHARTS_FLOWT}");
    let files = [
        ("charts.flowt", with_extra.as_str()),
        ("extra.flowt", "public constant extra = 1\n"),
    ];
    place.publish(CHARTS, "1.11.0", &files);
    place.flowt(&["update", "--yes", "charts"]);
    assert!(place.farm("libraries/charts/extra.flowt").exists());
    fs::remove_file(place.library(CHARTS).join("extra.flowt")).unwrap();
    place.publish(CHARTS, "1.12.0", &[("charts.flowt", CHARTS_FLOWT)]);
    place.flowt(&["update", "--yes", "charts"]);
    assert!(!place.farm("libraries/charts/extra.flowt").exists());
    let said = place.flowt(&["update", "--yes", "charts"]);
    assert_eq!(said.output, "charts 1.12.0 is the newest version.\n");

    place.refused(
        &["remove", "colours"],
        "charts needs colours, so it can't be removed alone.",
    );
    let said = place.flowt(&["remove", "charts"]);
    assert_eq!(
        said.output,
        "Removed charts. Nothing else needs colours, which came with it, so \"flowt remove colours\" can take that out too.\n"
    );
    let said = place.flowt(&["remove", "colours"]);
    assert_eq!(said.output, "Removed colours.\n");
    assert!(place.everything().is_empty(), "{:?}", place.everything());
}

#[test]
fn what_cannot_be_added_changes_nothing() {
    let place = two_libraries("refused");
    let empty = "github.com/someone/empty";
    place.publish(empty, "1.0.0", &[("README.md", "Nothing.\n")]);
    let broken = "github.com/someone/broken";
    place.publish(
        broken,
        "1.0.0",
        &[(
            "broken.flowt",
            "public to one returns Int\n    return \"one\"\n",
        )],
    );
    place.publish(
        "github.com/someone/json",
        "1.0.0",
        &[("json.flowt", "public constant a = 1\n")],
    );
    let none = "github.com/someone/none";
    place.publish(none, "1.0.0", &[("none.flowt", "public constant a = 1\n")]);
    git(&place.library(none), &["tag", "-d", "v1.0.0"]);
    git(&place.library(none), &["tag", "newest"]);

    let cases = [
        (
            vec!["github.com/someone/gone"],
            "There is no library at github.com/someone/gone, or it can't be reached.",
        ),
        (
            vec![none],
            "github.com/someone/none has no version yet. A version is a tag in git such as v1.0.0.",
        ),
        (
            vec![CHARTS, "7.0.0"],
            "github.com/someone/charts has no version 7.0.0. The newest one is 1.10.0.",
        ),
        (
            vec![CHARTS, "new"],
            "A version has three numbers, such as 1.2.0, and \"new\" isn't one.",
        ),
        (
            vec![empty],
            "github.com/someone/empty isn't a library for Flowt: it has no file empty.flowt.",
        ),
        (
            vec!["github.com/someone/json"],
            "Flowt has a part called json itself, so a library can't have that name.",
        ),
        (
            vec!["charts"],
            "\"charts\" isn't the address of a library. It looks like github.com/someone/charts.",
        ),
        (
            vec!["github.com/some one/charts"],
            "\"github.com/some one/charts\" isn't the address of a library. It looks like github.com/someone/charts.",
        ),
        (
            vec!["--upload-pack=x/y/z"],
            "There is no option --upload-pack=x/y/z.",
        ),
        (
            vec!["-u/y/charts"],
            "\"-u/y/charts\" isn't the address of a library. It looks like github.com/someone/charts.",
        ),
        (
            vec!["github.com/../charts"],
            "\"github.com/../charts\" isn't the address of a library. It looks like github.com/someone/charts.",
        ),
    ];
    for (words, reason) in cases {
        let words = [vec!["add", "--yes"], words].concat();
        let before = place.everything();
        let said = place.flowt(&words);
        assert_eq!(said.status, Some(1), "{words:?}: {}", said.output);
        assert!(
            said.errors.starts_with(reason),
            "{words:?}: {}",
            said.errors
        );
        assert_eq!(place.everything(), before, "{words:?}");
    }
    let said = place.flowt(&["add", "--yes", broken]);
    assert_eq!(said.status, Some(1));
    assert!(
        said.errors
            .starts_with("broken 1.0.0 has a mistake, so it wasn't added.\nE02"),
        "{}",
        said.errors
    );
    assert!(place.everything().is_empty());

    // A folder that somebody made by hand stays.
    fs::create_dir_all(place.farm("libraries/colours")).unwrap();
    fs::write(place.farm("libraries/colours/mine.txt"), "mine").unwrap();
    place.refused(
        &["add", "--yes", CHARTS],
        "There is a libraries/colours already that \"flowt add\" didn't put there. Give it another name, or delete it, and try again.",
    );
}

/// Whoever makes a library can put anything in git. Nothing of it runs, and
/// nothing gets out of its folder.
#[cfg(unix)]
#[test]
fn a_library_cannot_get_out_of_its_folder() {
    use std::os::unix::fs::PermissionsExt;
    let place = Place::new("sly");
    let address = "github.com/someone/sly";
    let folder = place.library(address);
    place.publish(
        address,
        "1.0.0",
        &[("sly.flowt", "public constant a = 1\n")],
    );
    std::os::unix::fs::symlink("/etc/passwd", folder.join("secrets.flowt")).unwrap();
    place.tag(address, "1.1.0");
    place.refused(
        &["add", "--yes", address],
        "sly 1.1.0 has a link in it, secrets.flowt, and a link can lead anywhere. So it wasn't added.",
    );
    fs::remove_file(folder.join("secrets.flowt")).unwrap();

    // What git would run on this computer, if it were asked to.
    let mark = place.folder.join("it_ran");
    let script = format!("#!/bin/sh\ntouch {}\n", mark.display());
    for name in ["post-checkout", "post-merge"] {
        let hook = folder.join(".git/hooks").join(name);
        fs::create_dir_all(hook.parent().unwrap()).unwrap();
        fs::write(&hook, &script).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let files = [
        (".gitattributes", "*.flowt filter=sly\n"),
        ("build.sh", script.as_str()),
        ("odd name; touch it_ran.flowt", "public constant b = 1\n"),
        (
            "sly.flowt",
            "use \"$(touch it_ran).flowt\"\nuse \"odd name; touch it_ran.flowt\"\n\npublic constant a = 1\n",
        ),
        ("nobody_uses_it.flowt", "public constant d = 1\n"),
        ("$(touch it_ran).flowt", "public constant c = 1\n"),
        ("tests/try.flowt", "print 1\n"),
    ];
    place.publish(address, "1.2.0", &files);
    let said = place.add(&[address]);
    assert!(said.contains("Added sly 1.2.0."), "{said}");
    assert!(!mark.exists());
    assert!(!place.farm("it_ran").exists());
    assert!(!place.farm("libraries/sly/build.sh").exists());
    assert!(!place.farm("libraries/sly/.gitattributes").exists());
    let names = fs::read_dir(place.farm("libraries/sly")).unwrap();
    let mut found: Vec<_> = names.map(|name| name.unwrap().file_name()).collect();
    found.sort();
    assert_eq!(
        found,
        [
            "$(touch it_ran).flowt",
            "odd name; touch it_ran.flowt",
            "sly.flowt"
        ]
    );
}

/// Flowt can get a part of its own with the name of a library that people use already.
#[test]
fn a_library_beside_the_program_stays_the_one_that_is_meant() {
    let place = Place::new("same-name");
    fs::create_dir_all(place.farm("libraries")).unwrap();
    let library = "public to tables_here returns Text\n    return \"mine\"\n";
    fs::write(place.farm("libraries/tables.flowt"), library).unwrap();
    fs::write(
        place.farm("farm.flowt"),
        "use tables\n\nprint tables_here\n",
    )
    .unwrap();
    let said = place.flowt(&["run", "farm.flowt"]);
    assert_eq!((said.output.as_str(), said.errors.as_str()), ("mine\n", ""));
}
