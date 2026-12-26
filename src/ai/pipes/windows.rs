//! On Windows the engine hands over what pages say, and prints nothing.

use crate::engine::web;
use anyhow::Result;
use futures_channel::mpsc;
use std::fs::File;
use std::io::{stderr, stdin, stdout};
use std::os::windows::io::{AsHandle, AsRawHandle};
use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};
use windows::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

/// A program with a window has no part in the terminal it was started from, unless it asks.
pub fn find_terminal() {
    if stdout().as_raw_handle().is_null() {
        // SAFETY: takes a number and nothing else. Without a terminal there is nobody to
        // read anything, which is no reason to stop.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

/// What is started from now on gets none of the pipes of this program. A window that has one
/// would keep whoever reads from it waiting for as long as it is open.
pub fn keep() {
    for pipe in [
        stdin().as_raw_handle(),
        stdout().as_raw_handle(),
        stderr().as_raw_handle(),
    ] {
        // SAFETY: the handles are those of this program, which nobody closes. One that is
        // missing or no pipe is refused, and then there is nothing to keep.
        let _ =
            unsafe { SetHandleInformation(HANDLE(pipe), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };
    }
}

/// A client connects through a pipe. A terminal or nothing at all means a person.
pub fn client_is_connected() -> Result<bool> {
    let input = HANDLE(stdin().as_raw_handle());
    // SAFETY: the handle is the one of standard input, which nobody closes; one that is
    // missing only has no kind.
    let kind = unsafe { GetFileType(input) };
    Ok(!input.0.is_null() && kind == FILE_TYPE_PIPE)
}

/// The output that leads to the client. From now on `console` gets what pages say.
pub fn take(console: mpsc::UnboundedSender<String>) -> Result<File> {
    web::on_console(move |line| {
        // Nobody listens any more when the browser is about to end.
        let _ = console.unbounded_send(line);
    });
    Ok(stdout().as_handle().try_clone_to_owned()?.into())
}
