//! Child process construction shared by desktop MCP and native worker.
use std::process::Command;

pub fn quiet_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: only console children are affected. Redirected
        // standard handles remain available to the JSON-RPC/worker transports.
        command.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    let _ = &mut command;
    command
}
