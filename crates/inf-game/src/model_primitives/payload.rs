//! One command's native payload bytes and which of them were written.
//!
//! The original packet payload is a fixed-size byte block in the command
//! arena; bytes the producer never wrote remain the allocation's carry.
//! Keeping only the written bits, as a bitset beside dense bytes, makes the
//! common reads and the arena record cheap without changing that policy.

use std::ops::{Bound, Range, RangeBounds};

const POOL_LIMIT: usize = 1 << 16;

thread_local! {
    static PAYLOAD_VECS: std::cell::RefCell<Vec<Vec<u8>>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Inline value bytes for payloads of up to four native 16-byte blocks.
const INLINE_BYTES: usize = 64;
/// Inline storage: 64 value bytes followed by one little-endian known-bits word.
const INLINE_STORAGE: usize = 72;

#[repr(C)]
#[derive(Clone)]
enum PayloadBytes {
    Inline([u8; INLINE_STORAGE]),
    Heap(Vec<u8>),
}

/// Packed payload storage: `bytes[..len]` are values, then u64 known bits.
#[repr(C)]
#[derive(Clone)]
pub struct PrimitivePayload {
    bytes: PayloadBytes,
    len: usize,
}

impl Default for PrimitivePayload {
    fn default() -> Self {
        Self {
            bytes: PayloadBytes::Inline([0; INLINE_STORAGE]),
            len: 0,
        }
    }
}

impl PartialEq for PrimitivePayload {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len
            && self.bytes.as_slice()[..Self::storage_len(self.len)]
                == other.bytes.as_slice()[..Self::storage_len(other.len)]
    }
}

impl Eq for PrimitivePayload {}

impl PayloadBytes {
    #[inline]
    fn as_slice(&self) -> &[u8] {
        match self {
            Self::Inline(bytes) => bytes,
            Self::Heap(bytes) => bytes,
        }
    }

    #[inline]
    fn as_mut_slice(&mut self) -> &mut [u8] {
        match self {
            Self::Inline(bytes) => bytes,
            Self::Heap(bytes) => bytes,
        }
    }
}

impl PrimitivePayload {
    #[inline]
    fn mask_start(len: usize) -> usize {
        (len + 7) & !7
    }

    #[inline]
    fn storage_len(len: usize) -> usize {
        Self::mask_start(len) + len.div_ceil(64) * 8
    }

    /// A payload of `len` bytes, all unknown.
    pub fn new(len: usize) -> Self {
        let bytes = if len <= INLINE_BYTES {
            PayloadBytes::Inline([0; INLINE_STORAGE])
        } else {
            let mut bytes = PAYLOAD_VECS
                .with_borrow_mut(|pool| pool.pop())
                .unwrap_or_default();
            bytes.clear();
            bytes.resize(Self::storage_len(len), 0);
            PayloadBytes::Heap(bytes)
        };
        Self { bytes, len }
    }

    /// The payload length in bytes.
    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    fn masks(&self) -> &[u8] {
        let storage = self.bytes.as_slice();
        &storage[Self::mask_start(self.len)..Self::storage_len(self.len)]
    }

    #[inline]
    fn masks_mut(&mut self) -> &mut [u8] {
        let start = Self::mask_start(self.len);
        let end = Self::storage_len(self.len);
        &mut self.bytes.as_mut_slice()[start..end]
    }

    #[inline]
    fn is_known(&self, offset: usize) -> bool {
        if offset >= self.len {
            return false;
        }
        let masks = self.masks();
        masks[offset >> 3] & (1 << (offset & 7)) != 0
    }

    #[inline]
    fn set_known_bit(&mut self, offset: usize, known: bool) {
        let masks = self.masks_mut();
        let slot = &mut masks[offset >> 3];
        let bit = 1 << (offset & 7);
        if known {
            *slot |= bit;
        } else {
            *slot &= !bit;
        }
    }

    #[inline]
    fn set_known_range(&mut self, offset: usize, count: usize, known: bool) {
        if count == 0 {
            return;
        }
        let start_word = offset >> 6;
        let end_word = (offset + count - 1) >> 6;
        let masks_start = Self::mask_start(self.len);
        let bytes = self.bytes.as_mut_slice();
        if start_word == end_word {
            let from = offset - (start_word << 6);
            let width = count;
            let bits = if width == 64 {
                u64::MAX
            } else {
                ((1u64 << width) - 1) << from
            };
            let at = masks_start + start_word * 8;
            let current = u64::from_le_bytes(
                bytes[at..at + 8].try_into().expect("eight mask bytes"),
            );
            let updated = if known { current | bits } else { current & !bits };
            bytes[at..at + 8].copy_from_slice(&updated.to_le_bytes());
            return;
        }
        for word in start_word..=end_word {
            let word_start = word << 6;
            let from = offset.saturating_sub(word_start).min(64);
            let to = (offset + count - word_start).min(64);
            if from >= to {
                continue;
            }
            let width = to - from;
            let bits = if width == 64 {
                u64::MAX
            } else {
                ((1u64 << width) - 1) << from
            };
            let at = masks_start + word * 8;
            let mut current = u64::from_le_bytes(
                bytes[at..at + 8].try_into().expect("eight mask bytes"),
            );
            if known {
                current |= bits;
            } else {
                current &= !bits;
            }
            bytes[at..at + 8].copy_from_slice(&current.to_le_bytes());
        }
    }

    #[inline]
    fn checked_bounds(&self, offset: usize, count: usize) -> Range<usize> {
        let end = offset
            .checked_add(count)
            .filter(|end| *end <= self.len)
            .expect("payload range outside allocation");
        offset..end
    }

    fn resolved_range(&self, range: impl RangeBounds<usize>) -> Range<usize> {
        let start = match range.start_bound() {
            Bound::Included(&at) => at,
            Bound::Excluded(&at) => at.checked_add(1).expect("payload range overflow"),
            Bound::Unbounded => 0,
        };
        let end = match range.end_bound() {
            Bound::Included(&at) => at.checked_add(1).expect("payload range overflow"),
            Bound::Excluded(&at) => at,
            Bound::Unbounded => self.len,
        };
        assert!(
            start <= end && end <= self.len,
            "payload range {start}..{end} outside {} bytes",
            self.len
        );
        start..end
    }

    /// Reads one byte, `None` where the producer never wrote it.
    #[inline]
    pub fn byte(&self, offset: usize) -> Option<u8> {
        if self.is_known(offset) {
            Some(self.bytes.as_slice()[offset])
        } else {
            None
        }
    }

    /// Writes or clears one byte.
    #[inline]
    pub fn set_byte(&mut self, offset: usize, value: Option<u8>) {
        self.checked_bounds(offset, 1);
        if let Some(value) = value {
            self.bytes.as_mut_slice()[offset] = value;
            self.set_known_bit(offset, true);
        } else {
            self.bytes.as_mut_slice()[offset] = 0;
            self.set_known_bit(offset, false);
        }
    }

    /// Clears one byte back to unknown.
    #[inline]
    pub fn clear_byte(&mut self, offset: usize) {
        self.set_byte(offset, None);
    }

    /// Writes a contiguous byte slice as known.
    #[inline]
    pub fn write_bytes(&mut self, offset: usize, values: &[u8]) {
        let end = self.checked_bounds(offset, values.len()).end;
        self.bytes.as_mut_slice()[offset..end].copy_from_slice(values);
        self.set_known_range(offset, values.len(), true);
    }

    /// Writes a 32-bit little-endian value.
    #[inline]
    pub fn write_u32(&mut self, offset: usize, value: u32) {
        let end = self.checked_bounds(offset, 4).end;
        let mask_start = Self::mask_start(self.len);
        let bit = offset & 63;
        if bit <= 60 {
            let storage = self.bytes.as_mut_slice();
            storage[offset..end].copy_from_slice(&value.to_le_bytes());
            let at = mask_start + (offset >> 6) * 8;
            let mask = &mut storage[at..at + 8];
            let mut current =
                u64::from_le_bytes(mask.try_into().expect("eight mask bytes"));
            current |= 0xFu64 << bit;
            mask.copy_from_slice(&current.to_le_bytes());
        } else {
            self.bytes.as_mut_slice()[offset..end].copy_from_slice(&value.to_le_bytes());
            self.set_known_range_cross(offset);
        }
    }

    #[cold]
    #[inline(never)]
    fn set_known_range_cross(&mut self, offset: usize) {
        self.set_known_range(offset, 4, true);
    }

    /// Clears known bytes back to unknown.
    #[inline]
    pub(crate) fn clear_known(&mut self, offset: usize, count: usize) {
        let end = self.checked_bounds(offset, count).end;
        self.bytes.as_mut_slice()[offset..end].fill(0);
        self.set_known_range(offset, count, false);
    }

    /// Fills a range with known or unknown bytes.
    pub fn fill_range(&mut self, range: impl RangeBounds<usize>, value: Option<u8>) {
        let Range { start, end } = self.resolved_range(range);
        match value {
            Some(value) => {
                self.bytes.as_mut_slice()[start..end].fill(value);
                self.set_known_range(start, end - start, true);
            }
            None => {
                self.bytes.as_mut_slice()[start..end].fill(0);
                self.set_known_range(start, end - start, false);
            }
        }
    }

    /// Reads a little-endian 32-bit value if all four bytes are known.
    #[inline(always)]
    pub fn read_u32(&self, offset: usize) -> Option<u32> {
        let bytes = self.read_bytes::<4>(offset)?;
        Some(u32::from_le_bytes(bytes))
    }

    /// Reads two adjacent little-endian DWORDs with one mask check.
    #[inline]
    pub fn read_u32_pair(&self, offset: usize) -> Option<(u32, u32)> {
        let bytes = self.read_bytes::<8>(offset)?;
        Some((
            u32::from_le_bytes(bytes[0..4].try_into().expect("four bytes")),
            u32::from_le_bytes(bytes[4..8].try_into().expect("four bytes")),
        ))
    }

    /// Reads `N` contiguous bytes if every one is known.
    #[inline(always)]
    pub fn read_bytes<const N: usize>(&self, offset: usize) -> Option<[u8; N]> {
        if N == 0 {
            return Some([0; N]);
        }
        let end = offset.checked_add(N)?;
        if end > self.len {
            return None;
        }
        let bit = offset & 63;
        let storage = self.bytes.as_slice();
        if bit + N <= 64 {
            let at = Self::mask_start(self.len) + (offset >> 6) * 8;
            let mask = u64::from_le_bytes(
                storage[at..at + 8].try_into().expect("eight mask bytes"),
            );
            let needed = if N == 64 {
                u64::MAX
            } else {
                ((1u128 << N) - 1) as u64
            };
            if (mask >> bit) & needed != needed {
                return None;
            }
            storage[offset..end].try_into().ok()
        } else {
            self.read_bytes_wrapped(offset)
        }
    }

    #[cold]
    #[inline(never)]
    fn read_bytes_wrapped<const N: usize>(&self, offset: usize) -> Option<[u8; N]> {
        if !(0..N).all(|index| self.is_known(offset + index)) {
            return None;
        }
        self.bytes.as_slice()[offset..offset + N].try_into().ok()
    }

    /// Iterates the payload as optional bytes.
    pub fn iter(&self) -> impl Iterator<Item = Option<u8>> + '_ {
        (0..self.len).map(move |offset| self.byte(offset))
    }

    /// The optional bytes in `range`, as fixtures compare them.
    pub fn range(&self, range: impl RangeBounds<usize>) -> Vec<Option<u8>> {
        let range = self.resolved_range(range);
        range.map(|offset| self.byte(offset)).collect()
    }

    /// The dense value bytes (only meaningful where the mask says known).
    #[inline]
    pub fn values(&self) -> &[u8] {
        &self.bytes.as_slice()[..self.len]
    }

    /// The value bytes and packed known bitset for a builder that writes a
    /// whole fixed-size payload block, as terrain's 64-byte quad does.
    #[inline]
    pub(crate) fn values_and_masks_mut(&mut self) -> (&mut [u8], &mut [u8]) {
        let len = self.len;
        let split = Self::mask_start(len);
        let end = Self::storage_len(len);
        let storage = &mut self.bytes.as_mut_slice()[..end];
        let (values, masks) = storage.split_at_mut(split);
        (&mut values[..len], masks)
    }

    /// The known bitset, one bit per payload byte, packed little-endian.
    #[inline]
    pub fn known_bytes(&self) -> &[u8] {
        self.masks()
    }

    /// Appends one byte (test/error-fixture packets only).
    pub fn push(&mut self, value: Option<u8>) {
        let old = std::mem::take(self);
        let len = old.len + 1;
        let mut next = PrimitivePayload::new(len);
        for (offset, byte) in old.iter().enumerate() {
            next.set_byte(offset, byte);
        }
        next.set_byte(len - 1, value);
        *self = next;
    }

    /// Removes the last byte (test/error-fixture packets only).
    pub fn pop(&mut self) -> Option<Option<u8>> {
        if self.len == 0 {
            return None;
        }
        let len = self.len - 1;
        let last = self.byte(len);
        let old = std::mem::take(self);
        let mut next = PrimitivePayload::new(len);
        for (offset, byte) in old.iter().take(len).enumerate() {
            next.set_byte(offset, byte);
        }
        *self = next;
        Some(last)
    }

    /// Shortens the payload (test/error-fixture packets only).
    pub fn truncate(&mut self, len: usize) {
        if len >= self.len {
            return;
        }
        let old = std::mem::take(self);
        let mut next = PrimitivePayload::new(len);
        for (offset, byte) in old.iter().take(len).enumerate() {
            next.set_byte(offset, byte);
        }
        *self = next;
    }

    /// Resizes the payload (test/error-fixture packets only).
    pub fn resize(&mut self, len: usize, fill: Option<u8>) {
        let old = std::mem::take(self);
        let mut next = PrimitivePayload::new(len);
        for (offset, byte) in old.iter().take(len).enumerate() {
            next.set_byte(offset, byte);
        }
        for offset in old.len()..len {
            next.set_byte(offset, fill);
        }
        *self = next;
    }
}

impl Drop for PrimitivePayload {
    fn drop(&mut self) {
        let PayloadBytes::Heap(bytes) = &mut self.bytes else {
            return;
        };
        if bytes.capacity() == 0 {
            return;
        }
        let mut bytes = std::mem::take(bytes);
        bytes.clear();
        let _ = PAYLOAD_VECS.try_with(|pool| {
            let Ok(mut pool) = pool.try_borrow_mut() else {
                return;
            };
            if pool.len() < POOL_LIMIT {
                pool.push(bytes);
            }
        });
    }
}

impl PartialEq<Vec<Option<u8>>> for PrimitivePayload {
    fn eq(&self, other: &Vec<Option<u8>>) -> bool {
        self.len == other.len() && self.iter().zip(other).all(|(a, b)| a == *b)
    }
}

impl PartialEq<[Option<u8>]> for PrimitivePayload {
    fn eq(&self, other: &[Option<u8>]) -> bool {
        self.len == other.len() && self.iter().zip(other).all(|(a, b)| a == *b)
    }
}

impl<const N: usize> PartialEq<[Option<u8>; N]> for PrimitivePayload {
    fn eq(&self, other: &[Option<u8>; N]) -> bool {
        self.len == N && self.iter().zip(other).all(|(a, b)| a == *b)
    }
}

impl std::fmt::Debug for PrimitivePayload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

impl serde::Serialize for PrimitivePayload {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}
