# Portal Files

Use the files on another computer: copy them either way, replace them, delete them, and undo it. The two
computers connect through [Portal](https://github.com/goldenwitch/portal), so the other one needs no public address.

Portal Files is a library, for applications that connect two computers.
[Portal Rescue](https://github.com/goldenwitch/portal-rescue) is one.

- [The journeys](design/README.md): what people do with it, and how to tell that it worked.
- [How it works](design/how-it-works.md): offers, addresses, changes and their outcomes, and the rules.
- [Look through a folder](docs/look-through-a-folder.md): how an application does this, and what the library does.
- [Walkthroughs](design/walkthroughs.md): what happens, step by step, in the other things that a person does.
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

CI runs these on Linux and Windows.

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
