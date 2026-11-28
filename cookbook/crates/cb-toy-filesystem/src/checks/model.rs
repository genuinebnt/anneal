//! The reference model: a map from path to node, plus file contents by identity (so hard links share data). Every
//! random operation runs on both the filesystem and the model, and they must agree.

use std::collections::{BTreeMap, HashMap};

use crate::device::BlockDevice;
use crate::errors::R;
use crate::fs::{Fs, Kind, Node};

#[derive(Clone, Debug)]
pub(crate) enum Op {
    Create(String),
    Mkdir(String),
    Write(String, u64, Vec<u8>),
    Read(String, u64, usize),
    Truncate(String, u64),
    Unlink(String),
    Rmdir(String),
    Rename(String, String),
    Link(String, String),
}
pub(crate) struct ReadResult(pub(crate) Option<Vec<u8>>);

pub(crate) fn apply_op<D: BlockDevice>(fs: &mut Fs<D>, op: &Op) -> (R<()>, ReadResult) {
    let mut rr = ReadResult(None);
    let r = match op {
        Op::Create(p) => fs.create(p).map(|_| ()),
        Op::Mkdir(p) => fs.mkdir(p).map(|_| ()),
        Op::Write(p, o, d) => fs.write(p, *o, d).map(|_| ()),
        Op::Read(p, o, l) => fs.read(p, *o, *l).map(|d| rr.0 = Some(d)),
        Op::Truncate(p, s) => fs.truncate(p, *s),
        Op::Unlink(p) => fs.unlink(p),
        Op::Rmdir(p) => fs.rmdir(p),
        Op::Rename(a, b) => fs.rename(a, b),
        Op::Link(a, b) => fs.link(a, b),
    };
    (r, rr)
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum MNode {
    Dir,
    File(usize),
}
/// The reference implementation: a map from path to node, plus file contents by identity (so hard links share data).
#[derive(Default)]
pub(crate) struct Model {
    pub(crate) nodes: BTreeMap<String, MNode>,
    data: HashMap<usize, Vec<u8>>,
    next: usize,
}
impl Model {
    fn parent_ok(&self, p: &str) -> bool {
        match p.rfind('/') {
            Some(0) => true,
            Some(i) => self.nodes.get(&p[..i]) == Some(&MNode::Dir),
            None => false,
        }
    }
    fn has_children(&self, p: &str) -> bool {
        let pre = format!("{p}/");
        self.nodes.keys().any(|k| k.starts_with(&pre))
    }
    pub(crate) fn apply(&mut self, op: &Op) -> (Result<(), ()>, Option<Vec<u8>>) {
        let mut rd = None;
        let r = match op {
            Op::Create(p) | Op::Mkdir(p) => {
                if self.nodes.contains_key(p) || !self.parent_ok(p) {
                    Err(())
                } else if matches!(op, Op::Mkdir(_)) {
                    self.nodes.insert(p.clone(), MNode::Dir);
                    Ok(())
                } else {
                    self.next += 1;
                    self.data.insert(self.next, Vec::new());
                    self.nodes.insert(p.clone(), MNode::File(self.next));
                    Ok(())
                }
            }
            Op::Write(p, off, d) => match self.nodes.get(p) {
                Some(MNode::File(id)) => {
                    if !d.is_empty() {
                        let v = self.data.get_mut(id).unwrap();
                        let end = *off as usize + d.len();
                        if v.len() < end {
                            v.resize(end, 0);
                        }
                        v[*off as usize..end].copy_from_slice(d);
                    }
                    Ok(())
                }
                _ => Err(()),
            },
            Op::Read(p, off, len) => match self.nodes.get(p) {
                Some(MNode::File(id)) => {
                    let v = &self.data[id];
                    let s = (*off as usize).min(v.len());
                    rd = Some(v[s..(s + len).min(v.len())].to_vec());
                    Ok(())
                }
                _ => Err(()),
            },
            Op::Truncate(p, s) => match self.nodes.get(p) {
                Some(MNode::File(id)) => {
                    self.data.get_mut(id).unwrap().resize(*s as usize, 0);
                    Ok(())
                }
                _ => Err(()),
            },
            Op::Unlink(p) => match self.nodes.get(p) {
                Some(MNode::File(_)) => {
                    self.nodes.remove(p);
                    Ok(())
                }
                _ => Err(()),
            },
            Op::Rmdir(p) => {
                if self.nodes.get(p) == Some(&MNode::Dir) && !self.has_children(p) {
                    self.nodes.remove(p);
                    Ok(())
                } else {
                    Err(())
                }
            }
            Op::Link(a, b) => match self.nodes.get(a).cloned() {
                Some(MNode::File(id)) if !self.nodes.contains_key(b) && self.parent_ok(b) => {
                    self.nodes.insert(b.clone(), MNode::File(id));
                    Ok(())
                }
                _ => Err(()),
            },
            Op::Rename(a, b) => self.rename(a, b),
        };
        (r, rd)
    }
    fn rename(&mut self, a: &str, b: &str) -> Result<(), ()> {
        let src = self.nodes.get(a).cloned().ok_or(())?;
        if !self.parent_ok(b) {
            return Err(());
        }
        if src == MNode::Dir && b.starts_with(&format!("{a}/")) {
            return Err(());
        }
        if a == b {
            return Ok(());
        }
        if let Some(dst) = self.nodes.get(b).cloned() {
            match (&src, &dst) {
                (MNode::File(x), MNode::File(y)) if x == y => return Ok(()),
                (MNode::File(_), MNode::File(_)) => {}
                (MNode::Dir, MNode::Dir) if !self.has_children(b) => {}
                _ => return Err(()),
            }
            self.nodes.remove(b);
        }
        self.nodes.remove(a);
        self.nodes.insert(b.to_string(), src.clone());
        if src == MNode::Dir {
            let pre = format!("{a}/");
            let moved: Vec<String> = self
                .nodes
                .keys()
                .filter(|k| k.starts_with(&pre))
                .cloned()
                .collect();
            for k in moved {
                let v = self.nodes.remove(&k).unwrap();
                self.nodes.insert(format!("{b}/{}", &k[pre.len()..]), v);
            }
        }
        Ok(())
    }
    pub(crate) fn dump(&self) -> BTreeMap<String, Node> {
        let mut out = BTreeMap::new();
        let subdirs = |p: &str| {
            let pre = if p == "/" {
                "/".to_string()
            } else {
                format!("{p}/")
            };
            self.nodes
                .iter()
                .filter(|(k, v)| {
                    **v == MNode::Dir && k.starts_with(&pre) && !k[pre.len()..].contains('/')
                })
                .count()
        };
        out.insert(
            "/".to_string(),
            Node {
                kind: Kind::Dir,
                data: Vec::new(),
                nlink: 2 + subdirs("/") as u16,
            },
        );
        for (p, n) in &self.nodes {
            out.insert(
                p.clone(),
                match n {
                    MNode::Dir => Node {
                        kind: Kind::Dir,
                        data: Vec::new(),
                        nlink: 2 + subdirs(p) as u16,
                    },
                    MNode::File(id) => Node {
                        kind: Kind::File,
                        data: self.data[id].clone(),
                        nlink: self
                            .nodes
                            .values()
                            .filter(|v| **v == MNode::File(*id))
                            .count() as u16,
                    },
                },
            );
        }
        out
    }
}
