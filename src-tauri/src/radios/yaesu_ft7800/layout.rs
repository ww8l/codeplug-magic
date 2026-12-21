//! FT-7800 / 7900 / 8800 / 8900 clone-image layouts. Constants only.
//!
//! The addresses are CHIRP's (`chirp/drivers/ft7800.py`, b63b38d1), decoded
//! against CHIRP's three radio-written test images and against the factory
//! saves G4HFQ ships with his programmers (US FT-7800R, FT-7900R, FT-8800R
//! and FT-8900R, EU FT-7900E). Where CHIRP is silent or wrong — the FT-8800's
//! right-side banks, every skip table but one, the CW ID and DTMF memories of
//! the FT-8900 — they were measured with his FTB7800, FTB8800 and FTB8900 (docs/radios/yaesu-ft7800-family.md). Nobody here owns one of
//! these radios: no address has been checked against a radio.

pub(crate) const HEADER_LEN: usize = 8;
/// The header is the model code, `24`, the version byte (US FT-7800/7900 `51`,
/// EU FT-7900 `75`, FT-8800 `41`, FT-8900 `81`) and `24`.
pub(crate) const MODEL_CODE_LEN: usize = 5;
pub(crate) const BLOCK_LEN: usize = 64;
pub(crate) const ENTRY_LEN: usize = 16;
pub(crate) const NAME_LEN: usize = 6;
pub(crate) const DTMF_COUNT: usize = 16;
pub(crate) const DTMF_LEN: usize = 16;
pub(crate) const CWID_LEN: usize = 6;
/// The settings block, at the same addresses on all four.
pub(crate) const SETTINGS_BASE: usize = 0x32;
pub(crate) const SETTINGS_END: usize = 0x47;

/// How a memory record is packed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Record {
    /// The FT-60's record, bit for bit; names and skips in tables of their own.
    Ft7800,
    /// Name in the record, the shift folded into the name cells' top bits.
    Ft8800,
    /// As the FT-8800, with the mode, skip and right-band flag moved.
    Ft8900,
}

/// One band side's memory set. The FT-8800 has two.
#[derive(Debug)]
pub(crate) struct Side {
    pub memory: usize,
    /// The bank bitmaps, first memory in the high bit; `None` without banks.
    pub banks: Option<usize>,
    /// Skip tables, two bits a memory from the high end, one per Hyper Memory:
    /// five on the FT-7800, six a side on the FT-8800 (left and right
    /// alternate). The FT-8900 keeps one skip, in the record.
    pub skips: &'static [usize],
}

#[derive(Debug)]
pub(crate) struct Layout {
    pub image_len: usize,
    pub model_code: &'static [u8; MODEL_CODE_LEN],
    pub record: Record,
    pub sides: &'static [Side],
    /// Memories the image holds, per side.
    pub slots: usize,
    pub bank_count: usize,
    pub bank_bytes: usize,
    /// The FT-7800's name table (8 bytes a memory).
    pub names: usize,
    pub cwid: usize,
    pub dtmf: usize,
}

impl Layout {
    pub(crate) const fn checksum_at(&self) -> usize {
        self.image_len - 1
    }
    pub(crate) const fn blocks(&self) -> usize {
        (self.image_len - HEADER_LEN - 1) / BLOCK_LEN
    }
}

/// 1000 memories: 001-999, then 000.
pub(crate) const FT7800: Layout = Layout {
    image_len: 31561,
    model_code: b"AH016",
    record: Record::Ft7800,
    sides: &[Side { memory: 0x04C8, banks: Some(0x6C48), skips: &[0x7648, 0x7748, 0x7848, 0x7948, 0x7A48] }],
    slots: 1000,
    bank_count: 20,
    bank_bytes: 128,
    names: 0x4988,
    cwid: 0x0218,
    dtmf: 0x00C8,
};

pub(crate) const FT8800: Layout = Layout {
    image_len: 22217,
    model_code: b"AH018",
    record: Record::Ft8800,
    sides: &[
        Side { memory: 0x0948, banks: Some(0x4BC8), skips: &[0x50C8, 0x51C8, 0x52C8, 0x53C8, 0x54C8, 0x55C8] },
        Side { memory: 0x2948, banks: Some(0x4E48), skips: &[0x5148, 0x5248, 0x5348, 0x5448, 0x5548, 0x5648] },
    ],
    slots: 512,
    bank_count: 10,
    bank_bytes: 64,
    names: 0,
    cwid: 0x0048,
    dtmf: 0x0148,
};

pub(crate) const FT8900: Layout = Layout {
    image_len: 14793,
    model_code: b"AH008",
    record: Record::Ft8900,
    sides: &[Side { memory: 0x0708, banks: None, skips: &[] }],
    slots: 799,
    bank_count: 0,
    bank_bytes: 0,
    names: 0,
    cwid: 0x00E8,
    dtmf: 0x0108,
};

/// The regions follow one another without overlap, and the frames add up to
/// the image.
const _: () = {
    const fn framed(l: &Layout) -> bool {
        HEADER_LEN + l.blocks() * BLOCK_LEN + 1 == l.image_len
    }
    const fn records_end(l: &Layout, side: usize) -> usize {
        l.sides[side].memory + l.slots * ENTRY_LEN
    }
    const fn banks_end(l: &Layout, side: usize) -> usize {
        match l.sides[side].banks {
            Some(b) => b + l.bank_count * l.bank_bytes,
            None => 0,
        }
    }
    assert!(framed(&FT7800) && framed(&FT8800) && framed(&FT8900));
    assert!(FT7800.blocks() == 493 && FT8800.blocks() == 347 && FT8900.blocks() == 231);
    // FT-7800: memories, names, banks, five skip tables of 256, the checksum.
    assert!(records_end(&FT7800, 0) <= FT7800.names && banks_end(&FT7800, 0) == FT7800.sides[0].skips[0]);
    assert!(FT7800.sides[0].skips[4] + 256 == FT7800.checksum_at());
    // FT-8800: left, right, then each side's banks, then twelve skip tables.
    assert!(records_end(&FT8800, 0) == FT8800.sides[1].memory);
    assert!(banks_end(&FT8800, 0) == 0x4E48 && banks_end(&FT8800, 1) == FT8800.sides[0].skips[0]);
    assert!(FT8800.sides[1].skips[5] + 128 == FT8800.checksum_at());
    assert!(records_end(&FT8900, 0) <= FT8900.checksum_at());
};

pub(crate) fn checksum(l: &Layout, image: &[u8]) -> u8 {
    image[..l.checksum_at()].iter().fold(0u8, |a, b| a.wrapping_add(*b))
}

pub(crate) fn fix_checksum(l: &Layout, image: &mut [u8]) {
    image[l.checksum_at()] = checksum(l, image);
}

/// The image's shape: length, model code, checksum. `short` names the radio.
pub(crate) fn check_image(l: &Layout, short: &str, image: &[u8]) -> Result<(), String> {
    if image.len() != l.image_len {
        return Err(format!("{} bytes is not an {short} clone image ({} bytes).", image.len(), l.image_len));
    }
    if !image.starts_with(l.model_code) {
        return Err(format!(
            "This image's model code is {:?}, not the {short}'s {}.",
            String::from_utf8_lossy(&image[..MODEL_CODE_LEN]),
            String::from_utf8_lossy(l.model_code)
        ));
    }
    let want = checksum(l, image);
    if image[l.checksum_at()] != want {
        return Err(format!(
            "This image's checksum is {:02X} where its bytes add up to {want:02X}: it is damaged.",
            image[l.checksum_at()]
        ));
    }
    Ok(())
}
