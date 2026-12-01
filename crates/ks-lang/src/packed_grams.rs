//! The orthotactic model's gram tables packed into two arrays: the same answers in a small part of the memory.
//!
//! A gram is its characters translated to one byte each; the keys, each as wide as the longest gram with zeros in
//! front, sit sorted in one buffer and a lookup is a binary search. In the Python `pack_channels` packs a loaded
//! model's dicts; here the channels are built packed from the start, so `pack_channels` has nothing left to do. The
//! artifact stores integers and a scale, and a value is `raw / scale` computed when asked, the very float the dict
//! held, so a gram costs five bytes of key and two of value instead of a float and an object.
//!
//! The first codes of a key are not stored either: they number the bucket the key lies in, and the start of each
//! bucket among the sorted keys is kept instead. A key of five codes costs three bytes so, and the binary search runs
//! inside its bucket.

use ks_cast::To as _;
use crate::constants::{PACKED_GRAM_KEY_BYTES, PACKED_GRAM_LAST_CODE, PACKED_GRAM_MAX_CHARACTERS, PACKED_GRAM_MIN_ENTRIES};
use crate::tables::{TableBuilder, WordTable};

/// How many leading codes of a key at most number its bucket instead of being stored. Declared here and not in
/// `constants.rs`: that file is pinned by the seals of the intent, boundary and orthotactic models.
const BUCKET_CODES: usize = 3;
/// Maximum bit width per character code that still saves space over one byte per code (`base <= 128`).
const PACKED_MAX_CODE_BITS: u8 = 7;
/// Maximum bit width per offset integer stored in [`GramValues::Bits`] (saves space over `i16`).
const PACKED_MAX_VALUE_BITS: u8 = 15;
/// Trailing zero padding bytes on bit-packed buffers so `u64::from_le_bytes` never reads past the slice.
const BIT_PACK_PAD_BYTES: usize = 8;
/// First code point covered by the direct Cyrillic lookup table (`U+0400..U+0460`).
const CYRILLIC_LUT_BASE: usize = 0x0400;
/// Length of the direct Cyrillic lookup table.
const CYRILLIC_LUT_LEN: usize = 96;
/// Upper code-point bound handled by the fast stack bitset in `sorted_keys`.
const PACKED_FAST_BITSET_LIMIT: usize = 0x8000;

#[inline]
fn read_bits_u64(data: &[u8], index: usize, bits: u8) -> u64 {
    let width = usize::from(bits);
    let bit_pos = index * width;
    let byte_pos = bit_pos >> 3;
    let shift = bit_pos & 7;
    let word = u64::from_le_bytes(data[byte_pos..byte_pos + 8].try_into().expect("bit-packed buffer is padded"));
    let mask = (1_u64 << width) - 1;
    (word >> shift) & mask
}

#[inline]
fn write_bits_u64(data: &mut [u8], index: usize, bits: u8, value: u64) {
    let width = usize::from(bits);
    let bit_pos = index * width;
    let byte_pos = bit_pos >> 3;
    let shift = bit_pos & 7;
    let mut word = u64::from_le_bytes(data[byte_pos..byte_pos + 8].try_into().expect("bit-packed buffer is padded"));
    word |= value << shift;
    data[byte_pos..byte_pos + 8].copy_from_slice(&word.to_le_bytes());
}

/// Compact staging buffer for integer weights parsed from JSON: stays 2 bytes per entry while every weight fits in
/// `i16` (true for all shipped orthotactic models) and widens to `i32` on demand.
pub(crate) enum RawInts {
    Small(Vec<i16>),
    Wide(Vec<i32>),
}

impl RawInts {
    pub(crate) fn with_capacity(capacity: usize) -> Self {
        RawInts::Small(Vec::with_capacity(capacity))
    }

    pub(crate) fn push(&mut self, value: i32) {
        match self {
            RawInts::Small(values) => {
                if let Ok(small) = i16::try_from(value) {
                    values.push(small);
                } else {
                    let mut wide = Vec::with_capacity(values.len() + 1);
                    wide.extend(values.iter().map(|&v| i32::from(v)));
                    wide.push(value);
                    *self = RawInts::Wide(wide);
                }
            }
            RawInts::Wide(values) => values.push(value),
        }
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            RawInts::Small(values) => values.len(),
            RawInts::Wide(values) => values.len(),
        }
    }

    fn get(&self, index: usize) -> i32 {
        match self {
            RawInts::Small(values) => i32::from(values[index]),
            RawInts::Wide(values) => values[index],
        }
    }

    fn min_max(&self) -> (i32, i32) {
        let (mut min_v, mut max_v) = (i32::MAX, i32::MIN);
        match self {
            RawInts::Small(values) => {
                for &v in values {
                    let v = i32::from(v);
                    min_v = min_v.min(v);
                    max_v = max_v.max(v);
                }
            }
            RawInts::Wide(values) => {
                for &v in values {
                    min_v = min_v.min(v);
                    max_v = max_v.max(v);
                }
            }
        }
        (min_v, max_v)
    }
}

/// Mutable builder for integer-backed [`GramValues`], covering only the three integer representations so `set_raw` has
/// no unreachable float arm.
enum IntGramValues {
    Bits { min: i32, bits: u8, data: Vec<u8> },
    Small(Vec<i16>),
    Int(Vec<i32>),
}

impl IntGramValues {
    fn allocated(count: usize, min_v: i32, max_v: i32) -> Self {
        let span = (i64::from(max_v) - i64::from(min_v)).to::<u64>();
        let bits = if span == 0 { 1_u8 } else { span.bit_width().to::<u8>() };
        if bits <= PACKED_MAX_VALUE_BITS {
            IntGramValues::Bits { min: min_v, bits, data: vec![0_u8; (count * usize::from(bits)).div_ceil(8) + BIT_PACK_PAD_BYTES] }
        } else if i16::try_from(min_v).is_ok() && i16::try_from(max_v).is_ok() {
            IntGramValues::Small(vec![0_i16; count])
        } else {
            IntGramValues::Int(vec![0_i32; count])
        }
    }

    #[inline]
    fn set(&mut self, index: usize, value: i32) {
        match self {
            IntGramValues::Bits { min, bits, data } => write_bits_u64(data, index, *bits, (i64::from(value) - i64::from(*min)).to::<u64>()),
            IntGramValues::Small(values) => values[index] = value.to::<i16>(),
            IntGramValues::Int(values) => values[index] = value,
        }
    }

    fn finish(self) -> GramValues {
        match self {
            IntGramValues::Bits { min, bits, data } => GramValues::Bits { min, bits, data },
            IntGramValues::Small(values) => GramValues::Small(values),
            IntGramValues::Int(values) => GramValues::Int(values),
        }
    }
}

#[derive(Clone, Debug)]
enum GramValues {
    Bits { min: i32, bits: u8, data: Vec<u8> },
    Small(Vec<i16>),
    Int(Vec<i32>),
    Float(Vec<f64>),
}

impl GramValues {
    fn from_raw_iter(count: usize, iter: impl Iterator<Item = i32> + Clone) -> Self {
        if count == 0 {
            return GramValues::Small(Vec::new());
        }
        let (mut min_v, mut max_v) = (i32::MAX, i32::MIN);
        for v in iter.clone() {
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        let mut values = IntGramValues::allocated(count, min_v, max_v);
        for (index, v) in iter.enumerate() {
            values.set(index, v);
        }
        values.finish()
    }
}

/// Remainder codes of each entry after its leading bucket codes: raw bytes or tightly bit-packed codes.
#[derive(Clone, Debug)]
enum KeyStorage {
    Raw(Vec<u8>),
    PackedBits { bits: u8, code_bits: u8, data: Vec<u8> },
}

impl KeyStorage {
    fn code_bytes(&self, index: usize, size: usize, out: &mut [u8; PACKED_GRAM_KEY_BYTES]) -> usize {
        match self {
            KeyStorage::Raw(keys) => {
                out[..size].copy_from_slice(&keys[index * size..(index + 1) * size]);
                size
            }
            KeyStorage::PackedBits { bits, code_bits, data } => {
                let packed = read_bits_u64(data, index, *bits);
                let shift = usize::from(*code_bits);
                let mask = (1_u64 << shift) - 1;
                for pos in 0..size {
                    out[pos] = ((packed >> ((size - 1 - pos) * shift)) & mask).to::<u8>();
                }
                size
            }
        }
    }
}

/// A read-only table of grams to floats, keyed by the grams' characters packed into integers.
#[derive(Clone, Debug)]
pub struct PackedGrams {
    /// Sorted; every character the table holds has a code from 1, its position plus one.
    alphabet: Vec<char>,
    /// Direct lookup for ASCII characters (`0` if absent, otherwise `code`), avoiding binary search on key-space lookups.
    ascii: [u8; 128],
    /// Direct lookup for Cyrillic `U+0400..U+0460` (`0` if absent, otherwise `code`).
    cyrillic: [u8; CYRILLIC_LUT_LEN],
    width: usize,
    /// How many leading codes of a key number its bucket.
    lead: usize,
    /// `starts[bucket]..starts[bucket + 1]` are the entries of a bucket; a bucket is the number its leading codes
    /// write in base `alphabet.len() + 1`.
    starts: Vec<u32>,
    /// The codes after the leading ones, `width - lead` of them per entry, in the order of the full keys.
    keys: KeyStorage,
    values: GramValues,
    scale: f64,
}

fn choose_lead(alphabet_len: usize, width: usize, count: usize) -> usize {
    let base = alphabet_len + 1;
    let mut lead = 0;
    while lead < BUCKET_CODES.min(width) {
        let next_buckets = base.pow((lead + 1).to::<u32>());
        let threshold = if lead < 2 { next_buckets } else { next_buckets.saturating_mul(4) };
        if threshold <= count {
            lead += 1;
        } else {
            break;
        }
    }
    lead
}

/// Choose bucket depth and pack sorted full keys straight from a key provider, avoiding intermediate sorted copies.
fn bucketed_from(alphabet_len: usize, width: usize, count: usize, key_at: impl Fn(usize, &mut [u8; PACKED_GRAM_KEY_BYTES])) -> (usize, Vec<u32>, KeyStorage) {
    let base = alphabet_len + 1;
    let lead = choose_lead(alphabet_len, width, count);
    let buckets = base.pow(lead.to::<u32>());
    let mut starts = vec![0_u32; buckets + 1];
    let rest_len = width - lead;
    let code_bits = (base - 1).bit_width().to::<u8>().max(1);
    let total_bits = rest_len * usize::from(code_bits);
    let use_bitpack = code_bits <= PACKED_MAX_CODE_BITS;
    let mut key_buf = [0_u8; PACKED_GRAM_KEY_BYTES];
    let storage = if use_bitpack {
        let bits = total_bits.to::<u8>();
        let shift = usize::from(code_bits);
        let mut data = vec![0_u8; (count * total_bits).div_ceil(8) + BIT_PACK_PAD_BYTES];
        for pos in 0..count {
            key_at(pos, &mut key_buf);
            let bucket = key_buf[..lead].iter().fold(0, |number, &code| number * base + usize::from(code));
            starts[bucket + 1] += 1;
            let packed = key_buf[lead..width].iter().fold(0_u64, |acc, &code| (acc << shift) | u64::from(code));
            write_bits_u64(&mut data, pos, bits, packed);
        }
        KeyStorage::PackedBits { bits, code_bits, data }
    } else {
        let mut keys = Vec::with_capacity(count * rest_len);
        for pos in 0..count {
            key_at(pos, &mut key_buf);
            let bucket = key_buf[..lead].iter().fold(0, |number, &code| number * base + usize::from(code));
            starts[bucket + 1] += 1;
            keys.extend_from_slice(&key_buf[lead..width]);
        }
        KeyStorage::Raw(keys)
    };
    for bucket in 0..buckets {
        starts[bucket + 1] += starts[bucket];
    }
    (lead, starts, storage)
}

/// How sorted keys are held between sorting and packing:
/// - `Inline` holds `(key_be << place_bits) | index` in a single `Vec<u64>` with no separate byte buffer or winners list.
/// - `Indexed` handles 7-8 byte keys or giant tables where the index does not fit beside the key inside `u64`.
enum SortedEntries {
    Inline { order: Vec<u64>, place_bits: u32 },
    Indexed { buffer: Vec<u8>, winners: Vec<u32> },
}

/// The sorted keys of a table and, for each, the position of the entry that holds it (the last of equal grams).
struct SortedKeys {
    alphabet: Vec<char>,
    width: usize,
    entries: SortedEntries,
}

impl SortedKeys {
    fn len(&self) -> usize {
        match &self.entries {
            SortedEntries::Inline { order, .. } => order.len(),
            SortedEntries::Indexed { winners, .. } => winners.len(),
        }
    }

    fn winner_at(&self, pos: usize) -> usize {
        match &self.entries {
            SortedEntries::Inline { order, place_bits } => (order[pos] & ((1_u64 << *place_bits) - 1)).to::<usize>(),
            SortedEntries::Indexed { winners, .. } => winners[pos].to::<usize>(),
        }
    }

    fn key_at(&self, pos: usize, out: &mut [u8; PACKED_GRAM_KEY_BYTES]) {
        match &self.entries {
            SortedEntries::Inline { order, place_bits } => {
                let key_be = order[pos] >> *place_bits;
                let bytes = key_be.to_be_bytes();
                out[..self.width].copy_from_slice(&bytes[PACKED_GRAM_KEY_BYTES - self.width..]);
            }
            SortedEntries::Indexed { buffer, winners } => {
                let index = winners[pos].to::<usize>();
                out[..self.width].copy_from_slice(&buffer[index * self.width..(index + 1) * self.width]);
            }
        }
    }
}

/// Summary collected during the first scan over gram names: alphabet, entry count, max width, per-length counts,
/// and whether each length's grams already arrived in strictly ascending code-point order.
struct AlphabetScan {
    alphabet: Vec<char>,
    count: usize,
    width: usize,
    len_counts: [usize; PACKED_GRAM_KEY_BYTES + 1],
    len_sorted: bool,
}

/// Collect sorted alphabet, entry count, maximum gram width, and per-length ordering. Returns `None` when packing does
/// not fit.
fn collect_alphabet<'a, I: Iterator<Item = &'a str>>(names: I, max_width: usize) -> Option<AlphabetScan> {
    let mut fast = [0u64; PACKED_FAST_BITSET_LIMIT / 64];
    let mut high: Vec<char> = Vec::new();
    let (mut count, mut width) = (0usize, 0usize);
    let mut len_counts = [0usize; PACKED_GRAM_KEY_BYTES + 1];
    let mut prev_of_len: [Option<&'a str>; PACKED_GRAM_KEY_BYTES + 1] = [None; PACKED_GRAM_KEY_BYTES + 1];
    let mut len_sorted = true;
    for name in names {
        let mut length = 0;
        for c in name.chars() {
            let cp = c.to::<usize>();
            if cp < PACKED_FAST_BITSET_LIMIT {
                fast[cp / 64] |= 1_u64 << (cp % 64);
            } else {
                high.push(c);
            }
            length += 1;
        }
        if length == 0 || length > max_width {
            return None;
        }
        len_counts[length] += 1;
        if len_sorted {
            if let Some(prev) = prev_of_len[length]
                && prev >= name
            {
                len_sorted = false;
            }
            prev_of_len[length] = Some(name);
        }
        width = width.max(length);
        count += 1;
    }
    let mut alphabet: Vec<char> = Vec::new();
    for (word_idx, &bits) in fast.iter().enumerate() {
        let mut remaining = bits;
        while remaining != 0 {
            let bit = remaining.trailing_zeros().to::<usize>();
            alphabet.push(char::from_u32((word_idx * 64 + bit).to::<u32>()).expect("marked from char"));
            remaining &= remaining - 1;
        }
    }
    if !high.is_empty() {
        high.sort_unstable();
        high.dedup();
        alphabet.extend(high);
    }
    if alphabet.len() > PACKED_GRAM_LAST_CODE || alphabet.first() == Some(&'\0') {
        return None;
    }
    Some(AlphabetScan { alphabet, count, width: width.max(1), len_counts, len_sorted })
}

/// Build direct BMP translation table during sorting.
fn build_bmp_codes(alphabet: &[char]) -> Vec<u8> {
    let max_bmp = alphabet.iter().copied().filter(|&c| c.to::<usize>() < PACKED_FAST_BITSET_LIMIT).map(ks_cast::To::to::<usize>).max().unwrap_or(0);
    let mut codes = vec![0u8; max_bmp + 1];
    for (index, &c) in alphabet.iter().enumerate() {
        let cp = c.to::<usize>();
        if cp < codes.len() {
            codes[cp] = index.to::<u8>() + 1;
        }
    }
    codes
}

/// Intermediate encoded keys before sorting; separate from `SortedKeys` so the caller can drop its source string
/// before sorting and packing.
enum EncodedKeys {
    Inline { order: Vec<u64>, place_bits: u32 },
    Buffer(Vec<u8>),
}

fn encode_keys<'a, I: Iterator<Item = &'a str>>(alphabet: &[char], count: usize, width: usize, names: I) -> EncodedKeys {
    let codes = build_bmp_codes(alphabet);
    let encode = |c: char| -> u8 {
        let cp = c.to::<usize>();
        if cp < codes.len() {
            codes[cp]
        } else {
            (alphabet.binary_search(&c).expect("alphabet collected from input") + 1).to::<u8>()
        }
    };
    let place_bits = u64::BITS - u8::BITS * width.to::<u32>();
    if place_bits > 0 && count.to::<u64>() >> place_bits == 0 {
        let mut order: Vec<u64> = Vec::with_capacity(count);
        for (index, name) in names.enumerate() {
            let mut key = 0_u64;
            for c in name.chars() {
                key = (key << 8) | u64::from(encode(c));
            }
            order.push((key << place_bits) | index.to::<u64>());
        }
        return EncodedKeys::Inline { order, place_bits };
    }
    let mut buffer = vec![0u8; count * width];
    for (slot, name) in buffer.chunks_exact_mut(width).zip(names) {
        let length = name.chars().count();
        for (byte, c) in slot[width - length..].iter_mut().zip(name.chars()) {
            *byte = encode(c);
        }
    }
    EncodedKeys::Buffer(buffer)
}

fn finish_sorted_keys(alphabet: Vec<char>, count: usize, width: usize, encoded: EncodedKeys) -> SortedKeys {
    match encoded {
        EncodedKeys::Inline { mut order, place_bits } => {
            order.sort_unstable();
            let mut write = 0usize;
            for read in 0..order.len() {
                if read + 1 == order.len() || order[read + 1] >> place_bits != order[read] >> place_bits {
                    order[write] = order[read];
                    write += 1;
                }
            }
            order.truncate(write);
            order.shrink_to_fit();
            SortedKeys { alphabet, width, entries: SortedEntries::Inline { order, place_bits } }
        }
        EncodedKeys::Buffer(buffer) => {
            let number = |index: u32| {
                let mut bytes = [0u8; PACKED_GRAM_KEY_BYTES];
                bytes[PACKED_GRAM_KEY_BYTES - width..].copy_from_slice(&buffer[index.to::<usize>() * width..(index.to::<usize>() + 1) * width]);
                u64::from_be_bytes(bytes)
            };
            let mut order: Vec<(u64, u32)> = (0..count.to::<u32>()).map(|index| (number(index), index)).collect();
            order.sort_unstable();
            let mut winners = Vec::with_capacity(count);
            for (position, &(num, index)) in order.iter().enumerate() {
                if position + 1 == order.len() || order[position + 1].0 != num {
                    winners.push(index);
                }
            }
            drop(order);
            winners.shrink_to_fit();
            SortedKeys { alphabet, width, entries: SortedEntries::Indexed { buffer, winners } }
        }
    }
}

/// `None` where packing does not fit: too many characters, a zero character, an empty or too long gram.
fn sorted_keys<'a, I: Iterator<Item = &'a str> + Clone>(names: I, max_width: usize) -> Option<SortedKeys> {
    let scan = collect_alphabet(names.clone(), max_width)?;
    let encoded = encode_keys(&scan.alphabet, scan.count, scan.width, names);
    Some(finish_sorted_keys(scan.alphabet, scan.count, scan.width, encoded))
}

fn build_luts(alphabet: &[char]) -> ([u8; 128], [u8; CYRILLIC_LUT_LEN]) {
    let mut ascii = [0_u8; 128];
    let mut cyrillic = [0_u8; CYRILLIC_LUT_LEN];
    for (index, &c) in alphabet.iter().enumerate() {
        let code = index.to::<u8>() + 1;
        let cp = c.to::<usize>();
        if cp < ascii.len() {
            ascii[cp] = code;
        } else if (CYRILLIC_LUT_BASE..CYRILLIC_LUT_BASE + CYRILLIC_LUT_LEN).contains(&cp) {
            cyrillic[cp - CYRILLIC_LUT_BASE] = code;
        }
    }
    (ascii, cyrillic)
}

/// Fast single-pass builder used when every gram length arrived strictly sorted in code-point order (true for every
/// channel of the shipped orthotactic model): places each entry straight into its final sorted slot with zero
/// intermediate key array and zero sorting.
fn pack_sorted_by_len<'a>(scan: AlphabetScan, names: impl Iterator<Item = &'a str>, raw: &RawInts) -> PackedGrams {
    let AlphabetScan { alphabet, count, width, len_counts, .. } = scan;
    let base = alphabet.len() + 1;
    let lead = choose_lead(alphabet.len(), width, count);
    let buckets = base.pow(lead.to::<u32>());
    let mut starts = vec![0_u32; buckets + 1];
    let rest_len = width - lead;
    let code_bits = (base - 1).bit_width().to::<u8>().max(1);
    let total_bits = rest_len * usize::from(code_bits);
    let use_bitpack = code_bits <= PACKED_MAX_CODE_BITS;
    let mut keys = if use_bitpack {
        KeyStorage::PackedBits { bits: total_bits.to::<u8>(), code_bits, data: vec![0_u8; (count * total_bits).div_ceil(8) + BIT_PACK_PAD_BYTES] }
    } else {
        KeyStorage::Raw(vec![0_u8; count * rest_len])
    };
    let mut values = if count == 0 {
        IntGramValues::Small(Vec::new())
    } else {
        let (min_v, max_v) = raw.min_max();
        IntGramValues::allocated(count, min_v, max_v)
    };
    let mut cursor = [0usize; PACKED_GRAM_KEY_BYTES + 1];
    let mut offset = 0usize;
    for length in 1..=width {
        cursor[length] = offset;
        offset += len_counts[length];
    }
    let codes = build_bmp_codes(&alphabet);
    let (ascii, cyrillic) = build_luts(&alphabet);
    let mut key_buf = [0_u8; PACKED_GRAM_KEY_BYTES];
    let mut char_codes = [0_u8; PACKED_GRAM_KEY_BYTES];
    for (entry_idx, name) in names.enumerate() {
        let mut length = 0usize;
        for c in name.chars() {
            let cp = c.to::<usize>();
            char_codes[length] = if cp < codes.len() {
                codes[cp]
            } else {
                (alphabet.binary_search(&c).expect("alphabet collected from input") + 1).to::<u8>()
            };
            length += 1;
        }
        let pad = width - length;
        key_buf[..pad].fill(0);
        key_buf[pad..width].copy_from_slice(&char_codes[..length]);
        let pos = cursor[length];
        cursor[length] = pos + 1;
        let bucket = key_buf[..lead].iter().fold(0, |number, &code| number * base + usize::from(code));
        starts[bucket + 1] += 1;
        match &mut keys {
            KeyStorage::PackedBits { bits, code_bits, data } => {
                let shift = usize::from(*code_bits);
                let packed = key_buf[lead..width].iter().fold(0_u64, |acc, &code| (acc << shift) | u64::from(code));
                write_bits_u64(data, pos, *bits, packed);
            }
            KeyStorage::Raw(buf) => buf[pos * rest_len..(pos + 1) * rest_len].copy_from_slice(&key_buf[lead..width]),
        }
        values.set(pos, raw.get(entry_idx));
    }
    for bucket in 0..buckets {
        starts[bucket + 1] += starts[bucket];
    }
    PackedGrams { alphabet, ascii, cyrillic, width, lead, starts, keys, values: values.finish(), scale: 1.0 }
}

impl PackedGrams {
    /// `PackedGrams.pack(table)`: the table packed, or `None` where packing does not fit (too few entries, too many
    /// characters, too long or an empty gram, a zero character). A key given twice keeps its last value.
    #[must_use]
    pub fn pack(table: &[(&str, f64)]) -> Option<PackedGrams> {
        let sorted = sorted_keys(table.iter().map(|entry| entry.0), PACKED_GRAM_MAX_CHARACTERS)?;
        if sorted.len() < PACKED_GRAM_MIN_ENTRIES {
            return None;
        }
        let values = (0..sorted.len()).map(|pos| table[sorted.winner_at(pos)].1).collect();
        Some(PackedGrams::new(sorted, GramValues::Float(values)))
    }

    /// The table of sorted keys and the values of their entries, its keys split into buckets.
    fn new(sorted: SortedKeys, values: GramValues) -> PackedGrams {
        let (lead, starts, keys) = bucketed_from(sorted.alphabet.len(), sorted.width, sorted.len(), |pos, buf| sorted.key_at(pos, buf));
        let (ascii, cyrillic) = build_luts(&sorted.alphabet);
        PackedGrams { alphabet: sorted.alphabet, ascii, cyrillic, width: sorted.width, lead, starts, keys, values, scale: 1.0 }
    }

    fn get_index(&self, gram: &[char]) -> Option<usize> {
        if gram.is_empty() || gram.len() > self.width {
            return None;
        }
        let mut key = [0u8; PACKED_GRAM_KEY_BYTES];
        let start = self.width - gram.len();
        for (byte, &c) in key[start..self.width].iter_mut().zip(gram) {
            let cp = c.to::<usize>();
            let code = if cp < self.ascii.len() {
                self.ascii[cp]
            } else if (CYRILLIC_LUT_BASE..CYRILLIC_LUT_BASE + CYRILLIC_LUT_LEN).contains(&cp) {
                self.cyrillic[cp - CYRILLIC_LUT_BASE]
            } else {
                (self.alphabet.binary_search(&c).ok()?).to::<u8>() + 1
            };
            if code == 0 {
                return None;
            }
            *byte = code;
        }
        let base = self.alphabet.len() + 1;
        let bucket = key[..self.lead].iter().fold(0, |number, &code| number * base + usize::from(code));
        let (mut low, mut high) = (self.starts[bucket].to::<usize>(), self.starts[bucket + 1].to::<usize>());
        match &self.keys {
            KeyStorage::Raw(keys) => {
                let rest = &key[self.lead..self.width];
                let size = self.width - self.lead;
                while low < high {
                    let middle = usize::midpoint(low, high);
                    match keys[middle * size..(middle + 1) * size].cmp(rest) {
                        std::cmp::Ordering::Less => low = middle + 1,
                        std::cmp::Ordering::Greater => high = middle,
                        std::cmp::Ordering::Equal => return Some(middle),
                    }
                }
            }
            KeyStorage::PackedBits { bits, code_bits, data } => {
                let shift = usize::from(*code_bits);
                let target = key[self.lead..self.width].iter().fold(0_u64, |acc, &code| (acc << shift) | u64::from(code));
                while low < high {
                    let middle = usize::midpoint(low, high);
                    match read_bits_u64(data, middle, *bits).cmp(&target) {
                        std::cmp::Ordering::Less => low = middle + 1,
                        std::cmp::Ordering::Greater => high = middle,
                        std::cmp::Ordering::Equal => return Some(middle),
                    }
                }
            }
        }
        None
    }

    fn value(&self, index: usize) -> f64 {
        match &self.values {
            GramValues::Bits { min, bits, data } => f64::from(*min + read_bits_u64(data, index, *bits).to::<i32>()) / self.scale,
            GramValues::Small(values) => f64::from(values[index]) / self.scale,
            GramValues::Int(values) => f64::from(values[index]) / self.scale,
            GramValues::Float(values) => values[index],
        }
    }

    #[must_use]
    pub fn get(&self, gram: &str) -> Option<f64> {
        let mut buf = ['\0'; PACKED_GRAM_KEY_BYTES];
        let mut len = 0;
        for c in gram.chars() {
            if len >= self.width {
                return None;
            }
            buf[len] = c;
            len += 1;
        }
        self.get_chars(&buf[..len])
    }

    #[must_use]
    pub fn get_chars(&self, gram: &[char]) -> Option<f64> {
        self.get_index(gram).map(|index| self.value(index))
    }

    /// `len(table)`.
    #[must_use]
    pub fn len(&self) -> usize {
        self.starts.last().map_or(0, |&count| count.to::<usize>())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The grams in the order of their keys (shorter ones first), with their values.
    pub fn iter(&self) -> impl Iterator<Item = (String, f64)> + '_ {
        let (base, size) = (self.alphabet.len() + 1, self.width - self.lead);
        (0..self.starts.len() - 1).flat_map(move |bucket| {
            let mut leading = vec![0_u8; self.lead];
            let mut number = bucket;
            for code in leading.iter_mut().rev() {
                *code = (number % base).to::<u8>();
                number /= base;
            }
            (self.starts[bucket].to::<usize>()..self.starts[bucket + 1].to::<usize>()).map(move |index| {
                let mut rest_buf = [0_u8; PACKED_GRAM_KEY_BYTES];
                let rest_len = self.keys.code_bytes(index, size, &mut rest_buf);
                let gram = leading.iter().chain(&rest_buf[..rest_len]).filter(|&&code| code != 0).map(|&code| self.alphabet[code.to::<usize>() - 1]).collect();
                (gram, self.value(index))
            })
        })
    }

}

/// A gram table of a channel: packed, or, where packing does not fit, a sorted table of the integers.
#[derive(Clone, Debug)]
pub enum GramTable {
    Packed(PackedGrams),
    Plain { table: WordTable, scale: f64, longest: usize },
}

impl GramTable {
    /// The table of the names and the integers the artifact stores, `dict(zip(names, raw))`.
    pub(crate) fn from_raw<'a, I: Iterator<Item = &'a str> + Clone>(names: I, raw: &[i32]) -> GramTable {
        if let Some(sorted) = sorted_keys(names.clone(), PACKED_GRAM_KEY_BYTES) {
            let values = GramValues::from_raw_iter(sorted.len(), (0..sorted.len()).map(|pos| raw[sorted.winner_at(pos)]));
            GramTable::Packed(PackedGrams::new(sorted, values))
        } else {
            let mut builder = TableBuilder::new();
            let mut longest = 0;
            for (name, &value) in names.zip(raw) {
                longest = longest.max(name.chars().count());
                builder.push(name, i64::from(value));
            }
            GramTable::Plain { table: builder.finish(|_earlier, later| later), scale: 1.0, longest }
        }
    }

    /// Build from gram names and compact [`RawInts`] weights, streaming directly without sorting when each length
    /// arrived strictly sorted.
    pub(crate) fn from_raw_ints<'a, I: Iterator<Item = &'a str> + Clone>(names: I, raw: &RawInts) -> GramTable {
        if let Some(scan) = collect_alphabet(names.clone(), PACKED_GRAM_KEY_BYTES) {
            if scan.len_sorted {
                return GramTable::Packed(pack_sorted_by_len(scan, names, raw));
            }
            let encoded = encode_keys(&scan.alphabet, scan.count, scan.width, names);
            let sorted = finish_sorted_keys(scan.alphabet, scan.count, scan.width, encoded);
            let values = GramValues::from_raw_iter(sorted.len(), (0..sorted.len()).map(|pos| raw.get(sorted.winner_at(pos))));
            return GramTable::Packed(PackedGrams::new(sorted, values));
        }
        let mut longest = 0;
        let mut builder = TableBuilder::new();
        for (index, name) in names.enumerate() {
            longest = longest.max(name.chars().count());
            builder.push(name, i64::from(raw.get(index)));
        }
        GramTable::Plain { table: builder.finish(|_, new| new), scale: 1.0, longest }
    }

    /// Build from an owned newline-delimited `grams` string and owned [`RawInts`] weights, avoiding sorting when
    /// pre-sorted and dropping `grams` / `raw` as early as possible so peak memory stays low on large channels.
    pub(crate) fn from_owned_lines(grams: String, raw: RawInts) -> GramTable {
        if grams.is_empty() {
            return GramTable::from_raw(std::iter::empty(), &[]);
        }
        if let Some(scan) = collect_alphabet(grams.split('\n'), PACKED_GRAM_KEY_BYTES) {
            if scan.len_sorted {
                return GramTable::Packed(pack_sorted_by_len(scan, grams.split('\n'), &raw));
            }
            let encoded = encode_keys(&scan.alphabet, scan.count, scan.width, grams.split('\n'));
            drop(grams);
            let sorted = finish_sorted_keys(scan.alphabet, scan.count, scan.width, encoded);
            let values = GramValues::from_raw_iter(sorted.len(), (0..sorted.len()).map(|pos| raw.get(sorted.winner_at(pos))));
            drop(raw);
            GramTable::Packed(PackedGrams::new(sorted, values))
        } else {
            GramTable::from_raw_ints(grams.split('\n'), &raw)
        }
    }

    pub(crate) fn set_scale(&mut self, value: f64) {
        match self {
            GramTable::Packed(packed) => packed.scale = value,
            GramTable::Plain { scale, .. } => *scale = value,
        }
    }

    /// The length of the longest gram.
    pub(crate) fn longest(&self) -> usize {
        match self {
            GramTable::Packed(packed) if packed.is_empty() => 0,
            GramTable::Packed(packed) => packed.width,
            GramTable::Plain { longest, .. } => *longest,
        }
    }

    #[must_use]
    pub fn get(&self, gram: &str) -> Option<f64> {
        match self {
            GramTable::Packed(packed) => packed.get(gram),
            GramTable::Plain { table, scale, .. } => table.get(gram).map(|value| value.to::<f64>() / *scale),
        }
    }

    #[must_use]
    pub fn get_chars(&self, gram: &[char]) -> Option<f64> {
        match self {
            GramTable::Packed(packed) => packed.get_chars(gram),
            GramTable::Plain { table, scale, .. } => table.get(&gram.iter().collect::<String>()).map(|value| value.to::<f64>() / *scale),
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            GramTable::Packed(packed) => packed.len(),
            GramTable::Plain { table, .. } => table.len(),
        }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The packed table, where it is one.
    #[must_use]
    pub fn packed(&self) -> Option<&PackedGrams> {
        match self {
            GramTable::Packed(packed) => Some(packed),
            GramTable::Plain { .. } => None,
        }
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn a_table_counts_its_grams() {
        let plain = GramTable::Plain { table: WordTable::default(), scale: 1.0, longest: 0 };
        assert_eq!(plain.len(), 0);
    }

    #[test]
    fn a_plain_table_and_an_empty_packed_one() {
        let packed = GramTable::from_raw(std::iter::empty::<&str>(), &[]);
        assert_eq!((packed.longest(), packed.len()), (0, 0));
        assert!(packed.is_empty());
    }

    fn grid() -> Vec<(String, f64)> {
        let letters: Vec<char> = ('a'..='z').chain('а'..='я').chain("\x02\x03,.;[]'`-".chars()).collect();
        let mut table = Vec::new();
        for &a in &letters {
            for &b in &letters {
                table.push((format!("{a}{b}"), -table.len().to::<f64>() / 512.0));
            }
        }
        table
    }

    #[test]
    fn packs_what_fits() {
        let table = grid();
        let entries: Vec<(&str, f64)> = table.iter().map(|(gram, value)| (gram.as_str(), *value)).collect();
        let packed = PackedGrams::pack(&entries).unwrap();
        assert_eq!(packed.len(), entries.len());
        for (gram, value) in &entries {
            assert_eq!(packed.get(gram), Some(*value));
        }
        for gram in ["", "\0", "é", "aé", "abc", "\u{1d41a}"] {
            assert_eq!(packed.get(gram), None);
        }
        assert!(PackedGrams::pack(&entries[..PACKED_GRAM_MIN_ENTRIES - 1]).is_none());
        assert!(PackedGrams::pack(&entries[..PACKED_GRAM_MIN_ENTRIES]).is_some());
        for extra in ["", "a\0", "abcdefgh"] {
            let mut more = entries.clone();
            more.push((extra, -1.0));
            assert!(PackedGrams::pack(&more).is_none(), "{extra:?}");
        }
        let mut seven = entries.clone();
        seven.push(("abcdefg", -2.5));
        assert_eq!(PackedGrams::pack(&seven).unwrap().get("abcdefg"), Some(-2.5));
        assert!(PackedGrams::pack(&[]).is_none());
    }

    #[test]
    fn keys_split_into_buckets_answer_as_whole_keys() {
        // Eight letters: grams of one to three letters, 584 of them, more than the 81 buckets of two leading codes.
        let letters: Vec<char> = ('a'..='h').collect();
        let mut grams: Vec<String> = letters.iter().map(char::to_string).collect();
        for &a in &letters {
            for &b in &letters {
                grams.push(format!("{a}{b}"));
                for &c in &letters {
                    grams.push(format!("{a}{b}{c}"));
                }
            }
        }
        let raw: Vec<i32> = (0..grams.len().to::<i32>()).map(|value| value * 3 - 700).collect();
        let table = GramTable::from_raw(grams.iter().map(String::as_str), &raw);
        let packed = table.packed().unwrap();
        assert_eq!((packed.lead, packed.len()), (2, grams.len()));
        for (gram, &value) in grams.iter().zip(&raw) {
            assert_eq!(table.get(gram), Some(f64::from(value)), "{gram}");
        }
        for gram in ["i", "ai", "abi", "abcd", "ia", "\u{1d41a}"] {
            assert_eq!(table.get(gram), None, "{gram}");
        }
        // The grams come back in the order of their keys: shorter ones first, then by letters.
        let mut wanted: Vec<(String, f64)> = grams.iter().cloned().zip(raw.iter().map(|&value| f64::from(value))).collect();
        wanted.sort_by(|a, b| a.0.chars().count().cmp(&b.0.chars().count()).then_with(|| a.0.cmp(&b.0)));
        assert_eq!(packed.iter().collect::<Vec<_>>(), wanted);
        // Fewer grams than buckets of one leading code: one bucket holds the whole keys.
        let single = GramTable::from_raw(["b", "a", "c"].into_iter(), &[1, 2, 3]);
        let packed = single.packed().unwrap();
        assert_eq!((packed.lead, packed.width, packed.len()), (0, 1, 3));
        assert_eq!((single.get("a"), single.get("c"), single.get("d")), (Some(2.0), Some(3.0), None));
        assert_eq!(packed.iter().map(|entry| entry.0).collect::<Vec<_>>(), ["a", "b", "c"]);
    }

    #[test]
    fn keys_of_eight_letters_keep_the_last_value_of_a_gram() {
        // Eight letters leave no room for the place beside the key: the other way of sorting, with a gram given twice.
        let names = ["abcdefgh", "b", "abcdefgh", "a"];
        let packed = GramTable::from_raw(names.iter().copied(), &[1, 2, 3, 4]);
        assert!(packed.packed().is_some());
        assert_eq!((packed.get("abcdefgh"), packed.get("a"), packed.len()), (Some(3.0), Some(4.0), 3));
    }

    #[test]
    fn raw_tables_answer_the_same_either_way() {
        let names = ["a", "ab", "b", "a"];
        let mut packed = GramTable::from_raw(names.iter().copied(), &[1, 2, 3, 40_000]);
        packed.set_scale(512.0);
        assert!(packed.packed().is_some());
        assert_eq!(packed.get("a"), Some(40_000.0 / 512.0));
        assert_eq!(packed.get("ab"), Some(2.0 / 512.0));
        assert_eq!(packed.get("ba"), None);
        assert_eq!(packed.len(), 3);
        assert_eq!(packed.longest(), 2);
        let names = ["a", "", "b"];
        let mut plain = GramTable::from_raw(names.iter().copied(), &[1, 2, 3]);
        plain.set_scale(2.0);
        assert!(plain.packed().is_none());
        assert_eq!(plain.get(""), Some(1.0));
        assert_eq!(plain.get_chars(&['b']), Some(1.5));
        assert_eq!(GramTable::from_raw(std::iter::empty(), &[]).len(), 0);
    }

    #[test]
    fn packed12_iteration_non_bmp_and_long_queries() {
        // Enough 4-char grams over 3 chars (base=4): lead=2 (4^2=16 <= 27, 4^3*4=256 > 27) -> rest_len=2 -> Packed12.
        let mut names = Vec::new();
        for a in ['a', 'b', 'c'] {
            for b in ['a', 'b', 'c'] {
                for c in ['a', 'b', 'c'] {
                    names.push(format!("{a}{b}{c}a"));
                }
            }
        }
        let values: Vec<i32> = (1..=names.len().to::<i32>()).collect();
        let table = GramTable::from_raw(names.iter().map(String::as_str), &values);
        let packed = table.packed().expect("packed");
        assert!(matches!(packed.keys, KeyStorage::PackedBits { bits: 4, .. }));
        let items: Vec<(String, f64)> = packed.iter().collect();
        assert_eq!(items.len(), names.len());
        assert_eq!(packed.get_chars(&['a', 'b', 'c', 'a', 'b']), None);
        // Non-BMP characters go through the `high` alphabet fallback path (both unsorted and sorted-by-len).
        let high_names = ["a\u{1F600}", "b\u{1F600}", "a\u{1F600}"];
        let high = GramTable::from_raw(high_names.iter().copied(), &[1, 2, 3]);
        assert_eq!(high.get("a\u{1F600}"), Some(3.0));
        assert_eq!(high.get("b\u{1F600}"), Some(2.0));
        let mut high_sorted_ints = RawInts::with_capacity(2);
        high_sorted_ints.push(10);
        high_sorted_ints.push(100_000); // widens Small -> Wide
        high_sorted_ints.push(-50_000); // push into Wide
        assert_eq!(high_sorted_ints.len(), 3);
        let sorted_high = GramTable::from_owned_lines("a\u{1F600}\nb\u{1F600}\nc\u{1F600}".to_owned(), high_sorted_ints);
        assert_eq!(sorted_high.get("a\u{1F600}"), Some(10.0));
        assert_eq!(sorted_high.get("b\u{1F600}"), Some(100_000.0));
        assert_eq!(sorted_high.get("c\u{1F600}"), Some(-50_000.0));
        // >128 distinct chars (code_bits == 8) -> KeyStorage::Raw on both sorted-by-len and unsorted paths, plus i16
        // full-span values (-20_000..=20_000 -> IntGramValues::Small).
        let big_alpha: Vec<char> = (0x0100_u32..0x0184_u32).filter_map(char::from_u32).collect();
        let raw_sorted_names: Vec<String> = big_alpha.iter().map(|&c| format!("{c}{c}")).collect();
        let mut raw_small_vals = RawInts::with_capacity(raw_sorted_names.len());
        for i in 0..raw_sorted_names.len() {
            raw_small_vals.push(if i == 0 { -20_000 } else { 20_000 });
        }
        let raw_sorted = GramTable::from_raw_ints(raw_sorted_names.iter().map(String::as_str), &raw_small_vals);
        let packed_raw = raw_sorted.packed().expect("packed raw");
        assert!(matches!(packed_raw.keys, KeyStorage::Raw(_)));
        assert_eq!(packed_raw.get(&raw_sorted_names[0]), Some(-20_000.0));
        assert_eq!(packed_raw.get(&raw_sorted_names[10]), Some(20_000.0));
        assert_eq!(packed_raw.get(&format!("{}{}", big_alpha[0], big_alpha[1])), None);
        assert_eq!(packed_raw.iter().count(), raw_sorted_names.len());
        // Same large alphabet unsorted (duplicate at end) -> bucketed_from KeyStorage::Raw path.
        let mut raw_unsorted_names: Vec<&str> = raw_sorted_names.iter().map(String::as_str).rev().collect();
        raw_unsorted_names.push(&raw_sorted_names[0]);
        let mut raw_unsorted_vals: Vec<i32> = vec![20_000; raw_unsorted_names.len()];
        raw_unsorted_vals[raw_unsorted_names.len() - 1] = -20_000;
        let raw_unsorted = GramTable::from_raw(raw_unsorted_names.iter().copied(), &raw_unsorted_vals);
        assert_eq!(raw_unsorted.get(&raw_sorted_names[0]), Some(-20_000.0));
        // `rest_len == 0` (width == lead) on both sorted-by-len and unsorted paths.
        let mut single_vals = RawInts::with_capacity(4);
        for v in [1, 2, 3, 4] {
            single_vals.push(v);
        }
        let single_sorted = GramTable::from_raw_ints(["a", "b", "c", "d"].into_iter(), &single_vals);
        assert_eq!(single_sorted.get("c"), Some(3.0));
        let single_unsorted = GramTable::from_raw(["d", "c", "b", "a"].into_iter(), &[4, 3, 2, 1]);
        assert_eq!(single_unsorted.get("b"), Some(2.0));
    }
}
