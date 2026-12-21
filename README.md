<div align="center">

# shaw

A small coding agent for your terminal, written in Rust.

[Website](https://shouryan01.github.io/shaw/) · [Quick start](#quick-start) · [Controls](#controls) · [Providers](#providers) · [What’s next](#whats-next)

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

Builds use system SQLite. On Linux install the SQLite development package (e.g. `libsqlite3-dev`) or append `--features bundled-sqlite` to the install command. Usage reports need SQLite JSON functions.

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
| **↑ ↓** | Recall recent prompts, then return to your draft |

Press **Enter** to apply a selection or **Esc** to cancel. Direct commands like `/model <id>` and `/effort medium` also work. Both commands `sw` and `shaw` restore your last confirmed model and provider account from `~/.config/shaw/model.json`. Effort stays session-local. CLI flags override the saved selection for one launch.

Each `!` command runs in a fresh shell in the launch directory. Its output stays local. **Ctrl+U** clears input. **Esc** interrupts a turn. **Ctrl+C** exits.

While a turn runs, the header shows a spinner and elapsed time. Set `NO_MOTION=1` to keep the timer without animation.

### Editing a prompt

**Shift+Enter** inserts a newline. **Enter** submits. The prompt grows to eight rows or a third of the terminal height, whichever is smaller. Long lines wrap. Use ↑ and ↓ to scroll through the draft. If your terminal sends the same key for both, use **Ctrl+J**. Bracketed paste keeps multiline blocks in the editor until you submit, including in shell mode.

| Key | Action |
| --- | --- |
| ← → / ↑ ↓ | Move through characters and lines. Single-line prompts retain history navigation. |
| Alt+← / Alt+→ | Move by word. Alt+B and Alt+F also work. |
| Home / End or Ctrl+A / Ctrl+E | Move to the start or end of the line |
| Ctrl+W / Ctrl+K | Cut the previous word or the rest of the line |
| Ctrl+Y | Insert the last cut |
| Ctrl+U | Clear the draft text |

### Images

Press **Ctrl+V** to attach a screenshot from the clipboard, or submit `/image path/to/screenshot.png`. Each attachment appears inline as `[Image 1]`, `[Image 2]` and so on. Type your question and press **Enter**. Repeat to attach up to four PNG, JPEG or WebP images totaling 5 MiB. Use `/image clear` to remove them.

Attachments follow queued messages. The selected provider receives the images during that turn. Image bytes stay out of saved sessions, so reattach them for a later turn. shaw blocks models listed as text-only. If the catalog omits image support, the provider may reject the request.

Clipboard images use macOS system tools, `wl-paste` on Wayland or `xclip` on X11. Use your terminal’s normal paste shortcut for text.

### Project instructions and skills

Before a model turn, shaw reads `AGENTS.md` files from the nearest Git root down to the launch directory. Outside Git it checks the launch directory only. The combined limit is 16 KiB. If the files exceed it, shaw reports an error. Only use this in trusted projects, since these instructions go to the provider.

- `/skills` lists installed skills and their paths locally.
- `/skills NAME TASK` includes the selected `SKILL.md` for that turn only (up to 32 KiB).

Place skills under `~/.agents/skills/NAME/SKILL.md` or `.agents/skills/NAME/SKILL.md` along the same project path. The closest project definition wins. Only explicitly selected skills add skill text to normal requests.

### While shaw is working

| Key | Action |
| --- | --- |
| **Enter** | Interrupt the current turn and send your message immediately. Completed changes stay in place. |
| **Tab** | Queue a message. shaw sends queued messages one at a time in arrival order after the current turn. |
| **↑** with empty input | Take the newest queued message out for editing. |
| **Esc** | Cancel the turn and pause the queue. Press **Tab** with empty input to resume. |

The two newest messages appear above the prompt. The arrow marks the message you can take back.

```text
 sw  ·  working
   1. Run the unit tests
 ↑ 2. Summarize the failures
 ┃
 2 queued · Enter send now · Tab queue · ↑ edit
```

With empty input, press **↑** to edit the full message, even if its preview was shortened. **Tab** puts it back at the end of the queue. **Enter** sends it now.

Errors pause the queue. Pending messages stay in memory and disappear on exit. You can attach images while shaw works. Wait until idle for other slash commands and manual shell commands.

### Sessions

Run `sw -c` to continue the most recent session in this directory and account, or `sw --resume ID` to open a specific session. An interrupted prompt returns as a draft for review.

| Command | Action |
| --- | --- |
| `/resume` | Search saved sessions |
| `/rename TITLE` | Name the current conversation |
| `/fork [TITLE]` | Continue from a copy of the current conversation |
| `/new` or `/clear` | Clear the screen and start fresh. Saved sessions remain available. |

shaw saves prompts, conversation history including tool results, and usage locally in `~/.config/shaw/sessions.sqlite3` (plaintext, mode `0600`). This includes single requests made with `-p`. There is no automatic expiration. Keep secrets out of prompts and command output.

## Modes

| Shortcut | What changes |
| --- | --- |
| `/grill-me` | Toggle amber **grill-me** and normal. Answer one question at a time. Enter submits the highlighted answer and advances immediately. Pick **Type my own answer** for free text. Independent questions can be queued together. |
| Shift+Tab | Cycle normal → plan → grill-me → normal, preserving your draft. Esc returns to normal when idle. |
| `/plans` | Search plans for this launch directory. Enter opens the viewer. |
| `/implement` | Execute the plan you opened, using normal host access. |
| `!` | Temporarily use the red shell prompt. Manual commands always have full host access. |
| `/sound` | Choose Off (initial), Notifications only, or Full. |

Use `!clear` to clear the screen and terminal scrollback without resetting the conversation. Esc leaves idle plan mode. When a viewer is open, Esc closes it first.

After a plan or grill-me summary is saved, press Enter to read it or Esc to dismiss. Use arrows, Page Up/Down and Home/End to scroll. Esc returns to the conversation. Plans are plaintext under `~/.config/shaw/plans/`. Opening a plan never executes it.

During planning and [grill-me](https://github.com/shouryan01/skills/tree/main/skills/grill-me), shaw accepts only literal Bash inspection commands from the model. Supported forms are `pwd`, `ls [path]`, `cat file`, `head file`, `tail file` and `grep word file`. Paths must be relative to the launch directory. Shell operators, symlinks and arbitrary flags are unavailable. These checks restrict commands but do not protect secrets in readable project files.

Sounds use afplay on macOS or ffplay on Linux. Notifications cover completed and failed turns. Full adds startup, selection, cancellation, clear-input and slash-menu cues. [fx audio](assets/sounds/) derives from [cuelume by Daniel Belyi](assets/sounds/NOTICE).

## Runtime

| Command | Result |
| --- | --- |
| `/status` | Inspect the current model, account, Git branch, jobs and context budget |
| `/usage` | Compare the last turn and session, including cached tokens, reported cost, time to first token and throughput. See account totals by period. |
| `/context` | Scroll through the current conversation and inspect estimated context usage |
| `/jobs` | List session jobs |
| `/jobs 1` | Show status and the latest 16 KiB of combined output |
| `/jobs stop 1` | Stop that job’s process group |

The model sees a short meter on each request. Context size is an estimate based on message bytes. A question mark means the provider did not report a value. The timer starts at the first model request. Switching accounts resets the meter.

The model can set a Bash timeout from one second to seven days, or leave it unset. In normal mode it can start a background job and inspect or stop it later. Up to 32 jobs are tracked. They belong to the running process, so keep the interactive session open. Jobs from another account are visible to you but unavailable to the model.

The model can replace earlier context with a summary and choose how many recent turns to keep. If the provider reports context overflow, shaw tries up to two reductions before stopping. It can shorten tool output or request a checkpoint from the same model without tools. Large histories may be excerpted. This can lose details and uses additional tokens. The latest user request is preserved. A request too large on its own must be shortened.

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

## What’s next

Proposed improvements include live Bash output with a bounded preview, `@path` completion that respects ignore rules, and Markdown rendering in the terminal.

See the [feature audit](TASKS.md) for comparisons and the full backlog.

## Development

```sh
cargo test --locked
cargo build --release --locked
python3 tests/mock.py
python3 tests/runtime.py
python3 tests/picker.py
python3 tests/sessions.py
```

The integration tests use a local mock server. To preview the Astro website, run `cd site && npm ci && npm run dev`.
