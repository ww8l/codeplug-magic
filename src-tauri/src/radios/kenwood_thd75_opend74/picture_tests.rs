use super::super::usb::tests::{image, FakeD75};
use super::super::usb::{restore_on, IMAGE_LEN};
use super::*;
use crate::radios::driver::{ImageReader, RadioDriver};
use crate::radios::kenwood_thd75_opend74::DRIVER;

fn png_of(w: u32, h: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut e = png::Encoder::new(&mut out, w, h);
    e.set_color(color);
    e.set_depth(png::BitDepth::Eight);
    if color == png::ColorType::Indexed {
        e.set_palette(vec![0, 0, 0, 255, 0, 0]);
    }
    e.write_header().unwrap().write_image_data(data).unwrap();
    out
}

const PIXELS: usize = (WIDTH * HEIGHT) as usize;

/// Red, green, blue and white in the first row, blue in the last pixel.
fn rgb() -> Vec<u8> {
    let mut d = vec![0; PIXELS * 3];
    d[..12].copy_from_slice(&[255, 0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255]);
    d[PIXELS * 3 - 1] = 255;
    png_of(WIDTH, HEIGHT, png::ColorType::Rgb, &d)
}

fn backup(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("opend74-picture-{name}-{}.img", std::process::id()))
}

#[test]
fn pixels_are_rgb565_little_endian_from_the_top_left() {
    let out = encode(&rgb()).unwrap();
    assert_eq!(out.len(), 86_400);
    assert_eq!(&out[..10], [0x00, 0xF8, 0xE0, 0x07, 0x1F, 0x00, 0xFF, 0xFF, 0, 0]);
    assert_eq!(&out[86_398..], [0x1F, 0x00]);
}

#[test]
fn palette_gray_and_opaque_alpha_are_read_too() {
    let same = |color, px: &[u8], want: [u8; 2]| {
        let out = encode(&png_of(WIDTH, HEIGHT, color, &px.repeat(PIXELS))).unwrap();
        assert!(out.as_chunks::<2>().0.iter().all(|p| *p == want), "{color:?}");
    };
    same(png::ColorType::Indexed, &[1], [0x00, 0xF8]);
    same(png::ColorType::Grayscale, &[255], [0xFF, 0xFF]);
    same(png::ColorType::Rgba, &[0, 0, 255, 255], [0x1F, 0x00]);
}

#[test]
fn the_wrong_size_format_or_transparency_is_refused() {
    let refuse = |file: &[u8], why: &str| {
        let e = DRIVER.as_startup_picture_writer().unwrap().check_picture(file).expect_err(why);
        assert!(e.contains(why), "{e}");
    };
    let wide = png_of(320, 180, png::ColorType::Rgb, &vec![0; 320 * 180 * 3]);
    refuse(&wide, "320 x 180");
    let turned = png_of(HEIGHT, WIDTH, png::ColorType::Rgb, &vec![0; PIXELS * 3]);
    refuse(&turned, "180 x 240");
    refuse(b"\xFF\xD8\xFF\xE0 a JPEG", "not a PNG");
    refuse(&png_of(WIDTH, HEIGHT, png::ColorType::Rgba, &vec![0; PIXELS * 4]), "transparent");
    let whole = rgb();
    refuse(&whole[..whole.len() / 2], "PNG");
}

#[test]
fn a_picture_changes_its_slot_and_the_switch_and_nothing_else() {
    let before = image();
    let mut p = FakeD75::port(before.clone());
    let file = backup("ok");
    let pixels = encode(&rgb()).unwrap();
    write_on(&mut p, &pixels, &file).unwrap();

    let mut want = before.clone();
    want[0x50000..0x65180].copy_from_slice(&pixels);
    want[0x11] = 1;
    assert_eq!(want.len(), IMAGE_LEN);
    assert!(p.radio.image == want);
    assert_eq!(p.radio.writes.last(), Some(&0), "the switch goes last");
    assert!(p.radio.ended);
    assert!(std::fs::read(&file).unwrap() == before);
    let _ = std::fs::remove_file(file);
}

#[test]
fn a_picture_that_did_not_arrive_is_not_switched_on() {
    let pixels = encode(&rgb()).unwrap();
    for refused in [true, false] {
        let mut p = FakeD75::port(image());
        *(if refused { &mut p.radio.refuse } else { &mut p.radio.forget }) = Some(0x501);
        let file = backup(if refused { "refused" } else { "forgot" });
        let e = write_on(&mut p, &pixels, &file).expect_err("must fail");
        assert!(e.contains("Send"), "{e}");
        // `image()` starts switched on, as a radio with a picture already does.
        assert!(image()[SWITCH_AT] != 0 && p.radio.image[SWITCH_AT] == 0);
        assert!(p.radio.ended);
        let _ = std::fs::remove_file(file);
    }
}

#[test]
fn a_restore_brings_the_old_picture_back() {
    let before = image();
    let mut p = FakeD75::port(before.clone());
    let file = backup("restore");
    write_on(&mut p, &encode(&rgb()).unwrap(), &file).unwrap();
    restore_on(&mut p, &std::fs::read(&file).unwrap()).unwrap();
    assert!(p.radio.image == before);
    let _ = std::fs::remove_file(file);
}

/// The addresses are only known for V1.03.
#[test]
fn another_firmware_version_is_not_written() {
    for fv in ["FV 1.02", "FV 1.030", "FV 2.00"] {
        let mut p = FakeD75::port(image());
        p.radio.fv = fv;
        let file = backup("version");
        let e = write_on(&mut p, &encode(&rgb()).unwrap(), &file).expect_err(fv);
        assert!(e.contains("1.03") && p.radio.writes.is_empty(), "{e}");

        // Its channels still restore, and the slot is left alone.
        let mut other = image();
        other[PICTURE_AT] ^= 0xFF;
        other[0x1001] ^= 0xFF;
        restore_on(&mut p, &other).unwrap();
        assert_eq!(p.radio.writes, [0x10], "{fv}");
    }
}

/// Puts `D75_PICTURE` on a real radio, saving it to `D75_BACKUP` first, and reads
/// the whole radio again in a new session.
#[test]
#[ignore = "needs a TH-D75 on D75_PORT; replaces its startup picture"]
fn hw_opend74_startup_picture() {
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n}"));
    let (port, backup) = (var("D75_PORT"), var("D75_BACKUP"));
    let file = std::fs::read(var("D75_PICTURE")).unwrap();
    DRIVER.write_picture(&port, &file, Path::new(&backup)).expect("write");
    let before = std::fs::read(&backup).unwrap();
    let (_, after) = DRIVER.download_image(&port).expect("read back");
    assert!(after[PICTURE_AT..][..PICTURE_LEN] == encode(&file).unwrap()[..]);
    assert_eq!(after[SWITCH_AT], 1);
    assert!(after[0x2000..0x15000] == before[0x2000..0x15000], "the memories changed");
    assert!(after[PICTURE_AT + PICTURE_LEN..] == before[PICTURE_AT + PICTURE_LEN..]);
    println!("startup picture written, verified, and read back in a new session");
}
