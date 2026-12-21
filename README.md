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

Open your project directory and type **`sw`** or **`shaw`**. Start without a key. Try `!pwd` or type `/` to browse commands. The first prompt that needs a model asks for a [Meta API key](https://dev.meta.ai/) unless you configured another provider. shaw saves keys by provider URL in `~/.config/shaw/credentials.json` (plaintext, mode `0600`). Processes running as your user, including Bash commands executed by shaw, can read this file.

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
| `/key` | Replace the active key using masked input |
| `/key <provider> [label]` | Add or update a provider account |
| `!command` | Run a local Bash command without sending it to the model |
| **↑ ↓** | Recall prompts and commands from this session, then return to your draft |

Press **Enter** to apply a selection or **Esc** to cancel. Direct commands like `/model <id>` and `/effort medium` also work. Both commands `sw` and `shaw` restore your last confirmed model and provider account from `~/.config/shaw/model.json`. Effort stays session-local. CLI flags override the saved selection for one launch.

Each `!` command runs in a fresh shell in the launch directory. Its output stays local. **Ctrl+U** clears input. **Esc** interrupts a turn. **Ctrl+C** exits.

While a turn runs, the header shows a spinner and elapsed time. Set `NO_MOTION=1` to keep the timer without animation.

## Modes

| Shortcut | What changes |
| --- | --- |
| `/grill-me` | Toggle amber **grill-me** and normal. Answer one question at a time. Enter submits the highlighted answer and advances immediately. Pick **Type my own answer** for free text. Independent questions can be queued together. |
| Shift+Tab | Toggle blue plan mode without submitting your draft. Press again or use Esc to return to the previous mode. |
| `/plans` | Search plans for this launch directory. Enter opens the viewer. |
| `/implement` | Execute the plan you opened, using normal host access. |
| `!` | Temporarily use the red shell prompt. Manual commands always have full host access. |
| `/sound` | Choose Off (initial), Notifications only, or Full. |

Use `!clear` to clear the screen and terminal scrollback without resetting the conversation. Esc leaves idle plan mode. When a viewer is open, Esc closes it first.

After a plan or grill-me summary is saved, press Enter to read it or Esc to dismiss. Use arrows, Page Up/Down and Home/End to scroll. Esc returns to the conversation. Plans are plaintext under `~/.config/shaw/plans/`. Opening a plan never executes it.

During planning and [grill-me](https://github.com/shouryan01/skills/tree/main/skills/grill-me), shaw accepts only literal Bash inspection commands from the model. Supported forms are `pwd`, `ls [path]`, `cat file`, `head file`, `tail file` and `grep word file`. Paths must be relative to the launch directory. Shell operators, symlinks and arbitrary flags are unavailable. These checks restrict commands but do not protect secrets in readable project files.

Sounds use afplay on macOS or ffplay on Linux. Notifications cover completed and failed turns. Full adds startup, selection, cancellation, clear-input and slash-menu cues. [fx audio](assets/sounds/) derives from [cuelume by Daniel Belyi](assets/sounds/NOTICE).

See [TASKS.md](TASKS.md) for the feature audit.

## Providers

Use a provider shortcut or a full API base URL. Enter the secret only in the masked prompt. An optional label separates keys for the same service.

```text
/key meta
/key openrouter personal
/key openrouter work
/key openai
/key https://api.example.org/v1 team
```

Open `/model` to search by model, provider or label. Switching accounts starts a fresh model conversation. Local terminal scrollback and input history remain available. To start with a named key, run `sw --base-url openrouter --account work`.

Interactive sessions fetch each saved account’s model list in the background. The menus open immediately and update as results arrive. Catalogs last for the session. If discovery is unavailable, use `/model <id>` on the active account. Meta starts at medium effort. For providers with unknown reasoning support, use `/effort` to opt in.

For a local OpenAI-compatible server, substitute its model ID below.

```sh
MODEL_API_KEY=local sw --base-url http://localhost:8000/v1 --model "your-model-id"
```

The server must support streaming Chat Completions and tool calls. Effort options come from model metadata when available. Suggested levels may be rejected by your provider.

> [!NOTE]
> `MODEL_API_KEY` overrides the unnamed key for Meta or an explicitly supplied base URL. Remembered custom endpoints use their own saved keys. The configured endpoint receives that key, conversation history and command results. shaw removes the variable from Bash's environment.

## Development

```sh
cargo test --locked
cargo build --release --locked
python3 tests/mock.py
python3 tests/picker.py
python3 tests/picker.py
```

The integration tests use a local mock server. To preview the Astro website, run `cd site && npm ci && npm run dev`.
