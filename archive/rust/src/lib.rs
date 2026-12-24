//! The Flowt compiler. SPEC.md describes the language.
//!
//! Each stage has its own module and its own data:
//!
//! | Stage | Module | Produces |
//! |---|---|---|
//! | Lexer | [`lexer`] | [`token`] |
//! | Library | [`library`] | the Flowt files that `use` brings in |
//! | Header pass | [`headers`] | function patterns |
//! | Parser | [`parser`] | [`ast`] |
//! | Type checker | [`checker`] | [`typed`] |
//! | Ownership checker | [`ownership`] | where values are freed |
//! | Lowering | [`lower`] | [`ir`] |
//! | Range analysis | [`ranges`] | the IR without checks that can't fail |
//! | Loops on small numbers | [`small_loops`] | the IR with a faster version of some loops |
//! | LLVM output | [`llvm`] | textual LLVM IR, which `clang` builds |

pub mod ast;
pub mod c_header;
pub mod checker;
pub mod diagnostic;
pub mod driver;
pub mod fix;
pub mod format;
pub mod headers;
pub mod inline;
pub mod ir;
pub mod json;
pub mod language_server;
pub mod lexer;
pub mod library;
pub mod llvm;
pub mod lower;
pub mod ownership;
pub mod parallel;
pub mod parser;
pub mod ranges;
pub mod similar;
pub mod small_loops;
pub mod source;
pub mod token;
pub mod typed;
pub mod types;
