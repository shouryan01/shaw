use super::*;

#[derive(Default)]
pub(super) struct Editor {
    // None follows the end, including when history replaces the draft.
    cursor: Option<usize>,
    killed: String,
}
impl Editor {
    pub fn end(&mut self) {
        self.cursor = None;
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
            K::Up if start > 0 => {
                let begin = s[..start - 1].rfind('\n').map_or(0, |i| i + 1);
                let line = &s[begin..start - 1];
                begin
                    + line
                        .char_indices()
                        .nth(s[start..at].chars().count())
                        .map_or(line.len(), |x| x.0)
            }
            K::Down if end < s.len() => {
                let line = s[end + 1..].split('\n').next().unwrap();
                end + 1
                    + line
                        .char_indices()
                        .nth(s[start..at].chars().count())
                        .map_or(line.len(), |x| x.0)
            }
            K::Up | K::Down if s.contains('\n') => at,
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
    // Show a two-line window when the draft spans lines. Keep the cursor visible.
    pub fn view(&self, s: &str, width: usize) -> (String, Option<String>, usize, usize) {
        let at = self.at(s);
        let left = &s[..at];
        let start = left.rfind('\n').map_or(0, |i| i + 1);
        let current = s[start..].split('\n').next().unwrap();
        let mut offset = 0;
        let mut x = 0;
        for (i, c) in left[start..].char_indices().rev() {
            let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(1);
            if x + w > width {
                offset = i + c.len_utf8();
                break;
            }
            x += w;
        }
        let line = queue_preview(&current[offset..], width + 1);
        if start > 0 {
            let before = s[..start - 1].rsplit('\n').next().unwrap();
            (queue_preview(before, width + 1), Some(line), x, 1)
        } else {
            (
                line,
                s.split('\n').nth(1).map(|t| queue_preview(t, width + 1)),
                x,
                0,
            )
        }
    }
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
        assert!(ed.key(&mut s, event::KeyEvent::new(k, m)));
    }
    assert_eq!(s, "a!\nb猫");
    assert_eq!(ed.view(&s, 10), ("a!".into(), Some("b猫".into()), 2, 0));
}
