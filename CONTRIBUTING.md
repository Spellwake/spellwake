# Contributing to Spellwake

A small, reproducible bug report is a useful contribution. You can also help by
writing a failing test, fixing a bug, or improving the wording players see.

## Report a bug

[Search existing issues](https://github.com/Spellwake/spellwake/issues) first.
If you find the same problem, add any new steps or platform details there.
Otherwise, [open a bug report](https://github.com/Spellwake/spellwake/issues/new?template=bug_report.yml).

For a rules question, include the exact card names, whose turn it was, the
phase or step, and the order of spells, abilities, and choices. The smallest
board that still reproduces the problem is usually the most useful.

> **Public reports are visible to everyone.** Remove names, email addresses,
> private messages, invite codes, payment details, and credentials from text,
> logs, and screenshots. Keep security vulnerabilities out of public issues.
> Ask a maintainer for a private reporting channel before sharing details.

For gameplay questions or help narrowing down a bug, [join us on Discord](https://discord.gg/KBquKDGFuA).

## Find the code

| Area | Start here |
| --- | --- |
| Play app and shared controls | [apps/play](apps/play) and [packages/ui](packages/ui) |
| Rules and card behavior | [crates/engine](crates/engine) and [crates/oracle_compiler](crates/oracle_compiler) |
| Application API and storage | [services/application](services/application) |
| Test suites and fixtures | [Test guide](tests/README.md) |

## Check your change

Fork the repository and create a branch from the latest `main`. Keep the
change focused. For a bug fix, add a regression test that fails before the fix
and passes afterward.

For TypeScript changes, run these commands from the repository root with Bun 1.3.11.

```sh
bun install --frozen-lockfile
bun run play:check
bun run play:test
```

The public checkout includes source and tests. Running the full client also
requires separately distributed artwork. Keep artwork, local configuration,
and generated build output out of your pull request.

For the Rust engine, use the [pinned toolchain](rust-toolchain.toml). These
commands use the same vocabulary fixture as CI. Run them in a POSIX shell
from the repository root.

```sh
cargo fmt --all --check
cargo clippy --locked --workspace --all-targets -- -D warnings
(
  vocabulary="$(mktemp)" || exit 1
  trap 'rm -f "$vocabulary"' EXIT
  python3 tests/support/prepare_ci_vocabulary.py "$vocabulary" &&
    SPELLWAKE_CREATURE_VOCABULARY_INPUT="$vocabulary" cargo test --locked --workspace
)
```

The application service has its own workspace. For service changes, run
`cargo test --locked --manifest-path services/application/Cargo.toml --workspace`
and check the [service CI workflow](.github/workflows/application-api.yml)
for database setup.

### Run targeted checks locally before pushing

Run the local checks that match the area you changed before pushing so avoidable
failures do not waste CI time:

- **Frontend, auth, updates, or web delivery:** `bun run play:check`, `bun run play:test`,
  and when relevant `bun run web:build`, `bun run play:qualify-auth`,
  `bun run play:qualify-updates`, or `bun run web:qualify`.
- **Rust engine or API:** `cargo fmt --all --check`, `cargo clippy --locked ... -- -D warnings`,
  and the relevant `cargo test --locked` targets.
- **CI workflows or scripts:** `python3 -m unittest discover -s scripts -p 'test_ci_*.py'`
  and `python3 scripts/check_public_boundary.py`.

CI is tiered: pull requests targeting `dev` run only the path-matched fast checks,
while `staging` and `main` run full release qualification (desktop installers, mobile
emulators, Linux container smoke, ARM64 reference replay, and domain health checks).
If a single flaky CI job fails on an otherwise healthy pull request, rerun only the
failed job (`gh run rerun <run-id> --failed`) rather than pushing empty commits or
restarting passing jobs.

## Open a pull request

Explain what a player or contributor will notice, link the issue if there is
one, and list the checks you ran. Mention any checks you could not run and why.
For visible changes, include a screenshot with private information removed.
Review the diff for unrelated files before submitting.
