//! FT-60 clone-image layout. Constants only.
//!
//! Every address is CHIRP's (`chirp/drivers/ft60.py`, b63b38d1) and has been
//! decoded against CHIRP's `Yaesu_FT-60.img`, which a radio wrote (committed
//! in 2012, three years before CHIRP read any setting from it). Nobody here
//! owns an FT-60: no address has been checked against a radio.

/// The whole image, as the radio sends it: an 8-byte header, 447 blocks of
/// 64, and the checksum byte alone.
pub(crate) const IMAGE_LEN: usize = 28617;
/// The header: the model code `AH017`, then three bytes the radio sends after
/// it (`24 0A 00` in CHIRP's image). Only the model code is checked — CHIRP
/// checks nothing, and three bytes from one radio are not a rule.
pub(crate) const HEADER_LEN: usize = 8;
pub(crate) const MODEL_CODE: &[u8; 5] = b"AH017";
pub(crate) const BLOCK_LEN: usize = 64;
pub(crate) const BLOCKS: usize = 447;
/// The sum of every byte before it, mod 256 (CHIRP `YaesuChecksum(0x0000,
/// 0x6FC7)`): the last byte of the image.
pub(crate) const CHECKSUM_AT: usize = 0x6FC8;

/// The settings block (CHIRP's `settings` struct).
pub(crate) const SETTINGS_BASE: usize = 0x24;
pub(crate) const SETTINGS_END: usize = 0x3F;
/// Memory Bank Link scan: bit `n` set = bank `n + 1` is in the link.
pub(crate) const MBS_AT: usize = 0x9E;
/// The nine DTMF autodialer memories (menu 17), 16 cells each.
pub(crate) const DTMF_AT: usize = 0xC8;
pub(crate) const DTMF_COUNT: usize = 9;
pub(crate) const DTMF_LEN: usize = 16;

/// The 16-byte record, for memories and PMS alike.
pub(crate) const ENTRY_LEN: usize = 16;
/// Memories 1-1000.
pub(crate) const MEMORY_AT: usize = 0x0248;
pub(crate) const CHANNEL_COUNT: usize = 1000;
/// PMS L1/U1 … L50/U50: no names, no skip, never touched.
pub(crate) const PMS_AT: usize = 0x40C8;
pub(crate) const PMS_COUNT: usize = 100;
/// One 8-byte entry per memory: six character indices, then the `use_name`
/// and `valid` bytes.
pub(crate) const NAMES_AT: usize = 0x4708;
pub(crate) const NAME_ENTRY: usize = 8;
pub(crate) const NAME_LEN: usize = 6;
/// Ten banks, one bit per memory (128 bytes = 1024 bits for 1000 memories).
pub(crate) const BANKS_AT: usize = 0x69C8;
pub(crate) const BANK_COUNT: usize = 10;
pub(crate) const BANK_BYTES: usize = 128;
/// Two scan-skip bits per memory, four memories a byte.
pub(crate) const SKIPS_AT: usize = 0x6EC8;
pub(crate) const SKIP_BYTES: usize = 250;

pub(crate) fn memory_offset(slot: usize) -> usize {
    MEMORY_AT + slot * ENTRY_LEN
}

pub(crate) fn name_offset(slot: usize) -> usize {
    NAMES_AT + slot * NAME_ENTRY
}

/// The regions follow one another without overlap, and the frames add up to
/// the image.
const _: () = {
    assert!(HEADER_LEN + BLOCKS * BLOCK_LEN + 1 == IMAGE_LEN);
    assert!(CHECKSUM_AT == IMAGE_LEN - 1);
    assert!(SETTINGS_BASE >= HEADER_LEN && SETTINGS_END < MBS_AT);
    assert!(MBS_AT + 2 <= DTMF_AT);
    assert!(DTMF_AT + DTMF_COUNT * DTMF_LEN <= MEMORY_AT);
    assert!(MEMORY_AT + CHANNEL_COUNT * ENTRY_LEN <= PMS_AT);
    assert!(PMS_AT + PMS_COUNT * ENTRY_LEN <= NAMES_AT);
    assert!(NAMES_AT + CHANNEL_COUNT * NAME_ENTRY <= BANKS_AT);
    assert!(BANKS_AT + BANK_COUNT * BANK_BYTES <= SKIPS_AT);
    assert!(BANK_BYTES * 8 >= CHANNEL_COUNT);
    assert!(SKIPS_AT + SKIP_BYTES <= CHECKSUM_AT);
    assert!(SKIP_BYTES * 4 == CHANNEL_COUNT);
};

/// The checksum the image should carry.
pub(crate) fn checksum(image: &[u8]) -> u8 {
    image[..CHECKSUM_AT].iter().fold(0u8, |a, b| a.wrapping_add(*b))
}

pub(crate) fn fix_checksum(image: &mut [u8]) {
    image[CHECKSUM_AT] = checksum(image);
}

/// The image's shape: length, model code, checksum.
pub(crate) fn check_image(image: &[u8]) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        return Err(format!("{} bytes is not an FT-60 clone image ({IMAGE_LEN} bytes).", image.len()));
    }
    if !image.starts_with(MODEL_CODE) {
        return Err(format!(
            "This image's model code is {:?}, not the FT-60's AH017.",
            String::from_utf8_lossy(&image[..MODEL_CODE.len()])
        ));
    }
    if image[CHECKSUM_AT] != checksum(image) {
        return Err(format!(
            "This image's checksum is {:02X} where its bytes add up to {:02X}: it is damaged.",
            image[CHECKSUM_AT],
            checksum(image)
        ));
    }
    Ok(())
}
