## Summary
Describe what this PR changes and why.

## Type of Change
- [ ] Bug fix
- [ ] New feature / board support
- [ ] Documentation update
- [ ] Refactor / CI / tooling

## Verification Checklist
- [ ] `cargo fmt --check` and `cargo fmt --manifest-path boards/lume-x1-attiny1616/Cargo.toml --check`
- [ ] `cargo clippy --all-targets` and `cargo clippy --manifest-path boards/lume-x1-attiny1616/Cargo.toml --all-targets`
- [ ] `cargo test` and `cargo test --manifest-path boards/lume-x1-attiny1616/Cargo.toml`
- [ ] `cargo run -p ember-cli -- build --safe-bringup` and `cargo run -p ember-cli -- build`
- [ ] Updated docs (`README.md`, `AGENTS.md`, `CHANGELOG.md`, `docs/*`) if UI, safety limits, or versions changed
- [ ] If `docs/USER_GUIDE.typ` changed: recompiled `docs/USER_GUIDE.pdf`, checked `pdffonts` (open fonts only), and visually inspected rendered pages

## Licensing & Provenance Attestation
- [ ] All code, ramp tables, and constants in this PR are original work derived from datasheets, schematics, bench measurements, and first principles — no code or tables were copied or derived from GPL/copyleft firmware repositories.
- [ ] Submitted under the project's dual license (`MIT OR Apache-2.0`).
