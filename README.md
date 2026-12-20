<div align="center">

# shaw

A small coding agent for your terminal, written in Rust.

[Website](https://shouryan01.github.io/shaw/) · [Quick start](#quick-start) · [Controls](#controls) · [Providers](#providers)

</div>

```console
$ sw
› Find the failing test and explain why it fails. Leave the files untouched.
```

Ask a question, follow the commands as they run, and keep the conversation in your terminal scrollback. Under the hood, shaw gives the model one tool, Bash.

> [!WARNING]
> Commands run immediately with your account permissions. They can read credentials, access the network and modify files outside your project. Use shaw in trusted environments. Esc stops a turn but cannot undo changes.

## Quick start

Install [Rust and Cargo](https://rustup.rs/) on macOS or Linux, then run

```sh
cargo install --git https://github.com/shouryan01/shaw --locked
```

Open your project directory and type **`sw`** or **`shaw`**. Enter your [Meta API key](https://dev.meta.ai/) when prompted. shaw saves keys by provider URL in `~/.config/shaw/credentials.json` (plaintext, mode `0600`). Processes running as your user, including Bash commands executed by shaw, can read this file.

For a single request, use the saved key or set `MODEL_API_KEY` first.

```sh
sw -p "Summarize the staged changes in three bullets."
```

## Controls

Type **`/`** to see suggestions. Keep typing to filter, use **↑ ↓** to move, **Tab** to complete, or **Enter** to run.

| Command | What it does |
| --- | --- |
| `/model` | Search provider models, move with ↑ ↓ and adjust effort with ← → |
| `/effort` | Adjust reasoning effort for the current model |
| `/key` | Replace the provider key |
| `/help` | Show commands and shortcuts |

Press **Enter** to apply a selection or **Esc** to cancel. Direct commands like `/model <id>`, `/effort medium` and `/effort default` also work. Selections last for the conversation.

**Ctrl+U** clears input. **Esc** interrupts a turn. **Ctrl+C** exits.

## Providers

shaw starts with Meta’s API. It checks `GET /models` on the first model request and prefers a provider-marked default. Otherwise it uses the first entry left after filtering out explicitly incompatible models. Use `--model` to bypass discovery.

For a local OpenAI-compatible server, substitute its model ID below.

```sh
MODEL_API_KEY=local sw --base-url http://localhost:8000/v1 --model "your-model-id"
```

The server must support streaming Chat Completions and tool calls. Effort options come from model metadata when available. Suggested levels may be rejected by your provider.

> [!NOTE]
> `MODEL_API_KEY` overrides the saved key. The configured endpoint receives that key, conversation history and command results. shaw removes the variable from Bash's environment.

## Development

```sh
cargo test --locked
cargo build --release --locked
python3 tests/mock.py
python3 tests/picker.py
```

The integration tests use a local mock server. To preview the Astro website, run `cd site && npm ci && npm run dev`.
