use std::process::{Child, Command, ExitStatus};

pub fn command_line(command: &Command) -> String {
    let mut args = vec![format!("{:?}", command.get_program())];

    for arg in command.get_args() {
        args.push(format!("{arg:?}"));
    }

    args.join(" ")
}

pub fn check_status(command: &Command, status: ExitStatus) -> Result<(), String> {
    if status.success() {
        Ok(())
    } else {
        Err(format!("{} failed with {status}", command_line(command)))
    }
}

pub fn spawn(command: &mut Command) -> Result<Child, String> {
    command
        .spawn()
        .map_err(|err| format!("Could not start {}: {err}", command_line(command)))
}

pub fn wait(command: &Command, child: &mut Child) -> Result<(), String> {
    let status = child
        .wait()
        .map_err(|err| format!("Could not wait for {}: {err}", command_line(command)))?;

    check_status(command, status)
}

pub fn run(command: &mut Command) -> Result<(), String> {
    let mut child = spawn(command)?;

    wait(command, &mut child)
}
