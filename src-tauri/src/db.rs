use std::path::Path;
use std::str::FromStr;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

/// Shared application state held by Tauri and injected into every command.
pub struct AppState {
    pub pool: SqlitePool,
}

/// Filename of the live master database inside the app-data directory.
pub const DB_FILENAME: &str = "codeplug_manager.sqlite3";

/// Open (creating if necessary) the SQLite database at `db_path`, enabling
/// foreign keys, then run migrations and seed the built-in radio model
/// library.
pub async fn init_pool(db_path: &Path) -> Result<SqlitePool, sqlx::Error> {
    if let Some(parent) = db_path.parent() {
        // Swallowing this meant a locked-down profile or a full disk surfaced
        // later as an opaque connect failure — and, before #73, as a panic with
        // no window (#73).
        std::fs::create_dir_all(parent).map_err(sqlx::Error::Io)?;
    }

    let url = format!("sqlite://{}", db_path.to_string_lossy());
    let options = SqliteConnectOptions::from_str(&url)?
        .create_if_missing(true)
        .foreign_keys(true)
        // sqlx 0.8 does NOT default this ("Don't set `journal_mode` unless the
        // user requested it"), so the database ran in SQLite's DELETE mode,
        // where a writer that outgrows its page cache takes an EXCLUSIVE lock
        // that blocks READERS too. Every other query then waited out the busy
        // timeout below and failed with "database is locked" (#72).
        .journal_mode(SqliteJournalMode::Wal)
        .busy_timeout(std::time::Duration::from_secs(10));

    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect_with(options)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;
    crate::seed::seed_radio_models(&pool).await?;
    crate::radios::anytone_atd890uv::settings::upgrade_anytone_profiles(&pool).await?;

    Ok(pool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn migrations_and_seed_run() {
        let dir = std::env::temp_dir().join(format!("cpm_test_{}", std::process::id()));
        let db_path = dir.join("test.sqlite3");
        let _ = std::fs::remove_file(&db_path);

        let pool = init_pool(&db_path).await.expect("init_pool failed");

        // Models are reintroduced one at a time (migration 0005 trimmed the
        // original set): currently the Baofeng UV-5R, TIDRADIO TD-H3, AnyTone
        // AT-D890UV, AT-D578UV and AT-D868UV, Yaesu FT5D, Icom ID-52, Kenwood TH-D75, Kenwood TH-D72
        // the Binteradio BT-9000, Kenwood TM-D710, Icom ID-5100, TYT MD-380 and Yaesu
        // FTM-300DR, FTM-400 and FTM-510DR, the FT-857D, FT-897D and FT-891, the Icom ID-51 Plus, the Quansheng UV-K5 (stock and egzumer), and
        // the UV-5R family's sixteen Experimental models and the UV-17Pro
        // family's fourteen, the TD-H8 family's five, the TIDRADIO TD-H3 Plus and the FT5D's three
        // siblings, FT-1D, FT2D and FT3D, the BTECH UV-5X3 and MTC UV-5R-3, the Baofeng UV-6R and
        // the Yaesu FT-817, FT-817ND, FT-818ND, FT-60, FT-70D, FT-7800, FT-7900, FT-8800 and FT-8900, the Icom IC-2730A and IC-2730E, and the Kenwood TM-D710G and TM-V71 (#168). (0015
        // removed the Vero VR-N76 placeholder.) None of the last five has a
        // migration of its own — seeding INSERTs new (manufacturer, model)
        // rows, so a new model reaches existing databases on the next startup
        // without one.
        let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM radio_models")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            count.0, 106,
            "expected the UV-5R, TD-H3, AT-D890UV, AT-D578UV, AT-D868UV, FT5D, ID-52, TH-D75, TH-D72, BT-9000, \
             TM-D710, ID-5100, MD-380, FTM-300DR, FTM-400, FTM-510DR, FT-857D, FT-897D, FT-891, ID-51 Plus, UV-K5, UV-K5 (egzumer), \
             UV-82, UV-82HP, UV-82X3, BF-F8HP, UV-6, GT-5R, UV-5G, BF-A58, UV-82WP, GT-3WP, RT6, BF-A58S, UV-S9X3, 5RX, UV-9R, UV-9G, \
             UV-17Pro, UV-21Pro V2, UV-25, UV-17R Plus, 5RM, P15, MT-5RM, K5-Plus, UV-5RH, UV-5RM Plus, UV-17Pro GPS, \
             UV-21Pro GPS, UV-28Plus, UV-32, TD-H8, TD-H8 HAM, TD-H8 3rd Gen, TD-H8 3rd Gen HAM, RT-730, RT-900, RT-900 BT, RT-910, RT-910 BT, RT-920, GS-10B, BJ7800, TD-H3 Plus, FT-1D, FT2D, FT3D, UV-5X3, UV-5R-3, UV-6R, FT-817, FT-817ND, FT-818ND, FT-60, FT-70D, FT-7800, FT-7900, FT-8800, FT-8900, IC-2730A, IC-2730E, TM-D710G, TM-V71, TH-D75 (OpenD74), \
             UV-25X2, UV-25X4 and UV-50X2 (each also as Gen 2), KT7900D, KT8900D, KT8900, MINI-8900, \
             RT-470, RT-470L, RT-470X, RT-470X BT, HI-8811, RT-630, RT-495, UV-A37, AR-730, A36plus and A36plus 8W seeded models"
        );

        let models: Vec<(String,)> =
            sqlx::query_as("SELECT model FROM radio_models ORDER BY model")
                .fetch_all(&pool)
                .await
                .unwrap();
        let names: Vec<&str> = models.iter().map(|m| m.0.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "5RM", "5RX", "A36plus", "A36plus 8W", "AR-730", "AT-D578UV", "AT-D868UV", "AT-D890UV",
                "BF-A58", "BF-A58S", "BF-F8HP", "BJ7800", "BT-9000", "FT-1D", "FT-60", "FT-70D", "FT-7800",
                "FT-7900", "FT-817", "FT-817ND", "FT-818ND", "FT-857D", "FT-8800", "FT-8900", "FT-891",
                "FT-897D", "FT2D", "FT3D", "FT5D", "FTM-300DR", "FTM-400", "FTM-510DR", "GS-10B", "GT-3WP",
                "GT-5R", "HI-8811", "IC-2730A", "IC-2730E", "ID-51 Plus", "ID-5100", "ID-52", "K5-Plus",
                "KT7900D", "KT8900", "KT8900D", "MD-380", "MINI-8900", "MT-5RM", "P15", "RT-470", "RT-470L",
                "RT-470X", "RT-470X BT", "RT-495", "RT-630", "RT-730", "RT-900", "RT-900 BT", "RT-910",
                "RT-910 BT", "RT-920", "RT6", "TD-H3", "TD-H3 Plus", "TD-H8", "TD-H8 3rd Gen",
                "TD-H8 3rd Gen HAM", "TD-H8 HAM", "TH-D72", "TH-D75", "TH-D75 (OpenD74)", "TM-D710", "TM-D710G",
                "TM-V71", "UV-17Pro", "UV-17Pro GPS", "UV-17R Plus", "UV-21Pro GPS", "UV-21Pro V2", "UV-25",
                "UV-25X2", "UV-25X2 Gen 2", "UV-25X4", "UV-25X4 Gen 2", "UV-28Plus", "UV-32", "UV-50X2",
                "UV-50X2 Gen 2", "UV-5G", "UV-5R", "UV-5R-3", "UV-5RH", "UV-5RM Plus", "UV-5X3", "UV-6",
                "UV-6R", "UV-82", "UV-82HP", "UV-82WP", "UV-82X3", "UV-9G", "UV-9R", "UV-A37", "UV-K5",
                "UV-K5 (egzumer)", "UV-S9X3",
            ]
        );

        // Seeding twice must remain idempotent.
        crate::seed::seed_radio_models(&pool).await.unwrap();
        let count2: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM radio_models")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count2.0, 106, "seeding should be idempotent");

        // A new database starts with NO talkgroups. The BrandMeister list used
        // to be compiled in and seeded here; it is downloaded on request now,
        // so this app ships none of somebody else's directory.
        let tg_count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM talkgroups")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            tg_count.0, 0,
            "a fresh database must hold no talkgroups, got {}",
            tg_count.0
        );

        // The UV-5R schema JSON (derived from the CHIRP driver) should be valid
        // and contain known CHIRP setting keys.
        let schema: (String,) = sqlx::query_as(
            "SELECT non_channel_settings_schema FROM radio_models WHERE model = 'UV-5R'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&schema.0).unwrap();
        let fields = parsed.as_array().unwrap();
        assert!(fields.iter().any(|f| f["key"] == "squelch"));
        assert!(fields.iter().any(|f| f["key"] == "poweron_msg.line1"));

        let _ = std::fs::remove_file(&db_path);
    }

    /// Migration 0022 against an FT5D profile saved under the CHIRP-labelled
    /// table — the shape Tim's own profile had: the old 0-15 position number
    /// goes, each relabelled value becomes the label of the byte it was
    /// writing, and nothing else (another key, another model) is touched.
    #[tokio::test]
    async fn ft5d_profiles_keep_their_bytes_across_the_vendor_relabel() {
        let dir = std::env::temp_dir().join(format!("cpm_test_0022_{}", std::process::id()));
        let db_path = dir.join("test.sqlite3");
        let _ = std::fs::remove_file(&db_path);
        let pool = init_pool(&db_path).await.expect("init_pool failed");

        let old = r#"{"aprs-selected-position": 1, "aprs-set-time-manually": "manual",
            "aprs-timezone": "-05:30", "opening-message-flag": "Normal",
            "digital-settings-ams-tx-mode": "TX DIGITAL", "beep": "On"}"#;
        for model in ["yaesu_ft5d", "yaesu_ft2d"] {
            sqlx::query(
                "INSERT INTO radio_profiles (display_name, radio_model_id, non_channel_settings) \
                 SELECT ?1, id, ?2 FROM radio_models WHERE driver_key = ?1",
            )
            .bind(model)
            .bind(old)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::raw_sql(include_str!("../migrations/0022_ft5d_settings_vendor_labels.sql"))
            .execute(&pool)
            .await
            .unwrap();

        let get = |model: &'static str| {
            let pool = pool.clone();
            async move {
                let (s,): (String,) = sqlx::query_as(
                    "SELECT p.non_channel_settings FROM radio_profiles p \
                     JOIN radio_models m ON m.id = p.radio_model_id WHERE m.driver_key = ?1",
                )
                .bind(model)
                .fetch_one(&pool)
                .await
                .unwrap();
                serde_json::from_str::<serde_json::Value>(&s).unwrap()
            }
        };
        let ft5d = get("yaesu_ft5d").await;
        assert!(ft5d.get("aprs-selected-position").is_none(), "{ft5d}");
        assert_eq!(ft5d["aprs-set-time-manually"], "GPS");
        assert_eq!(ft5d["aprs-timezone"], "-04:30");
        assert_eq!(ft5d["opening-message-flag"], "Callsign");
        assert_eq!(ft5d["digital-settings-ams-tx-mode"], "TX DIGITAL");
        assert_eq!(ft5d["beep"], "On");
        let other = get("yaesu_ft2d").await;
        assert_eq!(other, serde_json::from_str::<serde_json::Value>(old).unwrap());

        let _ = std::fs::remove_file(&db_path);
    }

    /// Migration 0023 against the rows the TSQL editor bug left behind (#190):
    /// a TSQL row with its uplink blanked and flagged as an override gets the
    /// shared tone back and loses the false flag; a genuine override, a manual
    /// row and a Cross "->Tone" row are left as they were.
    #[tokio::test]
    async fn tsql_rows_get_their_tx_tone_back() {
        let dir = std::env::temp_dir().join(format!("cpm_test_0023_{}", std::process::id()));
        let db_path = dir.join("test.sqlite3");
        let _ = std::fs::remove_file(&db_path);
        let pool = init_pool(&db_path).await.expect("init_pool failed");

        // id, tone_mode, cross_mode, up, dn, rb_up, rb_dn, rb id, up_over
        type Tone = Option<f64>;
        type Row<'a> = (i64, &'a str, &'a str, Tone, Tone, Tone, Tone, Option<&'a str>, bool);
        let rows: [Row; 4] = [
            (1, "TSQL", "Tone->Tone", None, Some(100.0), Some(100.0), Some(100.0), Some("rb1"), true),
            (2, "TSQL", "Tone->Tone", None, Some(123.0), Some(100.0), Some(100.0), Some("rb2"), true),
            (3, "TSQL", "Tone->Tone", None, Some(88.5), None, None, None, false),
            (4, "Cross", "->Tone", None, Some(110.9), Some(110.9), Some(110.9), Some("rb4"), true),
        ];
        for (id, tm, cm, up, dn, rbu, rbd, rbid, over) in rows {
            sqlx::query(
                "INSERT INTO channels (id, rx_freq, mode, source, tone_mode, cross_mode, \
                 ctcss_uplink, ctcss_downlink, rb_ctcss_uplink, rb_ctcss_downlink, \
                 repeaterbook_id, ctcss_uplink_overridden, ctcss_downlink_overridden, has_overrides) \
                 VALUES (?1, 449.575, 'FM', 'repeaterbook', ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?9 OR ?10)",
            )
            .bind(id).bind(tm).bind(cm).bind(up).bind(dn).bind(rbu).bind(rbd).bind(rbid)
            .bind(over)
            .bind(id == 2)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::raw_sql(include_str!("../migrations/0023_tsql_shares_its_tone.sql"))
            .execute(&pool)
            .await
            .unwrap();

        let get = |id: i64| {
            let pool = pool.clone();
            async move {
                let r: (String, Option<f64>, bool, bool) = sqlx::query_as(
                    "SELECT tone_mode, ctcss_uplink, ctcss_uplink_overridden, has_overrides \
                     FROM channels WHERE id = ?1",
                )
                .bind(id)
                .fetch_one(&pool)
                .await
                .unwrap();
                r
            }
        };
        assert_eq!(get(1).await, ("TSQL".into(), Some(100.0), false, false), "the #190 row");
        assert_eq!(get(2).await, ("TSQL".into(), Some(123.0), true, true), "a real override");
        assert_eq!(get(3).await, ("TSQL".into(), Some(88.5), false, false), "a manual row");
        assert_eq!(get(4).await, ("Cross".into(), None, true, true), "Cross is the operator's");

        let _ = std::fs::remove_file(&db_path);
    }

    /// 0024 drops what older forms saved without being asked, and nothing else.
    #[tokio::test]
    async fn old_td_h3_profiles_lose_only_the_forms_defaults() {
        let dir = std::env::temp_dir().join(format!("cpm_test_0024_{}", std::process::id()));
        let db_path = dir.join("test.sqlite3");
        let _ = std::fs::remove_file(&db_path);
        let pool = init_pool(&db_path).await.expect("init_pool failed");
        let saved = r#"{"lang":"English","rxled":true,"rogerprompt":"TONE1","micgain":"7","lowpower":"Low","squelch":"5","group1":"123"}"#;
        for (name, model, json) in [("old", "TD-H3", saved), ("plus", "TD-H3 Plus", saved), ("bad", "TD-H3", "{oops")] {
            sqlx::query(
                "INSERT INTO radio_profiles (display_name, radio_model_id, non_channel_settings) \
                 SELECT ?1, id, ?3 FROM radio_models WHERE model = ?2",
            )
            .bind(name)
            .bind(model)
            .bind(json)
            .execute(&pool)
            .await
            .unwrap();
        }
        sqlx::raw_sql(include_str!("../migrations/0024_tdh3_profile_form_defaults.sql"))
            .execute(&pool)
            .await
            .unwrap();
        let rows: Vec<(String, String)> =
            sqlx::query_as("SELECT display_name, non_channel_settings FROM radio_profiles ORDER BY id")
                .fetch_all(&pool)
                .await
                .unwrap();
        assert_eq!(rows[0].1, r#"{"rogerprompt":"TONE1","micgain":"7","squelch":"5","group1":"123"}"#);
        assert_eq!(rows[1].1, saved);
        assert_eq!(rows[2].1, "{oops");
        pool.close().await;
        let _ = std::fs::remove_dir_all(&dir);
    }
}
