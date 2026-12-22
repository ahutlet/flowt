//! Compares how the runtime prints decimals with Rust's own shortest form.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

/// What Flowt should print (SPEC.md section 6).
fn expected(value: f64) -> String {
    let size = value.abs();
    if value.is_nan() {
        "nan".into()
    } else if value.is_infinite() {
        if value > 0.0 { "infinity" } else { "-infinity" }.into()
    } else if (1e-5..1e-4).contains(&size) {
        // Rust's other form already switches to powers of ten here.
        format!("{value}")
    } else if size == 0.0 || (1e-4..1e16).contains(&size) {
        format!("{value:?}")
    } else {
        let short = format!("{value:e}");
        let (digits, power) = short.split_once('e').unwrap();
        let point = if digits.contains('.') { "" } else { ".0" };
        format!("{digits}{point}e{power}")
    }
}

fn values() -> Vec<f64> {
    let mut values = vec![0.0, -0.0, f64::MAX, f64::MIN_POSITIVE, f64::NAN];
    values.extend([f64::INFINITY, f64::NEG_INFINITY]);
    // Around every power of two and ten, where the spacing changes.
    let powers_of_two = (-1074..1024).map(|power| 2f64.powi(power));
    let powers_of_ten = (-323..309).map(|power| format!("1e{power}").parse().unwrap());
    for value in powers_of_two.chain(powers_of_ten) {
        let bits = value.to_bits();
        values.extend([bits.saturating_sub(1), bits, bits + 1].map(f64::from_bits));
    }
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for _ in 0..200_000 {
        // Any bits at all, numbers of ordinary size, and short decimals.
        values.push(f64::from_bits(random()));
        values.push(random() as f64 / (random() >> (random() % 60)) as f64);
        values.push((random() % 1_000_000) as f64 / 10f64.powi((random() % 9) as i32));
    }
    values
}

#[test]
fn decimals_print_in_the_shortest_form() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("decimals");
    fs::create_dir_all(&folder).unwrap();
    let program = folder.join("decimals");
    let built = Command::new("clang")
        .args(["-O2", "-Wall", "-Wextra", "-Werror", "-fsanitize=undefined"])
        .arg("-fno-sanitize-recover=all")
        .arg(root.join("runtime/flowt.c"))
        .arg(root.join("tests/decimals.c"))
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap();
    assert!(built.success());

    let values = values();
    let input = folder.join("input");
    let bytes: Vec<u8> = values
        .iter()
        .flat_map(|value| value.to_ne_bytes())
        .collect();
    fs::write(&input, bytes).unwrap();
    let output = Command::new(&program)
        .stdin(Stdio::from(fs::File::open(&input).unwrap()))
        .output()
        .unwrap();
    assert!(output.status.success());
    let printed = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), values.len());
    let wrong: Vec<String> = values
        .iter()
        .zip(lines)
        .filter(|(value, line)| expected(**value) != *line)
        .map(|(value, line)| format!("{line} should be {}", expected(*value)))
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} are wrong, such as:\n{}",
        wrong.len(),
        values.len(),
        wrong[..wrong.len().min(10)].join("\n")
    );
}
