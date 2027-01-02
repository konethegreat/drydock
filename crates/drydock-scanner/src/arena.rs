//! Contiguous arena-allocated directory tree for low-RAM disk scanning.

use drydock_core::DirectorySummary;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Compact index referencing a node inside an `ArenaTree`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(pub u32);

/// Compact ID referencing an interned lowercase file extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExtId(pub u16);

/// Shared UTF-8 string pool avoiding one heap allocation per filename.
#[derive(Debug, Default)]
pub struct StringPool {
    data: String,
}

impl StringPool {
    /// Appends `value` and returns its `(offset, len)` byte slice coordinates.
    pub fn intern(&mut self, value: &str) -> (u32, u16) {
        let offset = u32::try_from(self.data.len()).unwrap_or(u32::MAX);
        let max_len = usize::from(u16::MAX);
        let slice = if value.len() <= max_len {
            value
        } else {
            let mut end = max_len;
            while end > 0 && !value.is_char_boundary(end) {
                end -= 1;
            }
            &value[..end]
        };
        self.data.push_str(slice);
        (offset, slice.len() as u16)
    }

    /// Reads back a previously interned slice.
    pub fn get(&self, offset: u32, len: u16) -> &str {
        let start = offset as usize;
        let end = start.saturating_add(len as usize).min(self.data.len());
        self.data.get(start..end).unwrap_or("")
    }
}

/// Interner mapping lowercase file extensions to compact `u16` IDs.
#[derive(Debug)]
pub struct ExtInterner {
    map: HashMap<String, ExtId>,
    values: Vec<String>,
}

impl Default for ExtInterner {
    fn default() -> Self {
        Self {
            map: HashMap::new(),
            values: vec![String::new()],
        }
    }
}

impl ExtInterner {
    /// ID reserved for directories or files without an extension.
    pub const NONE: ExtId = ExtId(0);

    /// Interns an extension case-insensitively.
    pub fn intern(&mut self, ext: &str) -> ExtId {
        if ext.is_empty() {
            return Self::NONE;
        }
        let lower = ext.to_ascii_lowercase();
        if let Some(&id) = self.map.get(&lower) {
            return id;
        }
        if self.values.len() >= usize::from(u16::MAX) {
            return Self::NONE;
        }
        let id = ExtId(self.values.len() as u16);
        self.values.push(lower.clone());
        self.map.insert(lower, id);
        id
    }

    /// Looks up the lowercase extension string for an ID.
    pub fn get(&self, id: ExtId) -> &str {
        self.values
            .get(id.0 as usize)
            .map(String::as_str)
            .unwrap_or("")
    }
}

/// Single file or directory record stored inside the flat arena vector.
#[derive(Debug, Clone)]
pub struct ArenaNode {
    pub parent: Option<NodeId>,
    pub name_offset: u32,
    pub name_len: u16,
    pub ext_id: ExtId,
    pub is_dir: bool,
    pub own_bytes: u64,
    pub subtree_bytes: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub first_child: Option<NodeId>,
    pub next_sibling: Option<NodeId>,
}

/// Flat arena-allocated tree representing a scanned filesystem root.
#[derive(Debug)]
pub struct ArenaTree {
    root_path: PathBuf,
    nodes: Vec<ArenaNode>,
    strings: StringPool,
    exts: ExtInterner,
}

impl ArenaTree {
    /// Creates a new tree anchored at `root_path`.
    pub fn new(root_path: impl Into<PathBuf>) -> Self {
        let root_path = root_path.into();
        let mut tree = Self {
            root_path: root_path.clone(),
            nodes: Vec::new(),
            strings: StringPool::default(),
            exts: ExtInterner::default(),
        };
        let root_name = root_path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| root_path.to_string_lossy().into_owned());
        let (name_offset, name_len) = tree.strings.intern(&root_name);
        tree.nodes.push(ArenaNode {
            parent: None,
            name_offset,
            name_len,
            ext_id: ExtInterner::NONE,
            is_dir: true,
            own_bytes: 0,
            subtree_bytes: 0,
            file_count: 0,
            dir_count: 0,
            first_child: None,
            next_sibling: None,
        });
        tree
    }

    /// Root node identifier (`NodeId(0)`).
    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    /// Root path on disk.
    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    /// Total number of nodes stored in the arena.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// True if the tree holds no nodes (never true for a constructed tree).
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Adds a child file or directory under `parent`.
    pub fn add_child(
        &mut self,
        parent: NodeId,
        name: &str,
        is_dir: bool,
        own_bytes: u64,
    ) -> NodeId {
        let (name_offset, name_len) = self.strings.intern(name);
        let ext_id = if is_dir {
            ExtInterner::NONE
        } else {
            Path::new(name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| self.exts.intern(e))
                .unwrap_or(ExtInterner::NONE)
        };
        let id = NodeId(self.nodes.len() as u32);
        let prev_first = self.nodes[parent.0 as usize].first_child;
        self.nodes.push(ArenaNode {
            parent: Some(parent),
            name_offset,
            name_len,
            ext_id,
            is_dir,
            own_bytes,
            subtree_bytes: own_bytes,
            file_count: u64::from(!is_dir),
            dir_count: 0,
            first_child: None,
            next_sibling: prev_first,
        });
        self.nodes[parent.0 as usize].first_child = Some(id);
        id
    }

    /// Borrows a node by identifier.
    pub fn node(&self, id: NodeId) -> Option<&ArenaNode> {
        self.nodes.get(id.0 as usize)
    }

    /// Returns the stored name of `id`.
    pub fn name_of(&self, id: NodeId) -> &str {
        self.node(id)
            .map(|n| self.strings.get(n.name_offset, n.name_len))
            .unwrap_or("")
    }

    /// Returns the interned lowercase extension of `id`.
    pub fn ext_of(&self, id: NodeId) -> &str {
        self.node(id).map(|n| self.exts.get(n.ext_id)).unwrap_or("")
    }

    /// Reconstructs the full path of `id` relative to `root_path`.
    pub fn path_of(&self, id: NodeId) -> PathBuf {
        let mut parts = Vec::new();
        let mut cur = Some(id);
        while let Some(cid) = cur {
            let node = &self.nodes[cid.0 as usize];
            if node.parent.is_some() {
                parts.push(self.strings.get(node.name_offset, node.name_len));
            }
            cur = node.parent;
        }
        let mut path = self.root_path.clone();
        for part in parts.into_iter().rev() {
            path.push(part);
        }
        path
    }

    /// Returns direct child IDs of `parent`.
    pub fn children_of(&self, parent: NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut cur = self.node(parent).and_then(|n| n.first_child);
        while let Some(cid) = cur {
            out.push(cid);
            cur = self.nodes[cid.0 as usize].next_sibling;
        }
        out
    }

    /// Computes bottom-up subtree bytes, file counts, and directory counts.
    pub fn rollup_sizes(&mut self) {
        for i in (1..self.nodes.len()).rev() {
            let child_bytes = self.nodes[i].subtree_bytes;
            let child_files = self.nodes[i].file_count;
            let child_dirs = self.nodes[i].dir_count + u64::from(self.nodes[i].is_dir);
            if let Some(parent) = self.nodes[i].parent {
                let p = &mut self.nodes[parent.0 as usize];
                p.subtree_bytes = p.subtree_bytes.saturating_add(child_bytes);
                p.file_count = p.file_count.saturating_add(child_files);
                p.dir_count = p.dir_count.saturating_add(child_dirs);
            }
        }
    }

    /// Converts a node into a bounded `DirectorySummary`.
    pub fn summary_of(&self, id: NodeId) -> Option<DirectorySummary> {
        let node = self.node(id)?;
        Some(DirectorySummary {
            path: self.path_of(id).to_string_lossy().into_owned(),
            bytes: node.subtree_bytes,
            file_count: node.file_count,
            dir_count: node.dir_count,
            is_dir: node.is_dir,
        })
    }

    /// Returns the largest `limit` directories under `parent`, sorted descending by size.
    pub fn top_children(&self, parent: NodeId, limit: usize) -> Vec<DirectorySummary> {
        let mut items: Vec<DirectorySummary> = self
            .children_of(parent)
            .into_iter()
            .filter_map(|id| self.summary_of(id))
            .collect();
        items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.path.cmp(&b.path)));
        items.truncate(limit);
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_tree_has_only_root_with_zero_bytes() {
        let mut tree = ArenaTree::new("D:\\sample");
        tree.rollup_sizes();
        let root = tree.summary_of(tree.root()).unwrap();
        assert_eq!(root.bytes, 0);
        assert_eq!(root.file_count, 0);
        assert_eq!(root.dir_count, 0);
        assert_eq!(tree.len(), 1);
    }

    #[test]
    fn rollup_sizes_aggregates_nested_directories() {
        let mut tree = ArenaTree::new("D:\\root");
        let root = tree.root();
        let a = tree.add_child(root, "alpha", true, 0);
        let b = tree.add_child(root, "beta", true, 0);
        let nested = tree.add_child(a, "nested", true, 0);
        tree.add_child(a, "one.txt", false, 100);
        tree.add_child(nested, "two.RS", false, 400);
        tree.add_child(b, "three.log", false, 200);

        tree.rollup_sizes();

        let root_sum = tree.summary_of(root).unwrap();
        assert_eq!(root_sum.bytes, 700);
        assert_eq!(root_sum.file_count, 3);
        assert_eq!(root_sum.dir_count, 3);

        let top = tree.top_children(root, 2);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].bytes, 500);
        assert_eq!(top[1].bytes, 200);
        assert!(tree
            .path_of(nested)
            .ends_with(Path::new("alpha").join("nested")));
    }

    #[test]
    fn extension_interner_is_case_insensitive() {
        let mut tree = ArenaTree::new("D:\\exts");
        let f1 = tree.add_child(tree.root(), "a.PNG", false, 10);
        let f2 = tree.add_child(tree.root(), "b.png", false, 20);
        assert_eq!(tree.ext_of(f1), "png");
        assert_eq!(tree.ext_of(f2), "png");
        assert_eq!(tree.node(f1).unwrap().ext_id, tree.node(f2).unwrap().ext_id);
    }

    #[test]
    fn string_pool_truncates_safely_on_utf8_boundary() {
        let mut pool = StringPool::default();
        let long = "é".repeat(40_000);
        let (off, len) = pool.intern(&long);
        let got = pool.get(off, len);
        assert!(got.len() <= usize::from(u16::MAX));
        assert!(got.is_char_boundary(got.len()));
    }
}
