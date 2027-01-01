# Portal Files

A Rust library for using the files on another computer. The two computers connect through
[Portal](https://github.com/goldenwitch/portal). One of the two, whichever it is, needs an address that the other can
reach. Portal Files is made for applications that connect two computers for reasons of their own, such as rescuing a
computer that won't start.

## What the library does

- **[Look through a folder](docs/look-through-a-folder.md)** that the computer with the files offers.
- **[Get a file](docs/get-a-file.md)** from the folder: save the file, resume a download that was cut off, and learn
  which parts of the file couldn't be read.
- **[Pass on a stream](docs/pass-on-a-stream.md)**, such as a download, to the other computer without storing it first.

| | Linux | Windows |
| --- | --- | --- |
| Offer a folder | 5.6 or later | |
| Offer a stream | ✓ | ✓ |
| Look through a folder, and get files | ✓ | ✓ |

## Try it

On Linux, with git and the current stable Rust:

```sh
git clone https://github.com/goldenwitch/portal-files
cd portal-files
cargo test -p sharing
```

The last command runs the tests of [`sharing`](sharing), a small application with two sides. One side offers a folder,
and the other side lists the folder and gets files from it. Both sides run on your computer.

To use the library in an application of your own, start from [Look through a
folder](docs/look-through-a-folder.md#set-up).

## Design

[`docs`](docs) says how to do what the library does. [`design`](design) says what the library is designed to do:

- [The journeys](design/README.md): what people do with the library, and how they can tell that a journey worked.
- [How it works](design/how-it-works.md): offers, addresses, changes and their outcomes, and the rules.
- [How files are asked for](design/asking.md), and [how a file is saved](design/saving.md).
- [Walkthroughs](design/walkthroughs.md): what happens, step by step, in each action.
- [Vocabulary](design/vocabulary.md)

## Ask, or report a problem

[Open an issue](https://github.com/goldenwitch/portal-files/issues) to ask a question or report a problem. Report a
weakness that someone could use against others, such as a way to reach files outside an offered folder,
[privately](https://github.com/goldenwitch/portal-files/security/advisories/new).

## Develop it

You need the current stable Rust.

```sh
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo test --workspace --doc
cargo clippy --workspace --all-targets -- -D warnings
ci/spdx.sh
```

CI runs these commands on Linux and Windows. For the lines that a pull request changes, CI also runs
[cargo-mutants](https://mutants.rs), which breaks the library in small ways. Each break has to make a test fail.

## Licensing

**Dual-license (BUSL-1.1 + Commercial):**

- **Community**: Business Source License 1.1 (BUSL-1.1) with an Additional Use Grant permitting
  Production Use if you and your affiliates made **less than 100 million US dollars** in combined gross
  revenue in the prior fiscal year. See [`LICENSE`](LICENSE).
- **Commercial/Enterprise**: available under a separate agreement. See
  [`COMMERCIAL-TERMS.md`](COMMERCIAL-TERMS.md).

*Change Date/License*: [`LICENSE`](LICENSE) specifies a Change License of **MIT** on **2030-11-28**.

Every source file opens with `SPDX-License-Identifier: BUSL-1.1`, which [`ci/spdx.sh`](ci/spdx.sh)
checks; `ci/spdx.sh --fix` adds it to new files.
