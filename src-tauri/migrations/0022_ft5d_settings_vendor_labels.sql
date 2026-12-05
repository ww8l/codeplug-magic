-- FT5D profiles saved before the FT-1D / FT2D / FT3D work (#168), carried onto
-- the FT5D settings table as corrected from Yaesu's own programmers (ADMS-6,
-- -8 and -11). Four stored values would otherwise be written into the radio
-- with a different meaning than the bytes they have been producing:
--
--   aprs-selected-position  was a 0-15 number for body 0xBEDA, which ADMS reads
--                           as the beacon TX rate. The field is now the
--                           position select at 0xBED8 (GPS / Manual / P1-P10).
--                           The old number has no meaning there, and written
--                           as-is a stored 1 would set Manual. Dropped: a
--                           blank field is left alone on write.
--   aprs-set-time-manually  CHIRP's labels were reversed ("manual" = 0).
--                           0 is GPS. The labels are swapped so the profile
--                           keeps writing the bit it always has: a value read
--                           off a radio on GPS time was stored as "manual".
--   aprs-timezone           CHIRP swapped each negative half hour. Each old
--                           label becomes the label of the raw value it wrote.
--   opening-message-flag    3 was "Normal" (CHIRP); ADMS-8 calls it Callsign.
--
-- Digital popup and AMS TX mode keep their labels: those meant the same thing
-- before and after, and only the encoding underneath them was wrong.
--
-- Runs once, before seeding; on a fresh database there are no profiles.

UPDATE radio_profiles
SET non_channel_settings = json_remove(non_channel_settings, '$."aprs-selected-position"')
WHERE json_valid(non_channel_settings)
  AND radio_model_id IN (SELECT id FROM radio_models WHERE driver_key = 'yaesu_ft5d')
  AND json_type(non_channel_settings, '$."aprs-selected-position"') IS NOT NULL
  AND (json_type(non_channel_settings, '$."aprs-selected-position"') <> 'text'
       OR json_extract(non_channel_settings, '$."aprs-selected-position"') NOT IN
          ('GPS', 'Manual', 'P1', 'P2', 'P3', 'P4', 'P5', 'P6', 'P7', 'P8', 'P9', 'P10'));

UPDATE radio_profiles
SET non_channel_settings = json_set(non_channel_settings, '$."aprs-set-time-manually"',
    CASE json_extract(non_channel_settings, '$."aprs-set-time-manually"')
        WHEN 'manual' THEN 'GPS'
        ELSE 'manual'
    END)
WHERE json_valid(non_channel_settings)
  AND radio_model_id IN (SELECT id FROM radio_models WHERE driver_key = 'yaesu_ft5d')
  AND json_extract(non_channel_settings, '$."aprs-set-time-manually"') IN ('manual', 'GPS');

UPDATE radio_profiles
SET non_channel_settings = json_set(non_channel_settings, '$."aprs-timezone"',
    CASE json_extract(non_channel_settings, '$."aprs-timezone"')
        WHEN '-13:30' THEN '-12:30'
        WHEN '-12:30' THEN '-11:30'
        WHEN '-11:30' THEN '-10:30'
        WHEN '-10:30' THEN '-09:30'
        WHEN '-09:30' THEN '-08:30'
        WHEN '-08:30' THEN '-07:30'
        WHEN '-07:30' THEN '-06:30'
        WHEN '-06:30' THEN '-05:30'
        WHEN '-05:30' THEN '-04:30'
        WHEN '-04:30' THEN '-03:30'
        WHEN '-03:30' THEN '-02:30'
        WHEN '-02:30' THEN '-01:30'
        WHEN '-01:30' THEN '-00:30'
        WHEN '-00:30' THEN '+00:30'
    END)
WHERE json_valid(non_channel_settings)
  AND radio_model_id IN (SELECT id FROM radio_models WHERE driver_key = 'yaesu_ft5d')
  AND json_extract(non_channel_settings, '$."aprs-timezone"') IN
      ('-13:30', '-12:30', '-11:30', '-10:30', '-09:30', '-08:30', '-07:30',
       '-06:30', '-05:30', '-04:30', '-03:30', '-02:30', '-01:30', '-00:30');

UPDATE radio_profiles
SET non_channel_settings = json_set(non_channel_settings, '$."opening-message-flag"', 'Callsign')
WHERE json_valid(non_channel_settings)
  AND radio_model_id IN (SELECT id FROM radio_models WHERE driver_key = 'yaesu_ft5d')
  AND json_extract(non_channel_settings, '$."opening-message-flag"') = 'Normal';
