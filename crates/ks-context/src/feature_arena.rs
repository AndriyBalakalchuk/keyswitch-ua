//! Reusable zero-allocation ordered feature map bit-exact to `IndexMap<String, f64>`.
//!
//! Preserves exact first-insertion order, in-place overwrite on duplicate keys, and exact float values while storing
//! all feature names contiguously in one reusable byte arena indexed by an open-addressed FxHash table. Hot inference
//! paths (`ContextModel::predict`, `VersionedPrefixModel::predict_with_evidence`) borrow a thread-local arena and
//! score directly from it without allocating a single `String` or `IndexMap` per word.

use ks_cast::To as _;
use std::cell::RefCell;
use std::fmt;

/// Initial power-of-two slot capacity (covers normal 170-feature vectors with load <= 0.35 and no rehashing).
const INITIAL_SLOTS: usize = 512;

/// Small fixed-capacity UTF-8 buffer on the stack for formatting short constant-bounded feature prefixes without heap
/// allocation.
pub(crate) struct StackStr<const N: usize> {
    buf: [u8; N],
    len: usize,
}

impl<const N: usize> StackStr<N> {
    pub(crate) fn new() -> Self {
        StackStr { buf: [0; N], len: 0 }
    }

    pub(crate) fn clear(&mut self) {
        self.len = 0;
    }

    pub(crate) fn pop_ascii(&mut self) {
        self.len -= 1;
    }

    pub(crate) fn as_str(&self) -> &str {
        std::str::from_utf8(&self.buf[..self.len]).expect("StackStr stores valid UTF-8")
    }
}

impl<const N: usize> fmt::Write for StackStr<N> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.buf[self.len..self.len + text.len()].copy_from_slice(text.as_bytes());
        self.len += text.len();
        Ok(())
    }
}

/// Zero-cost `fmt::Write` sink appending valid UTF-8 directly into the contiguous name arena.
struct Utf8Vec<'a>(&'a mut Vec<u8>);

impl fmt::Write for Utf8Vec<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

#[inline]
fn fxhash_bytes(bytes: &[u8]) -> usize {
    let mut hash = 0_u64;
    let (chunks, rem) = bytes.as_chunks::<8>();
    for chunk in chunks {
        let word = u64::from_le_bytes(*chunk);
        hash = (hash.rotate_left(5) ^ word).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
    for &byte in rem {
        hash = (hash.rotate_left(5) ^ u64::from(byte)).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
    // The low 32 bits, the same on every target: `to` saturates, and on a 32-bit one every hash would become usize::MAX and
    // put every name in one chain of slots.
    (hash ^ (hash >> 32)).low::<u32>().to::<usize>()
}

#[inline]
fn cap_min(cap: f64, value: f64) -> f64 {
    if value < cap { value } else { cap }
}

/// Ordered string-to-float map backed by a single reusable UTF-8 byte arena.
pub(crate) struct FeatureArena {
    /// Contiguous valid UTF-8 bytes of all stored feature names.
    names: Vec<u8>,
    /// `(start, end, value)` in exact first-insertion order.
    entries: Vec<(u32, u32, f64)>,
    /// Power-of-two open-addressed FxHash table storing `entry_index + 1` (`0` = empty).
    slots: Vec<u32>,
}

impl FeatureArena {
    pub(crate) fn new() -> Self {
        FeatureArena { names: Vec::with_capacity(4096), entries: Vec::with_capacity(256), slots: vec![0; INITIAL_SLOTS] }
    }

    pub(crate) fn clear(&mut self) {
        self.names.clear();
        self.entries.clear();
        self.slots.fill(0);
    }

    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    fn name_bytes(&self, index: usize) -> &[u8] {
        let (start, end, _) = self.entries[index];
        &self.names[start.to::<usize>()..end.to::<usize>()]
    }

    #[inline]
    fn name_str(&self, index: usize) -> &str {
        std::str::from_utf8(self.name_bytes(index)).expect("FeatureArena stores valid UTF-8")
    }

    fn rebuild_index(&mut self) {
        self.slots.fill(0);
        let mask = self.slots.len() - 1;
        for (index, &(start, end, _)) in self.entries.iter().enumerate() {
            let mut slot = fxhash_bytes(&self.names[start.to::<usize>()..end.to::<usize>()]) & mask;
            while self.slots[slot] != 0 {
                slot = (slot + 1) & mask;
            }
            self.slots[slot] = (index + 1).to::<u32>();
        }
    }

    fn rehash(&mut self) {
        let new_len = self.slots.len() * 2;
        self.slots.resize(new_len, 0);
        self.rebuild_index();
    }

    fn finish_insert_at(&mut self, mark: usize, value: f64) {
        let end = self.names.len();
        let key = &self.names[mark..end];
        let mask = self.slots.len() - 1;
        let mut slot = fxhash_bytes(key) & mask;
        loop {
            let existing = self.slots[slot];
            if existing == 0 {
                let index = self.entries.len();
                self.entries.push((mark.to::<u32>(), end.to::<u32>(), value));
                self.slots[slot] = (index + 1).to::<u32>();
                if self.entries.len() * 2 >= self.slots.len() {
                    self.rehash();
                }
                return;
            }
            let index = (existing - 1).to::<usize>();
            let (s, e, _) = self.entries[index];
            if &self.names[s.to::<usize>()..e.to::<usize>()] == key {
                self.names.truncate(mark);
                self.entries[index].2 = value;
                return;
            }
            slot = (slot + 1) & mask;
        }
    }

    fn finish_add_capped_at(&mut self, mark: usize, step: f64, cap: f64) {
        let end = self.names.len();
        let key = &self.names[mark..end];
        let mask = self.slots.len() - 1;
        let mut slot = fxhash_bytes(key) & mask;
        loop {
            let existing = self.slots[slot];
            if existing == 0 {
                let index = self.entries.len();
                self.entries.push((mark.to::<u32>(), end.to::<u32>(), cap_min(cap, step)));
                self.slots[slot] = (index + 1).to::<u32>();
                if self.entries.len() * 2 >= self.slots.len() {
                    self.rehash();
                }
                return;
            }
            let index = (existing - 1).to::<usize>();
            let (s, e, _) = self.entries[index];
            if &self.names[s.to::<usize>()..e.to::<usize>()] == key {
                self.names.truncate(mark);
                self.entries[index].2 = cap_min(cap, self.entries[index].2 + step);
                return;
            }
            slot = (slot + 1) & mask;
        }
    }

    /// Insert or overwrite `name` with `value`.
    pub(crate) fn insert(&mut self, name: &str, value: f64) {
        let mark = self.names.len();
        self.names.extend_from_slice(name.as_bytes());
        self.finish_insert_at(mark, value);
    }

    /// Format a feature name directly into the arena and insert or overwrite it with `value`.
    pub(crate) fn insert_fmt(&mut self, args: fmt::Arguments<'_>, value: f64) {
        use fmt::Write as _;
        let mark = self.names.len();
        let _ = Utf8Vec(&mut self.names).write_fmt(args);
        self.finish_insert_at(mark, value);
    }

    /// Add `step` (capped at `cap`) to the feature named `prefix + suffix` without allocating.
    pub(crate) fn add_capped_parts(&mut self, prefix: &str, suffix: &str, step: f64, cap: f64) {
        let mark = self.names.len();
        self.names.extend_from_slice(prefix.as_bytes());
        self.names.extend_from_slice(suffix.as_bytes());
        self.finish_add_capped_at(mark, step, cap);
    }

    /// Look up the current value of `name`.
    #[cfg(test)]
    pub(crate) fn get(&self, name: &str) -> Option<f64> {
        let key = name.as_bytes();
        let mask = self.slots.len() - 1;
        let mut slot = fxhash_bytes(key) & mask;
        loop {
            let existing = self.slots[slot];
            if existing == 0 {
                return None;
            }
            let index = (existing - 1).to::<usize>();
            if self.name_bytes(index) == key {
                return Some(self.entries[index].2);
            }
            slot = (slot + 1) & mask;
        }
    }

    /// Insert every `(name, value)` pair in order.
    pub(crate) fn extend_pairs(&mut self, pairs: Vec<(String, f64)>) {
        for (name, value) in pairs {
            self.insert(&name, value);
        }
    }

    /// Keep only entries satisfying `keep(name, value)` in their original order.
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(&str, f64) -> bool) {
        let names = &self.names;
        self.entries.retain(|&(start, end, value)| {
            let name = std::str::from_utf8(&names[start.to::<usize>()..end.to::<usize>()]).expect("valid UTF-8");
            keep(name, value)
        });
        self.rebuild_index();
    }

    /// Append `(prefix + name, value)` for every non-zero entry in `0..limit` without allocating temporary `String`s.
    pub(crate) fn push_prefixed_nonzero(&mut self, prefix: &str, limit: usize) {
        let count = limit.min(self.entries.len());
        let prefix_bytes = prefix.as_bytes();
        for index in 0..count {
            let (start, end, value) = self.entries[index];
            if value == 0.0 {
                continue;
            }
            let mark = self.names.len();
            self.names.extend_from_slice(prefix_bytes);
            self.names.extend_from_within(start.to::<usize>()..end.to::<usize>());
            self.finish_insert_at(mark, value);
        }
    }

    /// Copy every non-zero entry of `self` into `into` under `prefix`, clearing `into` first.
    pub(crate) fn copy_prefixed_nonzero_into(&self, prefix: &str, into: &mut FeatureArena) {
        into.clear();
        let prefix_bytes = prefix.as_bytes();
        for &(start, end, value) in &self.entries {
            if value == 0.0 {
                continue;
            }
            let mark = into.names.len();
            into.names.extend_from_slice(prefix_bytes);
            into.names.extend_from_slice(&self.names[start.to::<usize>()..end.to::<usize>()]);
            into.finish_insert_at(mark, value);
        }
    }

    /// Visit `(name, value)` in exact first-insertion order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&str, f64)> {
        (0..self.entries.len()).map(|index| (self.name_str(index), self.entries[index].2))
    }

    /// Materialize into an `IndexMap<String, f64>` for public callers that inspect the map directly.
    pub(crate) fn to_index_map(&self) -> indexmap::IndexMap<String, f64> {
        let mut map = indexmap::IndexMap::with_capacity(self.entries.len());
        for (name, value) in self.iter() {
            map.insert(name.to_owned(), value);
        }
        map
    }
}

thread_local! {
    static ARENA_PRIMARY: RefCell<FeatureArena> = RefCell::new(FeatureArena::new());
    static ARENA_SECONDARY: RefCell<FeatureArena> = RefCell::new(FeatureArena::new());
}

/// Borrow the thread-local primary feature arena (cleared before use).
pub(crate) fn with_arena<R>(f: impl FnOnce(&mut FeatureArena) -> R) -> R {
    ARENA_PRIMARY.with(|cell| {
        let mut arena = cell.borrow_mut();
        arena.clear();
        f(&mut arena)
    })
}

/// Borrow both thread-local arenas simultaneously (for `KeptNextWord` prefixing without allocations).
pub(crate) fn with_two_arenas<R>(f: impl FnOnce(&mut FeatureArena, &mut FeatureArena) -> R) -> R {
    ARENA_PRIMARY.with(|first| {
        ARENA_SECONDARY.with(|second| {
            let mut a = first.borrow_mut();
            let mut b = second.borrow_mut();
            a.clear();
            b.clear();
            f(&mut a, &mut b)
        })
    })
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn arena_matches_indexmap_order_overwrite_caps_retain_rehash_and_prefix() {
        with_two_arenas(|arena, kept| {
            arena.insert("bias", 1.0);
            arena.insert_fmt(format_args!("dir:{}", 1), 2.0);
            arena.insert("zero", 0.0);
            // Overwrite keeps original position.
            arena.insert("bias", 3.0);
            assert_eq!(arena.get("bias"), Some(3.0));
            assert_eq!(arena.get("missing"), None);

            // Capped addition: new entry, repeat entry below cap, repeat entry hitting cap, and step > cap.
            arena.add_capped_parts("c:", "ab", 0.6, 1.0);
            arena.add_capped_parts("c:", "ab", 0.2, 1.0);
            assert!((arena.get("c:ab").unwrap() - 0.8).abs() < 1e-12);
            arena.add_capped_parts("c:", "ab", 0.5, 1.0);
            assert_eq!(arena.get("c:ab"), Some(1.0));
            arena.add_capped_parts("c:", "big", 2.0, 1.0);
            assert_eq!(arena.get("c:big"), Some(1.0));

            // Push enough entries to trigger rehash (> 256) and probe collisions on both insert and add_capped.
            for idx in 0..300 {
                arena.insert_fmt(format_args!("k:{idx}"), 1.0);
            }
            for idx in 0..40 {
                arena.add_capped_parts("g:", &format!("v{idx}"), 0.5, 1.0);
            }
            assert!(arena.len() > 340);

            // Prefixed copy to secondary arena drops zeros; push_prefixed_nonzero prefixes within same arena.
            arena.copy_prefixed_nonzero_into("kept:", kept);
            assert!(kept.get("kept:zero").is_none());
            assert_eq!(kept.get("kept:bias"), Some(3.0));
            let before_len = arena.len();
            arena.push_prefixed_nonzero("head:", 4);
            assert!(arena.len() > before_len);
            assert!(arena.get("head:zero").is_none());
            assert_eq!(arena.get("head:bias"), Some(3.0));

            // Extend pairs + retain + to_index_map preserve insertion order.
            arena.extend_pairs(vec![("extra".to_owned(), 7.0)]);
            arena.retain(|name, value| value != 0.0 && !name.starts_with("k:"));
            let map = arena.to_index_map();
            assert_eq!(map.get_index(0), Some((&"bias".to_owned(), &3.0)));
            assert_eq!(map.get("extra"), Some(&7.0));
            assert!(!map.contains_key("zero"));
        });
        with_arena(|a| {
            a.insert("only", 1.0);
            assert_eq!(a.len(), 1);
        });
        // Trigger rehash inside `add_capped_parts` on a fresh arena (`INITIAL_SLOTS == 512`).
        let mut fresh = FeatureArena::new();
        for idx in 0..300 {
            fresh.add_capped_parts("p:", &format!("k{idx}"), 1.0, 4.0);
        }
        assert_eq!(fresh.len(), 300);
    }

    #[test]
    fn a_name_lands_in_the_same_slot_on_a_32_and_a_64_bit_target() {
        // A hash wider than 32 bits saturates to usize::MAX on a 32-bit target, and every name lands in one chain.
        let names: Vec<String> = (0..300).map(|index| format!("w:слово{index}")).collect();
        for name in &names {
            assert!(fxhash_bytes(name.as_bytes()) <= u32::MAX.to::<usize>(), "{name}");
        }
        let mask = INITIAL_SLOTS - 1;
        let slots: std::collections::HashSet<usize> = names.iter().map(|name| fxhash_bytes(name.as_bytes()) & mask).collect();
        assert!(slots.len() > names.len() / 2, "{} slots for {} names", slots.len(), names.len());
    }
}
