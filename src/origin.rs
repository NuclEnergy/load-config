use std::{collections::HashMap, rc::Rc};

use crate::error::member_segment;

/// Records which file or environment variable each part of a value came from.
#[derive(Debug, Default)]
pub(crate) struct Origins {
    /// `None` means the same origin as the parent.
    name: Option<Rc<str>>,
    /// Keyed by path segment. Holds only the parts whose origin differs.
    children: HashMap<String, Origins>,
}

impl Origins {
    /// Names the origin, unless a directive at the same place already loaded the
    /// value from somewhere else.
    pub(crate) fn or_named(mut self, name: &str) -> Self {
        self.name.get_or_insert_with(|| name.into());
        self
    }

    /// Starts the origins of a map that overrides another one with `self`.
    pub(crate) fn same_name(&self) -> Self {
        Self {
            name: self.name.clone(),
            children: HashMap::new(),
        }
    }

    /// Removes the origins of a member, which then no longer depend on the parent.
    pub(crate) fn take_member(&mut self, key: &str) -> Self {
        let mut child = self
            .children
            .remove(&member_segment(key))
            .unwrap_or_default();
        child.name = child.name.or_else(|| self.name.clone());
        child
    }

    /// Sets the origins of a member, replacing any that it had.
    pub(crate) fn add_member(&mut self, key: &str, child: Self) {
        self.add(member_segment(key), child);
    }

    pub(crate) fn add_element(&mut self, index: usize, child: Self) {
        self.add(format!("[{index}]"), child);
    }

    fn add(&mut self, segment: String, child: Self) {
        if child.name.is_some() || !child.children.is_empty() {
            self.children.insert(segment, child);
        } else {
            self.children.remove(&segment);
        }
    }

    /// Finds the origin of the value at `path`, written as in `Error`.
    pub(crate) fn find(&self, path: &str) -> Option<&str> {
        let mut node = self;
        let mut name = self.name.as_deref();
        let mut rest = path;

        while let Some((child, remaining)) = node.step(rest) {
            node = child;
            name = child.name.as_deref().or(name);
            rest = remaining;
        }

        // An error about a value with several origins may be about any of them:
        // serde does not say which flattened field is wrong.
        if rest.is_empty() && !node.children.is_empty() {
            return None;
        }

        name
    }

    fn step<'a>(&self, path: &'a str) -> Option<(&Self, &'a str)> {
        self.children.iter().find_map(|(segment, child)| {
            let rest = path.strip_prefix(segment.as_str())?;
            let is_whole_segment = rest.is_empty() || rest.starts_with(['.', '[']);
            is_whole_segment.then(|| (child, rest.strip_prefix('.').unwrap_or(rest)))
        })
    }
}
