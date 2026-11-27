use super::codec;
use crate::ast::{argtype::Type, module::Module};
use std::io::{Result, Write};

pub fn start<W: Write>(ir: &Module, buf: &mut W) -> Result<()> {
    writeln!(
        buf,
        "#[allow(dead_code, non_snake_case, unused_imports, unused_variables)] pub mod bindings_{} {{",
        ir.name()
    )?;

    writeln!(buf, "mod values {{")?;
    codec::compile(ir, buf)?;

    writeln!(buf, "}} use values::bindings_{} as types;", ir.name())?;
    for s in ir.structs() {
        writeln!(buf, "pub use types::{};", s.name)?;
    }
    for e in ir.enums() {
        writeln!(buf, "pub use types::{};", e.name)?;
    }
    for interface in ir.interfaces() {
        for function in interface.functions() {
            writeln!(
                buf,
                "pub use types::{}::{{{}Request as {}Tx, {}Response as {}Rx}};",
                interface.name(),
                function.name(),
                function.name(),
                function.name(),
                function.name()
            )?;
        }
    }
    writeln!(
        buf,
        "use libc::handle::Handle; use rtl::error::ErrorType; use rokio::server::Server; mod transport {{"
    )?;
    buf.write_all(include_str!("transport.rs").as_bytes())?;
    writeln!(buf, "}}")
}

pub fn argument_type(tp: &Type) -> String {
    if matches!(tp, Type::Builtin(crate::ast::argtype::BuiltinTypes::Handle)) {
        "&Handle".into()
    } else {
        codec::rust_type(tp)
    }
}

pub fn argument_value(tp: &Type, name: &str) -> String {
    if matches!(tp, Type::Builtin(crate::ast::argtype::BuiltinTypes::Handle)) {
        format!("{name}.clone_handle()?")
    } else {
        name.into()
    }
}
