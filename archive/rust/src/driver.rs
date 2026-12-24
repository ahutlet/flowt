//! Runs the stages in order, from a source file to a native program.

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::ffi::OsString;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::ast;
use crate::c_header::{self, Export};
use crate::diagnostic::{Code, Diagnostic, Format};
use crate::headers::{FunctionId, Headers, Uses};
use crate::ir;
use crate::library::{self, Part, Use, Used};
use crate::source::{FileId, SourceFile, Sources, Span};
use crate::token::Token;
use crate::types::Types;
use crate::{
    checker, headers, inline, lexer, llvm, lower, ownership, parallel, parser, ranges, small_loops,
    typed,
};

const RUNTIME: &str = include_str!("../../../runtime/flowt.c");
/// What only programs that use the library need, to go after it.
const LIBRARY: &str = concat!(
    include_str!("../../../runtime/letters.c"),
    include_str!("../../../runtime/library.c")
);

/// What only programs with parallel loops need, after the library.
const PARALLEL: &str = include_str!("../../../runtime/parallel.c");

/// What only programs that use the network need, at the end.
const NETWORK: &str = include_str!("../../../runtime/network.c");

/// What only programs with databases need: Flowt's part, and SQLite itself.
const DATABASE: &str = include_str!("../../../runtime/database.c");
const SQLITE: &str = include_str!("../../../runtime/sqlite/sqlite3.c");
const SQLITE_VERSION: &str = "3.55.0";

/// How SQLite is built: what its makers recommend, with looking for words in
/// texts, and with references between tables that mean something.
const SQLITE_SETTINGS: [&str; 14] = [
    "-O2",
    "-w",
    "-fPIC",
    "-DSQLITE_DQS=0",
    "-DSQLITE_THREADSAFE=1",
    "-DSQLITE_DEFAULT_FOREIGN_KEYS=1",
    "-DSQLITE_DEFAULT_MEMSTATUS=0",
    "-DSQLITE_DEFAULT_WAL_SYNCHRONOUS=1",
    "-DSQLITE_LIKE_DOESNT_MATCH_BLOBS",
    "-DSQLITE_OMIT_DEPRECATED",
    "-DSQLITE_OMIT_LOAD_EXTENSION",
    "-DSQLITE_OMIT_SHARED_CACHE",
    "-DSQLITE_ENABLE_FTS5",
    "-DSQLITE_ENABLE_MATH_FUNCTIONS",
];

/// How long another Flowt may take to build SQLite, before this one does it.
const SQLITE_LIMIT: Duration = Duration::from_secs(300);

/// What only programs that read or write JSON need.
const JSON: &str = include_str!("../../../runtime/json.c");

/// What only programs that call other functions in C need.
const FOREIGN: &str = include_str!("../../../runtime/foreign.c");

/// How many steps of math in a row clang follows when it looks for work to do
/// in pairs. By itself it stops at 12, where C counts a multiplication and an
/// addition as one step. Flowt keeps them apart, so that decimals come out the
/// same on every machine, and needs more steps for the same math.
const LONGER_MATH: [&str; 2] = ["-mllvm", "-slp-recursion-max-depth=40"];

/// What a program can be built with to find mistakes of the compiler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sanitizer {
    /// AddressSanitizer and UndefinedBehaviorSanitizer.
    Memory,
    /// ThreadSanitizer.
    Threads,
}

/// Why there is no program.
pub enum Failure {
    /// Mistakes in the program, in the order of its lines.
    Mistakes(Vec<Diagnostic>),
    /// Anything else, such as a missing file.
    Other(String),
}

pub struct Compiler {
    pub format: Format,
    /// Build with a tool that watches the program, to test the compiler itself.
    pub sanitize: Option<Sanitizer>,
    /// Whether loops get a second version for small numbers. The tests compare
    /// programs with it and without it.
    pub splits_loops: bool,
    /// A folder that keeps the built runtime for the next program. The tests
    /// build hundreds of them.
    pub built_runtimes: Option<PathBuf>,
    /// What an editor has for these files, in place of what is saved.
    pub unsaved: HashMap<PathBuf, String>,
    pub sources: Sources,
    types: Types,
    /// The parts of the library that were needed so far.
    parts: Vec<(&'static str, FileId)>,
    /// What the last program needs from C, for clang.
    libraries: Vec<OsString>,
    /// Whether this makes a library for C programs, and what is in it.
    is_library: bool,
    exports: Vec<Export>,
    /// The names of all public functions in the program's own file.
    public: Vec<String>,
    /// Whether this makes a program that does its tests, and nothing else.
    pub runs_tests: bool,
    /// All tests in the last program and the files that it uses.
    pub tests: Vec<Test>,
}

/// A test, which has the number of its place among them.
pub struct Test {
    pub name: String,
    pub file: String,
    pub line: usize,
}

/// The error for a file that should only have definitions.
fn does_things(span: Span, message: &str) -> Diagnostic {
    Diagnostic::new(Code::E0139, span, message)
        .fix("put this in a function, or use \"constant\" for a value that never changes.")
}

/// The files of one program, while they are read.
#[derive(Default)]
struct Loading {
    headers: Headers,
    functions: Vec<(FunctionId, ast::Block)>,
    constants: Vec<ast::Constant>,
    usual: Vec<(Span, ast::Expression)>,
    tests: Vec<ast::Statement>,
    mistakes: Vec<Diagnostic>,
    /// The program's own files.
    files: Vec<Loaded>,
    /// The order in which they are checked: each one after those that it uses,
    /// except where files use each other.
    order: Vec<usize>,
    /// The parts of the library.
    parts: Vec<FileId>,
    /// The folder with the program's own libraries.
    libraries: PathBuf,
}

struct Loaded {
    /// One file can be found in several ways, but this is always the same.
    path: PathBuf,
    file: FileId,
    tokens: Vec<Token>,
    uses: Vec<Uses>,
    /// Whether its lines are clear enough to go on with it.
    is_clear: bool,
}

fn folder(path: &Path) -> &Path {
    path.parent().unwrap_or(Path::new(""))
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
            sanitize: None,
            splits_loops: true,
            built_runtimes: None,
            unsaved: HashMap::new(),
            sources: Sources::default(),
            types: Types::built_in(),
            parts: Vec::new(),
            libraries: Vec::new(),
            is_library: false,
            exports: Vec::new(),
            public: Vec::new(),
            runs_tests: false,
            tests: Vec::new(),
        }
    }

    /// Finds every mistake in a program without building it.
    pub fn check(&mut self, path: &str) -> Result<ir::Program, Failure> {
        let file = self.read(path)?;
        self.check_file(file).map_err(Failure::Mistakes)
    }

    /// Checks source code that is already loaded, with the files that it uses.
    pub fn check_file(&mut self, file: FileId) -> Result<ir::Program, Vec<Diagnostic>> {
        let path = PathBuf::from(&self.sources.file(file).path);
        let mut loading = Loading {
            libraries: folder(&path).join("libraries"),
            ..Loading::default()
        };
        // Code that isn't in a file can't be used by one either.
        let whole = fs::canonicalize(&path).unwrap_or(path);
        self.load(file, whole, &mut loading);
        let block = self.parse(file, &mut loading);
        self.find_libraries(&mut loading);
        if self.is_library
            && let Some(first) = block.statements.first()
        {
            loading.mistakes.push(does_things(
                first.span,
                "C calls the functions of a library, so it can't do anything by itself.",
            ));
        }
        self.number_tests(&mut loading.tests);
        let mut mistakes = loading.mistakes;
        if mistakes.is_empty() {
            let program = ast::Program {
                functions: loading.functions,
                constants: loading.constants,
                usual: loading.usual,
                block,
                tests: ast::Block {
                    statements: loading.tests,
                },
            };
            // Both are checked, whichever of them this is about.
            let mut other = Ok(());
            if !program.tests.statements.is_empty() {
                let checked =
                    self.check_meaning(file, &program, !self.runs_tests, &loading.headers);
                other = checked.map(|_| ());
            }
            let wanted = self.check_meaning(file, &program, self.runs_tests, &loading.headers);
            match (wanted, other) {
                (Ok(program), Ok(())) => return Ok(program),
                (Ok(_), Err(errors)) | (Err(errors), Ok(())) => mistakes = errors,
                (Err(errors), Err(others)) => {
                    mistakes = errors;
                    mistakes.extend(others);
                }
            }
        }
        mistakes.sort_by_key(|mistake| (mistake.span.file, mistake.span.start));
        // A function checked for several types finds the same mistake each time.
        mistakes.dedup_by_key(|mistake| (mistake.code, mistake.span));
        Err(mistakes)
    }

    fn number_tests(&mut self, tests: &mut [ast::Statement]) {
        self.tests.clear();
        for (at, test) in tests.iter_mut().enumerate() {
            let ast::StatementKind::Test { number, name, .. } = &mut test.kind else {
                unreachable!("the parser keeps only tests there");
            };
            *number = at as u32;
            self.tests.push(Test {
                name: name.clone(),
                file: self.sources.file(test.span.file).path.clone(),
                line: self.sources.line(test.span),
            });
        }
    }

    /// The libraries and files with the functions in C that the program
    /// describes, the way clang wants them.
    fn find_libraries(&mut self, loading: &mut Loading) {
        self.libraries.clear();
        for library in &loading.headers.libraries {
            let name = &library.text;
            let argument: OsString = if name.ends_with(".c") {
                let from = Path::new(&self.sources.file(library.span.file).path);
                let path = folder(from).join(name);
                if !path.is_file() {
                    let message = format!("There is no file called {}.", path.display());
                    let error = Diagnostic::new(Code::E0133, library.span, message);
                    loading.mistakes.push(error.fix(
                        "check its name. A file is found from the folder of the one that uses it.",
                    ));
                }
                path.into()
            } else {
                format!("-l{name}").into()
            };
            if !self.libraries.contains(&argument) {
                self.libraries.push(argument);
            }
        }
    }

    /// Reads a file, and the files that it uses.
    fn load(&mut self, file: FileId, path: PathBuf, loading: &mut Loading) {
        let at = loading.files.len();
        let lexed = lexer::lex(file, self.sources.file(file));
        loading.mistakes.extend(lexed.errors);
        loading.files.push(Loaded {
            path,
            file,
            tokens: lexed.tokens,
            uses: Vec::new(),
            is_clear: !lexed.broken_layout,
        });
        if !lexed.broken_layout {
            let (uses, errors) = headers::uses(&loading.files[at].tokens, &self.sources);
            loading.mistakes.extend(errors);
            let mut used = vec![Uses {
                file: self.library(&library::ALWAYS, loading),
                span: None,
            }];
            for Use { what, span } in uses {
                let other = match self.find(file, &what, span, loading) {
                    Ok(other) => other,
                    Err(mistake) => {
                        loading.mistakes.push(mistake);
                        continue;
                    }
                };
                if let Some(first) = used.iter().find(|first| first.file == other) {
                    let first = first.span.expect("nothing else uses that part");
                    let mistake = headers::used_twice(first, span, &self.sources);
                    loading.mistakes.push(mistake);
                    continue;
                }
                let span = Some(span);
                used.push(Uses { file: other, span });
            }
            loading.files[at].uses = used;
        }
        loading.order.push(at);
    }

    /// Goes through the code of all files that were read. Returns what the
    /// program's own file does by itself.
    fn parse(&mut self, program: FileId, loading: &mut Loading) -> ast::Block {
        // What is wrong in a file comes with what is wrong in its headers.
        let mut mistakes: HashMap<FileId, Vec<Diagnostic>> = HashMap::new();
        for loaded in loading.order.iter().map(|at| &loading.files[*at]) {
            if loaded.is_clear {
                let headers = &mut loading.headers;
                let errors = headers.read(loaded.file, &loaded.tokens, &self.sources);
                mistakes.insert(loaded.file, errors);
            }
        }
        for loaded in loading.order.iter().map(|at| &loading.files[*at]) {
            if loaded.is_clear {
                let uses = loaded.uses.clone();
                let headers = &mut loading.headers;
                let errors = headers.bring_in(loaded.file, uses, &self.sources);
                mistakes.entry(loaded.file).or_default().extend(errors);
            }
        }
        let mut does = ast::Block {
            statements: Vec::new(),
        };
        for at in std::mem::take(&mut loading.order) {
            let Loaded { file, uses, .. } = &loading.files[at];
            let has_mistakes = |file: FileId| {
                let mut known = loading.mistakes.iter();
                known.any(|mistake| mistake.span.file == file)
            };
            // Most of what is wrong here would come from there.
            if !loading.files[at].is_clear
                || (uses.iter()).any(|uses| uses.file != *file && has_mistakes(uses.file))
            {
                continue;
            }
            loading
                .mistakes
                .extend(mistakes.remove(file).unwrap_or_default());
            let tokens = &loading.files[at].tokens;
            let (parsed, errors) = parser::parse(tokens, &loading.headers, &self.sources);
            loading.mistakes.extend(errors);
            loading.functions.extend(parsed.functions);
            loading.constants.extend(parsed.constants);
            loading.usual.extend(parsed.usual);
            loading.tests.extend(parsed.tests.statements);
            if *file == program {
                does = parsed.block;
            } else if let Some(first) = parsed.block.statements.first() {
                loading.mistakes.push(does_things(
                    first.span,
                    "Another file uses this one, so it can't do anything by itself. Only the program can.",
                ));
            }
        }
        does
    }

    /// The file that a `use` in another file means. Reads it if that hasn't
    /// happened yet.
    fn find(
        &mut self,
        from: FileId,
        what: &Used,
        span: Span,
        loading: &mut Loading,
    ) -> Result<FileId, Diagnostic> {
        let path = match what {
            Used::File(name) => folder(Path::new(&self.sources.file(from).path)).join(name),
            Used::Name(name) => {
                if let Some(part) = Part::find(name) {
                    return Ok(self.library(part, loading));
                }
                let file = format!("{name}.flowt");
                let own = loading.libraries.join(&file);
                let in_folder = loading.libraries.join(name).join(&file);
                match (in_folder.exists(), own.exists()) {
                    (true, _) => in_folder,
                    (_, true) => own,
                    _ => {
                        let own = own.display().to_string();
                        return Err(headers::no_such_library(name, &own, span));
                    }
                }
            }
        };
        let missing = |message: String| {
            Diagnostic::new(Code::E0133, span, message)
                .fix("check its name. A file is found from the folder of the one that uses it.")
        };
        let shown = path.display().to_string();
        let whole = fs::canonicalize(&path);
        let whole = whole.map_err(|_| missing(format!("There is no file called {shown}.")))?;
        if let Some(known) = loading.files.iter().find(|known| known.path == whole) {
            if known.file != from {
                return Ok(known.file);
            }
            let message = "This is the file itself, which knows everything in it already.";
            let error = Diagnostic::new(Code::E0140, span, message);
            return Err(error.fix("leave out this line."));
        }
        let file = match self.read(&shown) {
            Ok(file) => file,
            Err(Failure::Other(message)) => return Err(missing(message)),
            Err(Failure::Mistakes(mut mistakes)) => return Err(mistakes.remove(0)),
        };
        self.load(file, whole, loading);
        Ok(file)
    }

    /// Reads a part of the library, and returns its file.
    fn library(&mut self, part: &'static Part, loading: &mut Loading) -> FileId {
        let known = self.parts.iter().find(|(name, _)| *name == part.name);
        let file = known.map(|(_, file)| *file).unwrap_or_else(|| {
            let mut source = SourceFile::new(part.name.into(), part.source.into());
            source.is_library = true;
            let file = self.sources.add(source);
            self.parts.push((part.name, file));
            file
        });
        if loading.parts.contains(&file) {
            return file;
        }
        loading.parts.push(file);
        let lexed = lexer::lex(file, self.sources.file(file));
        let (uses, errors) = headers::uses(&lexed.tokens, &self.sources);
        let mut used = Vec::new();
        if part.name != library::ALWAYS.name {
            let file = self.library(&library::ALWAYS, loading);
            used.push(Uses { file, span: None });
        }
        for Use { what, span } in uses {
            let Used::Name(name) = what else {
                panic!("the library only uses its own parts");
            };
            let part = Part::find(&name).expect("the library uses parts that exist");
            let file = self.library(part, loading);
            let span = Some(span);
            used.push(Uses { file, span });
        }
        let headers = &mut loading.headers;
        let mut mistakes = lexed.errors;
        mistakes.extend(errors);
        mistakes.extend(headers.read(file, &lexed.tokens, &self.sources));
        mistakes.extend(headers.bring_in(file, used, &self.sources));
        let (program, errors) = parser::parse(&lexed.tokens, headers, &self.sources);
        mistakes.extend(errors);
        if let Some(mistake) = mistakes.first() {
            let shown = Format::Person.render(mistake, &self.sources);
            panic!("the library has a mistake\n{shown}");
        }
        loading.functions.extend(program.functions);
        loading.usual.extend(program.usual);
        file
    }

    /// The stages after parsing. Each one only runs if the one before it found
    /// no mistakes.
    fn check_meaning(
        &mut self,
        file: FileId,
        program: &ast::Program,
        runs_tests: bool,
        headers: &Headers,
    ) -> Result<ir::Program, Vec<Diagnostic>> {
        self.types = Types::built_in();
        let defined = (0..headers.count_defined()).map(|id| headers.defined(FunctionId(id)));
        let public = defined
            .filter(|header| header.is_public && header.span.is_some_and(|span| span.file == file));
        self.public = public.map(|header| header.name.clone()).collect();
        let (program, mistakes) = checker::check(
            file,
            program,
            runs_tests,
            headers,
            &mut self.types,
            &self.sources,
            self.is_library,
        );
        if !mistakes.is_empty() {
            return Err(mistakes);
        }
        self.exports = (program.exports.iter())
            .map(|instance| self.export(&program.functions[instance.0 as usize]))
            .collect();
        let mut frees = Vec::new();
        let mut mistakes = Vec::new();
        for body in std::iter::once(&program.main).chain(&program.functions) {
            let (body_frees, errors) = ownership::check(body, &self.types, &self.sources);
            frees.push(body_frees);
            mistakes.extend(errors);
            mistakes.extend(parallel::check(body, &self.types));
        }
        if !mistakes.is_empty() {
            return Err(mistakes);
        }
        let mut program = lower::lower(&program, &frees, &self.types);
        ranges::remove_checks(&mut program, &self.types);
        if self.splits_loops {
            if inline::inline(&mut program, &self.types) {
                ranges::remove_checks(&mut program, &self.types);
            }
            small_loops::split(&mut program, &self.types);
        }
        Ok(program)
    }

    /// Makes a library for C programs in this folder, and its header file.
    pub fn build_library(&mut self, path: &str, name: &str, output: &Path) -> Result<(), Failure> {
        let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '_';
        if !name.starts_with(|c: char| c.is_ascii_alphabetic()) || !name.chars().all(is_plain) {
            return Err(Failure::Other(format!(
                "The name of the file is the start of every name in C, and {name} can't be. Use only the letters a to z, digits and _."
            )));
        }
        let header = output.join(format!("{name}.h"));
        let first = c_header::first_line(name);
        if fs::read(&header).is_ok_and(|old| !old.starts_with(first.as_bytes())) {
            return Err(Failure::Other(format!(
                "{} already exists and isn't from Flowt, so Flowt won't replace it.",
                header.display()
            )));
        }
        self.is_library = true;
        let end = if cfg!(target_os = "macos") {
            "dylib"
        } else {
            "so"
        };
        let library = output.join(format!("lib{name}.{end}"));
        self.build(path, &library, Speed::Optimized)?;
        let text = c_header::write(name, &self.exports, &self.not_exported(), &self.types);
        fs::write(&header, text).map_err(|error| {
            Failure::Other(format!(
                "{} couldn't be written: {error}.",
                header.display()
            ))
        })
    }

    /// The public functions that C can't call.
    fn not_exported(&self) -> Vec<String> {
        let names = self.public.iter();
        let names = names.filter(|name| self.exports.iter().all(|export| export.name != **name));
        names.cloned().collect()
    }

    fn export(&self, body: &typed::Body) -> Export {
        let parameters = body.parameters.iter().map(|parameter| {
            let local = body.local(parameter.local);
            (local.name.clone(), parameter.mode, local.ty)
        });
        let mut about = Vec::new();
        if let Some(name) = body.name {
            let file = self.sources.file(name.file);
            let lines: Vec<&str> = file.text.lines().collect();
            let above = lines[..self.sources.line(name) - 1].iter().rev();
            let comments = above.map_while(|line| line.strip_prefix('#'));
            about = comments.map(|line| line.trim().to_string()).collect();
            about.reverse();
        }
        Export {
            name: body.name_text.clone(),
            about,
            parameters: parameters.collect(),
            result: body.result,
        }
    }

    /// The program as text for LLVM.
    pub fn llvm(&mut self, path: &str) -> Result<String, Failure> {
        let program = self.check(path)?;
        Ok(self.write(&program, path, None))
    }

    fn write(&self, program: &ir::Program, path: &str, library: Option<String>) -> String {
        let options = llvm::Options {
            format: self.format,
            sanitize: self.sanitize,
            library,
        };
        llvm::write(program, &self.types, &self.sources, path, &options)
    }

    pub fn build(&mut self, path: &str, output: &Path, speed: Speed) -> Result<(), Failure> {
        let program = self.check(path)?;
        let library = match self.is_library {
            true if program.exports.is_empty() => {
                return Err(Failure::Other(format!(
                    "{path} has no public function that C can call."
                )));
            }
            true => output.file_stem().and_then(|name| name.to_str()),
            false => None,
        };
        let library = library.map(|name| name.trim_start_matches("lib").to_string());
        let code = self.write(&program, path, library);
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
        // Parallel loops look after the random numbers in the library.
        let is_parallel = program.is_parallel();
        let is_c = |step: &ir::Instruction| matches!(step, ir::Instruction::CallC { .. });
        let calls_c = program.instructions().any(is_c);
        let uses_library = is_parallel || calls_c || program.instructions().any(is_foreign);
        let calls = |start: &str| {
            program.instructions().any(|step| {
                matches!(step, ir::Instruction::CallForeign { function, .. } if function.starts_with(start))
            })
        };
        let uses_network = calls("flowt_net_");
        let uses_database = calls("flowt_database_");
        // Values go into a database the way they go into JSON.
        let uses_json = calls("flowt_json_") || uses_database;
        // A library brings text to C too.
        let calls_c = calls_c || self.is_library;
        let uses_library = uses_library || self.is_library;
        let is_guarded = program.is_guarded();
        let runtime = [
            if is_guarded {
                "#define FLOWT_GUARDED\n"
            } else {
                ""
            },
            if self.is_library {
                "#define FLOWT_LIBRARY\n"
            } else {
                ""
            },
            if program.gives_functions {
                "#define FLOWT_GIVES_FUNCTIONS\n"
            } else {
                ""
            },
            if is_parallel {
                "#define FLOWT_PARALLEL\n"
            } else {
                ""
            },
            RUNTIME,
            if uses_library { LIBRARY } else { "" },
            if uses_json { JSON } else { "" },
            if uses_database { DATABASE } else { "" },
            if is_parallel { PARALLEL } else { "" },
            if uses_network { NETWORK } else { "" },
            if calls_c { FOREIGN } else { "" },
        ];
        let runtime = runtime.concat();
        let runtime_path = write("flowt.c", &runtime)?;
        let sqlite = match uses_database {
            true => Some(self.sqlite(&folder.path)?),
            false => None,
        };
        let Some(built) = &self.built_runtimes else {
            let mut inputs = vec![&code_path, &runtime_path];
            inputs.extend(&sqlite);
            let inputs: Vec<&Path> = inputs.into_iter().map(PathBuf::as_path).collect();
            return self.clang(speed, &inputs, output);
        };
        let gives = program.gives_functions;
        let parts = (
            uses_library,
            is_parallel,
            uses_network,
            (uses_json, uses_database),
            is_guarded,
            calls_c,
            gives,
        );
        let kind = (speed, self.sanitize, parts);
        // One that was built from other source code is of no use.
        let mut hasher = DefaultHasher::new();
        runtime.hash(&mut hasher);
        let mut name = format!("flowt-{kind:?}-{:016x}.o", hasher.finish());
        name.retain(|letter| !matches!(letter, '(' | ')' | ' '));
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
        let mut inputs = vec![&code_path, &object];
        inputs.extend(&sqlite);
        let inputs: Vec<&Path> = inputs.into_iter().map(PathBuf::as_path).collect();
        self.clang(speed, &inputs, output)
    }

    /// SQLite, built. That takes a while, so it happens once for each computer,
    /// and again after an update of clang.
    fn sqlite(&self, scratch: &Path) -> Result<PathBuf, Failure> {
        let version = Command::new("clang").arg("--version").output();
        let version = version.map_or(Vec::new(), |output| output.stdout);
        // The compiler in `compiler/` works out the same name, so they share it.
        let about = [&version, SQLITE_SETTINGS.join(" ").as_bytes()].concat();
        let name = format!("sqlite-{SQLITE_VERSION}-{}.o", number_of(&about));
        let Some(kept) = cache_folder().filter(|folder| fs::create_dir_all(folder).is_ok()) else {
            return self.build_sqlite(scratch, &name);
        };
        let object = kept.join(&name);
        let mark = kept.join(format!("{name}.busy"));
        loop {
            if object.exists() {
                return Ok(object);
            }
            // Only one of them can make this folder.
            match fs::create_dir(&mark) {
                Ok(()) => break,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    let since = fs::metadata(&mark).and_then(|mark| mark.modified()).ok();
                    let age = since.and_then(|since| since.elapsed().ok());
                    if age.is_some_and(|age| age > SQLITE_LIMIT) {
                        // Whoever wanted to do it is gone.
                        let _ = fs::remove_dir(&mark);
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(_) => return self.build_sqlite(scratch, &name),
            }
        }
        let result = self.build_sqlite(scratch, &name).map(|new| {
            // It appears all at once, or this program uses its own.
            let beside = kept.join(format!("{name}-{}", std::process::id()));
            let moved = fs::copy(&new, &beside).and_then(|_| fs::rename(&beside, &object));
            match moved {
                Ok(()) => object,
                Err(_) => {
                    let _ = fs::remove_file(&beside);
                    new
                }
            }
        });
        let _ = fs::remove_dir(&mark);
        result
    }

    fn build_sqlite(&self, scratch: &Path, name: &str) -> Result<PathBuf, Failure> {
        if self.built_runtimes.is_none() && self.format == Format::Person {
            eprintln!(
                "Building SQLite, which Flowt does once on this computer. It takes about 20 seconds."
            );
        }
        let source = scratch.join("sqlite3.c");
        let object = scratch.join(name);
        fs::write(&source, SQLITE).map_err(|error| {
            Failure::Other(format!("Flowt couldn't write a temporary file: {error}."))
        })?;
        let built = Command::new("clang")
            .args(SQLITE_SETTINGS)
            .arg("-c")
            .arg(&source)
            .arg("-o")
            .arg(&object)
            .output();
        let _ = fs::remove_file(&source);
        match built {
            Ok(result) if result.status.success() => Ok(object),
            Ok(result) => Err(Failure::Other(format!(
                "clang couldn't build SQLite, which this program needs for its database.\n{}",
                String::from_utf8_lossy(&result.stderr)
            ))),
            Err(error) => Err(no_clang(&error)),
        }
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
            // Only some systems need this for threads.
            .arg("-pthread")
            .args(inputs)
            .arg("-o")
            .arg(output);
        // Where older systems keep what opens a library while a program runs.
        #[cfg(target_os = "linux")]
        clang.args(["-ldl", "-lm"]);
        if self.is_library {
            clang.args(["-shared", "-fPIC", "-fvisibility=hidden"]);
            #[cfg(target_os = "macos")]
            if let Some(name) = output.file_name().and_then(|name| name.to_str()) {
                clang.arg("-install_name").arg(format!("@rpath/{name}"));
            }
        }
        // One file by itself isn't a program yet, and needs no libraries.
        let uses_c = !self.libraries.is_empty() && inputs[0] != Path::new("-c");
        if uses_c {
            #[cfg(target_os = "macos")]
            for folder in ["/opt/homebrew/lib", "/usr/local/lib"] {
                if Path::new(folder).is_dir() {
                    clang.arg(format!("-L{folder}"));
                }
            }
            clang.args(&self.libraries);
        }
        match self.sanitize {
            Some(Sanitizer::Memory) => {
                clang.arg("-fsanitize=address,undefined");
                clang.arg("-fno-sanitize-recover=all");
            }
            Some(Sanitizer::Threads) => {
                clang.arg("-fsanitize=thread");
            }
            None => {}
        }
        match clang.output() {
            Ok(result) if result.status.success() => Ok(()),
            Ok(result) if uses_c => Err(Failure::Other(format!(
                "clang couldn't build this program together with the C code that it uses.\n{}",
                String::from_utf8_lossy(&result.stderr)
            ))),
            Ok(result) => Err(Failure::Other(format!(
                "clang couldn't build this program. That is a bug in Flowt, not in your code.\n{}",
                String::from_utf8_lossy(&result.stderr)
            ))),
            Err(error) => Err(no_clang(&error)),
        }
    }

    fn read(&mut self, path: &str) -> Result<FileId, Failure> {
        if !self.unsaved.is_empty() {
            // A new file may not be there at all yet.
            let whole = fs::canonicalize(path).unwrap_or_else(|_| path.into());
            if let Some(text) = self.unsaved.get(&whole) {
                let file = SourceFile::new(path.into(), text.clone());
                return Ok(self.sources.add(file));
            }
        }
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
            Ok(text) => {
                // Some editors start a file with a mark that nobody sees.
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text).to_string();
                Ok(self.sources.add(SourceFile::new(path.into(), text)))
            }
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

/// A number that other bytes are unlikely to have. It stays the same with every
/// version of Rust.
fn number_of(bytes: &[u8]) -> u64 {
    let next =
        |number: u64, byte: &u8| (number * 257 + u64::from(*byte) + 1) % 1_000_000_000_000_007;
    bytes.iter().fold(7, next)
}

/// A temporary folder that is removed when it goes out of use.
pub struct Scratch {
    pub path: PathBuf,
}

fn no_clang(error: &io::Error) -> Failure {
    Failure::Other(match error.kind() {
        io::ErrorKind::NotFound => {
            "Flowt needs clang to build programs, and it isn't installed. On Ubuntu and Debian, \"sudo apt install clang\" gets it, and on a Mac \"xcode-select --install\".".into()
        }
        _ => format!("clang couldn't start: {error}."),
    })
}

/// Where Flowt keeps what takes long to build. It can be deleted at any time.
fn cache_folder() -> Option<PathBuf> {
    let set = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
    if let Some(folder) = set("FLOWT_CACHE") {
        return Some(folder.into());
    }
    let folder = match set("XDG_CACHE_HOME") {
        Some(folder) => PathBuf::from(folder),
        None => PathBuf::from(set("HOME")?).join(".cache"),
    };
    Some(folder.join("flowt"))
}

impl Scratch {
    pub fn new() -> io::Result<Scratch> {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        Scratch::at(time)
    }

    /// `flowt test` makes several at once, and some clocks give all of them the
    /// same time. So they are counted too.
    fn at(time: u128) -> io::Result<Scratch> {
        static MADE: AtomicU64 = AtomicU64::new(0);
        let number = MADE.fetch_add(1, Ordering::Relaxed);
        let name = format!("flowt-{}-{time}-{number}", std::process::id());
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

#[cfg(test)]
mod tests {
    use super::Scratch;

    #[test]
    fn two_folders_at_the_same_time_are_different() {
        let folders: Vec<Scratch> = (0..20).map(|_| Scratch::at(7).unwrap()).collect();
        assert!(folders.iter().all(|folder| folder.path.is_dir()));
    }
}
