use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::{Command, ExitCode, ExitStatus};

mod testing;
mod tools;

use flowt::diagnostic::Format;
use flowt::driver::{Compiler, Failure, Sanitizer, Scratch, Speed};

const USAGE: &str = "\
Usage: flowt <command> [--json] <file.flowt>

  run      build a program and run it. What follows the file goes to the program
  build    make an optimized program in the current folder. With --library it
           makes a library for C programs, and its header file
  check    look for mistakes without building
  test     do the tests in a program and the files that it uses, or in every
           file of a folder. Without a name that is this folder
  fmt      put files, or every file in a folder, into the official format.
           With --check it only says which ones aren't. For - it reads the
           input and writes the output
  fix      write into a file what its errors say to write, where they say it
           exactly, such as a missing copy or \"use\" line, and format it
  outline  show what is in a file, without the bodies of its functions
  lsp      help an editor: a language server, for Zed, Neovim and others
  skills   teach your agents Flowt: puts skills where Claude Code, Codex, Cursor
           and others find them. A folder after it is for that project alone

  --json   write errors as one JSON object per line
";

/// The compiler follows the structure of a program with recursion, so it gets
/// more room than a main thread has by default.
const STACK: usize = 256 << 20;

fn main() -> ExitCode {
    let worker = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(command)
        .expect("the system can start a thread");
    worker.join().unwrap_or(ExitCode::from(101))
}

fn command() -> ExitCode {
    let mut words = Vec::new();
    let mut format = Format::Person;
    let mut only_checks = false;
    let mut is_library = false;
    let mut arguments = std::env::args_os().skip(1);
    for argument in arguments.by_ref() {
        let Ok(argument) = argument.into_string() else {
            return wrong("File names have to be UTF-8.");
        };
        match argument.as_str() {
            "--json" => format = Format::Json,
            "--library" if words.first().is_some_and(|word| word == "build") => is_library = true,
            "--check" if words.first().is_some_and(|word| word == "fmt") => only_checks = true,
            "--help" | "help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--version" => {
                println!("flowt {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            option if option.starts_with("--") => {
                return wrong(&format!("There is no option {option}.\n\n{USAGE}"));
            }
            _ => words.push(argument),
        }
        if words.len() == 2 && words[0] == "run" {
            break;
        }
    }
    let for_program: Vec<OsString> = arguments.collect();
    if let [command, paths @ ..] = &words[..]
        && command == "fmt"
        && !paths.is_empty()
    {
        return tools::format(paths, only_checks, format);
    }
    if let [command, paths @ ..] = &words[..]
        && command == "test"
    {
        return testing::test(paths, format, compiler);
    }
    if let [command, folder @ ..] = &words[..]
        && command == "skills"
        && folder.len() < 2
    {
        return tools::skills(folder.first().map(String::as_str));
    }
    if words == ["lsp"] {
        let input = std::io::BufReader::new(std::io::stdin());
        return match flowt::language_server::serve(input, std::io::stdout().lock()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => wrong(&format!("The editor went away: {error}.")),
        };
    }
    let [command, path] = &words[..] else {
        return wrong(USAGE.trim_end());
    };
    if !matches!(
        command.as_str(),
        "run" | "build" | "check" | "fix" | "outline"
    ) {
        return wrong(&format!("There is no command {command}.\n\n{USAGE}"));
    }
    let source = Path::new(path);
    let Some(name) = source
        .file_stem()
        .filter(|_| source.extension().is_some_and(|end| end == "flowt"))
    else {
        return wrong(&format!("{path} doesn't end in .flowt."));
    };

    if command == "fix" {
        return tools::fix(path, format);
    }
    if command == "outline" {
        return tools::outline(path, format);
    }
    let mut compiler = compiler(format);
    let result = match command.as_str() {
        "check" => compiler.check(path).map(|_| ExitCode::SUCCESS),
        "build" if is_library => {
            let name = name.to_string_lossy();
            let result = compiler.build_library(path, &name, Path::new(""));
            result.map(|()| ExitCode::SUCCESS)
        }
        "build" => build(&mut compiler, path, Path::new(name)),
        _ => run(&mut compiler, path, Path::new(name), &for_program),
    };
    match result {
        Ok(code) => code,
        Err(Failure::Other(message)) => wrong(&message),
        Err(Failure::Mistakes(mistakes)) => {
            for mistake in &mistakes {
                eprint!("{}", format.render(mistake, &compiler.sources));
            }
            ExitCode::from(1)
        }
    }
}

fn compiler(format: Format) -> Compiler {
    let mut compiler = Compiler::new(format);
    compiler.sanitize = std::env::var_os("FLOWT_SANITIZE").map(|kind| match kind == "threads" {
        true => Sanitizer::Threads,
        false => Sanitizer::Memory,
    });
    compiler.built_runtimes = std::env::var_os("FLOWT_BUILT_RUNTIMES").map(Into::into);
    compiler
}

/// Shows why there is no result.
fn wrong(message: &str) -> ExitCode {
    eprintln!("{}", message.trim_end());
    ExitCode::from(1)
}

fn build(compiler: &mut Compiler, path: &str, output: &Path) -> Result<ExitCode, Failure> {
    if let Ok(existing) = fs::metadata(output)
        && !is_program(&existing)
    {
        return Err(Failure::Other(format!(
            "{} already exists and isn't a program, so Flowt won't replace it.",
            output.display()
        )));
    }
    compiler.build(path, output, Speed::Optimized)?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(unix)]
fn is_program(file: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.is_file() && file.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_program(file: &fs::Metadata) -> bool {
    file.is_file()
}

fn run(
    compiler: &mut Compiler,
    path: &str,
    name: &Path,
    arguments: &[OsString],
) -> Result<ExitCode, Failure> {
    let folder = Scratch::new().map_err(|error| {
        Failure::Other(format!("Flowt couldn't make a temporary folder: {error}."))
    })?;
    let program = folder.path.join(name);
    compiler.build(path, &program, Speed::Quick)?;
    // The program is in a temporary folder, and its files are beside its code.
    let source = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let mut command = Command::new(&program);
    command.args(arguments).env(
        "FLOWT_PROGRAM_FOLDER",
        source.parent().unwrap_or(Path::new("/")),
    );
    // The program takes the place of this one, so whoever ends "flowt run" ends
    // the program too. It deletes its temporary folder itself. The checkers for
    // memory and threads still need the file, so they are started beside this.
    #[cfg(unix)]
    if compiler.sanitize.is_none() {
        let error =
            std::os::unix::process::CommandExt::exec(command.env("FLOWT_RUN_FOLDER", &folder.path));
        return Err(Failure::Other(format!(
            "The program couldn't start: {error}."
        )));
    }
    let status = command
        .status()
        .map_err(|error| Failure::Other(format!("The program couldn't start: {error}.")))?;
    Ok(ExitCode::from(status_code(status)))
}

/// The program's own status, or 128 plus the signal that ended it, as shells
/// report it.
fn status_code(status: ExitStatus) -> u8 {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return 128 + signal as u8;
    }
    status.code().unwrap_or(1) as u8
}
