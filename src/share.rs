//! A graph as a link.
//!
//! The graph becomes bytes, the bytes are compressed, and the result is written with 64 characters
//! that are allowed in an address. A link comes from anywhere, so reading one trusts nothing.

use crate::graph::Graph;
use crate::kind::{Kind, Slot};
use std::collections::BTreeMap;

const VERSION: u8 = 1;
/// No graph needs more than this, not even with the most nodes.
const MOST_BYTES: usize = 32 * 1024;
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const KEEP: u8 = 0;
const THREAD: u8 = 1;
const VALUE: u8 = 2;

/// The link was cut off, changed, or made by a newer version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadLink;

pub fn to_link(graph: &Graph) -> String {
    let index: BTreeMap<u32, u8> = graph.nodes().enumerate().map(|(n, (id, _))| (id, n as u8)).collect();
    let mut bytes = vec![VERSION, graph.len() as u8];
    for (_, node) in graph.nodes() {
        bytes.push(node.kind as u8);
        for at in [node.x, node.y] {
            bytes.extend((at.round() as i16).to_le_bytes());
        }
        for (plug, input) in node.plugs.iter().zip(node.kind.inputs()) {
            match plug.from {
                Some(from) => bytes.extend([THREAD, index[&from]]),
                None if plug.value == input.slot.start() => bytes.push(KEEP),
                None => {
                    bytes.push(VALUE);
                    if matches!(input.slot, Slot::Color(_)) {
                        bytes.extend(plug.value.map(|part| (part * 255.0).round() as u8));
                    } else {
                        bytes.extend(plug.value[0].to_le_bytes());
                    }
                }
            }
        }
    }
    encode(&miniz_oxide::deflate::compress_to_vec(&bytes, 9))
}

pub fn from_link(link: &str) -> Result<Graph, BadLink> {
    let packed = decode(link).ok_or(BadLink)?;
    let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(&packed, MOST_BYTES).map_err(|_| BadLink)?;
    let mut bytes = Reader(&bytes);
    let [version, count] = bytes.take()?;
    if version != VERSION {
        return Err(BadLink);
    }
    let mut graph = Graph::new();
    let mut ids = Vec::new();
    // Threads can go to nodes that come later, so they are tied at the end.
    let mut threads = Vec::new();
    for n in 0..count {
        let [kind] = bytes.take()?;
        let kind = Kind::from_number(kind).ok_or(BadLink)?;
        let (x, y) = (f32::from(i16::from_le_bytes(bytes.take()?)), f32::from(i16::from_le_bytes(bytes.take()?)));
        let id = if n == 0 {
            // The picture is always the first.
            graph.place(Graph::PICTURE, x, y);
            (kind == Kind::Picture).then_some(Graph::PICTURE)
        } else {
            graph.add(kind, x, y)
        };
        let id = id.ok_or(BadLink)?;
        ids.push(id);
        for (input, spec) in kind.inputs().iter().enumerate() {
            match bytes.take()? {
                [KEEP] => {}
                [THREAD] => threads.push((bytes.take::<1>()?[0], id, input)),
                [VALUE] if matches!(spec.slot, Slot::Color(_)) => {
                    graph.set(id, input, bytes.take()?.map(|part: u8| f32::from(part) / 255.0));
                }
                [VALUE] => graph.set(id, input, [f32::from_le_bytes(bytes.take()?); 3]),
                _ => return Err(BadLink),
            }
        }
    }
    for (from, to, input) in threads {
        let from = *ids.get(usize::from(from)).ok_or(BadLink)?;
        graph.connect(from, to, input).map_err(|_| BadLink)?;
    }
    if ids.is_empty() || !bytes.0.is_empty() { Err(BadLink) } else { Ok(graph) }
}

struct Reader<'b>(&'b [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], BadLink> {
        let (first, rest) = self.0.split_first_chunk().ok_or(BadLink)?;
        self.0 = rest;
        Ok(*first)
    }
}

fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let bits = (0..3).fold(0, |bits, n| bits << 8 | u32::from(chunk.get(n).copied().unwrap_or(0)));
        for n in 0..=chunk.len() {
            text.push(char::from(LETTERS[(bits >> (18 - 6 * n) & 63) as usize]));
        }
    }
    text
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    for chunk in text.as_bytes().chunks(4) {
        let mut bits = 0;
        for n in 0..4 {
            let part = match chunk.get(n) {
                Some(letter) => LETTERS.iter().position(|l| l == letter)? as u32,
                None => 0,
            };
            bits = bits << 6 | part;
        }
        if chunk.len() == 1 {
            return None;
        }
        bytes.extend(&bits.to_be_bytes()[1..chunk.len()]);
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::presets::Preset;

    #[test]
    fn a_link_brings_everything_back() {
        for preset in Preset::ALL {
            let mut graph = preset.graph();
            let places: Vec<_> = graph.nodes().map(|(id, node)| (id, node.x.round(), node.y.round())).collect();
            for (id, x, y) in places {
                graph.place(id, x, y);
            }
            let link = to_link(&graph);
            let back = from_link(&link).unwrap();
            assert!(back.same_shape(&graph), "{preset:?}");
            assert_eq!(to_link(&back), link, "{preset:?}");
            assert!(link.len() < 700, "{preset:?} takes {} letters", link.len());
        }
    }

    #[test]
    fn a_broken_link_is_no_problem() {
        let link = to_link(&Preset::Silk.graph());
        for end in 0..link.len() {
            assert_eq!(from_link(&link[..end]), Err(BadLink), "cut off after {end}");
        }
        for text in ["", "A", "hello", "😀", "%20", "____", "AAAAAAAAAAAAAAAA"] {
            assert_eq!(from_link(text), Err(BadLink), "{text}");
        }
        // Every single byte replaced: whatever comes out, nothing crashes and nothing runs in circles.
        let packed = decode(&link).unwrap();
        let bytes = miniz_oxide::inflate::decompress_to_vec(&packed).unwrap();
        for n in 0..bytes.len() {
            for value in [0, 1, 2, 7, 127, 128, 255] {
                let mut bytes = bytes.clone();
                bytes[n] = value;
                if let Ok(graph) = from_link(&encode(&miniz_oxide::deflate::compress_to_vec(&bytes, 1))) {
                    assert_eq!(graph.order().len(), graph.len());
                }
            }
        }
    }
}
