// SPDX-License-Identifier: BUSL-1.1
//! Generates the bindings of `sharing.contract`, which includes Portal Files' contract twice.

fn main() {
    let built = contracts_build::Build::new("sharing.contract")
        .include("from_owner", "::portal_files::files")
        .include("from_guest", "::portal_files::files")
        .compile();
    if let Err(error) = built {
        panic!("{error}");
    }
}
