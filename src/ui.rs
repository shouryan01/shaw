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
fn clears_line(k: event::KeyEvent) -> bool {
    match k.code {
        K::Char('u') => k.modifiers.contains(M::CONTROL),
        K::Backspace => k.modifiers.intersects(M::SUPER | M::META),
        _ => false,
    }
}

const COMMANDS: [(&str, &str); 3] = [
    ("/effort", "Show or change reasoning effort"),
    ("/key", "Save key · /key <provider or URL> [label]"),
    ("/model", "List models or switch model"),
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
        let _ = crossterm::execute!(stdout(), crossterm::cursor::Show);
        println!();
    }
}
fn prompt_key(
    term: &mut Terminal<CrosstermBackend<std::io::Stdout>>,
    opt: &mut Options,
) -> Result<()> {
    use event::{DisableBracketedPaste, EnableBracketedPaste, Event as Input};
    struct PasteGuard;
    impl Drop for PasteGuard {
        fn drop(&mut self) {
            let _ = crossterm::execute!(stdout(), DisableBracketedPaste);
        }
    }
    crossterm::execute!(stdout(), EnableBracketedPaste)?;
    let _guard = PasteGuard;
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
pub async fn run(mut opt: Options, mut history: Vec<Value>) -> Result<()> {
    enable_raw_mode()?;
    let _restore = Restore;
    let mut term = Terminal::with_options(
        CrosstermBackend::new(stdout()),
        ratatui::TerminalOptions {
            viewport: ratatui::Viewport::Inline(6),
        },
    )?;
    let mut catalog = catalog::Catalog::new(&opt)?;
    let mut prompts = Vec::<String>::new();
    let mut position = 0usize;
    let mut draft = String::new();
    let start = Instant::now();
    let mut input = String::new();
    let mut pending = String::new();
    let mut selected: usize = 0;
    let mut tokens = 0;
    let mut animated = std::env::var_os("NO_MOTION").is_none();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let emit = |e| {
        let _ = tx.send(e);
    };
    type Task<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<Value>>> + 'a>>;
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
        let width = term.size()?.width.max(1);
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
        let menu = suggestions(&input);
        selected = selected.min(menu.len().saturating_sub(1));
        term.draw(|f| {
            let a = f.area();
            let status = if input.starts_with('!') {
                "shell"
            } else if busy {
                "working · esc cancels"
            } else {
                "ready"
            };

            let text = if busy { &pending } else { &input };
            let skip = text
                .width()
                .saturating_sub(a.width.saturating_sub(6) as usize);
            let tail: String = text.chars().skip(skip.min(text.chars().count())).collect();
            let palette = !menu.is_empty();
            let lines = if palette {
                let mut rows = vec![Line::from(vec![
                    Span::styled(" › ", Style::default().fg(Color::LightBlue)),
                    Span::raw(tail.clone()),
                ])];
                for (i, (name, description)) in menu.iter().enumerate() {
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
                    Line::from(format!(" {logo}  ·  {status}")).bold(),
                    Line::default(),
                    Line::from(format!(" ┃ {tail}")),
                    Line::default(),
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
            f.render_widget(Paragraph::new(lines), a);
            if !busy && a.width > 4 {
                f.set_cursor_position((
                    a.x + (3 + tail.width() as u16).min(a.width - 1),
                    a.y + if palette { 0 } else { 3 },
                ))
            }
        })?;
        if event::poll(Duration::ZERO)? {
            if let event::Event::Key(k) = event::read()? {
                animated = false;
                match k.code {
                    K::Char('c' | 'd') if k.modifiers.contains(M::CONTROL) => return Ok(()),
                    K::Esc if busy => {
                        task = None;
                        pending.push_str("\nCancelled\n");
                    }
                    _ if busy => {}
                    K::Esc if input.starts_with(['/', '!']) => input.clear(),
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
                    K::Char(c) => {
                        selected = 0;
                        input.push(c)
                    }
                    K::Backspace => {
                        selected = 0;
                        input.pop();
                    }
                    K::Enter if !input.trim().is_empty() => {
                        if !menu.is_empty() {
                            input = menu[selected].0.to_owned();
                            selected = 0;
                        }
                        if input.trim().starts_with('/') {
                            let mut words = input.split_whitespace();
                            match words.next().unwrap() {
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
                                            history.truncate(1);
                                        }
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
                                            if !effort && result.is_some() {
                                                remember(&opt, &mut pending);
                                            }
                                            let result =
                                                result.unwrap_or_else(|| "Cancelled".into());
                                            if previous != opt.profile {
                                                history.truncate(1);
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
                        if !shell_mode && !greeting(&input) && opt.key.is_empty() {
                            prompt_key(&mut term, &mut opt)?;
                            catalog.refresh(&opt);
                            if opt.key.is_empty() {
                                continue;
                            }
                        }
                        if prompts.last() != Some(&input) {
                            prompts.push(input.clone())
                        }
                        position = prompts.len();
                        if shell_mode {
                            let cmd = std::mem::take(&mut input)[1..].trim().to_owned();
                            pending.push_str(&format!("$ {cmd}\n"));
                            let h = history.clone();
                            let output = &emit;
                            task = Some(Box::pin(async move {
                                output(Event::Text(shell::run(&cmd).await?));
                                Ok(h)
                            }));
                            continue;
                        }
                        pending.push_str(&format!("\n› {input}\n"));
                        let mut h = history.clone();
                        h.push(json!({"role":"user","content":std::mem::take(&mut input)}));
                        let output = &emit;
                        let opt = opt.clone();
                        task = Some(Box::pin(async move {
                            agent(&opt, &mut h, output).await.map(|_| h)
                        }));
                    }
                    _ => {}
                }
            }
            continue;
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
            match res{Ok(h)=>history=h,Err(e)=>pending.push_str(&clean(&format!("\n{e:#}")))}
            pending.push('\n');task=None;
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
    assert_eq!(suggestions("/").len(), 3);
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
