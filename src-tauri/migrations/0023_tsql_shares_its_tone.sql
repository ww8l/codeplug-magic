-- TSQL is one tone, sent on transmit and required on receive, so both CTCSS
-- columns hold it (#190). The channel editor used to save a TSQL channel with
-- the uplink blanked as "unused". On a RepeaterBook row that recorded a TX-tone
-- override ("RB says: TX tone 100.0 Hz, not used here"), and the next re-import
-- re-derived the pair (none, tone) as Cross "->Tone" — no tone on transmit.
--
-- Rows still on TSQL get the shared tone back in the uplink, and the override
-- flags are recomputed the way update_channel computes them: only a
-- RepeaterBook row can override, and it does when the value differs from the
-- snapshot (a NULL on one side only counts as differing).
--
-- Rows the re-import already turned into Cross "->Tone" are NOT touched: the
-- editor can produce exactly the same values on purpose, so they are left for
-- the operator ("Accept RB value" on the TX-tone note puts them back on TSQL).

UPDATE channels
SET ctcss_uplink = ctcss_downlink
WHERE tone_mode = 'TSQL'
  AND ctcss_uplink IS NULL
  AND ctcss_downlink IS NOT NULL;

UPDATE channels
SET ctcss_uplink_overridden = CASE
        WHEN repeaterbook_id IS NULL THEN 0
        WHEN rb_ctcss_uplink IS NULL THEN 1
        WHEN ctcss_uplink = rb_ctcss_uplink THEN 0
        ELSE 1
    END
WHERE tone_mode = 'TSQL'
  AND ctcss_uplink IS NOT NULL
  AND ctcss_uplink_overridden = 1;

UPDATE channels
SET has_overrides = (ctcss_uplink_overridden OR ctcss_downlink_overridden
                     OR operational_status_overridden OR notes_overridden)
WHERE tone_mode = 'TSQL';
