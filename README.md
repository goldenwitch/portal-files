# Portal Files

A Rust library for using the files that are on another computer. The two connect through
[Portal](https://github.com/goldenwitch/portal), so the other one needs no public address. It is made for applications
that connect two computers for their own reasons, such as one that rescues a computer that won't start.

## What it does

- **[Look through a folder](docs/look-through-a-folder.md)** that the other computer offers, and nothing outside it.
- **[Get a file](docs/get-a-file.md)** from it and save it, go on with one that was cut off, and be told of the parts
  that couldn't be read.

A folder is offered from Linux 5.6 or later, and its files are saved on Linux or Windows.

## What it does not do

- It doesn't get a whole folder in one call.
- It doesn't put files on the other computer, or change or delete any there.
- It doesn't offer a folder from Windows.
- It doesn't connect the two computers. The application does, [with Portal
  Contracts](https://github.com/goldenwitch/portal-contracts/blob/main/docs/quick-start.md).

## Try it

You need git and the current stable Rust.

```sh
git clone https://github.com/goldenwitch/portal-files
cd portal-files
cargo test -p sharing
```

On Linux, this runs the tests of [`sharing`](sharing), which has both sides of a small application: one offers a folder,
and the other lists it and gets files from it, all on your computer. To use the library in an application of your own,
start from [Look through a folder](docs/look-through-a-folder.md#set-up).

## Design

[`design`](design) says what the library is to do, and is ahead of what it can:

- [The journeys](design/README.md): what people do with it, and how to tell that it worked.
- [How it works](design/how-it-works.md): offers, addresses, changes and their outcomes, and the rules.
- [How a taker asks](design/asking.md) and [how a file is saved](design/saving.md): what the two sides send, and the
  states that a file goes through.
- [Walkthroughs](design/walkthroughs.md): what happens, step by step, in each thing that isn't in `docs`.
- [Vocabulary](design/vocabulary.md)

## Ask, or report a problem

[Open an issue](https://github.com/goldenwitch/portal-files/issues). For a weakness that someone could use against
others, such as a way to reach files outside an offered folder, [report it
privately](https://github.com/goldenwitch/portal-files/security/advisories/new).

## Develop it

You need the current stable Rust.

```sh
cargo fmt --all -- --check
cargo test --workspace --all-targets
cargo test --workspace --doc
cargo clippy --workspace --all-targets -- -D warnings
ci/spdx.sh
```

CI runs these on Linux and Windows. For the lines that a pull request changes, it also runs
[cargo-mutants](https://mutants.rs), which breaks the library in small ways, each of which has to make a test fail.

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
