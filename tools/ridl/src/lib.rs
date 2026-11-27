use std::io::*;
use std::path::Path;

#[macro_use]
extern crate log;
extern crate simplelog;

mod ast;
mod backend;
mod frontend;

#[macro_use]
mod error_reporter;

use frontend::lexer::*;
use frontend::parser::*;

enum Binding {
    Client,
    Server,
}

fn generate<I: AsRef<Path>, O: AsRef<Path>>(idl: I, out: O, binding: Binding) -> Result<()> {
    let source = std::fs::read_to_string(&idl)?;
    let reporter = error_reporter::ErrorReporter::new(source.as_bytes());
    let parser = Parser::new(Lexer::new(source.as_bytes()), &reporter);
    let ast = parser
        .parse()
        .ok_or(Error::other("Failed to parse source file"))?;
    let mut output = Vec::new();

    match binding {
        Binding::Client => backend::client::compile_client(&ast, &mut output)?,
        Binding::Server => backend::server::compile_server(&ast, &mut output)?,
    }

    println!("cargo::rerun-if-changed={}", idl.as_ref().display());
    std::fs::write(
        Path::new(&std::env::var("OUT_DIR").unwrap()).join(out),
        output,
    )
}

/// Generates endpoint RPC client bindings.
pub fn generate_client<I: AsRef<Path>, O: AsRef<Path>>(idl: I, out: O) -> Result<()> {
    generate(idl, out, Binding::Client)
}

/// Generates endpoint RPC server dispatch and typed requests/replies.
pub fn generate_server<I: AsRef<Path>, O: AsRef<Path>>(idl: I, out: O) -> Result<()> {
    generate(idl, out, Binding::Server)
}
