/// Width at which movetext tokens wrap, unless a single token is longer.
const WRAP_COLUMN: usize = 80;

/// PGN output with column tracking and token wrapping.
pub(super) struct TokenWriter {
    out: String,
    column: usize,
    line_empty: bool,
    after_comment_block: bool,
    suppress_space: bool,
}

impl TokenWriter {
    pub(super) fn new() -> Self {
        Self {
            out: String::new(),
            column: 0,
            line_empty: true,
            after_comment_block: false,
            suppress_space: false,
        }
    }

    pub(super) fn into_string(self) -> String {
        self.out
    }

    #[cfg(test)]
    pub(super) fn text(&self) -> &str {
        &self.out
    }

    pub(super) fn push_raw(&mut self, text: &str) {
        self.out.push_str(text);
        self.update_column(text);
        self.after_comment_block = false;
    }

    pub(super) fn line_empty(&self) -> bool {
        self.line_empty
    }

    pub(super) fn newline(&mut self) {
        if !self.line_empty {
            self.out.push('\n');
            self.column = 0;
            self.line_empty = true;
        }
    }

    pub(super) fn token(&mut self, token: &str) {
        let width = display_width(token);
        if !self.line_empty && !self.suppress_space && self.column + 1 + width > WRAP_COLUMN {
            self.out.push('\n');
            self.column = 0;
            self.line_empty = true;
        }
        if !self.line_empty && !self.suppress_space {
            self.out.push(' ');
            self.column += 1;
        }
        self.suppress_space = false;
        self.after_comment_block = false;
        self.push_raw(token);
    }

    pub(super) fn open_paren(&mut self) {
        self.token("(");
        self.suppress_space = true;
    }

    pub(super) fn close_paren(&mut self) {
        self.after_comment_block = false;
        self.out.push(')');
        self.column += 1;
        self.line_empty = false;
    }

    pub(super) fn comment(&mut self, comment: &str) {
        if comment.contains('}') {
            self.line_comment_block(comment);
        } else {
            self.token(&format!("{{{comment}}}"));
        }
    }

    fn line_comment_block(&mut self, comment: &str) {
        if self.after_comment_block {
            self.out.push('\n');
        }
        if !self.line_empty {
            self.out.push('\n');
        }
        self.column = 0;
        self.line_empty = true;
        for (index, line) in comment.split('\n').enumerate() {
            if index > 0 {
                self.out.push('\n');
            }
            self.out.push(';');
            let needs_extra = line.starts_with(' ');
            if needs_extra {
                self.out.push(' ');
            }
            self.out.push_str(line);
            if line.ends_with('\r') {
                self.out.push('\r');
            }
        }
        self.out.push('\n');
        self.column = 0;
        self.line_empty = true;
        self.after_comment_block = true;
        self.suppress_space = false;
    }

    fn update_column(&mut self, text: &str) {
        if text.contains('\n') {
            let last = text.rsplit('\n').next().unwrap_or("");
            self.column = display_width(last);
            self.line_empty = last.is_empty();
        } else {
            self.column += display_width(text);
            self.line_empty = false;
        }
    }
}

fn display_width(text: &str) -> usize {
    text.chars().count()
}

#[cfg(test)]
mod tests;
