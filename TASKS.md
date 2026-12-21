# shaw · feature audit

Keep normal turns small. Prefer terminal features that add no model context.
Check an item only after it works in both launchers.

## Recommended order

1. **Prompt editing.** Start with cursor movement, multiline input and bracketed paste. Test editing a recalled queue entry, restoring a draft and pasting a shell script without executing it. Add Ctrl+R history search next. See [Claude Code interactive mode](https://code.claude.com/docs/en/interactive-mode) and [FreeHand keyboard controls](https://github.com/microsoft/FreeHand/blob/main/docs/usage.md).
2. **Turn review.** Follow [FreeHand’s diff scopes](https://github.com/microsoft/FreeHand/blob/main/docs/usage.md). Compare against the start of the turn, label concurrent changes as unattributed and cover staged, unstaged and untracked files. Keep this read-only until rollback can preserve unrelated edits.
3. **Command feedback.** Keep [fx’s inline scrollback](https://github.com/vercel-labs/fx) and show elapsed time plus a bounded output tail. Verify cancellation under heavy output. Keep the model’s output budget unchanged.
4. **Project context.** Add local file completion first, then scoped project instructions. Show included paths and measure token cost before enabling automatic inclusion.

Track startup time, idle memory and binary size alongside these changes. Keep extensions and orchestration optional.

## P0 · Everyday use

Reference implementations include [fx](https://github.com/vercel-labs/fx),
[Claude Code](https://code.claude.com/docs/en/interactive-mode),
[pi](https://github.com/earendil-works/pi/tree/main/packages/coding-agent/examples/extensions/plan-mode),
[Codex](https://github.com/openai/codex/blob/main/codex-rs/collaboration-mode-templates/templates/plan.md)
and [Antigravity](https://antigravity.google/docs/plan/).

- [x] Streaming replies, inline scrollback and turn cancellation
- [x] One Bash tool and direct host execution in normal mode
- [x] Keyless startup and private local credential storage
- [x] Multi-account model discovery, persistent model selection and effort picker
- [x] Slash suggestions, keyboard selection and completion
- [x] Session prompt history and clear-line shortcuts
- [x] Local shell input with red separators and cancellation
- [x] /grill-me interviews with recommended choices and free-text answers
- [x] Shift+Tab mode cycling and restricted Bash during interviews and planning
- [x] Project plan files, viewer, revision, search and explicit implementation
- [x] Optional interaction sounds
- [ ] Multiline input, cursor movement, word navigation, deletion and yank
- [ ] Bracketed paste for messages, previews for large pastes
- [ ] @ file autocomplete and ignore rules
- [ ] Markdown rendering in chat and syntax-highlighted code blocks
- [ ] Stream command output, duration and expandable results
- [ ] Test narrow layouts and keyboard fallbacks across terminal emulators

## P1 · Sessions and execution

Compare [pi](https://pi.dev/), [Aider](https://aider.chat/docs/usage/commands.html),
[OpenCode](https://opencode.ai/docs/agents/) and [FreeHand](https://github.com/microsoft/FreeHand).

- [x] Project session autosave and interrupted draft recovery
- [ ] Session retention controls
- [x] /new, /resume, /rename, /fork and sw -c
- [x] Model-selected checkpoints and context overflow recovery
- [x] Model-controlled command timeouts
- [ ] /compact, optional threshold compaction and recoverable full history
- [x] /context and model-visible resource meter with provider usage and elapsed time
- [x] /status and /usage with request timings and historical totals
- [x] /clear and persistent prompt recall
- [ ] /copy, /export and input history search
- [ ] /diff and /review
- [ ] Checkpoints and /undo that preserve pre-existing changes
- [x] Background servers, watchers and /jobs management
- [x] Tab to queue prompts and Enter to redirect a running task
- [ ] Retry transient failures and display rate-limit countdowns
- [ ] Discover applicable AGENTS.md instructions
- [ ] Image attachments, clipboard images and vision capability checks

## P2 · Integrations

Keep the [mini-swe-agent](https://github.com/SWE-agent/mini-swe-agent) baseline measurable.

- [ ] /init and on-demand /skills discovery
- [ ] /config, /doctor and /update
- [ ] /login, /logout and native provider protocols
- [ ] Web search and URL reading
- [ ] Optional MCP and lifecycle hooks
- [ ] Subagents and isolated Git worktrees
- [ ] JSON event streaming for CI and ACP editor integration
- [ ] Themes and accessible keybinding customization

## P3 · Evaluate before committing

- [ ] Browser automation
- [ ] Multi-agent orchestration
- [ ] Repository embeddings and persistent semantic memory
- [ ] Remote workers and scheduled tasks
- [ ] Plugin marketplace
