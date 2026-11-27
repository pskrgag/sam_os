use super::bindings;
use crate::ast::module::Module;
use std::io::{Result, Write};

pub fn compile_server<W: Write>(ir: &Module, buf: &mut W) -> Result<()> {
    bindings::start(ir, buf)?;
    for interface in ir.interfaces() {
        let name = interface.name();
        writeln!(buf, "#[derive(Debug)] pub enum {name}Request {{")?;
        for function in interface.functions() {
            writeln!(buf, "{}({}Tx),", function.name(), function.name())?;
        }
        writeln!(buf, "}} #[derive(Debug)] pub enum {name}Response {{")?;
        for function in interface.functions() {
            writeln!(buf, "{}({}Rx),", function.name(), function.name())?;
        }
        writeln!(
            buf,
            r#"}}
pub struct {name};
impl {name} {{
    pub async fn for_each<F, Fut>(server: Server, handler: F) -> Result<(), ErrorType>
    where F: Fn({name}Request) -> Fut + Send + Sync + 'static,
        Fut: core::future::Future<Output = Result<{name}Response, ErrorType>> + Send + 'static,
    {{
        let handler = alloc::sync::Arc::new(handler);
        loop {{
            let request = server.wait_connection().await?;
            let handler = handler.clone();
            rokio::executor::spawn(async move {{
                let result = async move {{
                    let mut connection = transport::Connection::accept(request,
                        types::{name}::MAX_REQUEST_BYTES, types::{name}::MAX_RESPONSE_BYTES)?;
                    loop {{
                        let message = match connection.receive().await {{
                            Ok(message) => message,
                            Err(ErrorType::PeerDied) => return Ok::<(), ErrorType>(()),
                            Err(error) => return Err(error),
                        }};
                        let method = message.words[1];
                        let request = match method {{
"#
        )?;

        for function in interface.functions() {
            let method = function.name();
            writeln!(
                buf,
                "{method}Tx::METHOD => {name}Request::{method}(connection.decode::<{method}Tx>(message)?),"
            )?;
        }

        writeln!(
            buf,
            r#"_ => return Err(ErrorType::InvalidArgument), }};
                        let response = match handler(request).await {{
                            Ok(response) => response,
                            Err(error) => {{
                                connection.reply_error(error)?;
                                continue;
                            }}
                        }};
                        match (method, response) {{"#
        )?;

        for function in interface.functions() {
            let method = function.name();
            writeln!(
                buf,
                "({method}Tx::METHOD, {name}Response::{method}(value)) => connection.reply(&value)?,"
            )?;
        }

        writeln!(
            buf,
            r#"
                            _ => return Err(ErrorType::InvalidArgument),
                        }}
                    }}
                }}.await;

                if let Err(error) = result {{
                    let _ = libc::syscalls::Syscall::debug_write(
                        &alloc::format!("{name} connection failed: {{:?}}\n", error));
                }}
            }});
        }}
    }}
}}
"#
        )?;
    }
    writeln!(buf, "}}")
}
