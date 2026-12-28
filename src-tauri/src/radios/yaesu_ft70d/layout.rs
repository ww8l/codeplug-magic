//! FT-70D clone-image layout. Constants only.
//!
//! Every address is a clone-image offset, as CHIRP's `ft70.py` (7dd6b67) gives
//! them. Yaesu's own programmer, ADMS-10, works on the clone's body (the image
//! less its 10-byte header), and every address here is where ADMS-10 has it,
//! plus 10. Decoded against CHIRP's radio-written `Yaesu_FT-70D.img`. Nobody
//! here owns an FT-70D: no address has been checked against a radio.

/// 10-byte header, 65216 bytes of body, the checksum byte.
pub(crate) const IMAGE_LEN: usize = 65227;
/// `AH51G`, then the CPU type (0 USA, 1 Japan, 2 export, 3 China), a zero, the
/// country, and two expansion bytes (ADMS-10 `IsChk10Byte`). ADMS-10 will not
/// write data into a radio whose header differs, and neither does a restore.
pub(crate) const HEADER_LEN: usize = 10;
pub(crate) const MODEL_CODE: &[u8; 5] = b"AH51G";
pub(crate) const BODY_LEN: usize = 65216;

/// Whether the image is from a radio with the weather alert (menu 61, WX ALT):
/// the USA's. ADMS-10's own test, which hides the setting and the P1 / P2
/// choice on every other radio.
pub(crate) fn has_weather_alert(image: &[u8]) -> bool {
    match (image[5], image[7]) {
        (1, _) => false,
        (2 | 3, country) => country == 1,
        _ => true,
    }
}
/// The sum of every byte before it, mod 256.
pub(crate) const CHECKSUM_AT: usize = 0xFECA;

/// The state blocks, each with its own sum of the bytes before it in its last
/// one: the system block and its spare, the VFO A state and its spare. Both
/// CHIRP and ADMS-10 write a block and its spare alike.
pub(crate) const BLOCK_SUMS: [(usize, usize); 4] =
    [(0x05CA, 0x0609), (0x060A, 0x0649), (0x064A, 0x06C9), (0x06CA, 0x0749)];
/// Priority channel: a u16 record number (memory − 1), `FFFF` for none. Twice.
pub(crate) const PRIORITY_AT: [usize; 2] = [0x05CC, 0x060C];
/// VFO A's current bank and the member offset in it, u16 each. Twice.
pub(crate) const CURRENT_BANK_AT: [usize; 2] = [0x0654, 0x06D4];
/// Byte with SQL.EXP (menu 54) in bit 1.
pub(crate) const SQL_EXP_AT: usize = 0x4E8;
/// DIG VW (menu 16), stored as the menu lists it: ON first.
pub(crate) const DIG_VW_AT: usize = 0xCF84;
pub(crate) const DIG_VW_ON: u8 = 0;

pub(crate) const BANK_COUNT: usize = 24;
pub(crate) const BANK_SLOTS: usize = 100;
/// Per bank, a u16: the offset of its current member, `FFFF` for an empty
/// bank. VFO A's table, then VFO B's (all `FFFF` in every image seen).
pub(crate) const BANK_USED_A: usize = 0x054A;
pub(crate) const BANK_USED_B: usize = 0x0592;
/// Per bank: two character-set bytes, then 16 cells of name, 6 of them shown.
pub(crate) const BANK_NAMES_AT: usize = 0x0EFE;
pub(crate) const BANK_NAME_ENTRY: usize = 18;
/// Per bank, 100 u16 members: memory − 1 in bits 0-10, a type in 11-14 (0 a
/// memory, 3 a weather channel), `FFFF` free.
pub(crate) const BANK_MEMBERS_AT: usize = 0x154A;

/// One flag byte per memory: bit 0 valid, bit 1 used, bits 2-3 the scan skip.
pub(crate) const FLAGS_AT: usize = 0x280A;
pub(crate) const MEMORY_AT: usize = 0x2D4A;
pub(crate) const ENTRY_LEN: usize = 32;
pub(crate) const CHANNEL_COUNT: usize = 900;
/// Skip-search and PMS records follow the memories: never touched.
#[cfg(test)]
pub(crate) const SPECIALS_AT: usize = MEMORY_AT + CHANNEL_COUNT * ENTRY_LEN;

pub(crate) const NAME_CELLS: usize = 16;
pub(crate) const NAME_LEN: usize = 6;

pub(crate) fn memory_offset(slot: usize) -> usize {
    MEMORY_AT + slot * ENTRY_LEN
}

const _: () = {
    assert!(HEADER_LEN + BODY_LEN + 1 == IMAGE_LEN);
    assert!(CHECKSUM_AT == IMAGE_LEN - 1);
    assert!(BANK_USED_A + BANK_COUNT * 2 <= BANK_USED_B);
    assert!(BANK_USED_B + BANK_COUNT * 2 <= BLOCK_SUMS[0].0);
    assert!(BANK_NAMES_AT + BANK_COUNT * BANK_NAME_ENTRY <= BANK_MEMBERS_AT);
    assert!(BANK_MEMBERS_AT + BANK_COUNT * BANK_SLOTS * 2 <= FLAGS_AT);
    assert!(FLAGS_AT + CHANNEL_COUNT <= MEMORY_AT);
    assert!(MEMORY_AT + CHANNEL_COUNT * ENTRY_LEN < CHECKSUM_AT);
};

fn sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0u8, |a, b| a.wrapping_add(*b))
}

/// The four state blocks' own sums, then the image's.
pub(crate) fn fix_checksums(image: &mut [u8]) {
    for (from, at) in BLOCK_SUMS {
        image[at] = sum(&image[from..at]);
    }
    image[CHECKSUM_AT] = sum(&image[..CHECKSUM_AT]);
}

/// The image's shape: length, model code, checksum.
pub(crate) fn check_image(image: &[u8]) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        return Err(format!("{} bytes is not an FT-70D clone image ({IMAGE_LEN} bytes).", image.len()));
    }
    if !image.starts_with(MODEL_CODE) {
        return Err(format!(
            "This image's model code is {:?}, not the FT-70D's AH51G.",
            String::from_utf8_lossy(&image[..MODEL_CODE.len()])
        ));
    }
    let want = sum(&image[..CHECKSUM_AT]);
    if image[CHECKSUM_AT] != want {
        return Err(format!(
            "This image's checksum is {:02X} where its bytes add up to {want:02X}: it is damaged.",
            image[CHECKSUM_AT]
        ));
    }
    Ok(())
}

pub(crate) fn get_u16(image: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([image[at], image[at + 1]])
}

pub(crate) fn put_u16(image: &mut [u8], at: usize, v: u16) {
    image[at..at + 2].copy_from_slice(&v.to_be_bytes());
}
