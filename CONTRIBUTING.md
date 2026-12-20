# Contributing to tinsley

Thanks for picking up the magnifying glass. Contributions of every size are welcome: code, protocol
notes, tooling, documentation, or a well-written bug report with logs attached.

## Ground rules

1. **Verify your code.** There is a difference between "code that works" and "code that *will* work".
   Test against a real client before opening a pull request, and say what you tested in the PR.
2. **Keep the game out of the repo.** Do not commit game files, extracted assets, decompiled scripts,
   protobuf dumps, pak keys, account tokens or logs that contain personal data. In code, docs, commit
   messages and issues, call it *a certain anime detective game*, not by name.
3. **Never run a client experiment without a backup.** The client deletes local packages that
   disagree with its hot-update manifest. Run `cargo run --release -p tinsley-tools -- backup` first; see
   `tools/launch_guard.py` and the manifest checks in `server/tinsley/http_dir.py`.
4. **Small, focused pull requests.** One topic per PR makes review (and reverting) painless.

## Workflow

1. Fork the repository and create a branch from `main`.
2. Make your change, run the server locally (`cargo run --release -p tinsley-server`), and check the logs.
3. Open a pull request describing the problem, the approach, and the evidence (log lines, captures,
   or test output).

## Reporting bugs

Open an issue with:

- what you expected vs. what happened,
- the relevant lines from the client log and the server log (redact tokens, user IDs and paths),
- the client build version and which milestone (`docs/ROADMAP.md`) the issue relates to.

## Code style

- Rust: keep `cargo fmt` and `cargo clippy` clean; keep modules small and documented where practical.
- No machine-specific paths or game names in tracked files; read them from `TINSLEY_*` environment variables.
- Comments explain *why*, not *what*.

## License

By contributing, you agree that your contributions are licensed under the GNU Affero General Public
License v3.0 (see [LICENSE](LICENSE)).
