# Distribution review

The [MIT license](../LICENSE) covers this project's original Rust code. It does not grant permission for third-party code. GitHub allows public repositories to be viewed and forked, but that alone does not grant a general right to redistribute code or compiled libraries. See [GitHub's licensing guidance](https://choosealicense.com/no-permission/).

## Scope by artifact

- `reactive_quest_core` and `reactive_quest_macros` do not depend on the four projects below. The Android review is separate from publishing those two Rust crates.
- The Android facade and example use generated bindings and Rust wrappers. A compiled mod can include code from those crates. Confirm permission for the versions included in any binary release.
- The example resolves BSML and Flamingo as external shared libraries. Depending on a separately installed library and bundling its binary are distinct distribution choices. Keep the native libraries separate unless redistribution terms are confirmed.

## Open questions

The checked revisions have no identified repository license file or explicit license in the relevant package metadata. This is a record of missing evidence, not a conclusion about permission granted through other channels.

| Project and checked revision | Use in this workspace |
| --- | --- |
| [bs-cordl-rust v4700.3.0](https://github.com/QuestPackageManager/bs-cordl-rust/tree/4043f09b2df41db1aef191b8a4511ea5bdf39610) | Generated game and Unity bindings in the Android facade |
| [flamingo_rs 6692544](https://github.com/QuestPackageManager/flamingo_rs/tree/6692544667a701fb3b6b8ff20754c24525592a84) | Rust bindings selected by the Android hooking backend |
| [scotland2_rs v0.2.7](https://github.com/QuestPackageManager/scotland2_rs/tree/a3b22e8127baa52645ca9f3439be2d012eb14672) | Example mod loader bindings |
| [Quest-BSML v0.7.1](https://github.com/bsq-ports/Quest-BSML/tree/83f520ade73eb2cace9f1071995d647142eddd40) | External runtime dependency, imported through the BSML ABI |

The [quest-hook-rs repository has an MIT license](https://github.com/QuestPackageManager/quest-hook-rs/blob/bddef077db9a9ecadd61427b005e92ca72ca2c0f/LICENSE), though some internal packages omit the Cargo license field. Include required third-party notices when shipping binaries. Check the native runtimes separately from their Rust wrappers.

Before distributing affected artifacts, record applicable license text or written permission, the covered revisions, allowed distribution formats and required notices. A useful question for each maintainer is “Which license applies to this revision, and may we distribute a compiled Beat Saber mod using it? Are there any required notices or restrictions on bundling the library?”

This is a release checklist, not a complete legal review.
