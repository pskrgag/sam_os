use super::bindings;
use crate::ast::{function::Argument, module::Module};
use std::io::{Result, Write};

pub fn compile_client<W: Write>(ir: &Module, buf: &mut W) -> Result<()> {
    bindings::start(ir, buf)?;
    for interface in ir.interfaces() {
        let name = interface.name();
        writeln!(
            buf,
            r#"
pub struct {name} {{ server: Server, client: transport::Client }}
impl {name} {{
    pub async fn new(handle: Handle) -> Result<Self, ErrorType> {{
        let server = unsafe {{ Server::new(handle) }};
        let client = transport::Client::connect(&server,
            types::{name}::MAX_REQUEST_BYTES, types::{name}::MAX_RESPONSE_BYTES).await?;
        Ok(Self {{ server, client }})
    }}

    pub fn handle(&self) -> &Handle {{ self.server.handle() }}

    pub async fn try_clone(&self) -> Result<Self, ErrorType> {{
        Self::new(self.server.handle().clone_handle()?).await
    }}
"#
        )?;
        for function in interface.functions() {
            let method = function.name();

            write!(buf, "pub async fn {method}(&self")?;

            for arg in function.args() {
                if let Argument::In(tp, name) = arg {
                    write!(buf, ", {name}: {}", bindings::argument_type(tp))?;
                }
            }

            writeln!(
                buf,
                ") -> Result<{method}Rx, ErrorType> {{ let value = {method}Tx {{"
            )?;

            for arg in function.args() {
                if let Argument::In(tp, name) = arg {
                    writeln!(buf, "{name}: {},", bindings::argument_value(tp, name))?;
                }
            }

            writeln!(
                buf,
                "}}; self.client.call({method}Tx::METHOD, &value).await }}"
            )?;
        }
        writeln!(buf, "}}")?;
    }
    writeln!(buf, "}}")
}
