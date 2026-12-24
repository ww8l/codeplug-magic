-- Settings a radio keeps per memory that the channel library has no field for
-- (the Yaesu FT-891's noise blanker, attenuator, AGC, name-or-frequency display
-- and so on), chosen channel by channel on the codeplug page. Kept per codeplug,
-- like the scan-list assignment (0009) and the memory group (0020), because the
-- channel library is shared by every radio. Which options exist, and their
-- values, belong to the radio's driver. No row = leave what the radio has.
CREATE TABLE codeplug_channel_options (
    codeplug_id INTEGER NOT NULL REFERENCES codeplugs(id) ON DELETE CASCADE,
    channel_id  INTEGER NOT NULL REFERENCES channels(id) ON DELETE CASCADE,
    option_key  TEXT NOT NULL,
    value       TEXT NOT NULL,
    PRIMARY KEY (codeplug_id, channel_id, option_key)
);
