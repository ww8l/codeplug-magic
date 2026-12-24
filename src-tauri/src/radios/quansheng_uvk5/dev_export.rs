//! THROWAWAY (#44, step 4 gate): a real codeplug from the dev database,
//! resolved by the app's own pipeline against the SEEDED UV-K5 row, built into
//! a real read of Tim's radio — and counted. The DB is copied and seeded on the
//! copy; the dev DB itself is never written.
//!
//! `CPM_MODEL` picks the seeded row (default `UV-K5`; `UV-K5 (egzumer)` runs
//! the egzumer model through its own driver).
//!
//! ```sh
//! CPM_DEV_DB="$HOME/Library/Application Support/com.ww8l.codeplugmagic.dev/codeplug_manager.sqlite3" \
//! CPM_CODEPLUG=3 K5_BASE=…/capture-c.bin K5_OUT=../scratchpad/quansheng_uvk5/dev_export.bin \
//!   cargo test --lib quansheng_uvk5::dev_export -- --ignored --nocapture
//! ```

use std::collections::HashSet;

use crate::commands::export::{
    channel_fit, exclusion_reason, expand_for_export, expanded_names, resolve_codeplug_groups,
    ChannelFit, SlotChannel,
};
use crate::models::RadioModel;
use crate::radios::driver::ImageProgrammer;

use super::DRIVER;

#[tokio::test]
#[ignore = "needs the dev database and a real UV-K5 read"]
async fn a_real_codeplug_builds_through_the_app_pipeline() {
    let db = std::env::var("CPM_DEV_DB").expect("CPM_DEV_DB");
    let codeplug_id: i64 = std::env::var("CPM_CODEPLUG")
        .expect("CPM_CODEPLUG")
        .parse()
        .unwrap();
    // A CHIRP .img carries a metadata trailer after the 8 KB image.
    let mut base = std::fs::read(std::env::var("K5_BASE").expect("K5_BASE")).unwrap();
    base.truncate(0x2000);

    let copy = std::env::temp_dir().join("uvk5_dev_export.sqlite3");
    std::fs::copy(&db, &copy).expect("copy dev db");
    let pool = sqlx::SqlitePool::connect(&format!("sqlite:{}", copy.display()))
        .await
        .expect("open copy");
    crate::seed::seed_radio_models(&pool).await.expect("seed");
    let model_name = std::env::var("CPM_MODEL").unwrap_or_else(|_| "UV-K5".into());
    let model: RadioModel = sqlx::query_as("SELECT * FROM radio_models WHERE model = ?")
        .bind(&model_name)
        .fetch_one(&pool)
        .await
        .expect("seeded UV-K5 row");
    let driver = crate::radios::registry::driver_for_model(&model).expect("driver");
    println!("model {model_name} -> driver {}", driver.key());

    let groups = resolve_codeplug_groups(&pool, codeplug_id)
        .await
        .expect("groups");
    let mut seen = HashSet::new();
    let channels: Vec<_> = groups
        .iter()
        .flat_map(|g| g.channels.iter().cloned())
        .filter(|c| seen.insert(c.id))
        .collect();
    let expanded = expand_for_export(&pool, channels).await.expect("expand");
    let mut excluded = Vec::new();
    let included: Vec<_> = expanded
        .iter()
        .filter(|ec| match exclusion_reason(&ec.channel, &model) {
            Some(why) => {
                excluded.push(format!("  {:>10.4}  {why}", ec.channel.rx_freq));
                false
            }
            None => true,
        })
        .collect();
    let names = expanded_names(included.iter().copied(), &model);
    let slots: Vec<SlotChannel> = included
        .into_iter()
        .zip(names)
        .enumerate()
        .map(|(slot, (ec, name))| SlotChannel {
            slot,
            name,
            channel: ec.channel.clone(),
        })
        .collect();
    let rx_only = slots
        .iter()
        .filter(|s| matches!(channel_fit(&s.channel, &model), ChannelFit::ReceiveOnly(_)))
        .count();

    println!(
        "{} channels in, {} excluded, {rx_only} receive-only:",
        expanded.len(),
        excluded.len()
    );
    excluded.iter().for_each(|l| println!("{l}"));

    let slots: Vec<SlotChannel> = slots.into_iter().take(200).collect();
    let image = driver
        .as_image_programmer()
        .unwrap()
        .build_image(&model, &slots, &base)
        .expect("build");
    let decoded = driver.as_image_reader().unwrap().decode_sample(&image);
    for d in &decoded {
        println!(
            "{:4} {:<10} {:>10.5} {:>8} {:<16} {:<4} {}",
            d.index,
            d.name,
            d.rx_mhz,
            d.shift.as_deref().unwrap_or(""),
            d.tone,
            d.mode.as_deref().unwrap_or(""),
            d.power
        );
    }
    assert_eq!(
        decoded.len(),
        slots.len(),
        "every slot that went in came out"
    );
    for (s, d) in slots.iter().zip(&decoded) {
        assert_eq!(s.slot + 1, d.index);
        assert!(
            (s.channel.rx_freq - d.rx_mhz).abs() < 1e-5,
            "{} vs {}",
            s.channel.rx_freq,
            d.rx_mhz
        );
    }
    assert_eq!(
        image[0x1D00..],
        base[0x1D00..],
        "nothing at or above 0x1D00 moved"
    );
    println!("{} memories built", decoded.len());
    if let Ok(out) = std::env::var("K5_OUT") {
        std::fs::write(&out, &image).unwrap();
        println!("wrote {out}");
    }
}

/// Ladder 3: the full codeplug through `program_codeplug` itself — the exact
/// trait call the app makes. ONE radio operation.
#[tokio::test]
#[ignore = "writes to a real UV-K5"]
async fn ladder_program() {
    let db = std::env::var("CPM_DEV_DB").expect("CPM_DEV_DB");
    let codeplug_id: i64 = std::env::var("CPM_CODEPLUG")
        .expect("CPM_CODEPLUG")
        .parse()
        .unwrap();
    let port = std::env::var("K5_PORT").expect("K5_PORT");
    let dir = std::path::PathBuf::from(std::env::var("K5_DIR").expect("K5_DIR"));

    let copy = std::env::temp_dir().join("uvk5_ladder.sqlite3");
    std::fs::copy(&db, &copy).expect("copy dev db");
    let pool = sqlx::SqlitePool::connect(&format!("sqlite:{}", copy.display()))
        .await
        .expect("open copy");
    crate::seed::seed_radio_models(&pool).await.expect("seed");
    let model: RadioModel = sqlx::query_as("SELECT * FROM radio_models WHERE model = 'UV-K5'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let groups = resolve_codeplug_groups(&pool, codeplug_id).await.unwrap();
    let mut seen = HashSet::new();
    let channels: Vec<_> = groups
        .iter()
        .flat_map(|g| g.channels.iter().cloned())
        .filter(|c| seen.insert(c.id))
        .collect();
    let expanded = expand_for_export(&pool, channels).await.unwrap();
    let included: Vec<_> = expanded
        .iter()
        .filter(|ec| exclusion_reason(&ec.channel, &model).is_none())
        .collect();
    let names = expanded_names(included.iter().copied(), &model);
    let slots: Vec<SlotChannel> = included
        .into_iter()
        .zip(names)
        .enumerate()
        .map(|(slot, (ec, name))| SlotChannel {
            slot,
            name,
            channel: ec.channel.clone(),
        })
        .take(200)
        .collect();

    let req = crate::radios::driver::ImageProgramRequest {
        model: &model,
        channels: &slots,
        settings: None,
        banks: &[],
        zones: &[],
        memory_options: &Default::default(),
        backup_dir: &dir,
        label: "ladder3",
    };
    // Blocking serial I/O on the test's runtime thread is fine for a one-shot
    // harness; the app calls this same method inside spawn_blocking.
    let r = DRIVER.program_codeplug(&port, &req).expect("program");
    println!(
        "written {} · cleared {} · verified {:?} · blocks {}",
        r.channels_written,
        r.slots_cleared,
        r.verified,
        r.windows_written.join(" ")
    );
    if let Some(n) = &r.note {
        println!("NOTE: {n}");
    }
    println!("backup -> {}", r.backup_path);
    for d in &r.channels {
        println!(
            "{:4} {:<10} {:>10.5} {:>8} {}",
            d.index,
            d.name,
            d.rx_mhz,
            d.shift.as_deref().unwrap_or(""),
            d.tone
        );
    }
}

/// Ladder 4: band probe. A memory at each edge of the seeded coverage, the RX-only
/// spans included, plus a 146.520 control — written through `program_codeplug`
/// with the SEEDED model, so receive-only is decided exactly as the app decides it.
#[tokio::test]
#[ignore = "writes to a real UV-K5"]
async fn ladder_band_probe() {
    let db = std::env::var("CPM_DEV_DB").expect("CPM_DEV_DB");
    let port = std::env::var("K5_PORT").expect("K5_PORT");
    let dir = std::path::PathBuf::from(std::env::var("K5_DIR").expect("K5_DIR"));
    let copy = std::env::temp_dir().join("uvk5_probe.sqlite3");
    std::fs::copy(&db, &copy).expect("copy dev db");
    let pool = sqlx::SqlitePool::connect(&format!("sqlite:{}", copy.display()))
        .await
        .unwrap();
    crate::seed::seed_radio_models(&pool).await.unwrap();
    let model: RadioModel = sqlx::query_as("SELECT * FROM radio_models WHERE model = 'UV-K5'")
        .fetch_one(&pool)
        .await
        .unwrap();

    let probes: [(f64, &str, &str); 11] = [
        (50.000, "P 50.000", "FM"),
        (75.995, "P 75.995", "FM"),
        (108.000, "P 108.000", "AM"),
        (136.000, "P 136.000", "FM"),
        (173.995, "P 173.995", "FM"),
        (223.500, "P 223.500", "FM"),
        (350.000, "P 350.000", "FM"),
        (400.000, "P 400.000", "FM"),
        (469.995, "P 469.995", "FM"),
        (599.995, "P 599.995", "FM"),
        (146.520, "CTRL 146.52", "FM"),
    ];
    let slots: Vec<SlotChannel> = probes
        .iter()
        .enumerate()
        .map(|(slot, &(f, name, mode))| {
            let c = crate::models::Channel {
                rx_freq: f,
                mode: Some(mode.into()),
                tone_mode: Some("off".into()),
                dcs_polarity: "NN".into(),
                cross_mode: String::new(),
                ..Default::default()
            };
            let fit = match channel_fit(&c, &model) {
                ChannelFit::Included => "TX".to_string(),
                ChannelFit::ReceiveOnly(_) => "RX-only".to_string(),
                ChannelFit::Excluded(why) => panic!("{f} excluded: {why}"),
            };
            println!("  mem {:2}  {f:>8.3}  {fit}", slot + 1);
            SlotChannel {
                slot,
                name: name.into(),
                channel: c,
            }
        })
        .collect();

    let req = crate::radios::driver::ImageProgramRequest {
        model: &model,
        channels: &slots,
        settings: None,
        banks: &[],
        zones: &[],
        memory_options: &Default::default(),
        backup_dir: &dir,
        label: "ladder4",
    };
    let r = DRIVER.program_codeplug(&port, &req).expect("program");
    println!(
        "written {} · cleared {} · verified {:?}",
        r.channels_written, r.slots_cleared, r.verified
    );
    if let Some(n) = &r.note {
        println!("NOTE: {n}");
    }
    for d in &r.channels {
        println!(
            "{:4} {:<12} {:>10.5} {:>8} {}",
            d.index,
            d.name,
            d.rx_mhz,
            d.shift.as_deref().unwrap_or(""),
            d.mode.as_deref().unwrap_or("")
        );
    }
}
