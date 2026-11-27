use crate::ast::argtype::{BuiltinTypes, Enum, Struct, Type};
use crate::ast::function::Argument;
use crate::ast::module::Module;
use std::io::{Error, ErrorKind, Result, Write};

#[derive(Clone, Copy, Default)]
struct Bounds {
    bytes: usize,
    handles: usize,
}

impl Bounds {
    fn add(self, other: Self) -> Result<Self> {
        Ok(Self {
            bytes: self.bytes.checked_add(other.bytes).ok_or_else(overflow)?,
            handles: self
                .handles
                .checked_add(other.handles)
                .ok_or_else(overflow)?,
        })
    }

    fn multiply(self, count: usize) -> Result<Self> {
        Ok(Self {
            bytes: self.bytes.checked_mul(count).ok_or_else(overflow)?,
            handles: self.handles.checked_mul(count).ok_or_else(overflow)?,
        })
    }
}

fn overflow() -> Error {
    Error::new(ErrorKind::InvalidData, "RIDL message bounds overflow")
}

fn bounds(tp: &Type) -> Result<Bounds> {
    let bytes = match tp {
        Type::Builtin(BuiltinTypes::Handle) => {
            return Ok(Bounds {
                bytes: 0,
                handles: 1,
            });
        }
        Type::Builtin(
            BuiltinTypes::U8 | BuiltinTypes::I8 | BuiltinTypes::Char | BuiltinTypes::Bool,
        ) => 1,
        Type::Builtin(BuiltinTypes::U16 | BuiltinTypes::I16) => 2,
        Type::Builtin(BuiltinTypes::U32 | BuiltinTypes::I32) => 4,
        Type::Builtin(BuiltinTypes::U64 | BuiltinTypes::I64 | BuiltinTypes::USize) => 8,
        Type::Struct(s) => return struct_bounds(s),
        Type::Enum(e) => return bounds(&e.inner),
        Type::Array { inner, count } => return bounds(inner)?.multiply(*count),
        Type::Sequence { inner, count } => {
            u32::try_from(*count).map_err(|_| overflow())?;
            return bounds(inner)?.multiply(*count)?.add(Bounds {
                bytes: 4,
                handles: 0,
            });
        }
    };

    Ok(Bounds { bytes, handles: 0 })
}

fn struct_bounds(s: &Struct) -> Result<Bounds> {
    s.data
        .iter()
        .try_fold(Bounds::default(), |sum, (_, tp)| sum.add(bounds(tp)?))
}

pub(super) fn rust_type(tp: &Type) -> String {
    match tp {
        Type::Sequence { inner, .. } if **inner == Type::Builtin(BuiltinTypes::Char) => {
            "alloc::string::String".into()
        }
        Type::Sequence { inner, .. } => format!("alloc::vec::Vec<{}>", rust_type(inner)),
        Type::Array { inner, count } => format!("[{}; {count}]", rust_type(inner)),
        _ => tp.as_rust(),
    }
}

fn encode_value<W: Write>(buf: &mut W, tp: &Type, value: &str, depth: usize) -> Result<()> {
    match tp {
        Type::Builtin(BuiltinTypes::Handle) => writeln!(buf, "writer.write_handle({value})?;"),
        Type::Sequence { inner, count } if **inner == Type::Builtin(BuiltinTypes::Char) => {
            writeln!(buf, "writer.write_string({value}, {count})?;")
        }
        Type::Sequence { inner, count } => {
            writeln!(buf, "writer.write_len(({value}).len(), {count})?;")?;
            writeln!(buf, "for value{depth} in {value} {{")?;
            encode_value(buf, inner, &format!("value{depth}"), depth + 1)?;
            writeln!(buf, "}}")
        }
        Type::Array { inner, .. } => {
            writeln!(buf, "for value{depth} in {value} {{")?;
            encode_value(buf, inner, &format!("value{depth}"), depth + 1)?;
            writeln!(buf, "}}")
        }
        _ => writeln!(buf, "Encode::encode({value}, writer)?;"),
    }
}

fn decode_value(tp: &Type) -> String {
    match tp {
        Type::Builtin(BuiltinTypes::Handle) => "reader.read_handle()?".into(),
        Type::Sequence { inner, count } if **inner == Type::Builtin(BuiltinTypes::Char) => {
            format!("reader.read_string({count})?")
        }
        Type::Sequence { inner, count } => format!(
            "{{ let count = reader.read_len({count})?;
                let mut values = alloc::vec::Vec::new();
                values.try_reserve_exact(count).map_err(|_| ErrorType::NoMemory)?;
                for _ in 0..count {{ values.push({}); }}
                values }}",
            decode_value(inner)
        ),
        Type::Array { inner, count } => format!(
            "{{ let mut values: [Option<{}>; {count}] = core::array::from_fn(|_| None);
                for value in &mut values {{ *value = Some({}); }}
                values.map(Option::unwrap) }}",
            rust_type(inner),
            decode_value(inner)
        ),
        _ => format!("<{} as Decode>::decode(reader)?", rust_type(tp)),
    }
}

fn produce_struct<W: Write>(buf: &mut W, s: &Struct) -> Result<Bounds> {
    let size = struct_bounds(s)?;

    writeln!(buf, "#[derive(Debug)] pub struct {} {{", s.name)?;
    for (name, tp) in &s.data {
        writeln!(buf, "pub {name}: {},", rust_type(tp))?;
    }
    writeln!(buf, "}}")?;
    writeln!(
        buf,
        "impl {} {{ pub const MAX_BYTES: usize = {}; pub const MAX_HANDLES: usize = {}; }}",
        s.name, size.bytes, size.handles
    )?;
    writeln!(
        buf,
        "impl Encode for {} {{ fn encode(&self, writer: &mut Writer) -> Result<(), ErrorType> {{",
        s.name
    )?;
    for (name, tp) in &s.data {
        encode_value(buf, tp, &format!("&self.{name}"), 0)?;
    }
    writeln!(buf, "Ok(()) }} }}")?;
    writeln!(
        buf,
        "impl Decode for {} {{ fn decode(reader: &mut Reader) -> Result<Self, ErrorType> {{ Ok(Self {{",
        s.name
    )?;
    for (name, tp) in &s.data {
        writeln!(buf, "{name}: {},", decode_value(tp))?;
    }
    writeln!(buf, "}}) }} }}")?;
    Ok(size)
}

fn produce_enum<W: Write>(buf: &mut W, e: &Enum) -> Result<()> {
    let max = match *e.inner {
        Type::Builtin(BuiltinTypes::U8 | BuiltinTypes::Char) => u8::MAX as u64,
        Type::Builtin(BuiltinTypes::I8) => i8::MAX as u64,
        Type::Builtin(BuiltinTypes::U16) => u16::MAX as u64,
        Type::Builtin(BuiltinTypes::I16) => i16::MAX as u64,
        Type::Builtin(BuiltinTypes::U32) => u32::MAX as u64,
        Type::Builtin(BuiltinTypes::I32) => i32::MAX as u64,
        Type::Builtin(BuiltinTypes::I64) => i64::MAX as u64,
        Type::Builtin(BuiltinTypes::U64 | BuiltinTypes::USize) => u64::MAX,
        _ => {
            return Err(Error::new(
                ErrorKind::InvalidData,
                format!("{} needs an integer enum type", e.name),
            ));
        }
    };

    if e.entries.is_empty() || e.entries.len() as u128 - 1 > max as u128 {
        return Err(Error::new(
            ErrorKind::InvalidData,
            format!("{} has invalid enum bounds", e.name),
        ));
    }

    let inner = rust_type(&e.inner);
    writeln!(
        buf,
        "#[repr({inner})] #[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum {} {{",
        e.name
    )?;
    for (index, name) in e.entries.iter().enumerate() {
        writeln!(buf, "{name} = {index},")?;
    }
    writeln!(buf, "}}")?;
    writeln!(
        buf,
        "impl Encode for {} {{ fn encode(&self, writer: &mut Writer) -> Result<(), ErrorType> {{ (*self as {inner}).encode(writer) }} }}",
        e.name
    )?;
    writeln!(
        buf,
        "impl Decode for {} {{ fn decode(reader: &mut Reader) -> Result<Self, ErrorType> {{ match <{inner} as Decode>::decode(reader)? {{",
        e.name
    )?;
    for (index, name) in e.entries.iter().enumerate() {
        writeln!(buf, "{index} => Ok(Self::{name}),")?;
    }
    writeln!(buf, "_ => Err(ErrorType::InvalidArgument), }} }} }}")
}

pub fn compile<W: Write>(ir: &Module, buf: &mut W) -> Result<()> {
    writeln!(
        buf,
        "#[allow(dead_code, non_snake_case, unused_imports, unused_variables)] pub mod bindings_{} {{",
        ir.name()
    )?;
    writeln!(
        buf,
        "use libc::handle::Handle; use rokio::codec::{{Encode, Decode, Reader, Writer}}; use rtl::error::ErrorType;"
    )?;
    for e in ir.enums() {
        produce_enum(buf, e)?;
    }
    for s in ir.structs() {
        produce_struct(buf, s)?;
    }
    for interface in ir.interfaces() {
        writeln!(buf, "pub mod {} {{ use super::*;", interface.name())?;
        let mut request = Bounds::default();
        let mut response = Bounds::default();
        for (method, function) in interface.functions().iter().enumerate() {
            for (is_request, suffix) in [(true, "Request"), (false, "Response")] {
                let data = function
                    .args()
                    .iter()
                    .filter_map(|arg| match (is_request, arg) {
                        (true, Argument::In(tp, name)) | (false, Argument::Out(tp, name)) => {
                            Some((name.clone(), tp.clone()))
                        }
                        _ => None,
                    })
                    .collect();
                let s = Struct {
                    name: format!("{}{suffix}", function.name()),
                    data,
                };
                let size = produce_struct(buf, &s)?;
                writeln!(
                    buf,
                    "impl {} {{ pub const METHOD: usize = {method}; }}",
                    s.name
                )?;
                if size.handles > 10 {
                    return Err(Error::new(
                        ErrorKind::InvalidData,
                        format!(
                            "{}::{} needs up to {} handles; endpoint limit is 10",
                            interface.name(),
                            s.name,
                            size.handles
                        ),
                    ));
                }
                let max = if is_request {
                    &mut request
                } else {
                    &mut response
                };
                max.bytes = max.bytes.max(size.bytes);
                max.handles = max.handles.max(size.handles);
            }
        }
        writeln!(
            buf,
            "pub const MAX_REQUEST_BYTES: usize = {}; pub const MAX_RESPONSE_BYTES: usize = {};",
            request.bytes, response.bytes
        )?;
        writeln!(
            buf,
            "pub const MAX_REQUEST_HANDLES: usize = {}; pub const MAX_RESPONSE_HANDLES: usize = {}; }}",
            request.handles, response.handles
        )?;
    }
    writeln!(buf, "}}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error_reporter::ErrorReporter;
    use crate::frontend::{lexer::Lexer, parser::Parser};

    fn generate(source: &str) -> Result<Vec<u8>> {
        let reporter = ErrorReporter::new(source.as_bytes());
        let module = Parser::new(Lexer::new(source.as_bytes()), &reporter)
            .parse()
            .unwrap();
        let mut code = Vec::new();

        compile(&module, &mut code)?;
        Ok(code)
    }

    #[test]
    fn handle_bounds_include_nested_containers() {
        let source = "package Test;
            struct Entry { Array<Handle, 2> handles; }
            interface Service { Send(in Sequence<Entry, 5> entries); }";
        assert!(generate(source).is_ok());
        let error = generate(&source.replace("Entry, 5", "Entry, 6")).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Service::SendRequest needs up to 12 handles")
        );
        let source = "package Test; interface Service { Get(out Array<Handle, 11> handles); }";
        assert!(
            generate(source)
                .unwrap_err()
                .to_string()
                .contains("GetResponse")
        );
    }

    #[test]
    fn bound_arithmetic_and_length_prefixes_are_checked() {
        let source = format!(
            "package Test; interface Service {{ Send(in Array<U64, {}> data); }}",
            i64::MAX
        );
        assert!(
            generate(&source)
                .unwrap_err()
                .to_string()
                .contains("overflow")
        );
        let source = "package Test; interface Service { Send(in Sequence<U8, 4294967296> data); }";
        assert!(
            generate(source)
                .unwrap_err()
                .to_string()
                .contains("overflow")
        );
    }

    #[test]
    fn enums_require_representable_integer_tags() {
        let source =
            "package Test; enum Flag : Bool { Off, On, } interface Service { Set(in Flag flag); }";
        assert!(
            generate(source)
                .unwrap_err()
                .to_string()
                .contains("integer enum type")
        );
        let entries = (0..129).map(|i| format!("Value{i},")).collect::<String>();
        let source = format!(
            "package Test; enum Tag : I8 {{ {entries} }} interface Service {{ Set(in Tag tag); }}"
        );
        assert!(
            generate(&source)
                .unwrap_err()
                .to_string()
                .contains("invalid enum bounds")
        );
    }
}
