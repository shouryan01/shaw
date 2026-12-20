# Working on shaw

shaw is a small Rust coding agent for macOS and Linux. Both `sw` and `shaw`
call the shared entry point in `src/lib.rs`. Keep their behavior identical.

## Design

- Keep the system prompt short and the agent loop linear. Bash is the only model tool.
- Commands run directly on the host without approval. Keep the warning visible,
  preserve cancellation and bound command output. Never run live model tests
  against the developer's working directory.
- Keep API keys out of transcripts, child environments, logs, fixtures and Git.
  Use dummy credentials with local mock servers.
- Keep slash commands local to the inline Ratatui interface. Update the command palette and
  README.md when changing user-facing behavior.
- The Astro site in `site/` uses a scripted demo. Keep the wordmark animation
  one-shot, respect reduced motion and test assets under the Pages base path.

## Verification

- Run `cargo fmt --check`, `cargo clippy --locked --all-targets` and `cargo test --locked`.
- Run `cargo build --release --locked && python3 tests/mock.py` to exercise both binaries.
- For website changes run `cd site && npm ci && npm run build`.
- Commit both dependency lockfiles when dependencies change. Keep generated
  binaries, node_modules and site/dist out of main.
