use super::*;
struct Screen;
impl Drop for Screen {
    fn drop(&mut self) {
        let _ = crossterm::execute!(stdout(), LeaveAlternateScreen);
    }
}
fn description(level: &str) -> &'static str {
    match level {
        "minimal" => "Shortest reasoning pass",
        "low" => "Quick answers for straightforward tasks",
        "medium" => "Balance speed and depth",
        "high" => "Deeper reasoning for complex problems",
        "xhigh" => "More time for difficult problems",
        "max" => "Most reasoning time and token use",
        _ => "Provider-defined effort",
    }
}
fn slider(levels: &[String], pos: usize, width: usize) -> Vec<Line<'static>> {
    let step = levels.iter().map(|s| s.width()).max().unwrap_or(7).max(7) + 2;
    let count = (width.saturating_sub(6) / step).max(1).min(levels.len());
    let first = pos.saturating_sub(count / 2).min(levels.len() - count);
    let mut dots = vec![" ‹ ".light_blue()];
    let mut labels = vec!["   ".into()];
    for (i, level) in levels.iter().enumerate().skip(first).take(count) {
        let color = if i <= pos {
            Color::LightRed
        } else {
            Color::DarkGray
        };
        let before = if i == first { ' ' } else { '─' };
        let after = if i + 1 == first + count { ' ' } else { '─' };
        let left = step / 2;
        dots.push(Span::styled(
            before.to_string().repeat(left),
            Style::default().fg(color),
        ));
        dots.push(Span::styled(
            if i == pos {
                "◉"
            } else if i < pos {
                "●"
            } else {
                "○"
            },
            Style::default().fg(color),
        ));
        dots.push(Span::styled(
            after.to_string().repeat(step - left - 1),
            Style::default().fg(if i < pos { color } else { Color::DarkGray }),
        ));
        let label = format!("{:^step$}", level);
        labels.push(if i == pos {
            label.light_red().bold()
        } else {
            label.dim()
        });
    }
    dots.push(" ›".light_blue());
    vec![Line::from(dots), Line::from(labels)]
}
fn name(m: &provider::Model) -> String {
    format!(
        "{} · {}",
        if m.id.is_empty() { "auto" } else { &m.id },
        catalog::label(&m.profile)
    )
}
fn initial(m: &provider::Model, opt: &Options) -> String {
    if m.profile == opt.profile && m.id == opt.model {
        if let Some(level) = &opt.effort {
            return level.clone();
        }
    }
    if m.levels.is_empty() || m.levels.iter().any(|v| v == "medium") {
        "medium".into()
    } else {
        m.levels[0].clone()
    }
}
pub async fn open(
    catalog: &mut catalog::Catalog,
    opt: &mut Options,
    effort: bool,
) -> Result<String> {
    let title = if effort { "Set Effort" } else { "Switch Model" };
    let mut models = catalog.entries(opt);
    let mut current = models
        .iter()
        .position(|m| m.id == opt.model && m.profile == opt.profile)
        .unwrap_or(0);
    let mut index = current;
    let mut query = String::new();
    let mut adjusted = false;
    let mut level = initial(&models[current], opt);
    crossterm::execute!(stdout(), EnterAlternateScreen)?;
    let _screen = Screen;
    let mut term = Terminal::new(CrosstermBackend::new(stdout()))?;
    loop {
        let matches: Vec<_> = models
            .iter()
            .enumerate()
            .filter(|(_, m)| name(m).to_lowercase().contains(&query.to_lowercase()))
            .map(|(i, _)| i)
            .collect();
        let row = matches.iter().position(|&i| i == index).unwrap_or(0);
        let model = &models[index];
        let mut levels = Vec::new();
        if model.levels.is_empty() {
            levels.extend(["minimal", "low", "medium", "high", "xhigh", "max"].map(str::to_owned))
        } else {
            levels.extend(model.levels.clone())
        }
        if !levels.contains(&level) {
            levels.push(level.clone())
        }
        let pos = levels.iter().position(|v| v == &level).unwrap();
        term.draw(|f| {
            let area = f.area();
            let mut lines = vec![Line::from(format!(" {title}")).bold(), Line::default()];
            if !effort {
                lines.push(Line::from(format!("   Search: {query}")));
                lines.push(Line::default());
                let count = (area.height as usize).saturating_sub(12).clamp(1, 8);
                let offset = row
                    .saturating_sub(count / 2)
                    .min(matches.len().saturating_sub(count));
                for &i in matches.iter().skip(offset).take(count) {
                    let name = name(&models[i]);
                    let label = if index == i {
                        format!(" › {name}").light_blue().bold()
                    } else {
                        format!("   {name}").into()
                    };
                    lines.push(Line::from(vec![
                        label,
                        if i == current {
                            "   (current)".dim()
                        } else {
                            "".into()
                        },
                    ]));
                }
                if matches.is_empty() {
                    lines.push(Line::from("   No matching models").dim())
                }
                if area.width > 12 && area.height > 2 {
                    f.set_cursor_position(((11 + query.width() as u16).min(area.width - 1), 2));
                }
            } else {
                lines.push(Line::from(format!("   {}", name(model))).dim())
            }
            if model.no_effort {
                lines.push(Line::from("   Reasoning effort unavailable").dim());
            } else if !matches.is_empty() {
                lines.push(Line::default());
                lines.push(Line::from(if model.levels.is_empty() {
                    "   Effort · suggested levels"
                } else {
                    "   Effort"
                }));
                lines.extend(slider(&levels, pos, area.width as usize));
                let marker = if index == current && opt.effort.as_ref() == Some(&level) {
                    "  (current)"
                } else {
                    ""
                };
                lines.push(
                    Line::from(format!("   {}{marker}", description(&level)))
                        .italic()
                        .dim(),
                );
            }
            lines.push(Line::default());
            lines.push(
                Line::from(if effort {
                    "   ← → adjust   Enter apply   Esc cancel"
                } else {
                    "   ↑ ↓ model   ← → effort   Enter apply   Esc cancel"
                })
                .dim(),
            );
            f.render_widget(Paragraph::new(lines), area);
        })?;
        if !event::poll(Duration::ZERO)? {
            tokio::time::sleep(Duration::from_millis(25)).await;
            if catalog.update(opt) {
                let previous = name(model);
                models = catalog.entries(opt);
                current = models
                    .iter()
                    .position(|m| m.id == opt.model && m.profile == opt.profile)
                    .unwrap_or(0);
                index = models
                    .iter()
                    .position(|m| name(m) == previous)
                    .or_else(|| {
                        models
                            .iter()
                            .position(|m| name(m).to_lowercase().contains(&query.to_lowercase()))
                    })
                    .unwrap_or(current);
                if effort {
                    index = current
                }
                if name(&models[index]) != previous {
                    level = initial(&models[index], opt)
                }
            }
            continue;
        }
        let event::Event::Key(k) = event::read()? else {
            continue;
        };
        if matches!(k.code, K::Left | K::Right) {
            adjusted = true
        }
        match k.code {
            K::Esc => return Ok("Cancelled".into()),
            K::Char('c' | 'd') if k.modifiers.contains(M::CONTROL) => return Ok("Cancelled".into()),
            K::Enter if !matches.is_empty() => {
                let preserve = index == current && opt.effort.is_some();
                catalog.select(opt, model);
                let apply = effort
                    || adjusted
                    || preserve
                    || !model.levels.is_empty()
                    || provider::initial_effort(&opt.base_url).is_some();
                opt.effort = (!model.no_effort && apply).then(|| level.clone());
                return Ok(if opt.effort.is_none() {
                    name(model)
                } else {
                    format!("{} · {level}", name(model))
                });
            }
            K::Left => level = levels[pos.saturating_sub(1)].clone(),
            K::Right => level = levels[(pos + 1).min(levels.len() - 1)].clone(),
            _ if effort => {}
            _ => {
                let old = index;
                match k.code {
                    K::Up if row > 0 => index = matches[row - 1],
                    K::Down if row + 1 < matches.len() => index = matches[row + 1],
                    _ => {
                        match k.code {
                            _ if clears_line(k) => query.clear(),
                            K::Backspace => {
                                query.pop();
                            }
                            K::Char(c) => query.push(c),
                            _ => continue,
                        }
                        if let Some(n) = models
                            .iter()
                            .position(|m| name(m).to_lowercase().contains(&query.to_lowercase()))
                        {
                            index = n
                        }
                    }
                }
                if old != index {
                    adjusted = false;
                    level = initial(&models[index], opt);
                }
            }
        }
    }
}
