//! Compares the programs in `benchmarks/` with the same ones in C, built by the
//! same clang with `-O3`. Run it with `cargo bench`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const PROGRAMS: [&str; 10] = [
    "n_body",
    "spectral_norm",
    "matrix",
    "sort",
    "number_map",
    "blur",
    "words",
    "trees",
    "fib",
    "collatz",
];
const ROUNDS: usize = 7;

fn build(command: &mut Command) {
    let output = command.output().expect("it should start");
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{command:?}\n{errors}");
}

fn run(program: &Path) -> (Duration, String) {
    let start = Instant::now();
    let output = Command::new(program).output().expect("it should start");
    let time = start.elapsed();
    assert!(output.status.success(), "{} failed", program.display());
    (time, String::from_utf8(output.stdout).expect("text"))
}

fn main() {
    let sources = flowt_tests::root().join("benchmarks");
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("speed");
    fs::create_dir_all(&folder).expect("a folder for the programs");

    println!("| Program | Flowt | C | Flowt takes |");
    println!("|---|---|---|---|");
    for name in PROGRAMS {
        let source = |ending: &str| sources.join(name).with_extension(ending);
        let c: PathBuf = folder.join(format!("{name}_c"));
        build(
            Command::new(flowt_tests::flowt())
                .arg("build")
                .arg(source("flowt"))
                .current_dir(&folder),
        );
        build(
            Command::new("clang")
                .args(["-O3", "-o"])
                .args([&c, &source("c")])
                .arg("-lm"),
        );

        // Taking turns spreads whatever else the computer does over both. The
        // fastest run is the one that was disturbed the least.
        let mut fastest = [Duration::MAX; 2];
        for _ in 0..ROUNDS {
            let runs = [run(&folder.join(name)), run(&c)];
            assert_eq!(runs[0].1, runs[1].1, "{name} gives different answers");
            for (fastest, (time, _)) in fastest.iter_mut().zip(runs) {
                *fastest = time.min(*fastest);
            }
        }
        let [flowt, c] = fastest.map(|time| time.as_secs_f64());
        let difference = (flowt / c - 1.0) * 100.0;
        let compared = match difference {
            -1.0..=1.0 => "the same time".to_string(),
            1.0.. => format!("{difference:.0}% longer"),
            _ => format!("{:.0}% less time", -difference),
        };
        println!("| {name} | {flowt:.2} s | {c:.2} s | {compared} |");
    }
}
