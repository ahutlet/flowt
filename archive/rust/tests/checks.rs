//! Counts the checks that are left in programs whose numbers can be worked
//! out. The programs in `stop/` make sure that every needed check stays.

use std::fs;
use std::path::Path;

use flowt::diagnostic::Format;
use flowt::driver::Compiler;
use flowt::ir::{Instruction, Program};
use flowt::source::SourceFile;

fn compile(source: &str) -> Program {
    let mut compiler = Compiler::new(Format::Person);
    // A second version of a loop would have some checks of its own.
    compiler.splits_loops = false;
    let file = compiler
        .sources
        .add(SourceFile::new("test.flowt".into(), source.into()));
    compiler.check_file(file).unwrap_or_else(|mistakes| {
        for mistake in mistakes {
            eprintln!("{}", Format::Person.render(&mistake, &compiler.sources));
        }
        panic!("the program is wrong:\n{source}");
    })
}

/// How many places can stop because a number doesn't fit, or for a zero.
fn checks(program: &Program) -> usize {
    let functions = program.functions.iter();
    functions
        .flat_map(|function| &function.blocks)
        .flat_map(|block| &block.instructions)
        .map(|instruction| match instruction {
            Instruction::WholeMath { overflow, zero, .. } => {
                usize::from(overflow.is_some()) + usize::from(zero.is_some())
            }
            Instruction::Convert { too_large, .. } => usize::from(too_large.is_some()),
            _ => 0,
        })
        .sum()
}

#[test]
fn checks_that_cannot_fail_are_removed() {
    let programs: &[(&str, usize, &str)] = &[
        (
            "a sum of positions in a list",
            0,
            "
to show of items: List of Int
    last = count of items - 1
    for i in 0 to last
        for j in i + 1 to last
            print i + j

show of [1, 2, 3]
",
        ),
        (
            "through a call",
            // Only the multiplication.
            1,
            "
to cell at row by column
    return (row + column) * (row + column + 1) // 2 + row + 1

to show of items: List of Int
    last = count of items - 1
    for row in 0 to last
        for column in 0 to last
            print cell at row by column

show of [1, 2, 3]
",
        ),
        (
            "counting while looking at items",
            0,
            "
to first_above limit: Int in items: List of Int
    place = 0
    while items[place] <= limit
        place = place + 1
    return place

print first_above 2 in [1, 2, 3]
",
        ),
        (
            "a condition on the number itself",
            0,
            "
to raise of n: Int
    if n < 100
        return n + 1
    if not (n <= 1000)
        return n - 1
    return n * 1000

print raise of 5
print raise of 9223372036854775807
print raise of -9223372036854775807
",
        ),
        (
            "a remainder and a conversion",
            0,
            "
to digit of n: Int
    return UInt8 of (n * n % 10 + 48)

for n in 1 to 1000
    print digit of n
",
        ),
        (
            "a total that can grow without end",
            1,
            "
to total of items: List of Int
    result = 0
    for item in items
        result = result + item
    return result

print total of [1, 2, 3]
",
        ),
        (
            "any number at all",
            2,
            "
to change of n: Int
    if n > 5 or n < -5
        return n + 1
    return 100 // n

for item in [9223372036854775807, -4]
    print change of item
",
        ),
    ];
    let mut wrong = String::new();
    for (name, expected, source) in programs {
        let left = checks(&compile(source.trim_start()));
        if left != *expected {
            wrong += &format!("{name}: {left} checks are left, expected {expected}\n");
        }
    }
    assert!(wrong.is_empty(), "\n{wrong}");
}

#[test]
fn numbers_are_followed_through_many_calls() {
    let mut source = String::from("to f0 of n: Int returns Int\n    return n + 1\n\n");
    for at in 1..300 {
        let before = at - 1;
        source +=
            &format!("to f{at} of n: Int returns Int\n    return (f{before} of (n + 1)) + 1\n\n");
    }
    source += "print f299 of 5\n";
    // The compiler has more room than a test to follow calls.
    let work = move || checks(&compile(&source));
    let thread = std::thread::Builder::new().stack_size(256 << 20);
    let left = thread.spawn(work).expect("a thread can start").join();
    assert_eq!(left.expect("it compiles"), 0);
}

/// LLVM takes ever longer for a function with thousands of steps. The top level
/// runs only once, so without a loop there is nothing to win.
#[test]
fn a_long_top_level_is_not_optimized() {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join("long");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join("long.flowt");
    let top_level = |source: &str| {
        fs::write(&path, source).unwrap();
        let mut compiler = Compiler::new(Format::Person);
        let Ok(text) = compiler.llvm(path.to_str().unwrap()) else {
            panic!("it has a mistake");
        };
        let line = text.lines().find(|line| line.contains("@flowt_main()"));
        line.unwrap().to_string()
    };
    let lines: String = (0..500)
        .map(|at| format!("name{at} = \"a{at}\"\nprint \"{{name{at}}}!\"\n"))
        .collect();
    assert!(top_level(&lines).contains("noinline optnone"));
    let loops = format!("{lines}for i in 1 to 9\n    print i\n");
    assert!(!top_level(&loops).contains("optnone"));
    assert!(!top_level("print 1\n").contains("optnone"));
}

/// Each value of a long table would be a step of its own.
#[test]
fn a_table_is_one_step() {
    let steps = |source: &str| -> usize {
        let program = compile(source);
        program.functions[0]
            .blocks
            .iter()
            .map(|block| block.instructions.len())
            .sum()
    };
    let numbers = vec!["1"; 1000].join(", ");
    let words = vec!["\"hen\""; 1000].join(", ");
    assert!(steps(&format!("list = [{numbers}]\nprint list\n")) < 10);
    assert!(steps(&format!("list = [{words}]\nprint list\n")) < 10);
}
