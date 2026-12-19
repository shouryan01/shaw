use super::*;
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
                Line::from(if cfg!(target_os = "macos") {
                    " macOS Keychain · Enter to save · Esc to cancel"
                } else {
                    " Session only · Enter to use · Esc to cancel"
                })
                .dim(),
            ];
            f.render_widget(Paragraph::new(lines), f.area());
        })?;
        match event::read()? {
            Input::Paste(text) => key.push_str(text.trim()),
            Input::Key(k) => match k.code {
                K::Esc => return Ok(()),
                K::Char('c' | 'd') if k.modifiers.contains(M::CONTROL) => return Ok(()),
                K::Char('u') if k.modifiers.contains(M::CONTROL) => key.clear(),
                K::Backspace => {
                    key.pop();
                }
                K::Char(c) => key.push(c),
                K::Enter
                    if !key.trim().is_empty()
                        && key.trim().bytes().all(|b| b.is_ascii_graphic()) =>
                {
                    credentials::save(&opt.base_url, key.trim())?;
                    opt.key = key.trim().to_owned();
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
            viewport: ratatui::Viewport::Inline(5),
        },
    )?;
    if opt.key.is_empty() {
        prompt_key(&mut term, &mut opt)?;
        if opt.key.is_empty() {
            return Ok(());
        }
    }
    let start = Instant::now();
    let mut input = String::new();
    let mut pending = String::new();
    let mut tokens = 0;
    let mut animated = std::env::var_os("NO_MOTION").is_none();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let emit = |e| {
        let _ = tx.send(e);
    };
    type Task<'a> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Vec<Value>>> + 'a>>;
    let mut task: Option<Task<'_>> = None;
    loop {
        while let Ok(e) = rx.try_recv() {
            match e {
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
        term.draw(|f| {
            let a = f.area();
            let status = if busy {
                "working · esc cancels"
            } else {
                "ready · /help"
            };
            let mode = "host · no approvals";
            let text = if busy { &pending } else { &input };
            let skip = text
                .width()
                .saturating_sub(a.width.saturating_sub(6) as usize);
            let tail: String = text.chars().skip(skip.min(text.chars().count())).collect();
            f.render_widget(
                Paragraph::new(vec![
                    Line::from(format!(" {logo}  ·  {status}")).bold(),
                    Line::default(),
                    Line::from(format!(" ┃ {tail}")),
                    Line::default(),
                    Line::from(format!(
                        " {} · effort {} · {mode} · {tokens} tokens",
                        opt.model,
                        opt.effort.as_deref().unwrap_or("default")
                    ))
                    .dim(),
                ]),
                a,
            );
            if !busy && a.width > 4 {
                f.set_cursor_position((a.x + (3 + tail.width() as u16).min(a.width - 1), a.y + 2))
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
                    K::Char(c) => input.push(c),
                    K::Backspace => {
                        input.pop();
                    }
                    K::Enter if !input.trim().is_empty() => {
                        if input.trim().starts_with('/') {
                            let mut words = input.split_whitespace();
                            match words.next().unwrap() {
                                "/key" => prompt_key(&mut term, &mut opt)?,
cmd @ ("/model"|"/effort") => {
 let effort=cmd=="/effort";let cmd=if effort{"/effort"}else{"/model"};
 match (words.next(),words.next()){
 (None,_)=>{
 let current=if effort{opt.effort.as_deref().unwrap_or("default")}else{&opt.model};
 pending.push_str(&format!("{cmd}: {current}\n"));
 let output=&emit;
 let h=history.clone();
 let opt=opt.clone();
 task=Some(Box::pin(async move{
 let description=match provider::catalog(&opt).await{
 Ok(data)=>provider::describe(&data,&opt.model,effort),
 Err(e)=>format!("Catalog unavailable: {e}. Set manually with {cmd} <value>.")
 };
 output(Event::Text(description));
 Ok(h)
 }));
 }
 (Some(value),None)=>{
 if effort{opt.effort=(value!="default").then(||value.to_owned());}
 else if opt.model!=value{opt.model=value.to_owned();opt.effort=None;}
 pending.push_str(&format!("{cmd}: {value}\n"));
 }
 _=>pending.push_str(&format!("Usage: {cmd} <value>\n"))
 }
},
"/help" => pending.push_str("/model [id]      Show or change model\n/effort [level]  Show or change reasoning effort\n/key   Replace API key\n/help  Show commands\nEsc    Cancel turn\nCtrl+C Exit\n"),
                                _ => pending.push_str("Unknown command. Try /help.\n"),
                            }
                            input.clear();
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
            while let Ok(e)=rx.try_recv(){match e{Event::Text(s)=>pending.push_str(&clean(&s)),Event::Usage(n)=>tokens+=n,Event::Command(c)=>pending.push_str(&format!("\n$ {}\n",clean(&c)))}}
            match res{Ok(h)=>history=h,Err(e)=>pending.push_str(&clean(&format!("\n{e:#}")))}
            pending.push('\n');task=None;
            },_=delay=>{}}
        } else {
            delay.await
        }
    }
}
use unicode_width::UnicodeWidthStr;
