//! OPML 2.0 import/export. Outline groups map to tags (one level deep).
use crate::model::Subscription;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};

#[derive(Debug, thiserror::Error)]
#[error("OPML: {0}")]
pub struct OpmlError(String);

pub fn import(xml: &str) -> Result<Vec<Subscription>, OpmlError> {
    let mut r = Reader::from_str(xml);
    let mut groups: Vec<Option<String>> = Vec::new();
    let mut out: Vec<Subscription> = Vec::new();
    loop {
        match r.read_event().map_err(|e| OpmlError(e.to_string()))? {
            Event::Start(e) if e.name().as_ref() == b"outline" => {
                if let Some(s) = sub(&e, &groups) { out.push(s); groups.push(None) }
                else { groups.push(attr(&e, b"text").or_else(|| attr(&e, b"title"))) }
            }
            Event::Empty(e) if e.name().as_ref() == b"outline" => {
                if let Some(s) = sub(&e, &groups) { out.push(s) }
            }
            Event::End(e) if e.name().as_ref() == b"outline" => { groups.pop(); }
            Event::Eof => break,
            _ => {}
        }
    }
    // Same feed in several groups → one subscription, several tags.
    let mut merged: Vec<Subscription> = Vec::new();
    for s in out {
        match merged.iter_mut().find(|m| m.url == s.url) {
            Some(m) => for t in s.tags { if !m.tags.contains(&t) { m.tags.push(t) } },
            None => merged.push(s),
        }
    }
    Ok(merged)
}

fn sub(e: &BytesStart, groups: &[Option<String>]) -> Option<Subscription> {
    let url = attr(e, b"xmlUrl")?;
    let title = attr(e, b"title").or_else(|| attr(e, b"text")).unwrap_or_else(|| url.clone());
    let tags = groups.iter().flatten().cloned().collect();
    let mut s = Subscription::new(url, title); s.tags = tags; Some(s)
}

fn attr(e: &BytesStart, name: &[u8]) -> Option<String> {
    e.attributes().flatten().find(|a| a.key.as_ref() == name)
        .and_then(|a| a.unescape_value().ok().map(|v| v.into_owned()))
}

/// Untagged feeds at the top level; tagged feeds under one outline per (first) tag... and
/// under every tag they carry, so import(export(x)) gives back the same tag sets.
pub fn export(subs: &[Subscription]) -> String {
    let mut w = Writer::new_with_indent(Vec::new(), b' ', 2);
    let mut tags: Vec<&String> = Vec::new();
    for s in subs { for t in &s.tags { if !tags.contains(&t) { tags.push(t) } } }
    let feed = |w: &mut Writer<Vec<u8>>, s: &Subscription| {
        w.create_element("outline")
            .with_attributes([("type", "rss"), ("text", s.title.as_str()), ("title", s.title.as_str()), ("xmlUrl", s.url.as_str())])
            .write_empty().unwrap();
    };
    w.create_element("opml").with_attribute(("version", "2.0")).write_inner_content(|w| {
        w.create_element("head").write_inner_content(|w| {
            w.create_element("title").write_text_content(quick_xml::events::BytesText::new("Tang feeds"))?; Ok(())
        })?;
        w.create_element("body").write_inner_content(|w| {
            for s in subs.iter().filter(|s| s.tags.is_empty()) { feed(w, s) }
            for t in &tags {
                w.create_element("outline").with_attributes([("text", t.as_str()), ("title", t.as_str())])
                    .write_inner_content(|w| { for s in subs.iter().filter(|s| s.tags.contains(t)) { feed(w, s) } Ok(()) })?;
            }
            Ok(())
        })?;
        Ok(())
    }).unwrap();
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s.push_str(&String::from_utf8(w.into_inner()).unwrap());
    s.push('\n');
    s
}
