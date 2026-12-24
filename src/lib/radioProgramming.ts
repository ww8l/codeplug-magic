/**
 * Frontend half of the driver registry (Chunk 3.7).
 *
 * The backend picks a driver from `radio_models.driver_key`; the UI picks a
 * "Program radio" dialog from `radio_models.programming_ui` — the sibling
 * column added for exactly this in migration 0014. Adding a radio therefore
 * means a driver folder under `src-tauri/src/radios/<key>/`, one line in
 * `all_drivers()`, and — only if it needs a bespoke dialog — one line in
 * `PROGRAM_DIALOGS` below. Never a new arm in `Codeplugs.tsx`.
 *
 * A model with no `programming_ui` (or an unrecognised one) gets the generic
 * capability-driven dialog, which works for any registered driver with no new
 * frontend code at all.
 */
import { useEffect, useState, type ReactElement } from "react";
import { api } from "./api";
import type { DriverCapabilities, RadioModel } from "./types";

/// Every program dialog takes exactly this. A dialog reads what it needs off
/// `model` (`driver_key` to dispatch, `id` and `display_name` to label itself)
/// so the registry never has to know which props a given dialog wants.
export interface ProgramDialogProps {
  open: boolean;
  onClose: () => void;
  codeplugId: number;
  codeplugName: string;
  /// The codeplug's radio model. Null while it is still loading, or if the row
  /// has gone missing — dialogs must render something harmless in that case.
  model: RadioModel | null;
  /// The codeplug's radio profile. Settings and the call-sign DB are written
  /// per PROFILE (3.6d); the channel-set program stays codeplug-scoped.
  profileId: number | null;
}

/// A registered dialog. The `programming_ui` → component map itself lives in
/// `components/codeplugs/programDialogs.ts`, so this module holds only types
/// and data and never pulls component code into whatever imports it.
export type ProgramDialog = (props: ProgramDialogProps) => ReactElement;

/// The driver key a dialog should dispatch to, or "" when the model is still
/// loading or is export-only. Commands reject "" by name rather than opening a
/// port, so this is safe to pass straight through.
export function driverKeyOf(model: RadioModel | null): string {
  return model?.driver_key ?? "";
}

/// The "port" a radio that IS its own USB device is addressed by (the
/// MD-380): the driver ignores it and finds the radio by its USB id, but every
/// dialog must pass the SAME token, because it also keys the backend's
/// one-operation-at-a-time lock.
export function usbPortFor(driverKey: string): string {
  return `usb:${driverKey}`;
}

/// Why a profile's settings cannot be written yet, or `null` when they can.
/// One rule for every place that writes them — the profile page's radio and
/// card bars and the Program dialog's Profile option: the radio is written
/// from the SAVED profile, so unsaved edits block, and a profile holding no
/// value at all (#128's blank start) has nothing to send.
export function profileWriteBlocked(
  state: { neverSaved: boolean; dirty: boolean; nothingSet: boolean },
  destination: "radio" | "card",
): string | null {
  if (state.neverSaved) {
    return `This profile has not been saved yet. The ${destination} is written from the saved profile, so Save first.`;
  }
  if (state.dirty) {
    return `This profile has unsaved changes. The ${destination} is written from the saved profile, so Save first.`;
  }
  if (state.nothingSet) {
    return "This profile holds no settings yet, so there is nothing to write.";
  }
  return null;
}

/// Whether saved `non_channel_settings` JSON holds no value at all — every
/// field blank, the state a fresh profile starts in. Unparseable JSON is not
/// "nothing": the write path reports it properly.
export function savedSettingsEmpty(json: string | null | undefined): boolean {
  if (!json) return true;
  try {
    const v = JSON.parse(json) as Record<string, unknown>;
    return Object.values(v).every((x) => x === "" || x === null);
  } catch {
    return false;
  }
}

/// Can this model be programmed over a cable at all? False for export-only
/// models (NULL `driver_key`), which is what the generic dialog gates on.
export function isProgrammable(model: RadioModel | null): boolean {
  return model?.driver_key != null;
}

/// A radio programmed by writing a file onto its own removable media instead of
/// over a cable. This is still *programming* from the user's point of view — it
/// ends with a codeplug on the radio — so it belongs in the Program dialog next
/// to the cable actions, not hidden behind Export.
export interface MediaWrite {
  /// Action button label, e.g. "Write to SD card…".
  action: string;
  /// Title of the OS file picker.
  pickTitle: string;
  /// Extensions the picker accepts, and what to call them.
  filterName: string;
  extensions: string[];
  /// What the user does *on the radio* before and after. Both are front-panel
  /// menu steps, not app actions — the app never talks to a media radio, it
  /// only edits a file the radio itself wrote and will read back.
  before: string;
  after: string;
  /// Shown once the card has been found for them, in place of `before`.
  found: string;
  /// What survives the patch, and what the untouched copy is called. Every
  /// media radio is patched in place, and every one of them keeps settings this
  /// app has never heard of, so saying which is per-radio and not optional.
  preserves: string;
  /// The same fact read the other way round, for when the file is shared (#75).
  ///
  /// `preserves` is the reassurance — nothing you set on the radio is lost.
  /// This is the consequence: because the output is a patched COPY of the
  /// operator's own file, everything personal in it is copied too. A club
  /// codeplug posted to a mailing list carries the exporter's identity with it,
  /// and nothing in the flow used to say so.
  carries: string;
}

/// The `export_format` → media-write map. Keyed on the format rather than the
/// model so this is the one place a media-programmed radio is described, the
/// same bargain `PROGRAM_DIALOGS` makes for bespoke dialogs — the dialogs
/// themselves stay radio-agnostic.
/// The FT5D's siblings (#168): one backup file at a fixed path, written and
/// read back from SD CARD → 1 BACKUP. Menu wording is the FT2DR and FT1DR
/// operating manuals' (FT2DR EH060M203 p. 153, FT1DR EH044M204 p. 138); the
/// FT3D's is taken to be the FT2D's, its predecessor with the same touch menus.
/// Experimental — nobody here has run this on one of these radios.
function yaesuFamilyWrite(model: string, folder: string, menu: string): MediaWrite {
  return {
    action: "Write to SD card…",
    pickTitle: `Select ${folder}/BACKUP/BACKUP.dat on the radio’s microSD card`,
    filterName: `${model} backup`,
    extensions: ["dat"],
    before: `On the radio, back it up to the card: ${menu} → Write to SD. Then eject the card, put it in this computer, and pick ${folder}/BACKUP/BACKUP.dat below.`,
    after: `Put the card back in the radio and load it: ${menu} → Read from SD. The radio restarts with the new memories and settings.`,
    found: `It already holds a backup, so there is nothing to pick — just check it is current (the radio writes it with ${menu} → Write to SD).`,
    preserves:
      "Channel lists become banks, and everything else already on the radio — APRS, GPS, WIRES-X — is left untouched. The first write saves your untouched file beside it as BACKUP.dat.orig; later writes never overwrite that pristine copy.",
    carries:
      "your MYCALL, your APRS call sign and SSID, and the APRS and GPS settings the radio had stored",
  };
}

const MEDIA_WRITES: Record<string, MediaWrite> = {
  yaesu_ft1d_sd: yaesuFamilyWrite("FT-1D", "FT1D", "hold M (Set mode) → 10 SD CARD → 1 BACKUP"),
  yaesu_ft2d_sd: yaesuFamilyWrite("FT2D", "FT2D", "hold DISP (Set mode) → SD CARD → 1 BACKUP"),
  yaesu_ft3d_sd: yaesuFamilyWrite("FT3D", "FT3D", "hold DISP (Set mode) → SD CARD → 1 BACKUP"),
  yaesu_ft5d_sd: {
    action: "Write to SD card…",
    pickTitle: "Select FT5D/BACKUP/BACKUP.dat on the radio’s microSD card",
    filterName: "FT5D backup",
    extensions: ["dat"],
    // Menu paths are the ones in scratchpad/ft5d/CAPTURE-CHECKLIST.md, taken
    // off the radio itself. Firmware wording varies, so they read as a
    // direction to follow on screen rather than an exact incantation.
    before:
      "On the radio, save its memory to the card: SD CARD menu → Backup → Memory → SD card. Then eject the card, put it in this computer, and pick FT5D/BACKUP/BACKUP.dat below.",
    after:
      "Put the card back in the radio and load it: SD CARD menu → Backup → SD card → Memory.",
    found:
      "It already holds a backup, so there is nothing to pick — just check it is current (the radio writes it with SD CARD menu → Backup → Memory → SD card).",
    preserves:
      "Channel lists become banks, and everything else already on the radio — APRS, GPS, WIRES-X — is left untouched. The first write saves your untouched file beside it as BACKUP.dat.orig; later writes never overwrite that pristine copy.",
    carries:
      "your MYCALL, your APRS call sign and SSID, and the APRS and GPS settings the radio had stored",
  },
  // The ID-52 is the second card radio, and the first whose ONE file carries
  // both halves of a codeplug: Load Setting → ALL restores the memories and
  // every MENU setting together, so the profile's settings ride along with the
  // channels instead of needing a second trip.
  icom_id52_icf: {
    action: "Write to microSD…",
    pickTitle:
      "Select a settings file from ID-52/Setting/ on the radio’s microSD card — it will be rewritten in place",
    filterName: "ID-52 settings file",
    // The Memory CH CSV is the radio's other card file — memories only, and
    // imported separately. The exporter writes whichever one is picked.
    extensions: ["icf", "csv"],
    // Menu paths are the Advanced Manual's, cross-checked against Tim's radio.
    before:
      "On the radio, save its settings to the card: MENU → SET → SD Card → Save Setting. Then put the card in this computer — or connect the radio with SET → Function → USB Connect → SD Card Mode — and pick that file from ID-52/Setting/ below.",
    after:
      "Put the card back in the radio and load it: MENU → SET → SD Card → Load Setting → pick the file → ALL. That restores the memories and the settings together.",
    found:
      "It already holds a settings file, so there is nothing to pick — just check it is current (the radio writes one with MENU → SET → SD Card → Save Setting).",
    preserves:
      "Channel lists become memory groups, and everything else in the file — the repeater list, your call signs, GPS and Bluetooth — is carried across untouched. Writing to the card creates a NEW settings file named the way the radio names its own, built from the newest one there, so nothing you saved is modified at all.",
    carries:
      "your D-STAR and APRS call signs, your GPS and Bluetooth settings, and the rest of the radio's own configuration",
  },
  // The ID-51 Plus (#50): the ID-52's arrangement — one `.icf` carries the
  // memories, banks and every MENU setting, and Load Setting → ALL restores
  // them together. Menu paths are the ID-51A/E PLUS Advanced Manual's (p. 2-5).
  icom_id51_icf: {
    action: "Write to microSD…",
    pickTitle:
      "Select a settings file from ID-51/Setting/ on the radio’s microSD card — it will be rewritten in place",
    filterName: "ID-51 settings file",
    extensions: ["icf"],
    before:
      "On the radio, save its settings to the card: MENU → SD Card → Save Setting → <<New File>>. Then put the card in this computer and pick that file from ID-51/Setting/ below.",
    after:
      "Put the card back in the radio and load it: MENU → SD Card → Load Setting → pick the file → ALL. That restores the memories and the settings together.",
    found:
      "It already holds a settings file, so there is nothing to pick — just check it is current (the radio writes one with MENU → SD Card → Save Setting).",
    preserves:
      "Channel lists become banks A–Z (100 channels each). Everything else in the file — the repeater list, your call signs, call channels, scan edges, GPS and BC radio memories — is carried across untouched. Writing to the card creates a NEW settings file named the way the radio names its own, built from the newest one there, so nothing you saved is modified at all.",
    carries:
      "your D-STAR call signs, your D-PRS (APRS) and GPS settings, and the rest of the radio's own configuration",
  },
  // The third card radio. Like the ID-52 it keeps everything in one file the
  // radio writes and reads back, and like the ID-52 the card can stay in the
  // radio — USB-C mounts it as a drive.
  kenwood_thd75_sd: {
    action: "Write to microSD…",
    // Picking a file identifies the card, it does not nominate a file to
    // overwrite — the write always creates a new save beside it, so the title
    // says so rather than implying the picked file is about to be rewritten.
    pickTitle:
      "Select any config file from KENWOOD/TH-D75/SETTINGS/DATA/ on the radio’s microSD card — a new one will be written beside it",
    filterName: "TH-D75 config file",
    extensions: ["d75"],
    // Menu paths are the TH-D75 manual's, confirmed against Tim's radio.
    before:
      "On the radio, save its configuration to the card: Menu → Configuration → SD Card → Save Setting. Then put the card in this computer — or connect the radio over USB-C and switch it to SD card mode — and pick that file from KENWOOD/TH-D75/SETTINGS/DATA/ below.",
    after:
      "Put the card back in the radio and load it: Menu → Configuration → SD Card → Load Setting → pick the newest file. Then check the memory list in each group, not just the one the radio comes up on.",
    found:
      "It already holds a config file, so there is nothing to pick — just check it is current (the radio writes one with Menu → Configuration → SD Card → Save Setting).",
    preserves:
      "Channel lists become memory groups, and everything else in the file — APRS, your call sign history, the repeater list and every menu setting — is carried across untouched. Writing to the card creates a NEW config file named the way the radio names its own, built from the newest one there, so nothing you saved is modified at all.",
    carries:
      "your APRS and D-STAR call signs, your call sign history, your Bluetooth device name, and any APRS positions stored in the radio — beacon objects are held to 1/10000 of a minute, which for a home station is a street address",
  },
  // The same radio and file, running OpenD74.
  kenwood_thd75_opend74_sd: {
    action: "Write to microSD…",
    // As the stock radio's above: picking a file identifies the card, it does not nominate a file to
    // overwrite — the write always creates a new save beside it, so the title
    // says so rather than implying the picked file is about to be rewritten.
    pickTitle:
      "Select any config file from KENWOOD/TH-D75/SETTINGS/DATA/ on the radio’s microSD card — a new one will be written beside it",
    filterName: "TH-D75 config file",
    extensions: ["d75"],
    before:
      "The quick way is the USB cable: pick the port below and program the radio directly. To use its microSD card instead, save the radio’s configuration to the card first: Menu → Configuration → SD Card → Save Setting. Then put the card in this computer — or connect the radio over USB-C and switch it to SD card mode — and pick that file from KENWOOD/TH-D75/SETTINGS/DATA/ below.",
    after:
      "Put the card back in the radio and load it: Menu → Configuration → SD Card → Load Setting → pick the newest file. Then check that menu 993 still shows your DMR ID, and use DMR and Fusion memories on band B, or with a single band on screen: in dual display OpenD74 keeps band A to analog and D-STAR.",
    found:
      "It already holds a config file, so there is nothing to pick — just check it is current (the radio writes one with Menu → Configuration → SD Card → Save Setting).",
    preserves:
      "Channel lists become memory groups, and everything else in the file — APRS, your call sign history, the repeater list and every menu setting — is carried across untouched. Writing to the card creates a NEW config file named the way the radio names its own, built from the newest one there, so nothing you saved is modified at all.",
    carries:
      "your APRS and D-STAR call signs, your call sign history, your Bluetooth device name, and any APRS positions stored in the radio — beacon objects are held to 1/10000 of a minute, which for a home station is a street address",
  },
  // The fourth card radio: one fixed file, patched in place like the FT5D's.
  // Menu path is the FTM-300 Advance Manual's (Setup Menu: SD CARD). ALL is
  // the backup the writer is measured against; what MEMORY alone reads back
  // out of the same file is unverified.
  yaesu_ftm300_sd: {
    action: "Write to SD card…",
    pickTitle: "Select FTM300D/BACKUP/CLNFTM300D.dat on the radio’s microSD card",
    filterName: "FTM-300 backup",
    extensions: ["dat"],
    before:
      "On the radio, save everything to the card: press and hold [F(SETUP)] → SD CARD → 1 BACKUP → WRITE TO SD → ALL → OK. Then put the card in this computer and pick FTM300D/BACKUP/CLNFTM300D.dat below.",
    after:
      "Put the card back in the radio and load it: press and hold [F(SETUP)] → SD CARD → 1 BACKUP → READ FROM SD → ALL → OK.",
    found:
      "It already holds a backup, so there is nothing to pick — just check it is current (the radio writes it with [F(SETUP)] → SD CARD → 1 BACKUP → WRITE TO SD → ALL).",
    preserves:
      "The FTM-300 has no banks, so channel lists become one memory list in order. Everything else already on the radio — Home and PMS channels, APRS, GPS, WIRES-X and every Set Mode item — is left untouched. The first write saves your untouched file beside it as CLNFTM300D.dat.orig; later writes never overwrite that pristine copy.",
    carries:
      "your call sign, your APRS call sign and SSID, a fixed My Position if you have set one, and the APRS station list and messages the radio has heard — including other stations' positions",
  },
  // The FTM-400 (#52): the ALL backup lands in a CLONE subfolder. Menu path
  // is the FTM-400DR Operating Manual's (SD CARD → BACKUP, p.151).
  yaesu_ftm400_sd: {
    action: "Write to SD card…",
    pickTitle: "Select FTM400D/BACKUP/CLONE/CLNFTM400D.dat on the radio’s microSD card",
    filterName: "FTM-400 backup",
    extensions: ["dat"],
    before:
      "On the radio, save everything to the card: press and hold [DISP] → SD CARD → BACKUP → Write to SD → ALL → OK. Then put the card in this computer and pick FTM400D/BACKUP/CLONE/CLNFTM400D.dat below.",
    after:
      "Put the card back in the radio and load it: press and hold [DISP] → SD CARD → BACKUP → Read from SD → ALL → OK.",
    found:
      "It already holds a backup, so there is nothing to pick — just check it is current (the radio writes it with [DISP] → SD CARD → BACKUP → Write to SD → ALL).",
    preserves:
      "The FTM-400 keeps a 500-memory list on each band; your channel lists become one list in order, written to both Band A and Band B. Everything else already on the radio — Home, VFO and PMS channels, APRS, GPS, WIRES-X and every set-up menu item your profile does not set — is left untouched, except that RX COVERAGE is switched to WIDE on both bands when the codeplug has air-band or 480 MHz-and-up channels, which a band at NORMAL does not show. The first write saves your untouched file beside it as CLNFTM400D.dat.orig; later writes never overwrite that pristine copy.",
    carries:
      "your call sign, your APRS call sign and SSID, a fixed My Position if you have set one, and the APRS station list and messages the radio has heard — including other stations' positions",
  },
  // The FTM-300's sibling: same arrangement, its own folder and file. Menu
  // path is the FTM-510 Advance Manual's (107 BACKUP).
  yaesu_ftm510_sd: {
    action: "Write to SD card…",
    pickTitle: "Select FTM510D/BACKUP/CLNFTM510D.dat on the radio’s microSD card",
    filterName: "FTM-510 backup",
    extensions: ["dat"],
    before:
      "On the radio, save everything to the card: press and hold the FUNC knob → 107 BACKUP → WRITE TO SD → ALL → OK. Then put the card in this computer and pick FTM510D/BACKUP/CLNFTM510D.dat below.",
    after:
      "Put the card back in the radio and load it: press and hold the FUNC knob → 107 BACKUP → READ FROM SD → ALL → pick CLNFTM510D → OK. The radio restarts when it has loaded.",
    found:
      "It already holds a backup, so there is nothing to pick — just check it is current (the radio writes it with the FUNC knob → 107 BACKUP → WRITE TO SD → ALL).",
    preserves:
      "The FTM-510 has no banks, so channel lists become one memory list in order, and the channels you picked for M-GRP are flagged into it. Everything else already on the radio — Home, VFO and PMS channels, APRS, GPS, WIRES-X and every Setup Menu item your profile does not set — is left untouched. The first write saves your untouched file beside it as CLNFTM510D.dat.orig; later writes never overwrite that pristine copy.",
    carries:
      "your call sign, your APRS call sign and SSID, a fixed My Position if you have set one, and the APRS station list and messages the radio has heard — including other stations' positions",
  },
};

/// How a model is programmed from removable media, or null if it is a cable
/// radio. Callers must handle null — most radios have no media path.
export function mediaWriteFor(model: RadioModel | null): MediaWrite | null {
  return mediaWriteForFormat(model?.export_format ?? null);
}

/// The same lookup for callers holding only an export format — the export
/// preview carries one but no model row.
export function mediaWriteForFormat(format: string | null): MediaWrite | null {
  return (format && MEDIA_WRITES[format]) || null;
}

/// A radio with one user memory group that each memory is either in or out of
/// (the FTM-300's and FTM-510's M-GRP). The codeplug page shows a box for it and the export
/// carries the chosen channels. Keyed on the format, like `MEDIA_WRITES`.
export interface MemoryGroup {
  title: string;
  /// One line under the box's channel count.
  help: string;
}

const MEMORY_GROUPS: Record<string, MemoryGroup> = {
  yaesu_ftm300_sd: {
    title: "M-GRP (Memory Group)",
    help: "The radio's one user group. Pick channels one by one; on the radio, press and hold [BAND] in the memory list to see them.",
  },
  yaesu_ftm510_sd: {
    title: "M-GRP (Memory Group)",
    help: "The radio's one user group. Pick channels one by one; on the radio, press [BAND] in memory mode until M-GRP comes up, or look for blue channel numbers in the memory list.",
  },
};

export function memoryGroupFor(model: RadioModel | null): MemoryGroup | null {
  return MEMORY_GROUPS[model?.export_format ?? ""] ?? null;
}

/// Fetch a driver's capability flags. They are derived from the Rust trait
/// impls and never change at runtime, so results are cached per key for the
/// life of the process and each key is fetched at most once.
const capsCache = new Map<string, DriverCapabilities>();

export function useDriverCapabilities(
  driverKey: string | null,
): DriverCapabilities | null {
  return useDriverCapabilitiesState(driverKey).caps;
}

/**
 * `useDriverCapabilities` plus whether the answer is still on its way.
 * `loading` is true only while a fetch for a real driver key is in flight; a
 * failed fetch ends it with `caps: null`, so a caller gating on `loading`
 * never waits forever.
 */
export function useDriverCapabilitiesState(driverKey: string | null): {
  caps: DriverCapabilities | null;
  loading: boolean;
} {
  const cachedNow = driverKey ? (capsCache.get(driverKey) ?? null) : null;
  const [state, setState] = useState<{ key: string | null; caps: DriverCapabilities | null; done: boolean }>(
    () => ({ key: driverKey, caps: cachedNow, done: !driverKey || cachedNow !== null }),
  );

  useEffect(() => {
    if (!driverKey) {
      setState({ key: null, caps: null, done: true });
      return;
    }
    const cached = capsCache.get(driverKey);
    if (cached) {
      setState({ key: driverKey, caps: cached, done: true });
      return;
    }
    setState({ key: driverKey, caps: null, done: false });
    let live = true;
    api
      .driverCapabilities(driverKey)
      .then((c) => {
        capsCache.set(driverKey, c);
        if (live) setState({ key: driverKey, caps: c, done: true });
      })
      // A missing driver is not an error the user can act on here — the
      // dialog's own actions report it when they are actually invoked.
      .catch(() => {
        if (live) setState({ key: driverKey, caps: null, done: true });
      });
    return () => {
      live = false;
    };
  }, [driverKey]);

  // Until the effect catches up with a new key, answer from the cache or say
  // "loading" — never the previous key's capabilities.
  if (state.key !== driverKey) {
    return { caps: cachedNow, loading: !!driverKey && cachedNow === null };
  }
  return { caps: state.caps, loading: !state.done };
}
