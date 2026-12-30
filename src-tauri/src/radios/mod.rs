//! Live-USB radio drivers, organized as one folder per radio behind a shared
//! trait. See `codeplug-magic-launch-plan.md` Chunk 3.
//!
//! - `driver`   — the `RadioDriver` trait + capability sub-traits (3.1).
//! - `registry` — static driver list + model→driver lookup (3.2).
//! - `settings_bounds` — the one range check every settings write runs first.
//! - `wiring`   — test-only cross-cutting checks that a new driver is connected
//!   at both ends, including across the Rust/TypeScript boundary.
//! - `<key>/`   — one concrete driver per radio (3.3 UV-5R + 3.4 TD-H3 done;
//!   3.5 AnyTone D890UV still lives under `commands/`).
//!
//! `yaesu_ft5d` is the first driver added after Chunk 3 and is scaffolding
//! only — registered and identifiable, but advertising no capabilities until a
//! programming modality is proven against the radio (issue #32).
//!
//! `icom_id52` is the second (issue #38), and the second radio programmed from
//! a memory card rather than a cable. Its `.icf` container is finished; its
//! memory map is waiting on dumps from the radio.
//!
//! `kenwood_thd75` is the third card radio (issue #40) and the first Kenwood.
//! Its `.d75` layout came from CHIRP's `thd74.py`, verified against a save off
//! the radio before any of it was written.
//!
//! `kenwood_thd72` (issue #55) is a cable-clone radio like the UV-5R and TD-H3.
//! Phase 2 — container plus memory encoder — only: it is not in `registry.rs`
//! and claims no capabilities until the hardware ladder has run.
//!
//! `tyt_md380` (issue #42) is the first DMR radio after the AnyTone and the
//! first with no serial port: the radio enumerates as an STM32 DFU device and
//! its 256 KiB codeplug moves over USB control transfers.

pub(crate) mod anytone_atd578uv;
pub(crate) mod anytone_atd868uv;
pub(crate) mod anytone_atd890uv;
pub(crate) mod baofeng_uv5r;
pub(crate) mod baofeng_uv82;
pub(crate) mod baofeng_uv82hp;
pub(crate) mod radioddity_uv82x3;
pub(crate) mod baofeng_bff8hp;
pub(crate) mod baofeng_uv6;
pub(crate) mod baofeng_gt5r;
pub(crate) mod radioddity_uv5g;
pub(crate) mod baofeng_bfa58;
pub(crate) mod baofeng_uv82wp;
pub(crate) mod baofeng_gt3wp;
pub(crate) mod retevis_rt6;
pub(crate) mod baofeng_bfa58s;
pub(crate) mod baofeng_uvs9x3;
pub(crate) mod baofeng_5rx;
pub(crate) mod baofeng_uv9r;
pub(crate) mod baofeng_uv9g;
pub(crate) mod baofeng_uv17pro;
pub(crate) mod baofeng_uv21prov2;
pub(crate) mod baofeng_uv25;
pub(crate) mod baofeng_uv17rplus;
pub(crate) mod baofeng_5rm;
pub(crate) mod maxtalker_p15;
pub(crate) mod maxtalker_mt5rm;
pub(crate) mod baofeng_k5plus;
pub(crate) mod baofeng_uv5rh;
pub(crate) mod baofeng_uv5rmplus;
pub(crate) mod baofeng_uv17progps;
pub(crate) mod baofeng_uv21progps;
pub(crate) mod baofeng_uv28plus;
pub(crate) mod baofeng_uv32;
pub(crate) mod binteradio_bt9000;
pub(crate) mod card_file;
#[cfg(test)]
mod card_settings_write;
pub(crate) mod driver;
#[cfg(test)]
pub(crate) mod fake_port;
pub(crate) mod icom_card;
pub(crate) mod icom_ic2730;
pub(crate) mod icom_id51;
pub(crate) mod icom_id52;
pub(crate) mod icom_id5100;
pub(crate) mod kenwood_thd72;
pub(crate) mod kenwood_thd75;
pub(crate) mod kenwood_thd75_opend74;
pub(crate) mod kenwood_tmd710;
pub(crate) mod kenwood_tmd710g;
pub(crate) mod kenwood_tmv71;
/// Phase 1 capture harness for the TM-D710 (#113). Throwaway, like the FT5D's
/// `hw_probe`: it measures, it is never linked into the app, and it goes when
/// the driver it is informing exists.
#[cfg(test)]
mod kenwood_tmd710_probe;
pub(crate) mod operator;
pub(crate) mod port_lock;
pub(crate) mod quansheng_uvk5;
pub(crate) mod quansheng_uvk5_egzumer;
pub(crate) mod registry;
pub(crate) mod settings_bounds;
pub(crate) mod tidradio_tdh3;
pub(crate) mod tidradio_tdh8;
pub(crate) mod tidradio_tdh8ham;
pub(crate) mod tidradio_tdh3plus;
pub(crate) mod tidradio_tdh8g3;
pub(crate) mod tidradio_tdh8g3ham;
pub(crate) mod radtel_rt730;
pub(crate) mod radtel_rt900;
pub(crate) mod radtel_rt900bt;
pub(crate) mod radtel_rt910;
pub(crate) mod radtel_rt910bt;
pub(crate) mod radtel_rt920;
pub(crate) mod radioddity_gs10b;
pub(crate) mod bajeton_bj7800;
pub(crate) mod btech_uv5x3;
pub(crate) mod mtc_uv5r3;
pub(crate) mod baofeng_uv6r;
pub(crate) mod btech_uv25x2;
pub(crate) mod btech_uv25x2g2;
pub(crate) mod btech_uv25x4;
pub(crate) mod btech_uv25x4g2;
pub(crate) mod btech_uv50x2;
pub(crate) mod btech_uv50x2g2;
pub(crate) mod qyt_kt7900d;
pub(crate) mod qyt_kt8900d;
pub(crate) mod qyt_kt8900;
pub(crate) mod waccom_mini8900;
pub(crate) mod radtel_rt470;
pub(crate) mod radtel_rt470l;
pub(crate) mod radtel_rt470x;
pub(crate) mod radtel_rt470xbt;
pub(crate) mod hiroyasu_hi8811;
pub(crate) mod radtel_rt630;
pub(crate) mod radtel_rt495;
pub(crate) mod anysecu_uva37;
pub(crate) mod abbree_ar730;
pub(crate) mod talkpod_a36plus;
pub(crate) mod talkpod_a36plus8w;
pub(crate) mod tyt_md380;
#[cfg(test)]
mod wiring;
pub(crate) mod yaesu_ft1d;
pub(crate) mod yaesu_ft2d;
pub(crate) mod yaesu_ft3d;
pub(crate) mod yaesu_ft5d;
pub(crate) mod usb_ports;
pub(crate) mod yaesu_ft60;
pub(crate) mod yaesu_ft70d;
pub(crate) mod yaesu_ft7800;
pub(crate) mod yaesu_ft817;
pub(crate) mod yaesu_ft857d;
pub(crate) mod yaesu_ft891;
pub(crate) mod yaesu_ftm300;
pub(crate) mod yaesu_ftm400;
pub(crate) mod yaesu_ftm510;
