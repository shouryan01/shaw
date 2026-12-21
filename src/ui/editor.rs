use super::*;

#[derive(Default)]
pub(super) struct Editor {
    // None follows the end, including when history replaces the draft.
    cursor: Option<usize>,
    killed: String,
    starts: Vec<usize>,
    top: usize,
    prefix: usize,
    column: Option<usize>,
}
impl Editor {
    pub fn end(&mut self) {
        self.cursor = None;
        self.column = None;
    }
    fn at(&self, s: &str) -> usize {
        self.cursor
            .filter(|&n| s.is_char_boundary(n))
            .unwrap_or(s.len())
    }
    pub fn insert(&mut self, s: &mut String, text: &str) {
        let i = self.at(s);
        s.insert_str(i, text);
        self.cursor = (i + text.len() < s.len()).then_some(i + text.len());
    }
    pub fn key(&mut self, s: &mut String, key: event::KeyEvent) -> bool {
        if !matches!(key.code, K::Up | K::Down) {
            self.column = None;
        }
        let ctrl = key.modifiers.contains(M::CONTROL);
        let word = key.modifiers.intersects(M::ALT | M::CONTROL);
        let at = self.at(s);
        let (left, right) = s.split_at(at);
        let start = left.rfind('\n').map_or(0, |i| i + 1);
        let end = at + right.find('\n').unwrap_or(right.len());
        let prev = if word {
            let trimmed = left.trim_end();
            trimmed
                .rfind(char::is_whitespace)
                .map_or(0, |i| i + trimmed[i..].chars().next().unwrap().len_utf8())
        } else {
            left.char_indices().next_back().map_or(0, |x| x.0)
        };
        let next = if word {
            let trimmed = right.trim_start();
            s.len() - trimmed.len() + trimmed.find(char::is_whitespace).unwrap_or(trimmed.len())
        } else {
            at + right.chars().next().map_or(0, char::len_utf8)
        };
        let target = match key.code {
            K::Enter if key.modifiers.intersects(M::SHIFT | M::ALT) => {
                self.insert(s, "\n");
                return true;
            }
            K::Char('j' | '\n') if ctrl => {
                self.insert(s, "\n");
                return true;
            }
            K::Left => prev,
            K::Char('b') if key.modifiers.contains(M::ALT) => prev,
            K::Right => next,
            K::Char('f') if key.modifiers.contains(M::ALT) => next,
            K::Home => start,
            K::End => end,
            K::Char('a') if ctrl => start,
            K::Char('e') if ctrl => end,
            K::Up | K::Down if self.starts.len() > 1 => {
                let row = self.starts.partition_point(|&i| i <= at).saturating_sub(1);
                let next = if key.code == K::Up {
                    row.saturating_sub(1)
                } else {
                    (row + 1).min(self.starts.len() - 1)
                };
                let x = *self.column.get_or_insert_with(|| {
                    cells(&s[self.starts[row]..at]) + if row == 0 { self.prefix } else { 0 }
                });
                let mut col = if next == 0 { self.prefix } else { 0 };
                let mut pos = self.starts[next];
                let stop = self.starts.get(next + 1).copied().unwrap_or(s.len() + 1);
                for c in s[pos..].chars() {
                    col += cell(c);
                    if col > x || pos + c.len_utf8() >= stop {
                        break;
                    }
                    pos += c.len_utf8();
                }
                pos
            }
            K::Backspace if !clears_line(key) => {
                if word {
                    self.killed = s[prev..at].to_owned();
                }
                s.replace_range(prev..at, "");
                prev
            }
            K::Char('w') if ctrl => {
                self.killed = s.drain(prev..at).collect();
                prev
            }
            K::Char('k') if ctrl => {
                self.killed = s.drain(at..end).collect();
                at
            }
            K::Char('y') if ctrl => {
                s.insert_str(at, &self.killed);
                at + self.killed.len()
            }
            K::Delete => {
                s.replace_range(at..next, "");
                at
            }
            K::Char(c) if !ctrl && !c.is_control() => {
                s.insert(at, c);
                at + c.len_utf8()
            }
            _ => return false,
        };
        self.cursor = (target < s.len()).then_some(target);
        true
    }
    pub fn view(&mut self, s: &str, width: usize, limit: usize, prefix: usize) -> View {
        let at = self.at(s);
        let start = usize::from(s.starts_with('!'));
        self.starts.clear();
        self.starts.push(start);
        self.prefix = prefix;
        let mut col = prefix;
        for (i, c) in s.char_indices().skip(start) {
            if c == '\n' {
                self.starts.push(i + 1);
                col = 0;
            } else {
                let w = cell(c);
                if col + w > width && col > 0 {
                    self.starts.push(i);
                    col = 0;
                }
                col += w;
            }
        }
        let row = self.starts.partition_point(|&i| i <= at).saturating_sub(1);
        let x = cells(&s[self.starts[row]..at.max(start)]) + if row == 0 { prefix } else { 0 };
        let n = self.starts.len();
        self.top = self
            .top
            .min(n.saturating_sub(limit))
            .min(row)
            .max((row + 1).saturating_sub(limit));
        let bottom = (self.top + limit).min(n);
        let rows = (self.top..bottom)
            .map(|i| {
                let end = self.starts.get(i + 1).copied().unwrap_or(s.len());
                s[self.starts[i]..end]
                    .trim_end_matches('\n')
                    .replace('\t', " ")
            })
            .collect();
        View {
            rows,
            x,
            y: row - self.top,
            top: self.top,
            total: n,
        }
    }
}
fn cell(c: char) -> usize {
    unicode_width::UnicodeWidthChar::width(c).unwrap_or(1)
}
fn cells(text: &str) -> usize {
    text.chars().map(cell).sum()
}
pub struct View {
    pub rows: Vec<String>,
    pub x: usize,
    pub y: usize,
    pub top: usize,
    pub total: usize,
}

#[test]
fn edit_unicode_lines() {
    let mut ed = Editor::default();
    let mut s = "a猫".to_string();
    for (k, m) in [
        (K::Left, M::NONE),
        (K::Enter, M::SHIFT),
        (K::Char('b'), M::NONE),
        (K::Up, M::NONE),
        (K::Char('!'), M::NONE),
    ] {
        ed.view(&s, 10, 8, 0);
        assert!(ed.key(&mut s, event::KeyEvent::new(k, m)));
    }
    assert_eq!(s, "a!\nb猫");
    let v = ed.view(&s, 10, 8, 0);
    assert_eq!(v.rows, ["a!", "b猫"]);
    assert_eq!((v.x, v.y), (2, 0));
}

#[test]
fn grow_scroll_and_shrink() {
    let mut ed = Editor::default();
    let mut s = String::new();
    for _ in 0..2 {
        ed.key(&mut s, event::KeyEvent::new(K::Enter, M::SHIFT));
    }
    let v = ed.view(&s, 30, 8, 0);
    assert_eq!((v.rows.len(), v.y), (3, 2));
    s = "1234567890\nend".into();
    let v = ed.view(&s, 5, 2, 0);
    assert_eq!(v.rows, ["67890", "end"]);
    assert_eq!(v.top, 1);
    for _ in 0..2 {
        ed.key(&mut s, event::KeyEvent::new(K::Up, M::NONE));
    }
    let v = ed.view(&s, 5, 2, 0);
    assert_eq!((v.top, v.y, v.x), (0, 0, 3));
    let v = ed.view("", 30, 8, 10);
    assert_eq!((v.rows.len(), v.x), (1, 10));
}
