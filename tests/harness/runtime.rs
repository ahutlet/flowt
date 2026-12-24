//! Compares how Flowt prints decimals with Rust's own shortest form, and how it
//! rounds them with rounding those digits by hand.

use std::fs;
use std::path::Path;
use std::process::Command;

/// Prints each number in full, and with 0, 2 and 20 decimals.
const PROGRAM: &str = r#"use bits
use files
use text

to small_from bits: UInt64 returns Float32
    # Nothing larger than a Float32 comes here, but a nan and infinity do.
    return Float32 of (decimal_from_bits bits)

page = contents of "input" otherwise fail
for line in lines of page
    words = words of line
    bits = UInt64 from words[0] otherwise fail
    if words[1] is "true"
        small = small_from bits
        print small
        print "{small with 0 decimals}\n{small with 2 decimals}\n{small with 20 decimals}"
    else
        number = decimal_from_bits bits
        print number
        print "{number with 0 decimals}\n{number with 2 decimals}\n{number with 20 decimals}"
"#;

/// A number, and how Rust writes it.
struct Number {
    value: f64,
    is_small: bool,
    /// The shortest digits, never with a power of ten.
    plain: String,
    /// The same digits as in 2.5e3.
    short: String,
}

impl From<f64> for Number {
    fn from(value: f64) -> Number {
        Number {
            value,
            is_small: false,
            plain: value.to_string(),
            short: format!("{value:e}"),
        }
    }
}

impl From<f32> for Number {
    fn from(value: f32) -> Number {
        Number {
            value: value.into(),
            is_small: true,
            plain: value.to_string(),
            short: format!("{value:e}"),
        }
    }
}

/// What Flowt should print (SPEC.md section 6).
fn expected(number: &Number) -> String {
    let value = number.value;
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "infinity" } else { "-infinity" }.into();
    }
    let with_point = |digits: &str| match digits.contains('.') {
        true => digits.to_string(),
        false => format!("{digits}.0"),
    };
    let (digits, power) = number.short.split_once('e').unwrap();
    match power.parse().unwrap() {
        -5..16 => with_point(&number.plain),
        power => format!("{}e{power}", with_point(digits)),
    }
}

/// What `{value with _ decimals}` should print: the digits of the shortest form,
/// with a half rounded away from zero.
fn expected_rounded(number: &Number, places: usize) -> String {
    if !number.value.is_finite() {
        return expected(number);
    }
    let plain = number.plain.trim_start_matches('-');
    let (whole, fraction) = plain.split_once('.').unwrap_or((plain, ""));
    let kept: String = fraction
        .chars()
        .chain(std::iter::repeat('0'))
        .take(places)
        .collect();
    let mut digits: Vec<u8> = format!("0{whole}{kept}").into_bytes();
    if fraction
        .as_bytes()
        .get(places)
        .is_some_and(|next| *next >= b'5')
    {
        let last = digits.iter().rposition(|digit| *digit != b'9').unwrap();
        digits[last] += 1;
        digits[last + 1..].fill(b'0');
    }
    let digits = String::from_utf8(digits).unwrap();
    let (whole, fraction) = digits.split_at(digits.len() - places);
    let whole = match whole.trim_start_matches('0') {
        "" => "0",
        whole => whole,
    };
    let sign = match number.value < 0.0 && digits.contains(|digit| digit != '0') {
        true => "-",
        false => "",
    };
    let point = if places == 0 { "" } else { "." };
    format!("{sign}{whole}{point}{fraction}")
}

fn random() -> impl FnMut() -> u64 {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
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
    let mut random = random();
    for _ in 0..200_000 {
        // Any bits at all, numbers of ordinary size, and short decimals.
        values.push(f64::from_bits(random()));
        values.push(random() as f64 / (random() >> (random() % 60)) as f64);
        values.push((random() % 1_000_000) as f64 / 10f64.powi((random() % 9) as i32));
        // Exactly halfway between two hundredths, on both sides of zero.
        values.push(((random() % 200_000) as f64 - 100_000.0) / 100.0 + 0.005);
    }
    values
}

fn small_values() -> Vec<f32> {
    let mut values = vec![0.0, -0.0, f32::MAX, f32::MIN_POSITIVE, f32::NAN];
    values.extend([f32::INFINITY, f32::NEG_INFINITY]);
    let powers_of_two = (-149..128).map(|power| 2f32.powi(power));
    let powers_of_ten = (-45..39).map(|power| format!("1e{power}").parse().unwrap());
    for value in powers_of_two.chain(powers_of_ten) {
        let bits = value.to_bits();
        values.extend([bits.saturating_sub(1), bits, bits + 1].map(f32::from_bits));
    }
    let mut random = random();
    for _ in 0..100_000 {
        values.push(f32::from_bits(random() as u32));
        values.push((random() % 1_000_000) as f32 / 10f32.powi((random() % 9) as i32));
        values.push(((random() % 200_000) as f32 - 100_000.0) / 100.0 + 0.005);
    }
    values
}

#[test]
fn decimals_print_and_round_correctly() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("decimals");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("decimals.flowt"), PROGRAM).unwrap();
    let built = Command::new(flowt_tests::flowt())
        .args(["build", "decimals.flowt"])
        .current_dir(&folder)
        .status()
        .unwrap();
    assert!(built.success());

    let small = small_values().into_iter().map(Number::from);
    let values: Vec<Number> = values()
        .into_iter()
        .map(Number::from)
        .chain(small)
        .collect();
    let input = folder.join("input");
    let lines: String = (values.iter())
        .map(|number| format!("{} {}\n", number.value.to_bits(), number.is_small))
        .collect();
    fs::write(&input, lines).unwrap();
    let output = Command::new(folder.join("decimals"))
        .current_dir(&folder)
        .output()
        .unwrap();
    assert!(output.status.success());
    let printed = String::from_utf8(output.stdout).unwrap();
    let lines: Vec<&str> = printed.lines().collect();
    assert_eq!(lines.len(), 4 * values.len());
    let mut wrong = Vec::new();
    for (value, lines) in values.iter().zip(lines.chunks(4)) {
        let rounded = [0, 2, 20].map(|places| expected_rounded(value, places));
        for (line, right) in lines.iter().zip([expected(value)].iter().chain(&rounded)) {
            if line != right {
                wrong.push(format!("{line} should be {right}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} are wrong, such as:\n{}",
        wrong.len(),
        values.len(),
        wrong[..wrong.len().min(10)].join("\n")
    );
}

/// Programs are built without showing warnings, so this is where they show.
#[test]
fn the_library_builds_without_warnings() {
    let runtime = flowt_tests::root().join("runtime");
    let parts = [
        "flowt.c",
        "library.c",
        "json.c",
        "database.c",
        "parallel.c",
        "network.c",
        "foreign.c",
    ];
    let source = parts.map(|part| fs::read_to_string(runtime.join(part)).unwrap());
    // With everything that a program can ask for.
    let all = "#define FLOWT_GUARDED\n#define FLOWT_GIVES_FUNCTIONS\n#define FLOWT_PARALLEL\n";
    let source = [all.to_string(), source.concat()];
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("whole_runtime.c");
    fs::write(&path, source.concat()).unwrap();
    let built = Command::new("clang")
        .args(["-Wall", "-Wextra", "-Wshadow", "-Werror", "-fsyntax-only"])
        .arg(&path)
        .status()
        .unwrap();
    assert!(built.success());
}
