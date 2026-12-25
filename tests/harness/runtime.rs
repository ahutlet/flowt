//! Compares how Flowt prints decimals with Rust's own shortest form, how it
//! rounds them with rounding those digits by hand, and how it reads them with how
//! Rust does.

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

/// Reads each line, and prints the bits that both kinds of number get.
const READER: &str = r#"use bits
use files
use text

page = contents of "input" otherwise fail
for line in lines of page
    print "{wide_bits line} {small_bits line}"

to wide_bits line: Text returns Text
    number = Float from line otherwise return "large"
    return "{bits_of_decimal number}"

to small_bits line: Text returns Text
    number = Float32 from line otherwise return "large"
    return "{bits_of_decimal (Float of number)}"
"#;

/// All digits of the number in the middle between two others that aren't below
/// zero. No computer number has room for that one.
fn middle(low: f64, high: f64) -> String {
    let digits = |value: f64| format!("{value:0>1500.1100}").into_bytes();
    let (low, high) = (digits(low), digits(high));
    let mut sum = vec![0; low.len() + 1];
    let mut carried = 0;
    for at in (0..low.len()).rev().filter(|at| low[*at] != b'.') {
        let digit = low[at] - b'0' + high[at] - b'0' + carried;
        sum[at] = digit % 10;
        carried = digit / 10;
    }
    // Half of that, from the front.
    let mut left = 0;
    let mut half = String::new();
    for (at, digit) in sum.iter().enumerate() {
        if low.get(at) == Some(&b'.') {
            half.push('.');
            continue;
        }
        let whole = left * 10 + digit;
        half.push((b'0' + whole / 2) as char);
        left = whole % 2;
    }
    half
}

/// Numbers as people and programs write them, and the hardest ones to read.
fn written_numbers() -> Vec<String> {
    let mut random = random();
    let mut lines = Vec::new();
    for power in -345..312 {
        lines.push(format!("1e{power}"));
        lines.push(format!("9.999999999999999999999e{power}"));
    }
    for _ in 0..20_000 {
        lines.push(f64::from_bits(random()).to_string());
        lines.push(format!("{:e}", f64::from_bits(random())));
        lines.push(format!("{:e}", f32::from_bits(random() as u32)));
        lines.push(format!("{}.{}", random() % 10_000, random() % 10_000));
        let power = (random() % 700) as i64 - 370;
        lines.push(format!("{}{}e{power}", random(), random() % 1000));
    }
    for turn in 0..3_000 {
        // The middle, and a little to both sides of it.
        let middle = if turn % 2 == 0 {
            let bits = (random() % (0x7fe_u64 << 52)) >> (random() % 3 * 12);
            middle(f64::from_bits(bits), f64::from_bits(bits + 1))
        } else {
            let bits = ((random() % (0xfe << 23)) >> (random() % 3 * 8)) as u32;
            middle(f32::from_bits(bits).into(), f32::from_bits(bits + 1).into())
        };
        lines.push(format!("{middle}1"));
        let last = middle.rfind(|digit| digit != '0' && digit != '.').unwrap();
        let digit = middle.as_bytes()[last] - 1;
        lines.push(format!("{}{}9", &middle[..last], digit as char));
        lines.push(middle);
    }
    lines.retain(|line| !line.contains("inf") && !line.contains("NaN"));
    lines
}

#[test]
fn decimals_are_read_correctly() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("read_decimals");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("reader.flowt"), READER).unwrap();
    let built = Command::new(flowt_tests::flowt())
        .args(["build", "reader.flowt"])
        .current_dir(&folder)
        .status()
        .unwrap();
    assert!(built.success());

    let lines = written_numbers();
    fs::write(folder.join("input"), lines.join("\n")).unwrap();
    let output = Command::new(folder.join("reader"))
        .current_dir(&folder)
        .output()
        .unwrap();
    assert!(output.status.success());
    let printed = String::from_utf8(output.stdout).unwrap();
    assert_eq!(printed.lines().count(), lines.len());
    let mut wrong = Vec::new();
    for (line, read) in lines.iter().zip(printed.lines()) {
        let shown = |value: f64| match value.is_infinite() {
            true => "large".to_string(),
            false => value.to_bits().to_string(),
        };
        let wide = shown(line.parse().unwrap());
        let small = shown(line.parse::<f32>().unwrap().into());
        if read != format!("{wide} {small}") {
            wrong.push(format!("{line} is {read}, and should be {wide} {small}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} are wrong, such as:\n{}",
        wrong.len(),
        lines.len(),
        wrong[..wrong.len().min(10)].join("\n")
    );
}

/// Gives the bits of a result for each line, such as "sine 4607182418800017408 0".
const MATH: &str = r#"
use bits
use input
use math
use text

while true
    line = next_line otherwise break
    words = words of line
    a = decimal_from_bits (UInt64 from words[1] otherwise 0)
    b = decimal_from_bits (UInt64 from words[2] otherwise 0)
    result = 0.0
    if words[0] is "sine", result = sine of a
    if words[0] is "cosine", result = cosine of a
    if words[0] is "tangent", result = tangent of a
    if words[0] is "exponential", result = exponential of a
    if words[0] is "logarithm", result = natural_logarithm of a
    if words[0] is "arcsine", result = arcsine of a
    if words[0] is "arccosine", result = arccosine of a
    if words[0] is "arctangent", result = arctangent of a
    if words[0] is "angle", result = angle to a by b
    if words[0] is "power", result = power of a by b
    if words[0] is "rounded", result = Float of (rounded of a)
    print bits_of_decimal result
"#;

type Exact = fn(f64, f64) -> f64;

/// Builds the program above, and gives what it says for these lines.
fn math_of(test: &str, lines: &str) -> Vec<f64> {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("reader.flowt"), MATH).unwrap();
    let built = Command::new(flowt_tests::flowt())
        .args(["build", "reader.flowt"])
        .current_dir(&folder)
        .status()
        .unwrap();
    assert!(built.success());
    fs::write(folder.join("input"), lines).unwrap();
    let output = Command::new(folder.join("reader"))
        .stdin(fs::File::open(folder.join("input")).unwrap())
        .output()
        .unwrap();
    assert!(output.status.success());
    let printed = String::from_utf8(output.stdout).unwrap();
    let read = |line: &str| f64::from_bits(line.parse().unwrap());
    let numbers: Vec<f64> = printed.lines().map(read).collect();
    assert_eq!(numbers.len(), lines.lines().count());
    numbers
}

/// How many numbers there are from one to the other. Neighbours have neighbouring bits.
fn steps_from(one: f64, other: f64) -> u64 {
    (one.to_bits() as i64).abs_diff(other.to_bits() as i64)
}

/// Against results with hundreds of digits, which mpmath worked out: a name, the bits of two
/// numbers, and those of the result. Angles are as large as numbers can be.
#[test]
fn math_is_exact() {
    let table = fs::read_to_string(flowt_tests::root().join("tests/exact_math.txt")).unwrap();
    let mut wrong = Vec::new();
    for (line, read) in table.lines().zip(math_of("exact_math", &table)) {
        let exact = f64::from_bits(line.rsplit(' ').next().unwrap().parse().unwrap());
        // An angle to a point also needs a division, which rounds too.
        let most = if line.starts_with("angle") { 2 } else { 1 };
        if steps_from(read, exact) > most {
            wrong.push(format!("{line}: {read:?}, and should be {exact:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Many more numbers, against the library of this computer. That one can be a step beside the
/// exact result too, and the one of Intel Macs three for sines, cosines and tangents.
#[test]
fn math_is_as_exact_as_elsewhere() {
    let functions: [(&str, Exact); 11] = [
        ("sine", |a, _| a.sin()),
        ("cosine", |a, _| a.cos()),
        ("tangent", |a, _| a.tan()),
        ("exponential", |a, _| a.exp()),
        ("logarithm", |a, _| a.ln()),
        ("arcsine", |a, _| a.asin()),
        ("arccosine", |a, _| a.acos()),
        ("arctangent", |a, _| a.atan()),
        ("angle", |a, b| b.atan2(a)),
        ("power", |a, b| a.powf(b)),
        ("rounded", |a, _| {
            a.round().clamp(-(2_f64.powi(63)), 2_f64.powi(63)) + 0.0
        }),
    ];
    let mut random = random();
    let mut number = |round: u64| match round % 5 {
        0 => f64::from_bits(random()),
        1 => (random() % 2_000_001) as f64 / 1e6 - 1.0,
        2 => (random() % 2001) as f64 - 1000.0,
        3 => ((random() % 201) as f64 - 100.0) * std::f64::consts::FRAC_PI_4,
        _ => (random() % 2_000_001) as f64 / 1e4 - 100.0,
    };
    let mut lines = String::new();
    let mut expected = Vec::new();
    for round in 0..440_000 {
        let (name, exact) = functions[round as usize % functions.len()];
        let (a, b) = (number(round), number(round / 5));
        lines += &format!("{name} {} {}\n", a.to_bits(), b.to_bits());
        expected.push((name, a, b, exact(a, b)));
    }
    let intel_mac = cfg!(all(target_os = "macos", target_arch = "x86_64"));
    let mut wrong = Vec::new();
    for ((name, a, b, exact), read) in expected.iter().zip(math_of("math", &lines)) {
        let steps = steps_from(read, *exact);
        let most = match *name {
            "rounded" => 0,
            "sine" | "cosine" | "tangent" if intel_mac => 4,
            _ => 2,
        };
        let is_missing = exact.is_nan() && (read.is_nan() || *name == "rounded" && read == 0.0);
        if !is_missing && steps > most {
            wrong.push(format!(
                "{name} {a:?} {b:?} is {read:?}, and should be {exact:?}"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} are wrong, such as:\n{}",
        wrong.len(),
        expected.len(),
        wrong[..wrong.len().min(20)].join("\n")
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
