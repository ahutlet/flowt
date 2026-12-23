//! Runs the stages in order, from a source file to a native program.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::ast;
use crate::diagnostic::{Code, Diagnostic, Format};
use crate::headers::{FunctionId, Headers};
use crate::ir;
use crate::library::{self, Part, Use};
use crate::source::{FileId, SourceFile, Sources, Span};
use crate::types::Types;
use crate::{checker, headers, lexer, llvm, lower, ownership, parser, ranges};

const RUNTIME: &str = include_str!("../runtime/flowt.c");
/// What only programs that use the library need, to go after it.
const LIBRARY: &str = concat!(
    include_str!("../runtime/letters.c"),
    include_str!("../runtime/library.c")
);

/// How many steps of math in a row clang follows when it looks for work to do
/// in pairs. By itself it stops at 12, where C counts a multiplication and an
/// addition as one step. Flowt keeps them apart, so that decimals come out the
/// same on every machine, and needs more steps for the same math.
const LONGER_MATH: [&str; 2] = ["-mllvm", "-slp-recursion-max-depth=40"];

/// Why there is no program.
pub enum Failure {
    /// Mistakes in the program, in the order of its lines.
    Mistakes(Vec<Diagnostic>),
    /// Anything else, such as a missing file.
    Other(String),
}

pub struct Compiler {
    pub format: Format,
    /// Build with AddressSanitizer, to test the compiler itself.
    pub sanitize: bool,
    /// A folder that keeps the built runtime for the next program. The tests
    /// build hundreds of them.
    pub built_runtimes: Option<PathBuf>,
    pub sources: Sources,
    types: Types,
    /// The parts of the library that were needed so far.
    parts: Vec<(&'static str, FileId)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    /// Build quickly, for `flowt run`.
    Quick,
    /// Make the fastest program, for `flowt build`.
    Optimized,
}

impl Compiler {
    pub fn new(format: Format) -> Compiler {
        Compiler {
            format,
            sanitize: false,
            built_runtimes: None,
            sources: Sources::default(),
            types: Types::built_in(),
            parts: Vec::new(),
        }
    }

    /// Finds every mistake in a program without building it.
    pub fn check(&mut self, path: &str) -> Result<ir::Program, Failure> {
        let file = self.read(path)?;
        self.check_file(file).map_err(Failure::Mistakes)
    }

    /// Checks source code that is already loaded.
    pub fn check_file(&mut self, file: FileId) -> Result<ir::Program, Vec<Diagnostic>> {
        let lexed = lexer::lex(file, self.sources.file(file));
        let mut mistakes = lexed.errors;
        if !lexed.broken_layout {
            let (uses, errors) = headers::uses(&lexed.tokens, &self.sources);
            mistakes.extend(errors);
            let mut headers = Headers::default();
            let mut functions = Vec::new();
            let used = uses.iter().map(|used| used.part);
            let used: Vec<FileId> = std::iter::once(&library::ALWAYS)
                .chain(used)
                .map(|part| self.library(part, &mut headers, &mut functions))
                .collect();
            mistakes.extend(headers.read(&lexed.tokens, &used, &self.sources));
            let (mut program, errors) = parser::parse(&lexed.tokens, &headers, &self.sources);
            program.functions.append(&mut functions);
            mistakes.extend(errors);
            if mistakes.is_empty() {
                let last = uses.last().map_or(0, |used| used.span.end);
                let program = lexed.tokens.iter().filter(|token| token.span.start > last);
                let is_idle = |used: &&Use| !used.part.is_used_in(program.clone());
                mistakes.extend(uses.iter().filter(is_idle).map(|used| {
                    Diagnostic::new(
                        Code::E0134,
                        used.span,
                        format!("Nothing in this file needs {}.", used.part.name),
                    )
                    .fix("leave out this line.")
                }));
            }
            if mistakes.is_empty() {
                match self.check_meaning(file, &program, &headers) {
                    Ok(program) => return Ok(program),
                    Err(errors) => mistakes = errors,
                }
            }
        }
        mistakes.sort_by_key(|mistake| mistake.span.start);
        // A function checked for several types finds the same mistake each time.
        mistakes.dedup_by_key(|mistake| (mistake.code, mistake.span));
        Err(mistakes)
    }

    /// Reads a part of the library, and returns its file.
    fn library(
        &mut self,
        part: &'static Part,
        headers: &mut Headers,
        functions: &mut Vec<(FunctionId, ast::Block)>,
    ) -> FileId {
        let known = self.parts.iter().find(|(name, _)| *name == part.name);
        let file = known.map(|(_, file)| *file).unwrap_or_else(|| {
            let mut source = SourceFile::new(part.name.into(), part.source.into());
            source.is_library = true;
            let file = self.sources.add(source);
            self.parts.push((part.name, file));
            file
        });
        let lexed = lexer::lex(file, self.sources.file(file));
        let mut mistakes = lexed.errors;
        mistakes.extend(headers.read(&lexed.tokens, &[], &self.sources));
        let (program, errors) = parser::parse(&lexed.tokens, headers, &self.sources);
        mistakes.extend(errors);
        if let Some(mistake) = mistakes.first() {
            let shown = Format::Person.render(mistake, &self.sources);
            panic!("the library has a mistake\n{shown}");
        }
        functions.extend(program.functions);
        file
    }

    /// The stages after parsing. Each one only runs if the one before it found
    /// no mistakes.
    fn check_meaning(
        &mut self,
        file: FileId,
        program: &ast::Program,
        headers: &Headers,
    ) -> Result<ir::Program, Vec<Diagnostic>> {
        self.types = Types::built_in();
        let (program, mistakes) =
            checker::check(file, program, headers, &mut self.types, &self.sources);
        if !mistakes.is_empty() {
            return Err(mistakes);
        }
        let mut frees = Vec::new();
        let mut mistakes = Vec::new();
        for body in std::iter::once(&program.main).chain(&program.functions) {
            let (body_frees, errors) = ownership::check(body, &self.types, &self.sources);
            frees.push(body_frees);
            mistakes.extend(errors);
        }
        if !mistakes.is_empty() {
            return Err(mistakes);
        }
        let mut program = lower::lower(&program, &frees, &self.types);
        ranges::remove_checks(&mut program, &self.types);
        Ok(program)
    }

    pub fn build(&mut self, path: &str, output: &Path, speed: Speed) -> Result<(), Failure> {
        let program = self.check(path)?;
        let options = llvm::Options {
            format: self.format,
            sanitize: self.sanitize,
        };
        let code = llvm::write(&program, &self.types, &self.sources, path, &options);
        let folder = Scratch::new().map_err(|error| {
            Failure::Other(format!("Flowt couldn't make a temporary folder: {error}."))
        })?;
        let write = |name: &str, contents: &str| {
            let path = folder.path.join(name);
            fs::write(&path, contents).map_err(|error| {
                Failure::Other(format!("Flowt couldn't write a temporary file: {error}."))
            })?;
            Ok(path)
        };
        let code_path = write("program.ll", &code)?;
        let is_foreign =
            |step: &ir::Instruction| matches!(step, ir::Instruction::CallForeign { .. });
        let blocks = program
            .functions
            .iter()
            .flat_map(|function| &function.blocks);
        let uses_library = blocks.flat_map(|block| &block.instructions).any(is_foreign);
        let runtime = match uses_library {
            true => &format!("{RUNTIME}{LIBRARY}"),
            false => RUNTIME,
        };
        let runtime_path = write("flowt.c", runtime)?;
        let Some(built) = &self.built_runtimes else {
            return self.clang(speed, &[&code_path, &runtime_path], output);
        };
        let name = format!("flowt-{speed:?}-{}-{uses_library}.o", self.sanitize);
        let object = built.join(&name);
        if !object.exists() {
            let new = folder.path.join(&name);
            self.clang(speed, &[Path::new("-c"), &runtime_path], &new)?;
            // Another build may be doing the same, so it appears all at once.
            let beside = built.join(format!("{name}-{}", std::process::id()));
            fs::copy(&new, &beside)
                .and_then(|_| fs::rename(&beside, &object))
                .map_err(|error| {
                    Failure::Other(format!("Flowt couldn't keep its runtime: {error}."))
                })?;
        }
        self.clang(speed, &[&code_path, &object], output)
    }

    fn clang(&self, speed: Speed, inputs: &[&Path], output: &Path) -> Result<(), Failure> {
        // A clang without this setting makes a program that is as good, and
        // only a little slower.
        if speed == Speed::Optimized && self.run_clang(speed, &LONGER_MATH, inputs, output).is_ok()
        {
            return Ok(());
        }
        self.run_clang(speed, &[], inputs, output)
    }

    fn run_clang(
        &self,
        speed: Speed,
        settings: &[&str],
        inputs: &[&Path],
        output: &Path,
    ) -> Result<(), Failure> {
        let mut clang = Command::new("clang");
        clang
            .args(settings)
            .arg(match speed {
                Speed::Quick => "-O1",
                Speed::Optimized => "-O3",
            })
            // The IR leaves the target machine to clang.
            .arg("-Wno-override-module")
            .args(inputs)
            .arg("-o")
            .arg(output);
        if self.sanitize {
            clang.arg("-fsanitize=address,undefined");
            clang.arg("-fno-sanitize-recover=all");
        }
        match clang.output() {
            Ok(result) if result.status.success() => Ok(()),
            Ok(result) => Err(Failure::Other(format!(
                "clang couldn't build this program. That is a bug in Flowt, not in your code.\n{}",
                String::from_utf8_lossy(&result.stderr)
            ))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Err(Failure::Other(
                "Flowt needs clang to build programs, and it isn't installed.".into(),
            )),
            Err(error) => Err(Failure::Other(format!("clang couldn't start: {error}."))),
        }
    }

    fn read(&mut self, path: &str) -> Result<FileId, Failure> {
        let bytes = fs::read(path).map_err(|error| {
            Failure::Other(match error.kind() {
                io::ErrorKind::NotFound => format!("There is no file called {path}."),
                _ => format!("{path} couldn't be read: {error}."),
            })
        })?;
        if bytes.len() > i32::MAX as usize {
            return Err(Failure::Other(format!("{path} is too large.")));
        }
        match String::from_utf8(bytes) {
            Ok(text) => Ok(self.sources.add(SourceFile::new(path.into(), text))),
            Err(error) => {
                let at = error.utf8_error().valid_up_to();
                // The part before the mistake is enough to show its line.
                let text = String::from_utf8_lossy(&error.as_bytes()[..at]).into_owned();
                let file = self.sources.add(SourceFile::new(path.into(), text));
                let span = Span {
                    file,
                    start: at as u32,
                    end: at as u32,
                };
                let mistake = Diagnostic::new(
                    Code::E0100,
                    span,
                    "This file has something in it that isn't UTF-8 text.",
                );
                Err(Failure::Mistakes(vec![
                    mistake.fix("save the file as UTF-8 in your editor."),
                ]))
            }
        }
    }
}

/// A temporary folder that is removed when it goes out of use.
pub struct Scratch {
    pub path: PathBuf,
}

impl Scratch {
    pub fn new() -> io::Result<Scratch> {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        let name = format!("flowt-{}-{time}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // This fails if the folder exists, so nobody else can prepare it.
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        Ok(Scratch { path })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}
