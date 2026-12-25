//! Freeze an oversized projection only for the continuation reads. This
//! preserves both the captured task revision and the evidence record boundary.
use serde_json::{json, Value};
use std::collections::VecDeque;

pub(super) const LIMIT: usize = 24 * 1024;
const CACHE_BYTES: usize = 512 * 1024;

#[derive(Default)]
pub(super) struct Pages(VecDeque<Projection>);

struct Projection {
    id: String,
    text: String,
    offset: usize,
}

impl Pages {
    pub(super) fn first(&mut self, text: String, revision: Option<&Value>) -> Option<Value> {
        if text.len() > CACHE_BYTES {
            return None;
        }
        // Two concurrent reads on either side of a handoff. Abandoned pages
        // stay bounded even if the caller disappeared without another read.
        while self.0.len() >= 4
            || self.0.iter().map(|p| p.text.len()).sum::<usize>() + text.len() > CACHE_BYTES
        {
            self.0.pop_front();
        }
        let id = rand::random::<u64>().to_string();
        self.0.push_back(Projection {
            id: id.clone(),
            text,
            offset: 0,
        });
        self.part(&id, 0, revision)
    }
    pub(super) fn next(&mut self, id: &str, offset: u64) -> Option<Value> {
        self.part(id, offset, None)
    }
    fn part(&mut self, id: &str, offset: u64, revision: Option<&Value>) -> Option<Value> {
        let index = self
            .0
            .iter()
            .position(|p| p.id == id && p.offset as u64 == offset)?;
        let page = &mut self.0[index];
        let remaining = &page.text[page.offset..];
        // The JSON document itself is UTF-8. Quotes and backslashes need
        // one additional byte when embedded in the response.
        let mut bytes = LIMIT - 192; // Includes the first page's changeRevision.
        let mut len = 0;
        for b in remaining.bytes() {
            let cost = if matches!(b, b'"' | b'\\') { 2 } else { 1 };
            if bytes < cost {
                break;
            }
            len += 1;
            bytes -= cost;
        }
        while !remaining.is_char_boundary(len) {
            len -= 1;
        }
        let next = page.offset + len;
        let more = next < page.text.len();
        let mut value = json!({"id":id,"offset":page.offset,"part":&remaining[..len],"next":more.then_some(next)});
        if let Some(revision) = revision {
            value["changeRevision"] = revision.clone();
        }
        if len == 0 || serde_json::to_vec(&value).unwrap().len() > LIMIT {
            return None;
        }
        if more {
            page.offset = next;
        } else {
            self.0.remove(index);
        }
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_utf8_pages_preserve_escaped_output_and_release_at_end() {
        let mut pages = Pages::default();
        for text in [
            "a".repeat(LIMIT + 1),
            serde_json::to_string(
                &json!({"stdout":"\0".repeat(16384),"stderr":"🦀\\中文".repeat(4096)}),
            )
            .unwrap(),
        ] {
            let mut page = pages
                .first(text.clone(), Some(&json!(u64::MAX.to_string())))
                .unwrap();
            let mut received = String::new();
            loop {
                assert!(serde_json::to_vec(&page).unwrap().len() <= LIMIT);
                assert_eq!(page["offset"], received.len());
                received.push_str(page["part"].as_str().unwrap());
                let Some(next) = page["next"].as_u64() else {
                    break;
                };
                assert_eq!(received.len() as u64, next);
                let id = page["id"].as_str().unwrap();
                assert!(pages.next(id, next - 1).is_none());
                page = pages.next(id, next).unwrap();
            }
            assert_eq!(received, text);
            assert!(pages.0.is_empty());
        }
    }
    #[test]
    fn bounded_even_if_callers_disappear() {
        let mut pages = Pages::default();
        let first = pages.first("a".repeat(LIMIT + 1), None).unwrap();
        for _ in 0..10 {
            pages.first("x".repeat(140 * 1024), None).unwrap();
        }
        assert!(pages
            .next(
                first["id"].as_str().unwrap(),
                first["next"].as_u64().unwrap()
            )
            .is_none());
        assert_eq!(pages.0.len(), 3);
        assert!(pages.first("a".repeat(CACHE_BYTES + 1), None).is_none());
    }
}
