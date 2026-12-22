//! OSC 8 and OSC 133 annotations follow cell edits, scrolls, and reflow.
use super::Terminal;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hyperlink {
    pub uri: String,
    pub id: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Semantic {
    #[default]
    Output,
    Input,
    Prompt,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Annotation {
    pub(super) pin: u32,
    pub(super) anchor: u8,
    pub link: Option<Arc<Hyperlink>>,
    pub semantic: Semantic,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Pen {
    pub annotation: Annotation,
    pub clear_eol: bool,
}

impl Terminal {
    pub(super) fn hyperlink(&mut self, value: &str) {
        let Some((params, uri)) = value.split_once(';') else {
            return;
        };
        self.pen.annotation.link = if uri.is_empty() {
            None
        } else {
            let id = params
                .split(':')
                .find_map(|p| p.strip_prefix("id="))
                .map(str::to_string);
            Some(Arc::new(Hyperlink {
                uri: uri.to_string(),
                id,
            }))
        };
    }

    pub(super) fn prompt(&mut self, value: &str) {
        let marker = value.split(';').next().unwrap();
        if matches!(marker, "A" | "N" | "L") && self.cursor.x != 0 {
            self.cursor.x = 0;
            self.line_feed();
        }
        self.pen.annotation.semantic = match marker {
            "A" | "N" | "P" => Semantic::Prompt,
            "B" | "I" => Semantic::Input,
            "C" | "D" => Semantic::Output,
            _ => return,
        };
        self.pen.clear_eol = marker == "I";
    }

    /// Report the current semantic region, including an empty prompt.
    pub fn semantic(&self) -> Semantic {
        self.pen.annotation.semantic
    }

    pub fn cursor_at_prompt(&self) -> bool {
        !self.is_alternate()
            && (self.semantic() != Semantic::Output
                || self.grid[self.cursor.y as usize].cells.has_prompt())
    }
}
