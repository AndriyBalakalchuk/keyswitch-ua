//! Compact tables of strings: one UTF-8 arena plus offsets for mutable builders, and front-coded sorted blocks for
//! read-only lexicons and lookup tables.
//!
//! A lexicon has hundreds of thousands of words; a map of `String`s would spend more on the allocations than on the
//! text. Sorted UTF-8 is sorted by code point, the order of Python's `sorted` and `bisect` over `str`. Front-coding
//! sorted blocks of 32 words (and one-byte alphabet codes when a table holds non-ASCII text of at most 254 distinct
//! characters) cuts memory by 4-6x while keeping exact `bisect_left` and exact membership queries.

use ks_cast::To as _;
use std::cmp::Ordering;

/// Entries per front-coded block: small enough to scan inside L1 cache, large enough to shrink block offsets 16x.
const COMPACT_BLOCK_SIZE: usize = 16;
/// Stack scratch buffer width for lookups; strings longer than this spill to a `Vec<u8>`.
const SMALL_BUF_CAPACITY: usize = 256;
/// Maximum alphabet size for one-byte character coding (`1..=254`, reserving `0` and `255`).
const MAX_COMPACT_ALPHABET: usize = 254;
/// Upper code-point bound handled by the fast stack bitset when collecting a table's alphabet.
const FAST_BITSET_LIMIT: usize = 0x8000;
/// Sentinel `u16` slot for the dominant frequency value (e.g. a lexicon supplement's synthetic floor).
const VALUE_COMMON_SENTINEL: u16 = u16::MAX - 1;
/// Sentinel `u16` slot for rare values stored in the sorted `apart` table.
const VALUE_APART_SENTINEL: u16 = u16::MAX;
/// Largest non-negative value stored directly inside a `u16` slot.
const VALUE_DIRECT_MAX: i64 = 65_533;

/// Stack-backed byte buffer for allocation-free lookups on normal words and feature names.
enum SmallBuf {
    Stack([u8; SMALL_BUF_CAPACITY], usize),
    Heap(Vec<u8>),
}

impl SmallBuf {
    fn new() -> Self {
        SmallBuf::Stack([0; SMALL_BUF_CAPACITY], 0)
    }

    fn as_slice(&self) -> &[u8] {
        match self {
            SmallBuf::Stack(buf, len) => &buf[..*len],
            SmallBuf::Heap(vec) => vec.as_slice(),
        }
    }

    fn len(&self) -> usize {
        match self {
            SmallBuf::Stack(_, len) => *len,
            SmallBuf::Heap(vec) => vec.len(),
        }
    }

    fn clear(&mut self) {
        match self {
            SmallBuf::Stack(_, len) => *len = 0,
            SmallBuf::Heap(vec) => vec.clear(),
        }
    }

    fn truncate(&mut self, new_len: usize) {
        match self {
            SmallBuf::Stack(_, len) => *len = (*len).min(new_len),
            SmallBuf::Heap(vec) => vec.truncate(new_len),
        }
    }

    fn push(&mut self, byte: u8) {
        self.extend_from_slice(&[byte]);
    }

    fn extend_from_slice(&mut self, slice: &[u8]) {
        match self {
            SmallBuf::Stack(buf, len) if *len + slice.len() <= SMALL_BUF_CAPACITY => {
                buf[*len..*len + slice.len()].copy_from_slice(slice);
                *len += slice.len();
            }
            SmallBuf::Stack(buf, len) => {
                let mut vec = Vec::with_capacity(*len + slice.len());
                vec.extend_from_slice(&buf[..*len]);
                vec.extend_from_slice(slice);
                *self = SmallBuf::Heap(vec);
            }
            SmallBuf::Heap(vec) => vec.extend_from_slice(slice),
        }
    }
}

fn write_varint(out: &mut Vec<u8>, mut value: usize) {
    while value >= 0x80 {
        out.push(((value & 0x7F) | 0x80).to::<u8>());
        value >>= 7;
    }
    out.push(value.to::<u8>());
}

#[inline]
fn read_varint(data: &[u8], at: &mut usize) -> usize {
    let byte = data[*at];
    *at += 1;
    if byte < 0x80 {
        return usize::from(byte);
    }
    let mut value = usize::from(byte & 0x7F);
    let mut shift = 7u32;
    loop {
        let next = data[*at];
        *at += 1;
        value |= usize::from(next & 0x7F) << shift;
        if next < 0x80 {
            return value;
        }
        shift += 7;
    }
}

fn shared_prefix_len(left: &[u8], right: &[u8]) -> usize {
    left.iter().zip(right).take_while(|(a, b)| a == b).count()
}

/// How strings inside a [`CompactWords`] table are encoded as bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Encoding {
    Utf8,
    /// Sorted distinct characters mapped to `1..=chars.len()`, preserving Unicode code-point order, plus a compact
    /// direct lookup slice for code points in `lut_base..lut_base + lut.len()` (`0` = absent).
    Alphabet { chars: Vec<char>, lut_base: usize, lut: Vec<u8> },
}

/// A query string encoded in a [`CompactWords`]'s byte space. When the query contains a character absent from a
/// one-byte alphabet, `missing` holds `(prefix_len, lower_code)` so comparisons still preserve exact Unicode order.
struct EncodedQuery {
    bytes: SmallBuf,
    missing: Option<(usize, u8)>,
}

impl Encoding {
    fn from_alphabet(chars: Vec<char>) -> Self {
        let mut min_bmp = usize::MAX;
        let mut max_bmp = 0usize;
        for &c in &chars {
            let cp = c.to::<usize>();
            if cp < FAST_BITSET_LIMIT {
                min_bmp = min_bmp.min(cp);
                max_bmp = max_bmp.max(cp);
            }
        }
        let (lut_base, lut) = if min_bmp <= max_bmp && max_bmp - min_bmp < 4096 {
            let mut table = vec![0_u8; max_bmp - min_bmp + 1];
            for (index, &c) in chars.iter().enumerate() {
                let cp = c.to::<usize>();
                if cp <= max_bmp {
                    table[cp - min_bmp] = (index + 1).to::<u8>();
                }
            }
            (min_bmp, table)
        } else {
            (0, Vec::new())
        };
        Encoding::Alphabet { chars, lut_base, lut }
    }

    #[inline]
    fn alphabet_code(chars: &[char], lut_base: usize, lut: &[u8], c: char) -> Result<u8, u8> {
        let cp = c.to::<usize>();
        if !lut.is_empty() && cp >= lut_base && cp - lut_base < lut.len() {
            let code = lut[cp - lut_base];
            if code != 0 {
                return Ok(code);
            }
        }
        match chars.binary_search(&c) {
            Ok(index) => Ok((index + 1).to::<u8>()),
            Err(pos) => Err(pos.to::<u8>()),
        }
    }

    /// Encode `word` for exact lookup (`find`/`contains`): returns `None` immediately if any character is absent.
    #[inline]
    fn encode_exact(&self, word: &str) -> Option<SmallBuf> {
        let mut bytes = SmallBuf::new();
        match self {
            Encoding::Utf8 => {
                bytes.extend_from_slice(word.as_bytes());
                Some(bytes)
            }
            Encoding::Alphabet { chars, lut_base, lut } => {
                for c in word.chars() {
                    let cp = c.to::<usize>();
                    let code = if !lut.is_empty() && cp >= *lut_base && cp - *lut_base < lut.len() {
                        let found = lut[cp - *lut_base];
                        if found == 0 {
                            return None;
                        }
                        found
                    } else if !lut.is_empty() && chars.last().is_some_and(|&last| last.to::<usize>() < *lut_base + lut.len()) {
                        return None;
                    } else {
                        match chars.binary_search(&c) {
                            Ok(index) => (index + 1).to::<u8>(),
                            Err(_) => return None,
                        }
                    };
                    bytes.push(code);
                }
                Some(bytes)
            }
        }
    }

    fn encode_query(&self, word: &str) -> EncodedQuery {
        let mut bytes = SmallBuf::new();
        match self {
            Encoding::Utf8 => {
                bytes.extend_from_slice(word.as_bytes());
                EncodedQuery { bytes, missing: None }
            }
            Encoding::Alphabet { chars, lut_base, lut } => {
                for c in word.chars() {
                    match Self::alphabet_code(chars, *lut_base, lut, c) {
                        Ok(code) => bytes.push(code),
                        Err(pos) => {
                            let prefix_len = bytes.len();
                            return EncodedQuery { bytes, missing: Some((prefix_len, pos)) };
                        }
                    }
                }
                EncodedQuery { bytes, missing: None }
            }
        }
    }

    fn decode_into(&self, encoded: &[u8], out: &mut String) {
        out.clear();
        match self {
            Encoding::Utf8 => out.push_str(std::str::from_utf8(encoded).expect("stored UTF-8 is valid")),
            Encoding::Alphabet { chars, .. } => {
                for &code in encoded {
                    out.push(chars[usize::from(code) - 1]);
                }
            }
        }
    }
}

fn compare_missing(stored: &[u8], prefix: &[u8], lower_code: u8) -> Ordering {
    let prefix_len = prefix.len();
    let common = stored.len().min(prefix_len);
    match stored[..common].cmp(&prefix[..common]) {
        Ordering::Equal if stored.len() <= prefix_len => Ordering::Less,
        Ordering::Equal if stored[prefix_len] <= lower_code => Ordering::Less,
        Ordering::Equal => Ordering::Greater,
        other @ (Ordering::Less | Ordering::Greater) => other,
    }
}

/// A read-only sorted set of unique strings stored in front-coded blocks of 32.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompactWords {
    encoding: Encoding,
    data: Vec<u8>,
    blocks: Vec<u32>,
    len: usize,
}

impl Default for CompactWords {
    fn default() -> Self {
        CompactWords::empty()
    }
}

impl CompactWords {
    #[must_use]
    pub fn empty() -> Self {
        CompactWords { encoding: Encoding::Utf8, data: Vec::new(), blocks: Vec::new(), len: 0 }
    }

    /// Build from a strictly ascending sequence of strings (`a < b`).
    pub fn from_sorted<'a, I>(words: I) -> Self
    where
        I: IntoIterator<Item = &'a str>,
        I::IntoIter: Clone,
    {
        let iter = words.into_iter();
        let mut count = 0usize;
        let mut has_non_ascii = false;
        let mut total_bytes = 0usize;
        for word in iter.clone() {
            count += 1;
            total_bytes += word.len();
            if !word.is_ascii() {
                has_non_ascii = true;
            }
        }
        if count == 0 {
            return CompactWords::empty();
        }
        let encoding = if has_non_ascii {
            let mut fast = [0_u64; FAST_BITSET_LIMIT / 64];
            let mut high: Vec<char> = Vec::new();
            for word in iter.clone() {
                for c in word.chars() {
                    let cp = c.to::<usize>();
                    if cp < FAST_BITSET_LIMIT {
                        fast[cp / 64] |= 1_u64 << (cp % 64);
                    } else {
                        high.push(c);
                    }
                }
            }
            let mut alphabet: Vec<char> = Vec::new();
            for (word_idx, &bits) in fast.iter().enumerate() {
                let mut remaining = bits;
                while remaining != 0 {
                    let bit = remaining.trailing_zeros().to::<usize>();
                    let cp = (word_idx * 64 + bit).to::<u32>();
                    alphabet.push(char::from_u32(cp).expect("marked from char"));
                    remaining &= remaining - 1;
                }
            }
            if !high.is_empty() {
                high.sort_unstable();
                high.dedup();
                alphabet.extend(high);
            }
            if alphabet.len() <= MAX_COMPACT_ALPHABET {
                Encoding::from_alphabet(alphabet)
            } else {
                Encoding::Utf8
            }
        } else {
            Encoding::Utf8
        };

        // Direct BMP lookup table during construction avoids binary-searching the alphabet per character.
        let fast_lut: Vec<u8> = match &encoding {
            Encoding::Alphabet { chars, .. } => {
                let max_bmp = chars.iter().copied().filter(|&c| c.to::<usize>() < FAST_BITSET_LIMIT).map(ks_cast::To::to::<usize>).max().unwrap_or(0);
                let mut lut = vec![0_u8; max_bmp + 1];
                for (index, &c) in chars.iter().enumerate() {
                    let cp = c.to::<usize>();
                    if cp < lut.len() {
                        lut[cp] = (index + 1).to::<u8>();
                    }
                }
                lut
            }
            Encoding::Utf8 => Vec::new(),
        };

        let mut data = Vec::with_capacity((total_bytes / 3).max(64));
        let mut blocks = Vec::with_capacity(count.div_ceil(COMPACT_BLOCK_SIZE));
        let mut prev = Vec::<u8>::new();
        let mut current = Vec::<u8>::new();
        for (index, word) in iter.enumerate() {
            current.clear();
            match &encoding {
                Encoding::Utf8 => current.extend_from_slice(word.as_bytes()),
                Encoding::Alphabet { chars, .. } => {
                    for c in word.chars() {
                        let cp = c.to::<usize>();
                        let code = if cp < fast_lut.len() {
                            fast_lut[cp]
                        } else {
                            (chars.binary_search(&c).expect("alphabet collected from input") + 1).to::<u8>()
                        };
                        current.push(code);
                    }
                }
            }
            if index % COMPACT_BLOCK_SIZE == 0 {
                blocks.push(u32::try_from(data.len()).expect("compact word table stays under 4 GiB"));
                write_varint(&mut data, current.len());
                data.extend_from_slice(&current);
            } else {
                let shared = shared_prefix_len(&prev, &current);
                let suffix = &current[shared..];
                write_varint(&mut data, shared);
                write_varint(&mut data, suffix.len());
                data.extend_from_slice(suffix);
            }
            std::mem::swap(&mut prev, &mut current);
        }
        data.shrink_to_fit();
        blocks.shrink_to_fit();
        CompactWords { encoding, data, blocks, len: count }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.len
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Raw encoded bytes of entry 0 of `block`, plus the offset of entry 1 right after it.
    fn block_head(&self, block: usize) -> (&[u8], usize) {
        let mut at = self.blocks[block].to::<usize>();
        let length = read_varint(&self.data, &mut at);
        (&self.data[at..at + length], at + length)
    }

    fn block_len(&self, block: usize) -> usize {
        COMPACT_BLOCK_SIZE.min(self.len - block * COMPACT_BLOCK_SIZE)
    }

    /// Fast LCP-tracked search when every character of `q` is encodable (`missing == None`): never copies entries into
    /// a scratch buffer and compares each byte of `q` at most once across the entire block.
    fn search_exact_bytes(&self, q: &[u8]) -> (usize, bool) {
        if self.len == 0 {
            return (0, false);
        }
        let (mut low, mut high) = (0, self.blocks.len());
        while low < high {
            let middle = usize::midpoint(low, high);
            if self.block_head(middle).0 < q {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        if low < self.blocks.len() && self.block_head(low).0 == q {
            return (low * COMPACT_BLOCK_SIZE, true);
        }
        let Some(block) = low.checked_sub(1) else {
            return (0, false);
        };
        let (head, mut at) = self.block_head(block);
        let count = self.block_len(block);
        let mut lcp = shared_prefix_len(head, q);
        for offset in 1..count {
            let shared = read_varint(&self.data, &mut at);
            let suffix_len = read_varint(&self.data, &mut at);
            let suffix = &self.data[at..at + suffix_len];
            at += suffix_len;
            match shared.cmp(&lcp) {
                Ordering::Greater => {}
                Ordering::Less => return (block * COMPACT_BLOCK_SIZE + offset, false),
                Ordering::Equal => {
                    let more = shared_prefix_len(suffix, &q[lcp..]);
                    lcp += more;
                    match (suffix.get(more), q.get(lcp)) {
                        (None, None) => return (block * COMPACT_BLOCK_SIZE + offset, true),
                        (None, Some(_)) => {}
                        (Some(_), None) => return (block * COMPACT_BLOCK_SIZE + offset, false),
                        (Some(&a), Some(&b)) if a < b => {}
                        (Some(_), Some(_)) => return (block * COMPACT_BLOCK_SIZE + offset, false),
                    }
                }
            }
        }
        (block * COMPACT_BLOCK_SIZE + count, false)
    }

    /// Combined `lower_bound` and exact-match search: `(index, exact)`.
    fn search(&self, word: &str) -> (usize, bool) {
        if self.len == 0 {
            return (0, false);
        }
        let query = self.encoding.encode_query(word);
        let Some((prefix_len, lower_code)) = query.missing else {
            return self.search_exact_bytes(query.bytes.as_slice());
        };
        let prefix = &query.bytes.as_slice()[..prefix_len];
        let (mut low, mut high) = (0, self.blocks.len());
        while low < high {
            let middle = usize::midpoint(low, high);
            if compare_missing(self.block_head(middle).0, prefix, lower_code) == Ordering::Less {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        let Some(block) = low.checked_sub(1) else {
            return (0, false);
        };
        let (head, mut at) = self.block_head(block);
        let count = self.block_len(block);
        let mut buf = SmallBuf::new();
        buf.extend_from_slice(head);
        for offset in 1..count {
            let shared = read_varint(&self.data, &mut at);
            let suffix_len = read_varint(&self.data, &mut at);
            buf.truncate(shared);
            buf.extend_from_slice(&self.data[at..at + suffix_len]);
            at += suffix_len;
            if compare_missing(buf.as_slice(), prefix, lower_code) != Ordering::Less {
                return (block * COMPACT_BLOCK_SIZE + offset, false);
            }
        }
        (block * COMPACT_BLOCK_SIZE + count, false)
    }

    /// Exact index of `word`, if present.
    #[must_use]
    pub fn find(&self, word: &str) -> Option<usize> {
        let encoded = self.encoding.encode_exact(word)?;
        let (index, exact) = self.search_exact_bytes(encoded.as_slice());
        exact.then_some(index)
    }

    /// `bisect_left`: index of the first entry `>= word`, or `self.len()`.
    #[must_use]
    pub fn lower_bound(&self, word: &str) -> usize {
        self.search(word).0
    }

    /// Whether the set holds `word`.
    #[must_use]
    pub fn contains(&self, word: &str) -> bool {
        self.find(word).is_some()
    }

    /// Whether any entry starts with `prefix`.
    #[must_use]
    pub fn has_prefix(&self, prefix: &str) -> bool {
        if prefix.is_empty() {
            return !self.is_empty();
        }
        let index = self.lower_bound(prefix);
        if index >= self.len {
            return false;
        }
        let mut buf = String::new();
        self.get_into(index, &mut buf);
        buf.starts_with(prefix)
    }

    /// Decode the `index`-th string into `out`.
    pub fn get_into(&self, index: usize, out: &mut String) {
        let block = index / COMPACT_BLOCK_SIZE;
        let offset = index % COMPACT_BLOCK_SIZE;
        let (head, mut at) = self.block_head(block);
        let mut buf = SmallBuf::new();
        buf.extend_from_slice(head);
        for _ in 0..offset {
            let shared = read_varint(&self.data, &mut at);
            let suffix_len = read_varint(&self.data, &mut at);
            buf.truncate(shared);
            buf.extend_from_slice(&self.data[at..at + suffix_len]);
            at += suffix_len;
        }
        self.encoding.decode_into(buf.as_slice(), out);
    }

    /// The `index`-th string as an owned `String`.
    #[must_use]
    pub fn get(&self, index: usize) -> String {
        let mut out = String::new();
        self.get_into(index, &mut out);
        out
    }

    /// Call `visitor(index, word)` for each entry in `start..end`, reusing one scratch buffer.
    pub fn for_each_range(&self, start: usize, end: usize, mut visitor: impl FnMut(usize, &str)) {
        let end = end.min(self.len);
        if start >= end {
            return;
        }
        let mut cursor = self.cursor(start, end);
        while let Some((index, word)) = cursor.peek() {
            visitor(index, word);
            cursor.advance();
        }
    }

    /// Call `visitor(index, word)` for every entry in sorted order, reusing one scratch buffer.
    pub fn for_each(&self, visitor: impl FnMut(usize, &str)) {
        self.for_each_range(0, self.len, visitor);
    }

    /// A sequential cursor over `start..end` that decodes entries in order without random-access block rescans.
    #[must_use]
    pub fn cursor(&self, start: usize, end: usize) -> CompactCursor<'_> {
        let end = end.min(self.len);
        let start = start.min(end);
        let mut cursor = CompactCursor {
            table: self,
            index: start,
            end,
            at: 0,
            raw: SmallBuf::new(),
            text: String::new(),
            primed: false,
        };
        if start < end {
            cursor.seek_block(start);
        }
        cursor
    }

    /// Iterate over all words in sorted order.
    #[must_use]
    pub fn iter(&self) -> CompactIter<'_> {
        CompactIter { cursor: self.cursor(0, self.len) }
    }
}

impl<'a> IntoIterator for &'a CompactWords {
    type Item = String;
    type IntoIter = CompactIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Sequential decoding cursor over a range of [`CompactWords`].
pub struct CompactCursor<'a> {
    table: &'a CompactWords,
    index: usize,
    end: usize,
    at: usize,
    raw: SmallBuf,
    text: String,
    primed: bool,
}

impl CompactCursor<'_> {
    fn seek_block(&mut self, target: usize) {
        let block = target / COMPACT_BLOCK_SIZE;
        let offset = target % COMPACT_BLOCK_SIZE;
        let (head, mut at) = self.table.block_head(block);
        self.raw.clear();
        self.raw.extend_from_slice(head);
        for _ in 0..offset {
            let shared = read_varint(&self.table.data, &mut at);
            let suffix_len = read_varint(&self.table.data, &mut at);
            self.raw.truncate(shared);
            self.raw.extend_from_slice(&self.table.data[at..at + suffix_len]);
            at += suffix_len;
        }
        self.at = at;
        self.table.encoding.decode_into(self.raw.as_slice(), &mut self.text);
        self.primed = true;
    }

    /// The current `(index, word)` without advancing, or `None` at the end of the range.
    #[must_use]
    pub fn peek(&self) -> Option<(usize, &str)> {
        self.primed.then_some((self.index, self.text.as_str()))
    }

    /// Advance by one entry.
    pub fn advance(&mut self) {
        if !self.primed {
            return;
        }
        self.index += 1;
        if self.index >= self.end {
            self.primed = false;
            return;
        }
        if self.index.is_multiple_of(COMPACT_BLOCK_SIZE) {
            let block = self.index / COMPACT_BLOCK_SIZE;
            let (head, at) = self.table.block_head(block);
            self.raw.clear();
            self.raw.extend_from_slice(head);
            self.at = at;
        } else {
            let shared = read_varint(&self.table.data, &mut self.at);
            let suffix_len = read_varint(&self.table.data, &mut self.at);
            self.raw.truncate(shared);
            self.raw.extend_from_slice(&self.table.data[self.at..self.at + suffix_len]);
            self.at += suffix_len;
        }
        self.table.encoding.decode_into(self.raw.as_slice(), &mut self.text);
    }
}

/// Iterator yielding owned `String`s from a [`CompactWords`].
pub struct CompactIter<'a> {
    cursor: CompactCursor<'a>,
}

impl Iterator for CompactIter<'_> {
    type Item = String;

    fn next(&mut self) -> Option<String> {
        let word = self.cursor.peek()?.1.to_owned();
        self.cursor.advance();
        Some(word)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.cursor.end - self.cursor.index;
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for CompactIter<'_> {}

/// A list of strings in one allocation. `offsets[i]..offsets[i + 1]` is the `i`-th string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordList {
    arena: String,
    offsets: Vec<u32>,
}

impl Default for WordList {
    fn default() -> Self {
        WordList::new()
    }
}

impl WordList {
    #[must_use]
    pub fn new() -> Self {
        WordList { arena: String::new(), offsets: vec![0] }
    }

    /// Room for `words` strings of `bytes` bytes together, so that the list is built without reallocating.
    #[must_use]
    pub fn with_capacity(words: usize, bytes: usize) -> Self {
        let mut offsets = Vec::with_capacity(words + 1);
        offsets.push(0);
        WordList { arena: String::with_capacity(bytes), offsets }
    }

    pub fn push(&mut self, word: &str) {
        self.arena.push_str(word);
        self.offsets.push(u32::try_from(self.arena.len()).expect("a word list stays under 4 GiB"));
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.offsets.len() - 1
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The bytes of the arena, for the record of what a table costs.
    #[must_use]
    pub fn arena_bytes(&self) -> usize {
        self.arena.len()
    }

    #[must_use]
    pub fn get(&self, index: usize) -> &str {
        self.arena.get(self.offsets[index].to::<usize>()..(self.offsets[index + 1]).to::<usize>()).unwrap_or_default()
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = &str> + Clone {
        (0..self.len()).map(|index| self.get(index))
    }

    /// `bisect_left` over a sorted list.
    #[must_use]
    pub fn lower_bound(&self, word: &str) -> usize {
        let (mut low, mut high) = (0, self.len());
        while low < high {
            let middle = low + (high - low) / 2;
            if self.get(middle) < word {
                low = middle + 1;
            } else {
                high = middle;
            }
        }
        low
    }

    /// Whether a sorted list holds the word.
    #[must_use]
    pub fn contains_sorted(&self, word: &str) -> bool {
        let index = self.lower_bound(word);
        index < self.len() && self.get(index) == word
    }

    /// Whether every string is greater than the one before: `words == sorted(set(words))`.
    #[must_use]
    pub fn is_sorted_set(&self) -> bool {
        (1..self.len()).all(|index| self.get(index - 1) < self.get(index))
    }

    /// The same strings sorted, without repeats: `sorted(set(words))`.
    #[must_use]
    pub fn sorted_unique(self) -> WordList {
        if self.is_sorted_set() {
            return self.shrunk();
        }
        let mut order: Vec<u32> = (0..self.len().to::<u32>()).collect();
        order.sort_unstable_by(|&a, &b| self.get(a.to::<usize>()).cmp(self.get(b.to::<usize>())));
        let mut result = WordList::with_capacity(self.len(), self.arena.len());
        for (position, &index) in order.iter().enumerate() {
            let word = self.get(index.to::<usize>());
            if position == 0 || self.get((order[position - 1]).to::<usize>()) != word {
                result.push(word);
            }
        }
        result.shrunk()
    }

    #[must_use]
    pub fn shrunk(mut self) -> WordList {
        self.arena.shrink_to_fit();
        self.offsets.shrink_to_fit();
        self
    }

    /// `sorted(set(a) | set(b))` of two sorted sets.
    #[must_use]
    pub fn merged(&self, other: &WordList) -> WordList {
        let mut result = WordList::with_capacity(self.len() + other.len(), self.arena.len() + other.arena.len());
        let (mut i, mut j) = (0, 0);
        while i < self.len() || j < other.len() {
            if j == other.len() || (i < self.len() && self.get(i) <= other.get(j)) {
                if j < other.len() && self.get(i) == other.get(j) {
                    j += 1;
                }
                result.push(self.get(i));
                i += 1;
            } else {
                result.push(other.get(j));
                j += 1;
            }
        }
        result.shrunk()
    }
}

/// The values of a table: most counts fit `0..=65_533` or repeat one dominant value (such as a supplement floor), so
/// `Compact` keeps two bytes per entry plus a small sorted overflow table; denser tables fall back to `i32` or `i64`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Values {
    Compact { slots: Vec<u16>, common: i64, apart: Vec<(u32, i64)> },
    Narrow(Vec<i32>),
    Wide(Vec<i64>),
}

impl Values {
    fn new(values: Vec<i64>) -> Self {
        // Boyer-Moore majority vote over values outside `0..=VALUE_DIRECT_MAX` finds a repeated synthetic floor in O(n).
        let (mut common, mut votes) = (0_i64, 0_usize);
        for &value in &values {
            if !(0..=VALUE_DIRECT_MAX).contains(&value) {
                if votes == 0 {
                    common = value;
                    votes = 1;
                } else if value == common {
                    votes += 1;
                } else {
                    votes -= 1;
                }
            }
        }
        let apart_count = values.iter().filter(|&&value| !(0..=VALUE_DIRECT_MAX).contains(&value) && value != common).count();
        if values.len() * 2 + apart_count * 16 <= values.len() * 4 {
            let mut slots = Vec::with_capacity(values.len());
            let mut apart = Vec::with_capacity(apart_count);
            for (index, &value) in values.iter().enumerate() {
                if (0..=VALUE_DIRECT_MAX).contains(&value) {
                    slots.push(value.to::<u16>());
                } else if value == common {
                    slots.push(VALUE_COMMON_SENTINEL);
                } else {
                    slots.push(VALUE_APART_SENTINEL);
                    apart.push((index.to::<u32>(), value));
                }
            }
            return Values::Compact { slots, common, apart };
        }
        if values.iter().all(|&value| i32::try_from(value).is_ok()) {
            Values::Narrow(values.into_iter().map(ks_cast::To::to::<i32>).collect())
        } else {
            let mut values = values;
            values.shrink_to_fit();
            Values::Wide(values)
        }
    }

    fn get(&self, index: usize) -> i64 {
        match self {
            Values::Compact { slots, common, apart } => match slots[index] {
                VALUE_COMMON_SENTINEL => *common,
                VALUE_APART_SENTINEL => {
                    let at = apart.partition_point(|entry| entry.0.to::<usize>() < index);
                    apart[at].1
                }
                direct => i64::from(direct),
            },
            Values::Narrow(values) => i64::from(values[index]),
            Values::Wide(values) => values[index],
        }
    }
}

/// A `dict[str, int]`: lookups answer what the dict answers; iteration is in sorted order, not insertion order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordTable {
    words: CompactWords,
    values: Values,
}

impl Default for WordTable {
    fn default() -> Self {
        WordTable { words: CompactWords::empty(), values: Values::Compact { slots: Vec::new(), common: 0, apart: Vec::new() } }
    }
}

impl WordTable {
    /// `dict(pairs)`: a key given twice keeps its last value.
    pub fn from_pairs<S: AsRef<str>, I: IntoIterator<Item = (S, i64)>>(pairs: I) -> Self {
        let mut builder = TableBuilder::new();
        for (word, value) in pairs {
            builder.push(word.as_ref(), value);
        }
        builder.finish(|_earlier, later| later)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.words.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// `word in table and table[word]`.
    #[must_use]
    pub fn get(&self, word: &str) -> Option<i64> {
        self.words.find(word).map(|index| self.values.get(index))
    }

    /// `table.get(word, 0)`.
    #[must_use]
    pub fn get_or_zero(&self, word: &str) -> i64 {
        self.get(word).unwrap_or(0)
    }

    /// `word in table`.
    #[must_use]
    pub fn contains(&self, word: &str) -> bool {
        self.words.contains(word)
    }

    /// `max(table.values(), default=None)`.
    #[must_use]
    pub fn max_value(&self) -> Option<i64> {
        (0..self.len()).map(|index| self.values.get(index)).max()
    }

    /// Call `visitor(word, value)` for every entry in sorted order without allocating a `String` per entry.
    pub fn for_each(&self, mut visitor: impl FnMut(&str, i64)) {
        let mut cursor = self.words.cursor(0, self.len());
        while let Some((index, word)) = cursor.peek() {
            visitor(word, self.values.get(index));
            cursor.advance();
        }
    }

    /// Sorted by key.
    #[must_use]
    pub fn iter(&self) -> WordTableIter<'_> {
        WordTableIter { cursor: self.words.cursor(0, self.len()), values: &self.values }
    }

    /// The keys, sorted.
    #[must_use]
    pub fn words(&self) -> &CompactWords {
        &self.words
    }

    /// The value of the `index`-th key in sorted order.
    #[must_use]
    pub fn value_at(&self, index: usize) -> i64 {
        self.values.get(index)
    }
}

impl<'a> IntoIterator for &'a WordTable {
    type Item = (String, i64);
    type IntoIter = WordTableIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl WordTable {

    /// Every key of `extras` (a sorted set) set to `max(table.get(key, 0), value)`.
    #[must_use]
    pub fn with_floor(&self, extras: &WordList, value: i64) -> WordTable {
        let mut words = WordList::with_capacity(self.len() + extras.len(), extras.arena_bytes());
        let mut values = Vec::with_capacity(self.len() + extras.len());
        let mut cursor = self.words.cursor(0, self.len());
        let mut j = 0;
        while cursor.peek().is_some() || j < extras.len() {
            match cursor.peek() {
                Some((i, left)) if j == extras.len() || left < extras.get(j) => {
                    words.push(left);
                    values.push(self.values.get(i));
                    cursor.advance();
                }
                Some((i, left)) if left == extras.get(j) => {
                    words.push(left);
                    values.push(self.values.get(i).max(value));
                    cursor.advance();
                    j += 1;
                }
                _ => {
                    words.push(extras.get(j));
                    values.push(value.max(0));
                    j += 1;
                }
            }
        }
        let compact = CompactWords::from_sorted(words.iter());
        WordTable { words: compact, values: Values::new(values) }
    }
}

/// Iterator over `(word, value)` pairs of a [`WordTable`] in sorted order.
pub struct WordTableIter<'a> {
    cursor: CompactCursor<'a>,
    values: &'a Values,
}

impl Iterator for WordTableIter<'_> {
    type Item = (String, i64);

    fn next(&mut self) -> Option<(String, i64)> {
        let (index, word) = self.cursor.peek()?;
        let item = (word.to_owned(), self.values.get(index));
        self.cursor.advance();
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let remaining = self.cursor.end - self.cursor.index;
        (remaining, Some(remaining))
    }
}

impl ExactSizeIterator for WordTableIter<'_> {}

/// Collects entries in any order and any number of repeats, then sorts them into one table.
#[derive(Default)]
pub struct TableBuilder {
    words: WordList,
    values: Vec<i64>,
}

impl TableBuilder {
    #[must_use]
    pub fn new() -> Self {
        TableBuilder::default()
    }

    pub fn push(&mut self, word: &str, value: i64) {
        self.words.push(word);
        self.values.push(value);
    }

    /// The table; entries of one key are folded in the order they came, `merge(earlier, later)`.
    pub fn finish(self, merge: impl Fn(i64, i64) -> i64) -> WordTable {
        let mut order: Vec<u32> = (0..self.words.len().to::<u32>()).collect();
        // Stable: repeats of a key stay in the order they came.
        order.sort_by(|&a, &b| self.words.get(a.to::<usize>()).cmp(self.words.get(b.to::<usize>())));
        let mut unique_indices: Vec<u32> = Vec::with_capacity(self.words.len());
        let mut values: Vec<i64> = Vec::with_capacity(self.words.len());
        for (position, &index) in order.iter().enumerate() {
            let (word, value) = (self.words.get(index.to::<usize>()), self.values[index.to::<usize>()]);
            if position > 0 && self.words.get((order[position - 1]).to::<usize>()) == word {
                let last = values.last_mut().expect("the entry before this one is there");
                *last = merge(*last, value);
            } else {
                unique_indices.push(index);
                values.push(value);
            }
        }
        let compact = CompactWords::from_sorted(unique_indices.iter().map(|&index| self.words.get(index.to::<usize>())));
        WordTable { words: compact, values: Values::new(values) }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn word_list_is_sorted_by_code_point() {
        let mut list = WordList::new();
        for word in ["я", "a", "ё", "z", "a", "\u{1d41a}", "\u{ffff}", ""] {
            list.push(word);
        }
        let sorted = list.sorted_unique();
        let words: Vec<&str> = sorted.iter().collect();
        assert_eq!(words, ["", "a", "z", "я", "ё", "\u{ffff}", "\u{1d41a}"]);
        assert!(sorted.is_sorted_set());
        assert_eq!(sorted.lower_bound("a"), 1);
        assert_eq!(sorted.lower_bound("b"), 2);
        assert_eq!(sorted.lower_bound("\u{10000}"), 6);
        assert!(sorted.contains_sorted("ё") && !sorted.contains_sorted("е"));
    }

    #[test]
    fn compact_words_covers_utf8_alphabet_blocks_and_edges() {
        assert!(CompactWords::default().is_empty());
        assert_eq!(CompactWords::empty().lower_bound("a"), 0);
        assert!(!CompactWords::empty().has_prefix(""));
        assert!(!CompactWords::empty().has_prefix("a"));

        // Pure ASCII (> 32 entries -> multiple blocks) + long string > 256 bytes.
        let long_a = format!("zz{}", "a".repeat(280));
        let long_b = format!("zz{}", "b".repeat(280));
        let mut ascii: Vec<String> = (0..70).map(|i| format!("word_{i:02}")).collect();
        ascii.push(long_a.clone());
        ascii.push(long_b.clone());
        ascii.sort();
        let compact_ascii = CompactWords::from_sorted(ascii.iter().map(String::as_str));
        assert_eq!(compact_ascii.len(), ascii.len());
        assert!(compact_ascii.has_prefix(""));
        assert!(compact_ascii.has_prefix("word_"));
        assert!(!compact_ascii.has_prefix("zzz"));
        for (i, w) in ascii.iter().enumerate() {
            assert_eq!(compact_ascii.find(w), Some(i));
            assert_eq!(compact_ascii.lower_bound(w), i);
            assert_eq!(compact_ascii.get(i), *w);
        }
        assert_eq!(compact_ascii.lower_bound("aaa"), 0);
        assert_eq!(compact_ascii.lower_bound("word_31z"), 32);
        assert_eq!(compact_ascii.lower_bound("word_32"), 32);
        assert_eq!(compact_ascii.lower_bound("zzz"), ascii.len());
        assert_eq!(compact_ascii.iter().collect::<Vec<_>>(), ascii);

        // Cyrillic + non-BMP char in one-byte alphabet (> 32 entries).
        let mut cyr: Vec<String> = (0..70).map(|i| format!("привет_{i:02}")).collect();
        cyr.push("привет\u{1d41a}".to_owned());
        cyr.sort();
        let compact_cyr = CompactWords::from_sorted(cyr.iter().map(String::as_str));
        assert_eq!(compact_cyr.len(), cyr.len());
        for (i, w) in cyr.iter().enumerate() {
            assert_eq!(compact_cyr.find(w), Some(i));
            assert_eq!(compact_cyr.get(i), *w);
        }
        // Queries with characters missing before, inside and after the alphabet.
        assert_eq!(compact_cyr.lower_bound("a"), 0);
        assert_eq!(compact_cyr.lower_bound("привет\0"), 0);
        assert_eq!(compact_cyr.lower_bound("привет_35а"), 36);
        assert_eq!(compact_cyr.lower_bound("привет\u{ffff}"), cyr.len() - 1);
        assert_eq!(compact_cyr.lower_bound("яяя"), cyr.len());
        assert!(!compact_cyr.contains("привет_00я"));
        let mut collected = Vec::new();
        compact_cyr.for_each_range(30, 36, |idx, word| collected.push((idx, word.to_owned())));
        assert_eq!(collected.len(), 6);
        assert_eq!(collected[0], (30, cyr[30].clone()));
        assert_eq!(collected[5], (35, cyr[35].clone()));
        let mut empty_visit = 0usize;
        compact_cyr.for_each_range(5, 5, |_, _| empty_visit += 1);
        assert_eq!(empty_visit, 0);

        // Alphabet > 254 distinct characters falls back to UTF-8.
        let wide: Vec<String> = (0x4e00..0x4e00 + 260_u32).map(|cp| char::from_u32(cp).unwrap().to_string()).collect();
        let compact_wide = CompactWords::from_sorted(wide.iter().map(String::as_str));
        assert_eq!(compact_wide.len(), wide.len());
        assert_eq!(compact_wide.find(&wide[200]), Some(200));
        assert_eq!(compact_wide.get(200), wide[200]);
    }

    #[test]
    fn merged_sets() {
        let list = |words: &[&str]| {
            let mut l = WordList::new();
            for w in words {
                l.push(w);
            }
            l
        };
        let merged = list(&["a", "c", "e"]).merged(&list(&["b", "c", "d", "f"]));
        assert_eq!(merged.iter().collect::<Vec<_>>(), ["a", "b", "c", "d", "e", "f"]);
        assert_eq!(list(&[]).merged(&list(&["x"])).len(), 1);
        assert_eq!(list(&["x"]).merged(&list(&[])).len(), 1);
    }

    #[test]
    fn tables_answer_like_a_dict() {
        let table = WordTable::from_pairs([("b", 2), ("a", 1), ("b", 3)]);
        assert_eq!(table.get("b"), Some(3));
        assert_eq!(table.get("c"), None);
        assert_eq!(table.get_or_zero("c"), 0);
        assert_eq!(table.len(), 2);
        assert_eq!(table.max_value(), Some(3));
        assert_eq!(WordTable::default().max_value(), None);
        let wide = WordTable::from_pairs([("big", i64::MAX), ("small", -1)]);
        assert_eq!(wide.get("big"), Some(i64::MAX));
        assert_eq!(wide.get("small"), Some(-1));
        // Narrow fallback: many distinct values > VALUE_DIRECT_MAX that fit in i32.
        let narrow = WordTable::from_pairs((0..10).map(|i| (format!("k{i}"), 100_000 + i)));
        for i in 0..10 {
            assert_eq!(narrow.get(&format!("k{i}")), Some(100_000 + i));
        }
        // Compact with dominant common value + direct + apart.
        let mut pairs: Vec<(String, i64)> = (0..20).map(|i| (format!("c{i:02}"), 128_914)).collect();
        pairs.push(("d00".to_owned(), 42));
        pairs.push(("e00".to_owned(), 999_999));
        let compact = WordTable::from_pairs(pairs.iter().map(|(k, v)| (k.as_str(), *v)));
        assert_eq!(compact.get("c05"), Some(128_914));
        assert_eq!(compact.get("d00"), Some(42));
        assert_eq!(compact.get("e00"), Some(999_999));
        let mut seen = Vec::new();
        compact.for_each(|w, v| seen.push((w.to_owned(), v)));
        assert_eq!(seen.len(), 22);

        let mut extras = WordList::new();
        extras.push("a");
        extras.push("c");
        let floored = WordTable::from_pairs([("a", 100), ("b", 1)]).with_floor(&extras, 50);
        assert_eq!(floored.iter().collect::<Vec<_>>(), [("a".to_owned(), 100), ("b".to_owned(), 1), ("c".to_owned(), 50)]);
    }

    #[test]
    fn builder_folds_in_order() {
        let mut builder = TableBuilder::new();
        builder.push("x", 1);
        builder.push("a", 5);
        builder.push("x", 2);
        builder.push("x", 4);
        let table = builder.finish(|a, b| a * 10 + b);
        assert_eq!(table.get("x"), Some(124));
        assert_eq!(table.get("a"), Some(5));
        assert_eq!((&table).into_iter().collect::<Vec<_>>(), [("a".to_owned(), 5), ("x".to_owned(), 124)]);
    }

    #[test]
    fn compact_words_handles_long_entries_wide_alphabets_and_cursor_edges() {
        // Long words (> 128 bytes) exercise SmallBuf::Heap and multi-byte varints.
        let long_a = format!("{}{}", "a".repeat(140), "b");
        let long_b = format!("{}{}", "a".repeat(140), "c");
        let wide_a = "a\u{2000}x".to_owned();
        let wide_b = "a\u{1F600}y".to_owned();
        let mut raw = vec![long_a.clone(), long_b.clone(), wide_a.clone(), wide_b.clone()];
        raw.sort();
        let words = CompactWords::from_sorted(raw.iter().map(String::as_str));
        assert_eq!((&words).into_iter().collect::<Vec<_>>(), raw);
        assert_eq!(words.find(&long_b), raw.iter().position(|w| w == &long_b));
        assert_eq!(words.find(&wide_b), raw.iter().position(|w| w == &wide_b));
        assert_eq!(words.lower_bound("a\u{1F601}"), raw.len());
        // Advance past the end of a cursor and re-seek across blocks with long words.
        let mut many: Vec<String> = (0..40).map(|i| format!("{}{:02}", "z".repeat(130), i)).collect();
        many.sort();
        let big = CompactWords::from_sorted(many.iter().map(String::as_str));
        let mut cursor = big.cursor(0, 20);
        while cursor.peek().is_some() {
            cursor.advance();
        }
        cursor.advance();
        assert!(cursor.peek().is_none());
        // Wide alphabet exceeding LUT span, BMP+non-BMP inside LUT span, and non-BMP-only alphabet.
        let spread = CompactWords::from_sorted(["a", "\u{2000}", "\u{1F600}"]);
        assert_eq!(spread.find("\u{2000}"), Some(1));
        assert_eq!(spread.find("\u{1F600}"), Some(2));
        let bmp_and_high = CompactWords::from_sorted(["a", "\u{1F600}"]);
        assert_eq!(bmp_and_high.find("\u{1F600}"), Some(1));
        let high_only = CompactWords::from_sorted(["\u{1F600}", "\u{1F601}"]);
        assert_eq!(high_only.find("\u{1F601}"), Some(1));
        // SmallBuf heap clear & len paths (> SMALL_BUF_CAPACITY = 256) and 3-byte varint round-trip.
        let mut small = SmallBuf::new();
        small.extend_from_slice(&[b'x'; SMALL_BUF_CAPACITY + 16]);
        assert_eq!(small.len(), SMALL_BUF_CAPACITY + 16);
        small.clear();
        assert_eq!(small.len(), 0);
        let mut vbuf = Vec::new();
        write_varint(&mut vbuf, 20_000);
        let mut at = 0;
        assert_eq!(read_varint(&vbuf, &mut at), 20_000);
    }
}
