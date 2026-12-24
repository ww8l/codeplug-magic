//! THROWAWAY (#53): build the dev database the Windows test app starts from.
//!
//! The FT-891 sits on Tim's PC, which has no CodePlug Magic data at all, so the
//! app-level program test needs a database carried over. This makes one with
//! the app's own `init_pool` (every migration, the seed) and a codeplug that is
//! Tim's 68 memories IN THEIR OWN SLOTS plus one test channel filling the gap at
//! 026 — so a program run through the app should write exactly one memory,
//! re-send 029's tone untouched, and name 099 as the slot it cannot clear.
//!
//!   FT891_DB_OUT=/path/codeplug_manager.sqlite3 \
//!     cargo test --lib yaesu_ft891::pc_db -- --ignored --nocapture

use super::image::Ft891Image;
use super::memory::{decode_channel, mt_set, CHANNEL_COUNT};
use super::program::build_image;

const DUMP: &str = include_str!("tim_dump_01.txt");

#[tokio::test]
#[ignore]
async fn build_the_windows_test_database() {
    let out = std::path::PathBuf::from(std::env::var("FT891_DB_OUT").expect("FT891_DB_OUT"));
    assert!(!out.exists(), "{} exists — this never overwrites a database", out.display());
    let pool = crate::db::init_pool(&out).await.unwrap();
    let img = Ft891Image::parse(DUMP.as_bytes()).unwrap();

    let (model_id,): (i64,) = sqlx::query_as("SELECT id FROM radio_models WHERE model = 'FT-891'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let profile = sqlx::query(
        "INSERT INTO radio_profiles (display_name, radio_model_id) VALUES ('FT-891 (test)', ?)",
    )
    .bind(model_id)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    let list = sqlx::query("INSERT INTO channel_lists (name, description) VALUES ('FT-891 as read', \
         'Tim''s 68 memories in their own slots, plus LADDER 026 filling the gap')")
        .execute(&pool)
        .await
        .unwrap()
        .last_insert_rowid();

    for slot in 0..69usize {
        let (name, c) = match img.memory(slot).unwrap() {
            Some(m) => (m.tag.trim_end().to_string(), decode_channel(&m, img.band_offset_mhz(m.freq_hz))),
            None => {
                assert_eq!(slot, 25, "the only gap below 070 is 026");
                let c = crate::models::Channel {
                    rx_freq: 14.074,
                    tx_freq: Some(14.074),
                    mode: Some("USB".into()),
                    ..Default::default()
                };
                ("LADDER 026".to_string(), c)
            }
        };
        let id = sqlx::query(
            "INSERT INTO channels (name_long, name_short, rx_freq, tx_freq, offset, duplex, mode, \
             tone_mode, ctcss_uplink, ctcss_downlink, dcs_code, dcs_rx_code, source) \
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 'manual')",
        )
        .bind(&name)
        .bind(&name)
        .bind(c.rx_freq)
        .bind(c.tx_freq)
        .bind(c.offset)
        .bind(&c.duplex)
        .bind(&c.mode)
        .bind(&c.tone_mode)
        .bind(c.ctcss_uplink)
        .bind(c.ctcss_downlink)
        .bind(&c.dcs_code)
        .bind(&c.dcs_code)
        .execute(&pool)
        .await
        .unwrap()
        .last_insert_rowid();
        sqlx::query(
            "INSERT INTO channel_list_entries (channel_list_id, channel_id, position) VALUES (?, ?, ?)",
        )
        .bind(list)
        .bind(id)
        .bind(slot as i64)
        .execute(&pool)
        .await
        .unwrap();
    }
    let codeplug = sqlx::query(
        "INSERT INTO codeplugs (name, radio_profile_id, notes) VALUES ('FT-891 app test', ?, \
         'Programs exactly one memory (026) onto Tim''s radio; 099 is reported as not cleared.')",
    )
    .bind(profile)
    .execute(&pool)
    .await
    .unwrap()
    .last_insert_rowid();
    sqlx::query(
        "INSERT INTO codeplug_channel_lists (codeplug_id, channel_list_id, position) VALUES (?, ?, 0)",
    )
    .bind(codeplug)
    .bind(list)
    .execute(&pool)
    .await
    .unwrap();

    // The proof at the desk: the app's own resolver, then this driver's build,
    // against the radio's own read. Only 026 may differ.
    let (model, slots) = crate::commands::export::resolve_codeplug_slots(&pool, codeplug).await.unwrap();
    assert_eq!(slots.len(), 69);
    let (built, skipped) = build_image(&model, &slots, &img, &Default::default()).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    for slot in 0..CHANNEL_COUNT {
        let (a, b) = (img.memory(slot).unwrap(), built.memory(slot).unwrap());
        match (slot, a, b) {
            (25, None, Some(b)) => assert_eq!(b.tag, "LADDER 026  "),
            (_, Some(a), Some(b)) => {
                assert_eq!(mt_set(slot, &a), mt_set(slot, &b), "memory {:03}", slot + 1);
                assert_eq!(a.tone, b.tone, "memory {:03} tone", slot + 1);
            }
            (_, None, None) => {}
            (s, a, b) => panic!("memory {:03}: {a:?} -> {b:?}", s + 1),
        }
    }

    sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)").execute(&pool).await.unwrap();
    pool.close().await;
    println!(
        "built {} — codeplug {codeplug}, 69 channels; only memory 026 differs from the radio",
        out.display()
    );
}
