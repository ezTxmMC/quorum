#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompletionKind {
    Slash,
    Mention,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionItem {
    pub insert: String,
    pub label: String,
    pub hint: String,
}

pub struct ComposerState {
    text: String,
    cursor: usize,
    history: Vec<String>,
    history_idx: Option<usize>,
    draft_stash: String,
    pub completion_kind: Option<CompletionKind>,
    pub completions: Vec<CompletionItem>,
    pub completion_idx: usize,
}

pub const SLASH_COMMANDS: [(&str, &str); 16] = [
    (
        "/goal",
        "Zielmodus: arbeitet bis das genaue Ziel erreicht ist",
    ),
    ("/zip", "Workspace als ZIP in .quorum-Sandbox exportieren"),
    ("/new", "Neuen Chat starten"),
    ("/compact", "Chatverlauf kompaktieren"),
    ("/clear", "Eingabe leeren"),
    ("/model", "Modell & Anbieter wählen (Ctrl+M)"),
    ("/mode", "Berechtigungsmodus umschalten"),
    ("/effort", "Denktiefe / Effort umschalten"),
    ("/provider", "Anbieter wechseln (/provider <id>)"),
    ("/remote", "Remote-Host & Client öffnen (F4)"),
    ("/workflows", "Workflows öffnen (F5)"),
    ("/usage", "Nutzung & Limits anzeigen (F6)"),
    ("/tools", "CLI-Werkzeuge & Shell (F7)"),
    ("/plans", "Workspace-Pläne anzeigen (F8)"),
    ("/settings", "Einstellungen öffnen (F9)"),
    ("/help", "Tastenkürzel & Hilfe (F1)"),
];

impl ComposerState {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_idx: None,
            draft_stash: String::new(),
            completion_kind: None,
            completions: Vec::new(),
            completion_idx: 0,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn estimated_tokens(&self) -> usize {
        let chars = self.text.trim().chars().count();
        if chars == 0 {
            return 0;
        }
        chars.div_ceil(4)
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.history_idx = None;
        self.close_completions();
    }

    pub fn push_history(&mut self, prompt: &str) {
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            return;
        }
        if self.history.last().map(String::as_str) != Some(trimmed) {
            self.history.push(trimmed.to_owned());
            if self.history.len() > 200 {
                self.history.remove(0);
            }
        }
        self.history_idx = None;
    }

    pub fn insert_char(&mut self, ch: char) {
        let pos = self.cursor.min(self.text.len());
        self.text.insert(pos, ch);
        self.cursor = pos + ch.len_utf8();
        self.history_idx = None;
    }

    pub fn insert_str(&mut self, chunk: &str) {
        let pos = self.cursor.min(self.text.len());
        self.text.insert_str(pos, chunk);
        self.cursor = pos + chunk.len();
        self.history_idx = None;
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let prev = prev_char_boundary(&self.text, self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
        self.history_idx = None;
    }

    pub fn delete_forward(&mut self) {
        if self.cursor >= self.text.len() {
            return;
        }
        let next = next_char_boundary(&self.text, self.cursor);
        self.text.drain(self.cursor..next);
        self.history_idx = None;
    }

    pub fn delete_word_backward(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let start = word_boundary_left(&self.text, self.cursor);
        self.text.drain(start..self.cursor);
        self.cursor = start;
        self.history_idx = None;
    }

    pub fn move_left(&mut self) {
        self.cursor = prev_char_boundary(&self.text, self.cursor);
    }

    pub fn move_right(&mut self) {
        self.cursor = next_char_boundary(&self.text, self.cursor);
    }

    pub fn move_word_left(&mut self) {
        self.cursor = word_boundary_left(&self.text, self.cursor);
    }

    pub fn move_word_right(&mut self) {
        self.cursor = word_boundary_right(&self.text, self.cursor);
    }

    pub fn move_home(&mut self) {
        let line_start = self.text[..self.cursor]
            .rfind('\n')
            .map(|p| p + 1)
            .unwrap_or(0);
        self.cursor = line_start;
    }

    pub fn move_end(&mut self) {
        let line_end = self.text[self.cursor..]
            .find('\n')
            .map(|off| self.cursor + off)
            .unwrap_or(self.text.len());
        self.cursor = line_end;
    }

    pub fn history_prev(&mut self) -> bool {
        if self.history.is_empty() {
            return false;
        }
        let next_idx = match self.history_idx {
            None => {
                self.draft_stash = self.text.clone();
                self.history.len() - 1
            }
            Some(0) => 0,
            Some(i) => i - 1,
        };
        self.history_idx = Some(next_idx);
        self.text = self.history[next_idx].clone();
        self.cursor = self.text.len();
        self.close_completions();
        true
    }

    pub fn history_next(&mut self) -> bool {
        let Some(idx) = self.history_idx else {
            return false;
        };
        if idx + 1 >= self.history.len() {
            self.history_idx = None;
            self.text = std::mem::take(&mut self.draft_stash);
            self.cursor = self.text.len();
            self.close_completions();
            return true;
        }
        let next_idx = idx + 1;
        self.history_idx = Some(next_idx);
        self.text = self.history[next_idx].clone();
        self.cursor = self.text.len();
        self.close_completions();
        true
    }

    pub fn cursor_line_col(&self) -> (usize, usize) {
        let before = &self.text[..self.cursor.min(self.text.len())];
        let line = before.matches('\n').count();
        let col = before
            .rsplit('\n')
            .next()
            .map(unicode_width::UnicodeWidthStr::width)
            .unwrap_or(0);
        (line, col)
    }

    pub fn close_completions(&mut self) {
        self.completion_kind = None;
        self.completions.clear();
        self.completion_idx = 0;
    }

    pub fn update_completions(&mut self, workspace_files: &[String]) {
        let before = &self.text[..self.cursor.min(self.text.len())];
        if before.starts_with('/') && !before.contains(' ') && !before.contains('\n') {
            let query = before.to_lowercase();
            let items: Vec<CompletionItem> = SLASH_COMMANDS
                .iter()
                .filter(|(cmd, _)| cmd.starts_with(&query))
                .map(|(cmd, hint)| CompletionItem {
                    insert: format!("{cmd} "),
                    label: (*cmd).to_owned(),
                    hint: (*hint).to_owned(),
                })
                .collect();
            if items.is_empty() {
                self.close_completions();
                return;
            }
            self.completion_kind = Some(CompletionKind::Slash);
            self.completions = items;
            self.completion_idx = self.completion_idx.min(self.completions.len() - 1);
            return;
        }

        if let Some(at_pos) = before.rfind('@') {
            let valid_prefix = at_pos == 0
                || before[..at_pos]
                    .chars()
                    .last()
                    .is_some_and(char::is_whitespace);
            let token = &before[at_pos + 1..];
            if valid_prefix && !token.contains(char::is_whitespace) {
                let query = token.to_lowercase();
                let items: Vec<CompletionItem> = workspace_files
                    .iter()
                    .filter(|f| query.is_empty() || f.to_lowercase().contains(&query))
                    .take(10)
                    .map(|f| CompletionItem {
                        insert: format!("@{f} "),
                        label: format!("@{f}"),
                        hint: "Datei".to_owned(),
                    })
                    .collect();
                if !items.is_empty() {
                    self.completion_kind = Some(CompletionKind::Mention);
                    self.completions = items;
                    self.completion_idx = self.completion_idx.min(self.completions.len() - 1);
                    return;
                }
            }
        }
        self.close_completions();
    }

    pub fn move_completion(&mut self, delta: isize) {
        if self.completions.is_empty() {
            return;
        }
        let len = self.completions.len() as isize;
        let next = (self.completion_idx as isize + delta).rem_euclid(len);
        self.completion_idx = next as usize;
    }

    pub fn accept_completion(&mut self) -> bool {
        let Some(kind) = self.completion_kind.clone() else {
            return false;
        };
        let Some(item) = self.completions.get(self.completion_idx).cloned() else {
            return false;
        };
        match kind {
            CompletionKind::Slash => {
                self.text.replace_range(..self.cursor, &item.insert);
                self.cursor = item.insert.len();
            }
            CompletionKind::Mention => {
                if let Some(at_pos) = self.text[..self.cursor].rfind('@') {
                    self.text.replace_range(at_pos..self.cursor, &item.insert);
                    self.cursor = at_pos + item.insert.len();
                }
            }
        }
        self.close_completions();
        true
    }
}

fn prev_char_boundary(s: &str, pos: usize) -> usize {
    let mut i = pos.min(s.len());
    if i == 0 {
        return 0;
    }
    i -= 1;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn next_char_boundary(s: &str, pos: usize) -> usize {
    let mut i = pos.min(s.len());
    if i >= s.len() {
        return s.len();
    }
    i += 1;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

fn word_boundary_left(s: &str, pos: usize) -> usize {
    let mut i = pos.min(s.len());
    while i > 0 {
        let p = prev_char_boundary(s, i);
        let ch = s[p..i].chars().next().unwrap_or(' ');
        if !ch.is_whitespace() {
            break;
        }
        i = p;
    }
    while i > 0 {
        let p = prev_char_boundary(s, i);
        let ch = s[p..i].chars().next().unwrap_or(' ');
        if ch.is_whitespace() {
            break;
        }
        i = p;
    }
    i
}

fn word_boundary_right(s: &str, pos: usize) -> usize {
    let mut i = pos.min(s.len());
    while i < s.len() {
        let n = next_char_boundary(s, i);
        let ch = s[i..n].chars().next().unwrap_or(' ');
        if !ch.is_whitespace() {
            break;
        }
        i = n;
    }
    while i < s.len() {
        let n = next_char_boundary(s, i);
        let ch = s[i..n].chars().next().unwrap_or(' ');
        if ch.is_whitespace() {
            break;
        }
        i = n;
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_unicode_and_completes_slash_and_mentions() {
        let mut comp = ComposerState::new();
        comp.insert_str("Hällö Wölt");
        comp.move_word_left();
        comp.delete_word_backward();
        assert_eq!(comp.text(), "Wölt");

        comp.clear();
        comp.insert_str("/mo");
        comp.update_completions(&[]);
        assert_eq!(comp.completion_kind, Some(CompletionKind::Slash));
        assert!(comp.accept_completion());
        assert!(comp.text().starts_with("/mod"));

        comp.clear();
        comp.insert_str("prüfe @src");
        comp.update_completions(&["src/main.rs".to_owned(), "README.md".to_owned()]);
        assert_eq!(comp.completion_kind, Some(CompletionKind::Mention));
        assert!(comp.accept_completion());
        assert_eq!(comp.text(), "prüfe @src/main.rs ");
    }
}
