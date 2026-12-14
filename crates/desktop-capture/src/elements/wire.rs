//! Binary, bounded IPC: native identities and rectangles only. No general
//! serialization format or text fields, even on error.
use super::{Hit, Request};
use lexift_capture::{ElementCandidate, Point, Rect, WindowCandidate, WindowToken};
use std::{
    collections::HashSet,
    io::{self, ErrorKind, Read, Write},
};

pub(super) const MAX_NODES: usize = 128;
pub(super) const MAX_ID: usize = 129;
const REQUEST: usize = 48;
const LIMIT: usize = 4 + MAX_NODES * (24 + 4 * MAX_ID);
const ROOT: u16 = u16::MAX;

fn invalid() -> io::Error {
    ErrorKind::InvalidData.into()
}
fn u32le(input: &mut &[u8]) -> io::Result<u32> {
    let (word, tail) = input.split_first_chunk::<4>().ok_or_else(invalid)?;
    *input = tail;
    Ok(u32::from_le_bytes(*word))
}
fn u16le(input: &mut &[u8]) -> io::Result<u16> {
    let (word, tail) = input.split_first_chunk::<2>().ok_or_else(invalid)?;
    *input = tail;
    Ok(u16::from_le_bytes(*word))
}
fn rectangle(data: &mut &[u8]) -> io::Result<Rect> {
    let r = Rect::new(
        u32le(data)? as i32,
        u32le(data)? as i32,
        u32le(data)? as i32,
        u32le(data)? as i32,
    );
    if !r.valid() {
        return Err(invalid());
    }
    Ok(r)
}
fn coords(r: Rect) -> [i32; 4] {
    [r.left, r.top, r.right, r.bottom]
}

pub(super) fn send_ready(pipe: &mut impl Write, ready: bool) -> io::Result<()> {
    pipe.write_all(if ready { b"LXR1" } else { b"LXU1" })?;
    pipe.flush()
}

pub(super) fn receive_ready(pipe: &mut impl Read) -> io::Result<()> {
    let mut magic = [0; 4];
    pipe.read_exact(&mut magic)?;
    match &magic {
        b"LXR1" => Ok(()),
        b"LXU1" => Err(ErrorKind::Unsupported.into()),
        _ => Err(invalid()),
    }
}

pub fn send_request(pipe: &mut impl Write, request: Request) -> io::Result<()> {
    let w = request.window;
    let mut out = Vec::with_capacity(REQUEST);
    out.extend_from_slice(b"LXG1");
    out.extend_from_slice(&(w.window.0 as i64).to_le_bytes());
    for word in [w.process_id, request.thread, w.order] {
        out.extend_from_slice(&word.to_le_bytes());
    }
    for edge in coords(w.bounds)
        .into_iter()
        .chain([request.point.x, request.point.y])
    {
        out.extend_from_slice(&edge.to_le_bytes());
    }
    debug_assert_eq!(out.len(), REQUEST);
    pipe.write_all(&out)?;
    pipe.flush()
}

pub fn receive_request(pipe: &mut impl Read) -> io::Result<Request> {
    let mut bytes = [0u8; REQUEST];
    pipe.read_exact(&mut bytes)?;
    if &bytes[..4] != b"LXG1" {
        return Err(invalid());
    }
    let token = i64::from_le_bytes(bytes[4..12].try_into().unwrap());
    let mut rest = &bytes[12..];
    let process_id = u32le(&mut rest)?;
    let thread = u32le(&mut rest)?;
    let order = u32le(&mut rest)?;
    let bounds = rectangle(&mut rest)?;
    let point = Point {
        x: u32le(&mut rest)? as i32,
        y: u32le(&mut rest)? as i32,
    };
    if token == 0 || process_id == 0 || thread == 0 || !bounds.contains(point) {
        return Err(invalid());
    }
    let window = WindowCandidate {
        window: WindowToken(token.try_into().map_err(|_| invalid())?),
        process_id,
        bounds,
        order,
    };
    Ok(Request {
        window,
        point,
        thread,
    })
}

pub fn send_hit(pipe: &mut impl Write, hit: &Hit) -> io::Result<()> {
    if hit.nodes.len() > MAX_NODES {
        return Err(invalid());
    }
    let mut out = Vec::with_capacity(256);
    out.extend_from_slice(&u16::from(hit.leaf).to_le_bytes());
    out.extend_from_slice(&(hit.nodes.len() as u16).to_le_bytes());
    for (index, node) in hit.nodes.iter().enumerate() {
        if !(2..=MAX_ID).contains(&node.id.len()) {
            return Err(invalid());
        }
        let parent = match &node.parent {
            Some(id) => hit.nodes[..index]
                .iter()
                .position(|p| p.id == *id)
                .ok_or_else(invalid)? as u16,
            None => ROOT,
        };
        out.extend_from_slice(&parent.to_le_bytes());
        out.extend_from_slice(&(node.id.len() as u16).to_le_bytes());
        out.extend_from_slice(&node.order.to_le_bytes());
        for word in coords(node.bounds).iter().chain(node.id.iter()) {
            out.extend_from_slice(&word.to_le_bytes());
        }
    }
    pipe.write_all(&(out.len() as u32).to_le_bytes())?;
    pipe.write_all(&out)?;
    pipe.flush()
}

pub fn receive_hit(pipe: &mut impl Read, request: Request) -> io::Result<Hit> {
    let mut len = [0; 4];
    pipe.read_exact(&mut len)?;
    let size = u32::from_le_bytes(len) as usize;
    if !(4..=LIMIT).contains(&size) {
        return Err(invalid());
    }
    let mut bytes = vec![0; size];
    pipe.read_exact(&mut bytes)?;
    let mut rest = &bytes[..];
    let leaf = match u16le(&mut rest)? {
        0 => false,
        1 => true,
        _ => return Err(invalid()),
    };
    let count = u16le(&mut rest)? as usize;
    if count > MAX_NODES || (leaf && count == 0) {
        return Err(invalid());
    }
    let mut nodes = Vec::<ElementCandidate>::with_capacity(count);
    let mut ids = HashSet::new();
    for i in 0..count {
        let parent = u16le(&mut rest)?;
        let parent = match parent {
            ROOT if i == 0 => None,
            p if (p as usize) < i => Some(nodes[p as usize].id.clone()),
            _ => return Err(invalid()),
        };
        let n = u16le(&mut rest)? as usize;
        if !(2..=MAX_ID).contains(&n) {
            return Err(invalid());
        }
        let order = u32le(&mut rest)?;
        let bounds = rectangle(&mut rest)?;
        if !bounds.contains(request.point) || nodes.last().is_some_and(|prev| order <= prev.order) {
            return Err(invalid());
        }
        let id = (0..n)
            .map(|_| u32le(&mut rest).map(|x| x as i32))
            .collect::<io::Result<Vec<_>>>()?;
        if id[0] as u32 != request.window.process_id || !ids.insert(id.clone()) {
            return Err(invalid());
        }
        nodes.push(ElementCandidate {
            window: request.window.window,
            id,
            parent,
            bounds,
            order,
        });
    }
    if !rest.is_empty() {
        return Err(invalid());
    }
    Ok(Hit { nodes, leaf })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Request {
        Request {
            window: WindowCandidate {
                window: WindowToken(3),
                process_id: 8,
                bounds: Rect::new(-200, -60, 160, 140),
                order: 3,
            },
            thread: 19,
            point: Point { x: -22, y: 2 },
        }
    }
    #[test]
    fn only_a_full_readiness_signal_allows_queries() {
        let mut bytes = vec![];
        send_ready(&mut bytes, true).unwrap();
        for n in 0..bytes.len() {
            assert!(receive_ready(&mut &bytes[..n]).is_err());
        }
        receive_ready(&mut &bytes[..]).unwrap();
        bytes.clear();
        send_ready(&mut bytes, false).unwrap();
        assert_eq!(
            receive_ready(&mut &bytes[..]).unwrap_err().kind(),
            ErrorKind::Unsupported
        );
        assert_eq!(
            receive_ready(&mut &b"LXG1"[..]).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }
    #[test]
    fn geometry_request_rejects_truncation_missing_owner_and_points_outside() {
        let req = fixture();
        let mut out = vec![];
        send_request(&mut out, req).unwrap();
        for n in 0..REQUEST {
            assert!(receive_request(&mut &out[..n]).is_err());
        }
        assert_eq!(receive_request(&mut &out[..]).unwrap(), req);
        for start in [0, 4, 12, 16] {
            let mut bad = out.clone();
            bad[start..start + 4].fill(0);
            assert!(receive_request(&mut &bad[..]).is_err())
        }
        out[40..44].copy_from_slice(&160i32.to_le_bytes());
        assert!(receive_request(&mut &out[..]).is_err());
    }
    #[test]
    fn bounded_tree_round_trips_and_rejects_bad_parent_owner_and_lengths() {
        let req = fixture();
        let root = ElementCandidate {
            window: req.window.window,
            id: vec![8, 1],
            parent: None,
            bounds: req.window.bounds,
            order: 1,
        };
        let leaf = ElementCandidate {
            parent: Some(root.id.clone()),
            id: vec![8, 2],
            bounds: Rect::new(-70, 1, 0, 20),
            order: 2,
            ..root.clone()
        };
        let hit = Hit {
            nodes: vec![root, leaf],
            leaf: true,
        };
        let mut out = vec![];
        send_hit(&mut out, &hit).unwrap();
        let read = receive_hit(&mut &out[..], req).unwrap();
        assert!(read.leaf && read.nodes == hit.nodes);
        for end in 0..out.len() {
            assert!(receive_hit(&mut &out[..end], req).is_err());
        }
        for index in [0, 4, 8, 10, 32, 40, 42, 64] {
            let mut corrupt = out.clone();
            corrupt[index] ^= 0x80;
            assert!(receive_hit(&mut &corrupt[..], req).is_err(), "{index}");
        }
    }
}
