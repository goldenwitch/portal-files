// SPDX-License-Identifier: BUSL-1.1
//! Generates the typed bindings of `files.contract`, and publishes it for an application's contract
//! to include.

fn main() {
    if let Err(error) = contracts_build::compile("files.contract") {
        panic!("{error}");
    }
}
