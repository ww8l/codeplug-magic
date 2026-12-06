//! FT-817 / FT-817ND / FT-818ND clone-image layouts. Constants only.
//!
//! Every address is CHIRP's (`ft817.py` for the FT-817 and FT-817ND, `ft818.py`
//! for the FT-818ND; CHIRP b63b38d1) and has been decoded against CHIRP's four
//! test images, which are byte-identical to the files first committed in 2012
//! and 2018. Nobody here owns one of these radios: no address has been checked
//! against a radio.
//!
//! The three layouts differ in two ways, and only these two:
//!
//! - **The FT-818ND has one more VFO memory per side** (a 5 MHz band), so its
//!   VFO area is 52 bytes longer and everything after it — the bitmaps, the
//!   memories, the CW ID call sign, the 60 m channels — sits 0x34 later. The
//!   clone carries the extra bytes as two blocks of 208 where the FT-817's are
//!   182.
//! - **The FT-817 (the original, non-ND) sends a last block of 118 bytes**
//!   where the FT-817ND and FT-818ND send 130. Its image is 12 bytes shorter
//!   and has no 60 m channels at all.
//!
//! A US FT-817ND or FT-818ND sends one more 130-byte block, the five fixed 60 m
//! channels. Which kind of radio it is is decided by the radio sending that
//! block or not — CHIRP has separate "(US)" models and errors on the wrong one.

/// One memory record: 8 bytes of flags, RIT, frequency, offset, 8-byte tag.
/// The same stride for memories, PMS, VFOs, HOME, QMB and the 60 m channels.
pub(crate) const ENTRY_LEN: usize = 26;
pub(crate) const NAME_OFFSET: usize = 18;
pub(crate) const NAME_LEN: usize = 8;

/// Regular memories 1-200, then the two PMS edges (PMS-L, PMS-U).
pub(crate) const CHANNEL_COUNT: usize = 200;
pub(crate) const PMS_COUNT: usize = 2;
/// One bit per regular memory, LSB first; a 26th byte holds the PMS pair.
pub(crate) const BITMAP_LEN: usize = 25;
/// The CW ID call sign (menu CW ID / ID): 7 cells, one alphabet index each.
pub(crate) const CALLSIGN_LEN: usize = 7;
/// The five fixed US 60 m channels.
pub(crate) const SIXTY_M_COUNT: usize = 5;
/// The 130-byte block a US radio sends last.
pub(crate) const US_EXTRA_BLOCK: usize = 130;
/// The settings block: the same addresses in all three layouts.
pub(crate) const SETTINGS_BASE: usize = 0x04;
/// The VFO-A memories start here in all three layouts.
pub(crate) const VFO_BASE: usize = 0x2A;

/// Where everything is, for one model.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Layout {
    /// VFO memories per side (A and B): 15 band VFOs, 16 on the FT-818ND.
    pub vfo_count: usize,
    pub visible: usize,
    pub filled: usize,
    pub memory: usize,
    pub callsign: usize,
    /// The 60 m channels: present only in a US image, which ends with them.
    pub sixty_m: usize,
    /// The clone's blocks up to and including the memory run, in the order
    /// the radio sends them. Then [`MEMORY_BLOCKS`] of [`MEMORY_BLOCK`], then
    /// `tail`, then (US) [`US_EXTRA_BLOCK`].
    pub head: [usize; 8],
    pub tail: [usize; 2],
    /// A non-US image.
    pub image_len: usize,
    /// A US image, where the model has one.
    pub us_len: Option<usize>,
}

/// CHIRP's "block 8, 130 bytes, repeated 40 times".
pub(crate) const MEMORY_BLOCK: usize = 130;
pub(crate) const MEMORY_BLOCKS: usize = 40;

/// CHIRP `FT817Radio`: 6509 bytes, no US form.
pub(crate) static FT817: Layout = Layout {
    vfo_count: 15,
    visible: 0x3FD,
    filled: 0x417,
    memory: 0x431,
    callsign: 0x18CF,
    sixty_m: 0x1979,
    head: [2, 40, 208, 182, 208, 182, 198, 53],
    tail: [118, 118],
    image_len: 6509,
    us_len: None,
};

/// CHIRP `FT817NDRadio` (6521) and `FT817NDUSRadio` (6651): the FT-817's map,
/// a 12-byte-longer last block, and the US 60 m block.
pub(crate) static FT817ND: Layout = Layout {
    vfo_count: 15,
    visible: 0x3FD,
    filled: 0x417,
    memory: 0x431,
    callsign: 0x18CF,
    sixty_m: 0x1979,
    head: [2, 40, 208, 182, 208, 182, 198, 53],
    tail: [118, 130],
    image_len: 6521,
    us_len: Some(6651),
};

/// CHIRP `FT818Radio` (6573) and `FT818NDUSRadio` (6703).
pub(crate) static FT818: Layout = Layout {
    vfo_count: 16,
    visible: 0x431,
    filled: 0x44B,
    memory: 0x465,
    callsign: 0x1903,
    sixty_m: 0x19AD,
    head: [2, 40, 208, 208, 208, 208, 198, 53],
    tail: [118, 130],
    image_len: 6573,
    us_len: Some(6703),
};

/// Every layout, for naming the model a radio's clone actually fits.
pub(crate) static ALL: [(&str, &Layout); 3] =
    [("FT-817", &FT817), ("FT-817ND", &FT817ND), ("FT-818ND", &FT818)];

impl Layout {
    /// The block lengths in the order the radio sends them, US block included
    /// when `us`.
    pub(crate) fn blocks(&self, us: bool) -> Vec<usize> {
        let mut v = self.head.to_vec();
        v.extend(std::iter::repeat_n(MEMORY_BLOCK, MEMORY_BLOCKS));
        v.extend(self.tail);
        if us {
            v.push(US_EXTRA_BLOCK);
        }
        v
    }

    /// Offset of regular memory `slot` (0-based).
    pub(crate) fn memory_offset(&self, slot: usize) -> usize {
        self.memory + slot * ENTRY_LEN
    }

    /// Whether `len` is an image this model's radio sends.
    pub(crate) fn accepts_len(&self, len: usize) -> bool {
        len == self.image_len || Some(len) == self.us_len
    }

    pub(crate) fn is_us(&self, image: &[u8]) -> bool {
        Some(image.len()) == self.us_len
    }
}

// The layouts' own arithmetic, checked at compile time: the regions follow one
// another without overlap, the VFO area ends where CHIRP's bitmaps begin, and
// every block table sums to its image.
const fn sum(a: &[usize]) -> usize {
    let mut s = 0;
    let mut i = 0;
    while i < a.len() {
        s += a[i];
        i += 1;
    }
    s
}

const fn check(l: &Layout) {
    // vfoa + vfob + home[4] + qmb + mtqmb + mtune
    let vfo_end = VFO_BASE + (2 * l.vfo_count + 7) * ENTRY_LEN;
    assert!(vfo_end <= l.visible);
    assert!(l.visible + BITMAP_LEN + 1 == l.filled);
    assert!(l.filled + BITMAP_LEN + 1 == l.memory);
    assert!(l.memory + (CHANNEL_COUNT + PMS_COUNT) * ENTRY_LEN <= l.callsign);
    assert!(l.callsign + CALLSIGN_LEN <= l.sixty_m);
    assert!(sum(&l.head) + MEMORY_BLOCK * MEMORY_BLOCKS + sum(&l.tail) == l.image_len);
    match l.us_len {
        Some(us) => {
            assert!(l.sixty_m == l.image_len);
            assert!(us == l.image_len + US_EXTRA_BLOCK);
            assert!(l.sixty_m + SIXTY_M_COUNT * ENTRY_LEN == us);
        }
        None => assert!(l.sixty_m >= l.image_len),
    }
}

const _: () = {
    check(&FT817);
    check(&FT817ND);
    check(&FT818);
    // The FT-818ND's extra VFO pair is exactly the 0x34 everything moves by,
    // and exactly the 2 × 26 bytes its two longer blocks carry.
    assert!(FT818.memory - FT817ND.memory == 2 * ENTRY_LEN);
    assert!(FT818.image_len - FT817ND.image_len == 2 * ENTRY_LEN);
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_tables_match_chirps_block_counts() {
        // CHIRP: `len(_block_lengths) + 39` blocks.
        assert_eq!(FT817.blocks(false).len(), 50);
        assert_eq!(FT817ND.blocks(true).len(), 51);
        assert_eq!(FT818.blocks(false).len(), 50);
        for (_, l) in ALL {
            assert_eq!(l.blocks(false).iter().sum::<usize>(), l.image_len);
            if let Some(us) = l.us_len {
                assert_eq!(l.blocks(true).iter().sum::<usize>(), us);
            }
        }
    }
}
