# Portal Files

A library for using the files that are on another computer. The two connect through
[Portal](https://github.com/goldenwitch/portal), so the other one needs no public address. It is made for applications that
connect computers for their own reasons, such as [Portal Rescue](https://github.com/goldenwitch/portal-rescue).

[`docs`](docs) says how to do each thing that the library can do:

- [Look through a folder](docs/look-through-a-folder.md)
- [Get a file](docs/get-a-file.md)

[`design`](design) says what the library is to do, and is ahead of what it can:

- [The journeys](design/README.md): what people do with it, and how to tell that it worked.
- [How it works](design/how-it-works.md): offers, addresses, changes and their outcomes, and the rules.
- [Walkthroughs](design/walkthroughs.md): what happens, step by step, in each thing that isn't in `docs` yet.
- [Vocabulary](design/vocabulary.md)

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
