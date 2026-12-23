//! A small, forgiving XML tree for RSS and Atom. Document type definitions are ignored, so entity
//! expansion attacks have nothing to expand, and both node count and depth are bounded.

use quick_xml::{Reader, events::Event};

use crate::text::{decode_entities, entity};

const MAX_NODES: usize = 200_000;
const MAX_DEPTH: usize = 64;

#[derive(Debug, Default)]
pub(crate) struct Node {
    /// Local name without its namespace prefix.
    pub name: String,
    pub attrs: Vec<(String, String)>,
    children: Vec<Child>,
}

#[derive(Debug)]
enum Child {
    Node(Node),
    Text(String),
}

impl Node {
    fn new(e: &quick_xml::events::BytesStart<'_>) -> Self {
        let mut attrs = e.html_attributes();
        let attrs = attrs
            .with_checks(false)
            .flatten()
            .take(32)
            .map(|a| (a.key.local_name().as_ref().to_owned(), decode_entities(&a.value)))
            .collect();
        Self { name: e.local_name().as_ref().to_owned(), attrs, children: vec![] }
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }

    pub fn elements(&self) -> impl Iterator<Item = &Node> {
        self.children.iter().filter_map(|c| match c {
            Child::Node(n) => Some(n),
            Child::Text(_) => None,
        })
    }

    pub fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> {
        self.elements().filter(move |n| n.name == name)
    }

    /// Text of the first child called `name`, trimmed; `None` when missing or empty.
    pub fn child_text(&self, name: &str) -> Option<String> {
        self.all(name).map(|n| n.text().trim().to_owned()).find(|t| !t.is_empty())
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, false);
        out
    }

    /// The content as HTML: nested elements are written back as tags and their text is escaped.
    /// Content that holds no elements is already HTML once XML decoding is done.
    pub fn html(&self) -> String {
        let mut out = String::new();
        self.write(&mut out, self.elements().next().is_some());
        out
    }

    fn write(&self, out: &mut String, tags: bool) {
        for c in &self.children {
            match c {
                Child::Text(t) if tags => {
                    out.push_str(&t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;"));
                }
                Child::Text(t) => out.push_str(t),
                Child::Node(n) if tags => {
                    out.push_str(&format!("<{}>", n.name));
                    n.write(out, tags);
                    out.push_str(&format!("</{}>", n.name));
                }
                Child::Node(n) => n.write(out, tags),
            }
        }
    }

    fn push_text(&mut self, s: &str) {
        match self.children.last_mut() {
            Some(Child::Text(t)) => t.push_str(s),
            _ => self.children.push(Child::Text(s.to_owned())),
        }
    }
}

/// Parses as much as possible. A syntax error ends the document there: elements completed before it
/// are kept and the ones still open are dropped, except for the ancestors that hold them.
pub(crate) fn parse(xml: &str) -> Result<Node, String> {
    let mut reader = Reader::from_str(xml);
    let c = reader.config_mut();
    c.check_end_names = false;
    c.allow_unmatched_ends = true;
    c.allow_dangling_amp = true;
    let mut stack = vec![Node::default()];
    let mut nodes = 0;
    let mut skipped = 0usize;
    let mut broken = None;
    loop {
        let event = match reader.read_event() {
            Ok(e) => e,
            Err(e) => {
                broken = Some(e.to_string());
                break;
            }
        };
        match event {
            Event::Start(e) => {
                nodes += 1;
                if nodes > MAX_NODES {
                    return Err("the feed has too many elements".into());
                }
                if stack.len() >= MAX_DEPTH || skipped > 0 {
                    skipped += 1;
                } else {
                    stack.push(Node::new(&e));
                }
            }
            Event::Empty(e) => {
                nodes += 1;
                if nodes > MAX_NODES {
                    return Err("the feed has too many elements".into());
                }
                if skipped == 0
                    && let Some(top) = stack.last_mut()
                {
                    top.children.push(Child::Node(Node::new(&e)));
                }
            }
            Event::End(e) => {
                if skipped > 0 {
                    skipped -= 1;
                    continue;
                }
                // Close up to the matching element; a stray end tag matches nothing and is ignored.
                let name = e.local_name();
                if let Some(at) = stack.iter().skip(1).rposition(|n| n.name == name.as_ref()) {
                    close(&mut stack, at + 1);
                }
            }
            Event::Text(t) if skipped == 0 => add_text(&mut stack, &t.into_inner()),
            Event::CData(t) if skipped == 0 => add_text(&mut stack, &t.into_inner()),
            Event::GeneralRef(r) if skipped == 0 => {
                let name = r.into_inner();
                match entity(&name) {
                    Some(c) => add_text(&mut stack, c.encode_utf8(&mut [0; 4])),
                    None => add_text(&mut stack, &format!("&{name};")),
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    // Containers that never closed keep their finished children; an unfinished entry is discarded.
    while stack.len() > 1 {
        let last = stack.pop().unwrap_or_default();
        if matches!(last.name.as_str(), "rss" | "channel" | "feed" | "RDF")
            && let Some(top) = stack.last_mut()
        {
            top.children.push(Child::Node(last));
        }
    }
    let root = stack.pop().unwrap_or_default();
    let empty = root.elements().next().is_none();
    match broken {
        Some(e) if empty => Err(format!("the feed is not valid XML: {e}")),
        None if empty => Err("the feed is empty".into()),
        _ => Ok(root),
    }
}

fn close(stack: &mut Vec<Node>, to: usize) {
    while stack.len() > to {
        let Some(done) = stack.pop() else { return };
        if let Some(top) = stack.last_mut() {
            top.children.push(Child::Node(done));
        }
    }
}

fn add_text(stack: &mut [Node], s: &str) {
    if let Some(top) = stack.last_mut() {
        top.push_text(s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_cdata_entities_and_nested_markup() {
        let n = parse("<a x='1&amp;2'><b>T &lt;i&gt; &#38; <![CDATA[<c>]]></b><p>x<q>y&lt;z</q></p></a>")
            .unwrap();
        let a = n.all("a").next().unwrap();
        assert_eq!(a.attr("x"), Some("1&2"));
        assert_eq!(a.child_text("b").unwrap(), "T <i> & <c>");
        assert_eq!(a.all("p").next().unwrap().html(), "x<q>y&lt;z</q>");
    }

    #[test]
    fn entity_bombs_are_not_expanded() {
        let n = parse(
            r#"<?xml version="1.0"?><!DOCTYPE x [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;"><!ENTITY f SYSTEM "file:///etc/passwd">]><x>&b;&f;</x>"#,
        )
        .unwrap();
        assert_eq!(n.child_text("x").unwrap(), "&b;&f;");
    }

    #[test]
    fn depth_and_node_count_are_bounded() {
        let deep = format!("<r>{}x{}<ok>1</ok></r>", "<d>".repeat(50_000), "</d>".repeat(50_000));
        assert_eq!(parse(&deep).unwrap().all("r").next().unwrap().child_text("ok").unwrap(), "1");
        assert!(parse(&format!("<r>{}</r>", "<d/>".repeat(MAX_NODES + 1))).is_err());
    }

    #[test]
    fn damage_costs_only_the_unfinished_entry() {
        let n = parse("<rss><channel><item><t>1</t></item></stray><item><t>2</t></item><item><t>3").unwrap();
        let c = n.all("rss").next().unwrap().all("channel").next().unwrap();
        assert_eq!(c.all("item").count(), 2);
        assert!(parse("").is_err());
        assert!(parse("not xml").is_err());
    }
}
