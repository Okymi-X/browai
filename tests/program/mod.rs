//! Browai as a program, away from the profiles and the keyring of whoever runs the tests.

use crate::support::Scratch;
use std::process::Command;

pub fn browai(scratch: &Scratch) -> Command {
    // Another one is given where the tests run on another computer than they are built on.
    let program = std::env::var_os("BROWAI_TEST_PROGRAM");
    let program = program.unwrap_or_else(|| env!("CARGO_BIN_EXE_browai").into());
    let mut browai = Command::new(program);
    // The first is for Linux, the second for Windows.
    for data in ["XDG_DATA_HOME", "LOCALAPPDATA"] {
        browai.env(data, scratch.join("data"));
    }
    browai
        .env("SECRET_BACKEND", "file")
        .env("SECRET_FILE_TEST_PATH", scratch.join("test.keyring"))
        .env("SECRET_FILE_TEST_PASSWORD", "test");
    browai
}
