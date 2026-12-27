//! Optional byte provenance for native draw allocation carry. No heap address
//! is fabricated. Unresolved pointers and sorted scratch values stay unknown.
use super::*;

/// One allocation's bytes and which of them are known, handed to a queue's
/// consumer recorder as the allocation is made.
///
/// Bytes are dense values; `known` holds one written bit per byte, packed
/// little-endian, so recording a command writes its block without converting
/// every byte to an `Option`.
pub struct NativeDrawBytes<'a> {
    bytes: &'a mut [u8],
    known: &'a mut [u8],
}

impl NativeDrawBytes<'_> {
    /// The allocation's byte length.
    #[inline]
    pub fn len(&self) -> usize {
        self.bytes.len()
    }

    /// True when the allocation has no payload bytes.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    /// Writes or clears one byte.
    #[inline]
    pub fn set_byte(&mut self, offset: usize, value: Option<u8>) {
        let offset = self.checked(offset, 1);
        let bit = 1u8 << (offset & 7);
        let mask = &mut self.known[offset >> 3];
        match value {
            Some(value) => {
                self.bytes[offset] = value;
                *mask |= bit;
            }
            None => {
                self.bytes[offset] = 0;
                *mask &= !bit;
            }
        }
    }

    /// Writes bytes as known, replacing both their values and their bits.
    #[inline]
    pub fn write_known(&mut self, offset: usize, values: &[u8]) {
        let offset = self.checked(offset, values.len());
        self.bytes[offset..offset + values.len()].copy_from_slice(values);
        self.set_known_range(offset, values.len(), true);
    }

    /// Writes the known bytes of `values`, keeping bytes whose `known_bits`
    /// bit is clear, as the allocator's carry does.
    ///
    /// `known_bits` packs one bit per byte of `values`, little-endian.
    #[inline]
    pub fn blend_known(&mut self, offset: usize, values: &[u8], known_bits: &[u8]) {
        let offset = self.checked(offset, values.len());
        assert!(
            known_bits.len() >= values.len().div_ceil(8),
            "known bits shorter than payload"
        );
        if offset & 7 == 0 {
            let target_mask = offset >> 3;
            let chunks = values.len() / 8;
            for index in 0..chunks {
                let bits = known_bits[index];
                if bits == 0 {
                    continue;
                }
                let at = offset + index * 8;
                let source = &values[index * 8..index * 8 + 8];
                if bits == 0xFF {
                    self.known[target_mask + index] = 0xFF;
                    self.bytes[at..at + 8].copy_from_slice(source);
                    continue;
                }
                self.known[target_mask + index] |= bits;
                let current =
                    u64::from_le_bytes(self.bytes[at..at + 8].try_into().expect("eight bytes"));
                let source = u64::from_le_bytes(source.try_into().expect("eight bytes"));
                let expand = BYTE_MASKS[usize::from(bits)];
                let blended = (current & !expand) | (source & expand);
                self.bytes[at..at + 8].copy_from_slice(&blended.to_le_bytes());
            }
            for index in chunks * 8..values.len() {
                if known_bits[index >> 3] & (1 << (index & 7)) != 0 {
                    let at = offset + index;
                    self.bytes[at] = values[index];
                    self.known[at >> 3] |= 1 << (at & 7);
                }
            }
        } else {
            for index in 0..values.len() {
                if known_bits[index >> 3] & (1 << (index & 7)) != 0 {
                    let at = offset + index;
                    self.bytes[at] = values[index];
                    self.known[at >> 3] |= 1 << (at & 7);
                }
            }
        }
    }

    /// Clears a byte range back to unknown.
    #[inline]
    pub fn clear_known(&mut self, offset: usize, len: usize) {
        let offset = self.checked(offset, len);
        self.bytes[offset..offset + len].fill(0);
        self.set_known_range(offset, len, false);
    }

    #[inline]
    fn checked(&self, offset: usize, len: usize) -> usize {
        let end = offset
            .checked_add(len)
            .filter(|end| *end <= self.bytes.len())
            .expect("allocation byte range outside recorder target");
        let _ = end;
        offset
    }

    #[inline]
    fn set_known_range(&mut self, offset: usize, len: usize, known: bool) {
        if len == 0 {
            return;
        }
        let end = offset + len;
        if offset & 7 == 0 && len & 7 == 0 {
            let first = offset >> 3;
            let last = end >> 3;
            self.known[first..last].fill(if known { 0xFF } else { 0 });
            return;
        }
        let first = offset >> 3;
        let last = (end - 1) >> 3;
        if first == last {
            let low = offset & 7;
            let high = end - (first << 3);
            let bits = if high - low == 8 {
                0xFF
            } else {
                (((1u16 << (high - low)) - 1) as u8) << low
            };
            if known {
                self.known[first] |= bits;
            } else {
                self.known[first] &= !bits;
            }
            return;
        }
        let low = offset & 7;
        if low != 0 {
            let bits = 0xFFu8 << low;
            if known {
                self.known[first] |= bits;
            } else {
                self.known[first] &= !bits;
            }
        }
        let full_start = if low == 0 { first } else { first + 1 };
        let high = end & 7;
        let full_end = if high == 0 { last + 1 } else { last };
        if full_start < full_end {
            let fill = if known { 0xFF } else { 0x00 };
            self.known[full_start..full_end].fill(fill);
        }
        if high != 0 {
            let bits = ((1u16 << high) - 1) as u8;
            if known {
                self.known[last] |= bits;
            } else {
                self.known[last] &= !bits;
            }
        }
    }
}

#[inline]
const fn byte_masks() -> [u64; 256] {
    let mut table = [0u64; 256];
    let mut mask = 0usize;
    while mask < 256 {
        let mut bytes = [0u8; 8];
        let mut bit = 0usize;
        while bit < 8 {
            if mask & (1 << bit) != 0 {
                bytes[bit] = 0xFF;
            }
            bit += 1;
        }
        table[mask] = u64::from_le_bytes(bytes);
        mask += 1;
    }
    table
}

const BYTE_MASKS: [u64; 256] = byte_masks();

#[derive(Debug)]
pub(super) struct NativeDrawMemory<C> {
    /// Logical fresh-epoch values; dense bytes plus packed known bits.
    values: Box<[u8]>,
    known: Box<[u8]>,
    /// Chunks initialized in the current epoch. [`Self::renew`] advances the
    /// epoch instead of zeroing a whole frame arena; a touched chunk is
    /// restored to the fresh block's state then.
    epochs: Box<[u32]>,
    epoch: u32,
    fresh_known: bool,
    recorder: fn(&C, &mut NativeDrawBytes<'_>),
}

/// Chunk size of the lazy arena reset; every allocation and allocation mask
/// is 16-byte aligned, so chunks and masks stay byte-aligned.
const CHUNK: usize = 256;

/// The Win32 heap's virtual-memory threshold (0x7F000 bytes on a 32-bit
/// process): a larger block, as 004A43A0's `malloc(0xC8000)` arena is, comes
/// from fresh `NtAllocateVirtualMemory` pages, which are all zero.
const FRESH_PAGES_THRESHOLD: u32 = 0x7_f000;

impl<C> DrawQueue<C> {
    /// Same allocator as new(), with an explicit consumer-owned store recorder.
    /// A smaller fresh malloc's contents are heap residue, unknown; a block
    /// past the heap's virtual-memory threshold starts zero. reset() keeps them.
    pub fn with_native_memory(
        capacity: u32,
        recorder: fn(&C, &mut NativeDrawBytes<'_>),
    ) -> Result<Self, DrawQueueFault> {
        let mut queue = Self::new(capacity)?;
        let fresh_known = capacity > FRESH_PAGES_THRESHOLD;
        queue.memory = Some(NativeDrawMemory::new(
            queue.capacity,
            fresh_known,
            recorder,
        ));
        Ok(queue)
    }

    /// The queue as [`Self::with_native_memory`] makes it, keeping this
    /// queue's allocations where its size is the same: a frame's new arena
    /// (004A43A0) holds what a fresh one would, its byte record refilled with
    /// a fresh block's (zero past the heap's threshold, else unknown), without
    /// allocating and freeing 0xC8000 records a frame.
    pub fn renew_with_native_memory(
        &mut self,
        capacity: u32,
        recorder: fn(&C, &mut NativeDrawBytes<'_>),
    ) -> Result<(), DrawQueueFault> {
        let aligned = capacity
            .checked_add(15)
            .ok_or(DrawQueueFault::AllocationSize)?
            & !15;
        match self.memory.as_mut() {
            Some(memory) if self.capacity == aligned => {
                let fresh_known = aligned > FRESH_PAGES_THRESHOLD;
                memory.renew(fresh_known, recorder);
                self.reset();
            }
            _ => *self = Self::with_native_memory(capacity, recorder)?,
        }
        Ok(())
    }

    /// Read the next allocation's payload without allocating or advancing it.
    /// An unknown byte is not a zero or a sampled native address.
    pub fn next_payload_word(&self, offset: u32) -> Option<u32> {
        let memory = self.memory.as_ref()?;
        let start = self.front.checked_add(16)?.checked_add(offset)? as usize;
        memory.word_at(start)
    }
}

impl<C> NativeDrawMemory<C> {
    fn new(capacity: u32, fresh_known: bool, recorder: fn(&C, &mut NativeDrawBytes<'_>)) -> Self {
        let capacity = capacity as usize;
        let mask_len = capacity.div_ceil(8);
        let chunks = capacity.div_ceil(CHUNK);
        Self {
            values: vec![0; capacity].into_boxed_slice(),
            known: vec![if fresh_known { 0xFF } else { 0 }; mask_len].into_boxed_slice(),
            epochs: vec![1; chunks].into_boxed_slice(),
            epoch: 1,
            fresh_known,
            recorder,
        }
    }

    fn renew(&mut self, fresh_known: bool, recorder: fn(&C, &mut NativeDrawBytes<'_>)) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.epoch = 1;
            self.epochs.fill(0);
        }
        self.fresh_known = fresh_known;
        self.recorder = recorder;
    }

    fn capacity(&self) -> usize {
        self.values.len()
    }

    /// Restores every chunk overlapping `offset..offset+len` to this epoch's
    /// fresh bytes. The range must lie in the arena.
    #[inline]
    fn ensure_range(&mut self, offset: usize, len: usize) {
        if len == 0 {
            return;
        }
        let end = offset
            .checked_add(len)
            .expect("draw memory range overflow");
        assert!(
            end <= self.capacity(),
            "draw memory range {offset}..{end} outside {} bytes",
            self.capacity()
        );
        let first = offset / CHUNK;
        let last = (end - 1) / CHUNK;
        if first == last {
            if self.epochs[first] != self.epoch {
                self.init_chunk(first);
            }
            return;
        }
        for chunk in first..=last {
            if self.epochs[chunk] != self.epoch {
                self.init_chunk(chunk);
            }
        }
    }

    #[inline]
    fn init_chunk(&mut self, chunk: usize) {
        self.epochs[chunk] = self.epoch;
        let start = chunk * CHUNK;
        let end = (start + CHUNK).min(self.capacity());
        if end - start == CHUNK {
            let values: &mut [u8; CHUNK] =
                (&mut self.values[start..start + CHUNK]).try_into().unwrap();
            *values = [0; CHUNK];
            let known: &mut [u8; CHUNK / 8] =
                (&mut self.known[chunk * (CHUNK / 8)..(chunk + 1) * (CHUNK / 8)])
                    .try_into()
                    .unwrap();
            *known = if self.fresh_known { [0xFF; CHUNK / 8] } else { [0; CHUNK / 8] };
        } else {
            self.values[start..end].fill(0);
            let mask_start = start / 8;
            let mask_end = end.div_ceil(8);
            self.known[mask_start..mask_end].fill(if self.fresh_known { 0xFF } else { 0 });
        }
    }

    #[inline]
    fn byte_at(&self, offset: usize) -> Option<u8> {
        if offset >= self.capacity() {
            return None;
        }
        if self.epochs[offset / CHUNK] != self.epoch {
            return self.fresh_known.then_some(0);
        }
        if self.known[offset >> 3] & (1 << (offset & 7)) != 0 {
            Some(self.values[offset])
        } else {
            None
        }
    }

    fn word_at(&self, offset: usize) -> Option<u32> {
        if offset.checked_add(4)? > self.capacity() {
            return None;
        }
        Some(u32::from_le_bytes([
            self.byte_at(offset)?,
            self.byte_at(offset + 1)?,
            self.byte_at(offset + 2)?,
            self.byte_at(offset + 3)?,
        ]))
    }

    #[inline]
    fn store(&mut self, offset: u32, value: Option<u32>) {
        let start = offset as usize;
        let Some(end) = start.checked_add(4) else {
            return;
        };
        if end > self.capacity() {
            return;
        }
        self.ensure_range(start, 4);
        self.store_ensured(start, value);
    }

    #[inline]
    fn store_ensured(&mut self, start: usize, value: Option<u32>) {
        debug_assert_eq!(start & 3, 0);
        let mask_bit = 1u8 << (start & 7);
        let bits = mask_bit | (mask_bit << 1) | (mask_bit << 2) | (mask_bit << 3);
        let mask = &mut self.known[start >> 3];
        match value {
            Some(value) => {
                self.values[start..start + 4].copy_from_slice(&value.to_le_bytes());
                *mask |= bits;
            }
            None => {
                self.values[start..start + 4].fill(0);
                *mask &= !bits;
            }
        }
    }

    pub(super) fn pending(&mut self, back: u32, sorting: bool, depth: u32) {
        if let Some(pointer) = back.checked_sub(16) {
            self.store(pointer, None);
        }
        if sorting {
            if let Some(key) = back.checked_sub(32) {
                self.store(key, Some(depth));
            }
        }
    }

    pub(super) fn record(&mut self, offset: u32, length: u32, receiver: u32, command: &C) {
        let start = offset as usize;
        let length = length as usize;
        self.ensure_range(start, length);
        debug_assert_eq!(start & 7, 0);
        let recorder = self.recorder;
        {
            let mask_end = (start + length).div_ceil(8);
            let mut target = NativeDrawBytes {
                bytes: &mut self.values[start..start + length],
                known: &mut self.known[start / 8..mask_end],
            };
            recorder(command, &mut target);
        }
        // Header+04 is supplied to the allocator independently of C.
        self.store_ensured(start + 4, Some(receiver));
    }

    pub(super) fn group(&mut self, offset: u32) {
        self.store(offset, Some(0x4a4430));
        for at in [4, 8, 12] {
            self.store(offset + at, Some(0));
        }
        // Sorting byte is filled by begin_group; the other three bytes survive.
        self.store(offset + 24, None); // Saved pending pointer.
        self.store(offset + 28, None); // Parent group pointer.
    }

    pub(super) fn group_sorting(&mut self, offset: u32, sorting: bool) {
        let at = offset as usize + 16;
        self.ensure_range(at, 1);
        self.values[at] = u8::from(sorting);
        self.known[at >> 3] |= 1 << (at & 7);
    }

    pub(super) fn group_closed(&mut self, offset: u32) {
        self.store(offset + 20, None); // Forward list start pointer.
        self.store(offset + 24, None); // Forward list end pointer.
    }

    pub(super) fn close(&mut self, front: u32, back: u32, start: u32, count: usize, sorting: bool) {
        if sorting {
            // 4A46F9 writes only one pointer DWORD per reserved 16 bytes.
            for index in 0..count as u32 {
                self.store(front + index * 16, None);
            }
            // Native heap swaps only the key/pointer DWORDs. Its intermediate
            // permutation isn't represented by the typed ordering owner; mark
            // those overwritten words unknown, retaining untouched padding.
            for offset in (back..start).step_by(16) {
                self.store(offset, None);
            }
        } else {
            // 4A44CB calls 5129F0 with the entire pending range, including
            // the twelve untouched bytes in each 16-byte pointer cell.
            let (front, back, start) = (front as usize, back as usize, start as usize);
            let length = start - back;
            self.ensure_range(back, length);
            self.ensure_range(front, length);
            self.values.copy_within(back..start, front);
            debug_assert_eq!((back | start | front) & 7, 0);
            self.known
                .copy_within(back / 8..start / 8, front / 8);
        }
    }

    #[cfg(test)]
    fn options(&self) -> Vec<Option<u8>> {
        (0..self.capacity())
            .map(|offset| self.byte_at(offset))
            .collect()
    }

    #[cfg(test)]
    fn options_range(&self, range: std::ops::Range<usize>) -> Vec<Option<u8>> {
        range
            .map(|offset| self.byte_at(offset))
            .collect()
    }
}

#[cfg(test)]
#[path = "memory/tests.rs"]
mod tests;
