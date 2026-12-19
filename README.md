# shaw

Install with `cargo install --path . --locked` on macOS or Linux.
Enter your Muse API key when prompted. On macOS, shaw saves it in Keychain for this endpoint. On Linux it lasts for this session.
Use `/model` and `/effort` to query provider models and available effort metadata. The provider validates manual selections. Switching models resets effort. Change them with
`/model muse-spark-1.3` or `/effort medium`. Use `/effort default` to restore provider defaults.
Use /key to replace it or /help for commands. MODEL_API_KEY overrides Keychain. Both also work with -p. Keep secrets outside the project.
Run `sw` or `shaw` in the project directory.

    sw -p "Explain this project"
    sw --model muse-spark-1.3
    sw --base-url http://localhost:8000/v1 --model local

The endpoint must accept streaming OpenAI Chat Completions with tools and usage.
Your configured endpoint receives the key, conversation and command results.
Use a dummy key for local servers. Esc cancels a turn, Ctrl+C exits.
Set NO_MOTION=1 to skip startup animation.

Commands execute directly in Bash with your account permissions, without
approval or sandboxing. They can change files outside the project. Cancellation
cannot undo writes. MODEL_API_KEY is removed from the Bash environment, but
other credentials may be accessible. Use only with trusted projects.

Run `cargo build --release && python3 tests/mock.py` for offline integration tests.
For the static demo, run `cd site && npm ci && npm run dev`.
