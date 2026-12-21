mod dashboard;
mod editor;
mod interview;
mod plans;
mod sound;
use super::*;
mod catalog;
mod picker;
use crossterm::{
    event::{self, KeyCode as K, KeyModifiers as M},
    terminal::*,
};
use ratatui::{
    prelude::*,
    widgets::{Paragraph, Wrap},
};
use std::{
    io::stdout,
    time::{Duration, Instant},
};
fn image_labels(count: usize) -> String {
    (1..=count).map(|i| format!("[Image {i}] ")).collect()
}
fn queue_preview(message: &str, width: usize) -> String {
    let mut text = String::new();
    let mut used = 0;
    for c in message.chars() {
        let c = if c.is_control() { ' ' } else { c };
        used += unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
        if used > width {
            if width > 0 {
                while text.width() >= width {
                    text.pop();
                }
                text.push('…');
            }
            break;
        }
        text.push(c);
    }
    text
}

#[test]
fn queue_preview_fits_terminal_cells() {
    assert_eq!(queue_preview("a\nb", 3), "a b");
    assert_eq!(queue_preview("猫猫猫", 4), "猫…");
    assert_eq!(queue_preview("hello", 0), "");
}

fn clears_line(k: event::KeyEvent) -> bool {
    match k.code {
        K::Char('u') => k.modifiers.contains(M::CONTROL),
        K::Backspace => k.modifiers.intersects(M::SUPER | M::META),
        _ => false,
    }
}

const COMMANDS: [(&str, &str); 18] = [
    ("/model", "List models or switch model"),
    ("/resume", "Search project sessions"),
    ("/new", "Start fresh"),
    ("/clear", "Start fresh and clear the screen"),
    ("/rename", "Rename session · /rename <name>"),
    ("/fork", "Branch this session"),
    ("/context", "Inspect working history"),
    ("/status", "Session, model and workspace"),
    ("/usage", "Tokens, cost and latency"),
    ("/jobs", "List jobs, inspect id or stop id"),
    ("/grill-me", "Interview · Shift+Tab cycles modes"),
    ("/plans", "Browse saved plans"),
    ("/implement", "Run the reviewed plan"),
    ("/sound", "Configure sound effects"),
    ("/effort", "Show or change reasoning effort"),
    ("/image", "Attach image · /image PATH or Ctrl+V"),
    ("/skills", "List skills or run /skills NAME TASK"),
    ("/key", "Save key · /key <provider or URL> [label]"),
];
fn suggestions(input: &str) -> Vec<(&'static str, &'static str)> {
    if !input.starts_with('/') || input.contains(char::is_whitespace) {
        return vec![];
    }
    let query = input.to_ascii_lowercase();
    COMMANDS
        .into_iter()
        .filter(|(name, _)| name.starts_with(&query))
        .collect()
}
struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = crossterm::execute!(
            stdout(),
            event::PopKeyboardEnhancementFlags,
            event::DisableBracketedPaste,
            crossterm::cursor::Show
        );
        println!();
    }
}
fn prompt_key(
    term: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    opt: &mut Options,
) -> Result<()> {
    use event::Event as Input;
    let mut key = String::new();
    loop {
        term.draw(|f| {
            let lines = vec![
                Line::from(" shaw · Enter API key").bold(),
                Line::from(format!(" {}", clean(&opt.base_url))),
                Line::from(if key.is_empty() {
                    " ┃ Paste key here"
                } else {
                    " ┃ ••••••••"
                }),
                Line::default(),
                Line::from(" Local file · Enter to save · Esc to cancel").dim(),
            ];
            f.render_widget(Paragraph::new(lines), f.area());
        })?;
        match event::read()? {
            Input::Paste(text) => key.push_str(text.trim()),
            Input::Key(k) => match k.code {
                K::Esc => return Ok(()),
                K::Char('c' | 'd') if k.modifiers.contains(M::CONTROL) => return Ok(()),
                _ if clears_line(k) => key.clear(),
                K::Backspace => {
                    key.pop();
                }
                K::Char(c) => key.push(c),
                K::Enter
                    if !key.trim().is_empty()
                        && key.trim().bytes().all(|b| b.is_ascii_graphic()) =>
                {
                    credentials::save(&opt.profile, key.trim())?;
                    opt.key = key.trim().to_owned();
                    opt.catalog = Default::default();
                    return Ok(());
                }
                K::Enter => key.clear(),
                _ => {}
            },
            _ => {}
        }
    }
}
fn composer(height: u16) -> Result<Terminal<CrosstermBackend<std::io::Stdout>>> {
    Ok(Terminal::with_options(
        CrosstermBackend::new(stdout()),
        ratatui::TerminalOptions {
            viewport: ratatui::Viewport::Inline(height),
        },
    )?)
}
pub async fn run(mut opt: Options, mut history: Vec<Value>, mut input: String) -> Result<()> {
    enable_raw_mode()?;
    let _restore = Restore;
    crossterm::execute!(
        stdout(),
        event::EnableBracketedPaste,
        event::PushKeyboardEnhancementFlags(
            event::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
        )
    )?;
    let mut editor = editor::Editor::default();
    let mut height = 6;
    let mut term = composer(height)?;
    let mut sounds = sound::load();
    sound::play(sounds, "bloom");
    let mut plan: Option<plans::Plan> = None;
    let mut preview = false;
    let mut shell_task = false;
    let mut catalog = catalog::Catalog::new(&opt)?;
    let mut initialized = opt.session.id != 0;
    let mut prompts = if initialized {
        opt.session.prompts(&opt.profile)?
    } else {
        vec![]
    };
    let mut position = prompts.len();
    let mut draft = String::new();
    let start = Instant::now();

    let mut pending = if opt.session.id != 0 {
        format!("Resumed #{} · {}\n", opt.session.id, opt.session.name()?)
    } else {
        String::new()
    };
    let mut selected: usize = 0;
    let mut tokens = if initialized { opt.session.total()? } else { 0 };
    let motion = std::env::var_os("NO_MOTION").is_none();
    let mut animated = motion;
    let timer = std::cell::Cell::new(start);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let emit = |e| {
        let _ = tx.send(e);
    };
    type Task<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<Value>>> + 'a>>;
    let mut images = image::Images::default();
    let mut queue = std::collections::VecDeque::<(String, image::Images)>::new();
    let mut paused = false;
    let mut immediate = None;
    let mut interrupt: Option<tokio::sync::oneshot::Sender<()>> = None;
    let mut task: Option<Task<'_>> = None;
    loop {
        catalog.update(&mut opt);
        while let Ok(e) = rx.try_recv() {
            match e {
                Event::Model(id) => opt.model = id,
                Event::Usage(n) => tokens += n,
                Event::Text(t) => pending.push_str(&clean(&t)),
                Event::Command(c) => pending.push_str(&format!("\n$ {}\n", clean(&c))),
            }
        }
        let busy = task.is_some();
        let size = term.size()?;
        let width = size.width.max(1);
        let limit = (size.height / 3).clamp(1, 8) as usize;
        let menu = if busy { vec![] } else { suggestions(&input) };
        let palette = !menu.is_empty();
        let available = width.saturating_sub(5).max(1) as usize;
        let mut badge = String::new();
        if !images.empty() && !input.starts_with('!') && !palette {
            badge = image_labels(images.count());
            if badge.len() >= available {
                badge = format!("[{} img] ", images.count());
            }
            if badge.len() >= available {
                badge.clear();
            }
        }
        let view = editor.view(&input, available, limit, badge.len());
        let desired = if preview || palette {
            6
        } else {
            5 + view.rows.len() as u16
        };
        if desired != height {
            term.clear()?;
            height = desired;
            term = composer(height)?;
        }
        while let Some(i) = pending.find('\n') {
            let line: String = pending.drain(..=i).collect();
            let p = Paragraph::new(line.trim_end()).wrap(Wrap { trim: false });
            let height = (line.width() / width as usize + 1).min(65535) as u16;
            term.insert_before(height, |buf| p.render(buf.area, buf))?;
        }
        let logo = if animated {
            ["shaw", "sh w", "s  w", "s w", "sw"]
                [(start.elapsed().as_millis() / 85).min(4) as usize]
        } else {
            "sw"
        };
        selected = selected.min(menu.len().saturating_sub(1));
        term.draw(|f| {
            let a = f.area();
            let (label, mark, color) = if input.starts_with('!') {
                ("shell", "!", Color::LightRed)
            } else {
                match opt.mode {
                    Mode::Normal => ("ready", "┃", Color::Reset),
                    Mode::Grill => ("grill-me", "?", Color::Yellow),
                    Mode::Plan => ("plan", "◇", Color::LightBlue),
                }
            };
            let accent = if std::env::var_os("NO_COLOR").is_some() {
                Color::Reset
            } else {
                color
            };
            let rule = if mark == "┃" {
                String::new()
            } else {
                "─".repeat(a.width as usize)
            };
            let activity;
            let status = if input.starts_with('!') {
                "shell"
            } else if busy {
                activity = working(
                    timer.get().elapsed(),
                    motion,
                    if shell_task {
                        "shell"
                    } else if opt.mode == Mode::Normal {
                        "working"
                    } else {
                        label
                    },
                );
                &activity
            } else {
                label
            };

            let x = view.x;
            let mut lines = if preview {
                vec![
                    Line::default(),
                    Line::from(format!(" › {}", plan.as_ref().unwrap().name)).light_blue(),
                    Line::from(" Enter to view · Esc to dismiss").dim(),
                ]
            } else if palette {
                let mut rows = vec![Line::from(vec![
                    Span::styled(" › ", Style::default().fg(Color::LightBlue)),
                    Span::raw(view.rows[view.y].clone()),
                ])];
                for (i, (name, description)) in menu
                    .iter()
                    .enumerate()
                    .skip((selected + 1).saturating_sub(5))
                    .take(5)
                {
                    let label = if i == selected {
                        format!(" › {name:<12}").light_blue().bold()
                    } else {
                        format!("   {name:<12}").into()
                    };
                    rows.push(Line::from(vec![label, Span::raw(*description).dim()]));
                }
                rows
            } else {
                vec![
                    Line::default(),
                    Line::from(format!(" {logo}  ·  {status}"))
                        .bold()
                        .fg(accent),
                    Line::from(rule.clone()).fg(accent),
                    Line::default(),
                    if busy || paused || !queue.is_empty() {
                        Line::from(format!(
                            " {}{} queued · {}",
                            if paused { "paused · " } else { "" },
                            queue.len(),
                            if busy || !input.is_empty() {
                                "Enter send now · Tab queue · ↑ edit"
                            } else {
                                "↑ edit · Tab resume"
                            }
                        ))
                        .dim()
                    } else {
                        Line::from(rule).fg(accent)
                    },
                    Line::from(format!(
                        " {}{} · {tokens} tokens",
                        if opt.model.is_empty() {
                            "auto"
                        } else {
                            &opt.model
                        },
                        opt.effort
                            .as_ref()
                            .map(|v| format!(" · {v}"))
                            .unwrap_or_default()
                    ))
                    .dim(),
                ]
            };
            if !preview && !palette && !queue.is_empty() {
                // Keep the input on row three even as the queue grows.
                let first = queue.len().saturating_sub(2);
                let count = queue.len() - first;
                if count == 2 {
                    lines.swap(0, 1);
                }
                for (i, (message, attached)) in queue.iter().enumerate().skip(first) {
                    let pointer = if i + 1 == queue.len() { "↑" } else { " " };
                    let mut prefix = format!(" {pointer} {}. ", i + 1);
                    if !attached.empty() {
                        prefix.push_str(&format!("[{} img] ", attached.count()));
                    }
                    let available = (a.width as usize).saturating_sub(prefix.width());
                    lines[3 - count + i - first] = Line::from(vec![
                        prefix.fg(accent),
                        queue_preview(message, available).dim(),
                    ]);
                }
            }
            let cursor_y = if palette { 0 } else { 3 + view.y as u16 };
            if !preview && !palette {
                let rows = view.rows.iter().enumerate().map(|(i, text)| {
                    let pointer = if i == 0 && view.top > 0 {
                        "↑"
                    } else if i + 1 == view.rows.len() && view.top + i + 1 < view.total {
                        "↓"
                    } else {
                        mark
                    };
                    let mut parts = vec![format!(" {pointer} ").fg(accent).bold()];
                    if view.top + i == 0 && !badge.is_empty() {
                        parts.push(badge.as_str().fg(accent).bold());
                    }
                    if busy && input.is_empty() && images.empty() {
                        let tail: String = pending.chars().rev().take(available).collect();
                        parts.push(tail.chars().rev().collect::<String>().into());
                    } else {
                        parts.push(Span::raw(text.as_str()));
                    }
                    Line::from(parts)
                });
                lines.splice(3..4, rows);
            }
            f.render_widget(Paragraph::new(lines), a);
            if !preview
                && (!busy || !input.is_empty() || !images.empty())
                && a.width > 4
                && cursor_y < a.height
            {
                f.set_cursor_position((a.x + (3 + x as u16).min(a.width - 1), a.y + cursor_y))
            }
        })?;
        let dispatch = !busy && !preview && !paused && !queue.is_empty();
        let menu = if dispatch { vec![] } else { menu };
        let mut saved_input = None;
        if dispatch || event::poll(Duration::ZERO)? {
            let key = if dispatch {
                let (queued, media) = queue.pop_front().unwrap();
                saved_input = Some((
                    std::mem::replace(&mut input, queued),
                    std::mem::replace(&mut images, media),
                ));
                event::Event::Key(event::KeyEvent::new(K::Enter, M::NONE))
            } else {
                event::read()?
            };
            if let event::Event::Paste(text) = &key {
                if !preview {
                    let pasted = clean(&text.replace("\r\n", "\n").replace('\r', "\n"));
                    editor.insert(&mut input, &pasted);
                    animated = false;
                    selected = 0;
                }
                continue;
            }
            if let event::Event::Key(k) = key {
                animated = false;
                if !initialized && matches!(k.code, K::Enter | K::Up) {
                    opt.session = Session::open()?;
                    prompts = opt.session.prompts(&opt.profile)?;
                    position = prompts.len();
                    initialized = true;
                }
                if preview {
                    match k.code {
                        K::Enter => {
                            plans::view(plan.as_mut().unwrap())?;
                            preview = false
                        }
                        K::Esc => {
                            preview = false;
                            if opt.mode == Mode::Plan {
                                opt.mode = Mode::Normal
                            }
                        }
                        _ => {}
                    }
                    continue;
                }
                if !busy {
                    match k.code {
                        K::Char('/') if input.is_empty() => sound::play(sounds, "toggle"),
                        _ if clears_line(k) && !input.is_empty() => sound::play(sounds, "release"),
                        K::BackTab if !input.starts_with('!') => {
                            opt.mode = match opt.mode {
                                Mode::Normal => Mode::Plan,
                                Mode::Plan => Mode::Grill,
                                Mode::Grill => Mode::Normal,
                            };
                            sound::play(sounds, "click");
                            continue;
                        }
                        _ => {}
                    }
                }
                let paste_image = k.code == K::Char('v') && k.modifiers.contains(M::CONTROL);
                let image_command = k.code == K::Enter
                    && k.modifiers.is_empty()
                    && (input == "/image"
                        || input.starts_with("/image ")
                        || menu.get(selected).is_some_and(|c| c.0 == "/image"));
                if paste_image || image_command {
                    let path = if paste_image {
                        ""
                    } else {
                        input.strip_prefix("/image").unwrap_or("").trim()
                    };
                    if path == "clear" {
                        images = image::Images::default();
                    } else if let Err(e) = images.attach((!path.is_empty()).then_some(path)).await {
                        pending.push_str(&format!("Image: {e}\n"));
                    }
                    if image_command {
                        input.clear();
                        editor.end();
                    }
                    continue;
                }
                if editor.key(&mut input, k) {
                    selected = 0;
                    continue;
                }
                if !dispatch {
                    editor.end();
                }
                match k.code {
                    K::Char('c' | 'd') if k.modifiers.contains(M::CONTROL) => return Ok(()),
                    K::Esc if busy => {
                        sound::play(sounds, "press");
                        if !shell_task {
                            opt.session.cancel()?;
                        }
                        paused = !queue.is_empty();
                        interrupt = None;
                        task = None;
                        pending.push_str("\nCancelled\n");
                    }
                    K::Up if input.is_empty() && images.empty() && !queue.is_empty() => {
                        (input, images) = queue.pop_back().unwrap();
                        position = prompts.len();
                    }
                    K::Tab if paused && !busy && input.is_empty() => paused = false,
                    K::Enter | K::Tab
                        if busy || (paused && k.code == K::Tab && menu.is_empty()) =>
                    {
                        if input.trim().is_empty() {
                            continue;
                        }
                        if input.trim_start().starts_with(['/', '!']) {
                            pending.push_str("\nLocal commands must wait for the current turn.\n");
                            continue;
                        }
                        if k.code == K::Tab {
                            queue.push_back((
                                std::mem::take(&mut input),
                                std::mem::take(&mut images),
                            ));
                        } else if shell_task {
                            task = None;
                            queue.push_front((
                                std::mem::take(&mut input),
                                std::mem::take(&mut images),
                            ));
                            paused = false;
                        } else if let Some(tx) = interrupt.take() {
                            immediate =
                                Some((std::mem::take(&mut input), std::mem::take(&mut images)));
                            let _ = tx.send(());
                        }
                    }
                    K::Esc if input.starts_with(['/', '!']) => input.clear(),
                    K::Esc if opt.mode != Mode::Normal => {
                        opt.mode = Mode::Normal;
                        sound::play(sounds, "press");
                    }
                    K::Down if !menu.is_empty() => selected = (selected + 1) % menu.len(),
                    K::Up if !menu.is_empty() => {
                        selected = (selected + menu.len() - 1) % menu.len()
                    }
                    K::Up if position > 0 => {
                        if position == prompts.len() {
                            draft = input.clone()
                        }
                        position -= 1;
                        input = prompts[position].clone();
                    }
                    K::Down if position < prompts.len() => {
                        position += 1;
                        input = prompts.get(position).unwrap_or(&draft).clone();
                    }
                    K::Tab if !menu.is_empty() => input = format!("{} ", menu[selected].0),
                    _ if clears_line(k) => input.clear(),
                    K::Enter if !input.trim().is_empty() => {
                        if input == "/plan" || input.starts_with("/plan ") {
                            pending.push_str("Cycle to plan mode with Shift+Tab.\n");
                            input = input[5..].trim_start().to_owned();
                            continue;
                        }
                        if !menu.is_empty() {
                            input = menu[selected].0.to_owned();
                            selected = 0;
                        }
                        let mut implementing = false;
                        if input == "/implement" {
                            if !plan.as_ref().is_some_and(|p| p.reviewed) {
                                pending.push_str("Review a plan with /plans first.\n");
                                input.clear();
                                continue;
                            }
                            implementing = true;
                        } else if input.trim().starts_with('/')
                            && !input.trim_end().starts_with("/skills ")
                        {
                            let mut words = input.split_whitespace();
                            match words.next().unwrap() {
                                cmd @ ("/new" | "/clear") => {
                                    history.truncate(1);
                                    opt.session.reset();
                                    queue.clear();
                                    images = image::Images::default();
                                    paused = false;
                                    opt.meter = Default::default();
                                    opt.mode = Mode::Normal;
                                    plan = None;
                                    tokens = 0;
                                    if cmd == "/clear" {
                                        pending.clear();
                                        crossterm::execute!(
                                            stdout(),
                                            Clear(ClearType::All),
                                            Clear(ClearType::Purge),
                                            crossterm::cursor::MoveTo(0, 0)
                                        )?;
                                        term = composer(height)?;
                                    }
                                    pending.push_str("New session\n");
                                }
                                "/rename" => {
                                    let title = words.collect::<Vec<_>>().join(" ");
                                    match opt.session.rename(&title) {
                                        Ok(()) => pending.push_str("Renamed session\n"),
                                        Err(e) => pending.push_str(&format!("{e}\n")),
                                    }
                                }
                                "/fork" => {
                                    let title = words.collect::<Vec<_>>().join(" ");
                                    let title = if title.is_empty() {
                                        format!("Fork of {}", opt.session.name()?)
                                    } else {
                                        title
                                    };
                                    Session::create(&mut opt, &history, &title)?;
                                    tokens = 0;
                                    pending.push_str(&format!("Forked into #{}\n", opt.session.id));
                                }
                                "/resume" => {
                                    let list = opt.session.list(&opt.profile)?;
                                    let names = list
                                        .iter()
                                        .map(|(_, name)| name.clone())
                                        .collect::<Vec<_>>();
                                    if names.is_empty() {
                                        pending
                                            .push_str("No sessions in this project and account\n")
                                    } else if let Some(i) =
                                        plans::choose("Resume session", &names, true)?
                                    {
                                        let r = Session::resume(&mut opt, list[i].0, &history[0])?;
                                        queue.clear();
                                        images = image::Images::default();
                                        paused = false;
                                        history = r.history;
                                        input = r.draft;
                                        opt.mode = r.mode;
                                        plan = None;
                                        tokens = opt.session.total()?;
                                        pending.push_str(&format!("Resumed {}\n", names[i]));
                                        continue;
                                    }
                                }
                                "/grill-me" => {
                                    opt.mode = if opt.mode == Mode::Grill {
                                        Mode::Normal
                                    } else {
                                        Mode::Grill
                                    };
                                    sound::play(sounds, "click");
                                }
                                cmd @ ("/status" | "/usage" | "/context") => {
                                    dashboard::open(cmd, &opt, &history)?
                                }
                                "/jobs" => {
                                    pending.push_str(&format!(
                                        "{}\n",
                                        clean(&opt.jobs.show(
                                            None,
                                            input.trim().strip_prefix("/jobs").unwrap()
                                        ))
                                    ))
                                }
                                "/skills" => match project::skills() {
                                    Ok(list) if list.is_empty() => {
                                        pending.push_str("No skills found in .agents/skills.\n")
                                    }
                                    Ok(list) => {
                                        pending.push_str("Use /skills NAME TASK\n");
                                        for (name, path) in list {
                                            pending.push_str(&format!(
                                                "  {name}  ·  {}\n",
                                                clean(&path.display().to_string())
                                            ));
                                        }
                                    }
                                    Err(e) => pending.push_str(&format!("{e}\n")),
                                },
                                "/sound" => {
                                    sound::select(&mut sounds)?;
                                    sound::play(sounds, "click");
                                }
                                "/plans" => match plans::browse() {
                                    Ok(Some(mut p)) => {
                                        plans::view(&mut p)?;
                                        plan = Some(p);
                                        opt.mode = Mode::Plan;
                                    }
                                    Ok(None) => {}
                                    Err(e) => pending.push_str(&format!("{e}\n")),
                                },
                                "/key" => {
                                    let mut account = opt.clone();
                                    if let Some(url) = words.next() {
                                        let name = words.next().unwrap_or("");
                                        if words.next().is_some()
                                            || !name.chars().all(|c| {
                                                c.is_ascii_alphanumeric() || c == '-' || c == '_'
                                            })
                                        {
                                            pending.push_str(
                                                "Usage: /key <provider or URL> [label]\n",
                                            );
                                            input.clear();
                                            continue;
                                        }
                                        account.base_url = match credentials::endpoint(url) {
                                            Ok(url) => url,
                                            Err(e) => {
                                                pending.push_str(&format!("{e}\n"));
                                                input.clear();
                                                continue;
                                            }
                                        };
                                        account.profile = if name.is_empty() {
                                            account.base_url.clone()
                                        } else {
                                            format!("{} {name}", account.base_url)
                                        };
                                    }
                                    account.key.clear();
                                    prompt_key(&mut term, &mut account)?;
                                    if !account.key.is_empty() {
                                        if account.profile != opt.profile {
                                            account.model.clear();
                                            account.effort =
                                                provider::initial_effort(&account.base_url);
                                            plan = None;
                                            opt.meter = Default::default();
                                            history.truncate(1);
                                            opt.session.reset();
                                            queue.clear();
                                            images = image::Images::default();
                                            paused = false;
                                            tokens = 0;
                                            draft.clear();
                                        }
                                        account.session = opt.session.clone();
                                        prompts = account.session.prompts(&account.profile)?;
                                        position = prompts.len();
                                        account.meter = opt.meter.clone();
                                        opt = account;
                                        catalog.refresh(&opt);
                                        pending.push_str(&format!(
                                            "Saved key for {}\n",
                                            catalog::label(&opt.profile)
                                        ));
                                    }
                                }
                                cmd @ ("/model" | "/effort") => {
                                    let effort = cmd == "/effort";
                                    match (words.next(), words.next()) {
                                        (None, _) => {
                                            let previous = opt.profile.clone();
                                            let result =
                                                picker::open(&mut catalog, &mut opt, effort)
                                                    .await?;
                                            if result.is_some() {
                                                sound::play(sounds, "click");
                                            }
                                            if !effort && result.is_some() {
                                                remember(&opt, &mut pending);
                                            }
                                            let result =
                                                result.unwrap_or_else(|| "Cancelled".into());
                                            if previous != opt.profile {
                                                plan = None;
                                                opt.meter = Default::default();
                                                history.truncate(1);
                                                opt.session.reset();
                                                queue.clear();
                                                images = image::Images::default();
                                                paused = false;
                                                tokens = 0;
                                                prompts = opt.session.prompts(&opt.profile)?;
                                                position = prompts.len();
                                                draft.clear();
                                            }
                                            pending.push_str(&format!("› {cmd}\n  └ {result}\n"));
                                        }
                                        (Some(value), None) => {
                                            if effort {
                                                if value == "default" {
                                                    pending.push_str(
                                                        "Choose an explicit level with /effort.\n",
                                                    );
                                                    input.clear();
                                                    continue;
                                                }
                                                opt.effort = Some(value.to_owned());
                                            } else if opt.model != value {
                                                opt.model = value.to_owned();
                                                opt.effort =
                                                    provider::initial_effort(&opt.base_url);
                                            }
                                            if !effort {
                                                remember(&opt, &mut pending);
                                            }
                                            pending.push_str(&format!("{cmd}: {value}\n"));
                                        }
                                        _ => pending.push_str(&format!("Usage: {cmd} <value>\n")),
                                    }
                                }
                                _ => pending.push_str("Unknown command. Type / for commands.\n"),
                            }
                            input.clear();
                            continue;
                        }
                        let shell_mode = input.starts_with('!');
                        if shell_mode && input[1..].trim().is_empty() {
                            continue;
                        }
                        if !shell_mode
                            && (!images.empty() || opt.mode != Mode::Normal || !greeting(&input))
                            && opt.key.is_empty()
                        {
                            prompt_key(&mut term, &mut opt)?;
                            catalog.refresh(&opt);
                            if opt.key.is_empty() {
                                continue;
                            }
                        }
                        if !shell_mode
                            && !images.empty()
                            && opt.catalog.get().is_some_and(|models| {
                                models
                                    .iter()
                                    .any(|m| m.id == opt.model && m.vision == Some(false))
                            })
                        {
                            pending.push_str("This model does not accept images. Choose another with /model or use /image clear.\n");
                            if let Some(draft) = saved_input {
                                queue.push_front((input, images));
                                (input, images) = draft;
                                paused = true;
                            }
                            continue;
                        }
                        if prompts.last() != Some(&input) {
                            prompts.push(input.clone())
                        }
                        position = prompts.len();
                        timer.set(Instant::now());
                        shell_task = shell_mode;
                        if shell_mode {
                            let cmd = std::mem::take(&mut input)[1..].trim().to_owned();
                            if cmd == "clear" {
                                pending.clear();
                                crossterm::execute!(
                                    stdout(),
                                    Clear(ClearType::All),
                                    Clear(ClearType::Purge),
                                    crossterm::cursor::MoveTo(0, 0)
                                )?;
                                term = composer(height)?;
                                continue;
                            }
                            pending.push_str(&format!("$ {cmd}\n"));
                            let h = history.clone();
                            let output = &emit;
                            task = Some(Box::pin(async move {
                                output(Event::Text(shell::run(&cmd).await?));
                                Ok(h)
                            }));
                            continue;
                        }
                        let badge = image_labels(images.count());
                        if input.len() > 1024 || input.lines().count() > 6 {
                            pending.push_str(&format!(
                                "\n› {badge}{} … ({} lines, {} bytes)\n",
                                queue_preview(&input, 60),
                                input.lines().count(),
                                input.len()
                            ));
                        } else {
                            pending.push_str(&format!("\n› {badge}{input}\n"));
                        }
                        Session::begin(&mut opt, &history, &input)?;
                        let mut h = history.clone();
                        let mut request = std::mem::take(&mut input);
                        if implementing {
                            opt.mode = Mode::Normal;
                            request = format!(
                                "Implement this reviewed plan:\n{}",
                                plan.as_ref().unwrap().text
                            )
                        } else if opt.mode == Mode::Plan {
                            if let Some(p) = &plan {
                                if !h.iter().any(|m| m["content"] == p.text) {
                                    request = format!(
                                        "Selected plan for reference:\n{}\n\nRequest: {request}",
                                        p.text
                                    )
                                }
                            }
                        }
                        h.push(json!({"role":"user","content":request}));
                        let output = &emit;
                        let mut opt = opt.clone();
                        opt.images = std::mem::take(&mut images);
                        let (tx, stop) = tokio::sync::oneshot::channel();
                        interrupt = Some(tx);
                        let clock = &timer;
                        task = Some(Box::pin(async move {
                            let forward = |event| {
                                if opt.mode == Mode::Normal
                                    || matches!(event, Event::Usage(_) | Event::Model(_))
                                {
                                    output(event)
                                }
                            };
                            tokio::select! {
                            biased;
                            _=stop=>seal_interrupted(&mut h),
                            result=interview::run(&opt,&mut h,&forward,clock)=>result?,
                            }
                            Ok(h)
                        }));
                    }
                    _ => {}
                }
            }
            if let Some(draft) = saved_input {
                (input, images) = draft
            }
            if immediate.is_none() {
                continue;
            }
        }
        let delay = tokio::time::sleep(Duration::from_millis(
            if busy || start.elapsed().as_secs() < 1 {
                20
            } else {
                40
            },
        ));
        if let Some(t) = &mut task {
            tokio::select! {res=t=>{
            while let Ok(e)=rx.try_recv(){match e{Event::Text(s)=>pending.push_str(&clean(&s)),Event::Model(id)=>opt.model=id,Event::Usage(n)=>tokens+=n,Event::Command(c)=>pending.push_str(&format!("\n$ {}\n",clean(&c)))}}
            task=None;
            interrupt=None;
            if let Some(next)=immediate.take(){
                let mut h=res?;
                h[0]=history[0].clone();
                history=h;
                Session::finish(&opt,&history)?;
                pending.push_str("\nRedirected\n");
                queue.push_front(next);
                paused=false;
                continue;
            }
            let success=res.is_ok();
            finish(res,&mut history,&mut pending,&mut input,&mut plan,&mut preview,if shell_task{Mode::Normal}else{opt.mode},sounds)?;
            if !success { paused = !queue.is_empty() }
            if success && !shell_task{Session::finish(&opt,&history)?}
            pending.push('\n');
            },_=delay=>{}}
        } else {
            delay.await
        }
    }
}
use unicode_width::UnicodeWidthStr;

#[test]
fn clear_shortcuts() {
    use event::KeyEvent;
    for modifier in [M::SUPER, M::META] {
        assert!(clears_line(KeyEvent::new(K::Backspace, modifier)));
    }
    assert!(clears_line(KeyEvent::new(K::Char('u'), M::CONTROL)));
    assert!(!clears_line(KeyEvent::new(K::Backspace, M::NONE)));
}

#[test]
fn slash_suggestions() {
    assert_eq!(suggestions("/").len(), COMMANDS.len());
    assert_eq!(suggestions("/mo")[0].0, "/model");
    assert!(suggestions("/model example").is_empty());
    assert!(suggestions("hello").is_empty());
}

fn remember(opt: &Options, pending: &mut String) {
    if let Err(err) = credentials::remember_model(&opt.profile, &opt.model) {
        pending.push_str(&format!(
            "Model changed for this session only. Could not save selection: {err}\n"
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn finish(
    res: Result<Vec<Value>>,
    history: &mut Vec<Value>,
    pending: &mut String,
    input: &mut String,
    plan: &mut Option<plans::Plan>,
    preview: &mut bool,
    mode: Mode,
    sounds: usize,
) -> Result<()> {
    let mut h = match res {
        Ok(h) => h,
        Err(e) => {
            pending.push_str(&clean(&format!("\n{e:#}")));
            sound::play(sounds, "error");
            return Ok(());
        }
    };
    sound::play(sounds, "success");
    h[0] = history[0].clone();
    *history = h;
    if mode == Mode::Normal {
        return Ok(());
    }
    let text = clean(
        history
            .last()
            .and_then(|m| m["content"].as_str())
            .unwrap_or(""),
    );
    let text = text.trim();
    if let Some(q) = text.strip_prefix("QUESTION:").or_else(|| {
        (mode == Mode::Grill && !text.contains('\n') && text.ends_with('?')).then_some(text)
    }) {
        let question = q.split("OPTION:").next().unwrap().trim();
        pending.push_str(question);
        let mut options: Vec<_> = q.split("OPTION:").skip(1).map(choice_text).collect();
        if !options.is_empty() {
            options[0].push_str(" (recommended)");
            options.push("Type my own answer".into());
            if let Some(i) = plans::choose(question, &options, false)? {
                if i + 1 < options.len() {
                    *input = format!("Answer: {}", options[i].trim_end_matches(" (recommended)"))
                }
            }
        }
    } else {
        if text.is_empty() {
            pending.push_str("Empty plan response");
            return Ok(());
        }
        match plans::save(text) {
            Ok(p) => {
                pending.push_str(&format!("✓ {}", p.name));
                *plan = Some(p);
                *preview = true
            }
            Err(e) => pending.push_str(&format!("Cannot save plan: {e}")),
        }
    }
    Ok(())
}

fn choice_text(value: &str) -> String {
    let mut text = value.trim();
    const LABEL: &str = "(recommended)";
    while text.to_ascii_lowercase().ends_with(LABEL) {
        text = text[..text.len() - LABEL.len()].trim_end();
    }
    text.to_owned()
}

#[test]
fn normalize_recommendations() {
    assert_eq!(
        choice_text("Personal (Recommended) (recommended)"),
        "Personal"
    );
    assert_eq!(choice_text("Personal (optional)"), "Personal (optional)");
}

fn working(elapsed: Duration, motion: bool, label: &str) -> String {
    const SPINNER: [char; 4] = ['|', '/', '-', '\\'];
    let frame = if motion {
        SPINNER[(elapsed.as_millis() / 90 % SPINNER.len() as u128) as usize]
    } else {
        '·'
    };
    format!("{frame} {label} · {}s · Esc to cancel", elapsed.as_secs())
}
#[test]
fn progress_motion() {
    let frame = |ms, motion| working(Duration::from_millis(ms), motion, "working");
    assert_ne!(frame(0, true), frame(90, true));
    assert_eq!(frame(0, false), frame(90, false));
    assert!(frame(2300, true).contains("2s"));
}

// Close any in-flight tool group without claiming its side effects were rolled back.
fn seal_interrupted(messages: &mut Vec<Value>) {
    let start = messages
        .iter()
        .rposition(|m| m["role"] != "tool")
        .unwrap_or(0);
    let missing = messages[start]["tool_calls"]
        .as_array()
        .into_iter()
        .flatten()
        .skip(messages.len() - start - 1)
        .map(|c| c["id"].clone())
        .collect::<Vec<_>>();
    for id in missing {
        messages.push(json!({"role":"tool","tool_call_id":id,"content":"Interrupted or skipped. Check state before retrying."}))
    }
    messages.push(json!({"role":"assistant","content":"[Interrupted by user]"}));
}
