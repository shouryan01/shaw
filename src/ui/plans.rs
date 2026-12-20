use super::*;
use std::{
    fs,
    hash::{Hash, Hasher},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::PathBuf,
};
struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = crossterm::execute!(stdout(), LeaveAlternateScreen);
    }
}
fn screen() -> Result<(Screen, Terminal<CrosstermBackend<std::io::Stdout>>)> {
    crossterm::execute!(stdout(), EnterAlternateScreen)?;
    Ok((Screen, Terminal::new(CrosstermBackend::new(stdout()))?))
}
pub fn choose(title: &str, entries: &[String], search: bool) -> Result<Option<usize>> {
    let (_guard, mut term) = screen()?;
    let mut query = String::new();
    let mut pos: usize = 0;
    loop {
        let hits: Vec<_> = entries
            .iter()
            .enumerate()
            .filter(|(_, v)| v.to_lowercase().contains(&query.to_lowercase()))
            .collect();
        term.draw(|f| {
            let a = f.area();
            let mut rows = vec![
                Line::from(title).bold(),
                Line::from(if search {
                    format!(" Search: {query}")
                } else {
                    " ↑↓ select · Enter confirm · Esc cancel".into()
                })
                .dim(),
                Line::default(),
            ];
            let count = a.height.saturating_sub(3).max(1) as usize;
            for (i, (_, v)) in hits
                .iter()
                .enumerate()
                .skip((pos + 1).saturating_sub(count))
                .take(count)
            {
                rows.push(if pos == i {
                    Line::from(format!(" › {v}")).light_blue()
                } else {
                    Line::from(format!("   {v}"))
                });
            }
            f.render_widget(Paragraph::new(rows).wrap(Wrap { trim: false }), a);
        })?;
        if let event::Event::Key(k) = event::read()? {
            match k.code {
                K::Esc => return Ok(None),
                K::Enter => {
                    if let Some((i, _)) = hits.get(pos) {
                        return Ok(Some(*i));
                    }
                }
                K::Up => pos = pos.saturating_sub(1),
                K::Down if pos + 1 < hits.len() => pos += 1,
                K::Char('c') if k.modifiers.contains(M::CONTROL) => return Ok(None),
                K::Char(c) if search => {
                    query.push(c);
                    pos = 0
                }
                K::Backspace if search => {
                    query.pop();
                    pos = 0
                }
                _ => {}
            }
        }
    }
}
fn directory() -> Result<PathBuf> {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    std::env::current_dir()?.hash(&mut h);
    let dir = PathBuf::from(std::env::var_os("HOME").context("Missing HOME")?)
        .join(format!(".config/shaw/plans/{:016x}", h.finish()));
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)?;
    Ok(dir)
}
#[derive(Clone)]
pub struct Plan {
    pub name: String,
    pub text: String,
    pub reviewed: bool,
}
pub fn save(text: &str) -> Result<Plan> {
    let dir = directory()?;
    let slug = text
        .lines()
        .next()
        .unwrap_or("")
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|v| !v.is_empty())
        .take(8)
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    let slug = if slug.is_empty() {
        "plan"
    } else {
        &slug[..slug.len().min(90)]
    };
    for n in 1.. {
        let name = if n == 1 {
            format!("{slug}.md")
        } else {
            format!("{slug}-{n}.md")
        };
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dir.join(&name))
        {
            Ok(mut file) => {
                file.write_all(text.as_bytes())?;
                return Ok(Plan {
                    name,
                    text: text.into(),
                    reviewed: false,
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    unreachable!()
}
pub fn browse() -> Result<Option<Plan>> {
    let dir = directory()?;
    let mut names = vec![];
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_file() && name.ends_with(".md") && clean(&name) == name {
            names.push(name)
        }
    }
    names.sort();
    if names.is_empty() {
        bail!("No saved plans in this project")
    }
    let Some(i) = choose("Project plans", &names, true)? else {
        return Ok(None);
    };
    let name = names.remove(i);
    let text = clean(&fs::read_to_string(dir.join(&name))?);
    Ok(Some(Plan {
        name,
        text,
        reviewed: false,
    }))
}
pub fn view(plan: &mut Plan) -> Result<()> {
    let (_guard, mut term) = screen()?;
    let mut top: usize = 0;
    loop {
        let size = term.size()?;
        let page = size.height.saturating_sub(3).max(1) as usize;
        let mut lines = Vec::new();
        for line in plan.text.lines() {
            let mut row = String::new();
            let mut width = 0;
            for c in line.chars() {
                let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
                if width + w > size.width as usize {
                    lines.push(Line::from(std::mem::take(&mut row)));
                    width = 0
                }
                row.push(c);
                width += w;
            }
            lines.push(if line.starts_with('#') {
                Line::from(row).light_blue().bold()
            } else {
                Line::from(row)
            });
        }
        let end = lines.len().saturating_sub(page);
        top = top.min(end);
        term.draw(|f| {
            let mut rows = vec![
                Line::from(format!("{}   {}/{}", plan.name, top + 1, end + 1)).bold(),
                Line::default(),
            ];
            rows.extend(lines.into_iter().skip(top).take(page));
            rows.push(Line::from(" ↑↓ scroll · PgUp/PgDn · Home/End · Esc return").dim());
            f.render_widget(Paragraph::new(rows), f.area());
        })?;
        if let event::Event::Key(k) = event::read()? {
            match k.code {
                K::Esc => {
                    plan.reviewed = true;
                    return Ok(());
                }
                K::Up => top = top.saturating_sub(1),
                K::Down => top += 1,
                K::PageDown => top += page,
                K::PageUp => top = top.saturating_sub(page),
                K::Home => top = 0,
                K::End => top = end,
                _ => {}
            }
        }
    }
}

pub fn custom_answer(title: &str) -> Result<Option<String>> {
    let (_guard, mut term) = screen()?;
    let mut answer = String::new();
    loop {
        term.draw(|f| {
            let lines = vec![
                Line::from(title).bold(),
                Line::from(" Enter submit · Esc back").dim(),
                Line::default(),
                Line::from(format!(" › {answer}▏")),
            ];
            f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), f.area());
        })?;
        if let event::Event::Key(k) = event::read()? {
            match k.code {
                K::Esc => return Ok(None),
                K::Enter if !answer.trim().is_empty() => return Ok(Some(answer.trim().to_owned())),
                K::Backspace => {
                    answer.pop();
                }
                _ if clears_line(k) => answer.clear(),
                K::Char('c') if k.modifiers.contains(M::CONTROL) => return Ok(None),
                K::Char(c) => answer.push(c),
                _ => {}
            }
        }
    }
}
