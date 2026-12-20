-- TD-H3 profiles saved before the driver wrote these fields. Until #128 a
-- profile was saved with a default for every field its owner never set, and the
-- TD-H3 driver ignored the ones below, so nobody noticed. It writes them now,
-- and an old profile would put those defaults over the radio's own settings.
--
-- Each value equal to a default the form has used (the schema's own, or the
-- first option / off) is dropped, which leaves the radio's setting alone. Any
-- other value was chosen, or read from a radio, and stays. A default that was
-- chosen on purpose cannot be told apart and is dropped too.
--
-- The text fields defaulted to blank, which is never written.
--
-- Runs once, before seeding; on a fresh database there are no profiles.

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.ssidekey1')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.ssidekey1') IN ('Monitor', 'None') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.lsidekey3')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.lsidekey3') IN ('FM Radio', 'None') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.dtmfdecode')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.dtmfdecode') IN ('false') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.dtmfautorst')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.dtmfautorst') IN ('Off') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.dtmfdecoderesp')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.dtmfdecoderesp') IN ('NULL') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.dtmfspeed')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.dtmfspeed') IN ('100ms', '80ms') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.scanband')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.scanband') IN ('All') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.dtmfst')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.dtmfst') IN ('false', 'true') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.pritx')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.pritx') IN ('Edit') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.rxled')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.rxled') IN ('false', 'true') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.txled')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.txled') IN ('false', 'true') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.aworkmode')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.aworkmode') IN ('CH Mode', 'VFO') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.sync')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.sync') IN ('false') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.tonevoice')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.tonevoice') IN ('1000 Hz', '1750 Hz') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.bworkmode')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.bworkmode') IN ('CH Mode', 'VFO') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.fmroad')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.fmroad') IN ('0') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.tailclean')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.tailclean') IN ('false', 'true') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.astep')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.astep') IN ('2.5', '5.0') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.bstep')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.bstep') IN ('2.5', '5.0') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.lang')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.lang') IN ('Chinese', 'English') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.rogerprompt')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.rogerprompt') IN ('Off') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.onlychmode')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.onlychmode') IN ('false') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.gcode')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.gcode') IN ('Off') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.bcl')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.bcl') IN ('false') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.specialqta')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.specialqta') IN ('false') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.lowpower')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.lowpower') IN ('High', 'Low') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.wide')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.wide') IN ('Wide') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.bclb')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.bclb') IN ('false') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.specialqtb')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_type(non_channel_settings, '$.specialqtb') IN ('false') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.lowpowerb')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.lowpowerb') IN ('High', 'Low') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.wideb')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.wideb') IN ('Wide') ELSE 0 END;

UPDATE radio_profiles SET non_channel_settings = json_remove(non_channel_settings, '$.micgain')
WHERE radio_model_id IN (SELECT id FROM radio_models WHERE manufacturer = 'TIDRADIO' AND model = 'TD-H3')
  AND CASE WHEN json_valid(non_channel_settings)
           THEN json_extract(non_channel_settings, '$.micgain') IN ('0', '5') ELSE 0 END;
