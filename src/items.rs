//! What a banner shows: one item per Claude Code session, newest first, and the messages
//! that hooks send to a running banner. Shared by every platform.

/// Rows shown at once by default, and at most (the `rows` setting); the rest are summarized
/// as "+N".
pub const DEFAULT_ROWS: usize = 3;
pub const MAX_ROWS: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// The hook's `session_id` (or `cwd`); empty when run by hand.
    pub id: String,
    pub title: String,
    pub sub: String,
}

#[derive(Debug, PartialEq)]
pub enum Msg {
    /// Add an item, or replace the one with the same id, and move it to the top.
    Show(Item),
    /// Remove one session's item, or every item (`None`).
    Dismiss(Option<String>),
}

const SEP: char = '\u{1f}'; // ASCII unit separator: never part of a title or path

fn clean(s: &str) -> String {
    s.replace(SEP, " ")
}

impl Msg {
    pub fn encode(&self) -> String {
        match self {
            Msg::Show(i) => format!("S{SEP}{}{SEP}{}{SEP}{}", clean(&i.id), clean(&i.title), clean(&i.sub)),
            Msg::Dismiss(None) => "D".into(),
            Msg::Dismiss(Some(id)) => format!("D{SEP}{}", clean(id)),
        }
    }

    pub fn decode(s: &str) -> Option<Msg> {
        let mut parts = s.split(SEP);
        match parts.next()? {
            "S" => {
                let id = parts.next()?.to_string();
                let title = parts.next()?.to_string();
                let sub = parts.next().unwrap_or("").to_string();
                Some(Msg::Show(Item { id, title, sub }))
            }
            "D" => Some(Msg::Dismiss(parts.next().map(str::to_string))),
            _ => None,
        }
    }
}

#[derive(Debug)]
pub struct Items {
    list: Vec<Item>,
    rows: usize,
}

impl Default for Items {
    fn default() -> Self {
        Items::new(DEFAULT_ROWS)
    }
}

impl Items {
    /// Shows up to `rows` items as rows (1 to `MAX_ROWS`).
    pub fn new(rows: usize) -> Self {
        Items { list: Vec::new(), rows: rows.clamp(1, MAX_ROWS) }
    }

    /// Applies a message. Returns false when nothing is left to show.
    pub fn apply(&mut self, msg: Msg) -> bool {
        match msg {
            Msg::Show(item) => {
                self.list.retain(|i| i.id != item.id);
                self.list.insert(0, item);
            }
            Msg::Dismiss(None) => self.list.clear(),
            Msg::Dismiss(Some(id)) => self.list.retain(|i| i.id != id),
        }
        !self.list.is_empty()
    }

    /// Removes the item shown in `row` (a click). Returns false when nothing is left.
    pub fn remove_row(&mut self, row: usize) -> bool {
        if row < self.visible().len() {
            self.list.remove(row);
        }
        !self.list.is_empty()
    }

    pub fn visible(&self) -> &[Item] {
        &self.list[..self.list.len().min(self.rows)]
    }

    /// Items not shown as rows.
    pub fn hidden(&self) -> usize {
        self.list.len().saturating_sub(self.rows)
    }

    /// The summary line under the rows, if any.
    pub fn more_label(&self) -> Option<String> {
        (self.hidden() > 0).then(|| format!("+{}", self.hidden()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: &str, title: &str) -> Item {
        Item { id: id.into(), title: title.into(), sub: format!("{id} · hint") }
    }

    #[test]
    fn messages_roundtrip() {
        for msg in [Msg::Show(item("s1", "Task complete")), Msg::Dismiss(None), Msg::Dismiss(Some("s1".into())), Msg::Dismiss(Some(String::new()))] {
            let text = msg.encode();
            assert_eq!(Msg::decode(&text), Some(msg));
        }
        assert_eq!(Msg::decode(""), None);
        assert_eq!(Msg::decode("X"), None);
        // a separator inside a field cannot break the message
        let tricky = Msg::Show(Item { id: "a\u{1f}b".into(), title: "t".into(), sub: "s".into() });
        assert!(matches!(Msg::decode(&tricky.encode()), Some(Msg::Show(i)) if i.id == "a b" && i.title == "t"));
    }

    #[test]
    fn one_item_per_session_newest_first() {
        let mut items = Items::default();
        assert!(items.apply(Msg::Show(item("a", "Task complete"))));
        assert!(items.apply(Msg::Show(item("b", "Task complete"))));
        assert!(items.apply(Msg::Show(item("a", "Waiting for your response"))));
        let v = items.visible();
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].id.as_str(), v[0].title.as_str()), ("a", "Waiting for your response"));
        assert_eq!(v[1].id, "b");
    }

    #[test]
    fn dismissing_one_session_keeps_the_others() {
        let mut items = Items::default();
        items.apply(Msg::Show(item("a", "done")));
        items.apply(Msg::Show(item("b", "done")));
        assert!(items.apply(Msg::Dismiss(Some("b".into()))));
        assert_eq!(items.visible()[0].id, "a");
        assert!(items.apply(Msg::Dismiss(Some("unknown".into()))));
        assert!(!items.apply(Msg::Dismiss(Some("a".into()))));
    }

    #[test]
    fn dismiss_all_and_click_rows() {
        let mut items = Items::default();
        for id in ["a", "b", "c", "d", "e"] {
            items.apply(Msg::Show(item(id, "done")));
        }
        assert_eq!(items.visible().len(), DEFAULT_ROWS);
        assert_eq!(items.more_label().as_deref(), Some("+2"));
        assert!(items.remove_row(1)); // "d"
        assert_eq!(items.visible().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["e", "c", "b"]);
        assert!(items.remove_row(7)); // outside the rows: nothing happens
        assert_eq!(items.hidden(), 1);
        assert!(!items.apply(Msg::Dismiss(None)));
    }

    #[test]
    fn one_row_and_a_count() {
        let mut items = Items::new(1);
        for id in ["a", "b", "c"] {
            items.apply(Msg::Show(item(id, "done")));
        }
        assert_eq!(items.visible().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["c"]);
        assert_eq!(items.more_label().as_deref(), Some("+2"));
        assert!(items.remove_row(0)); // the next one moves up
        assert_eq!(items.visible()[0].id, "b");
        assert_eq!(Items::new(0).rows, 1);
        assert_eq!(Items::new(9).rows, MAX_ROWS);
    }
}
