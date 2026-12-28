import { useEffect, useRef, useState } from "react";
import {
  RadioTower,
  Search,
  DownloadCloud,
  Upload,
  CheckCircle2,
  XCircle,
  ShieldCheck,
  AlertTriangle,
  Usb,
  Undo2,
  MemoryStick,
  Ear,
  Image as ImageIcon,
} from "lucide-react";
import { api } from "../../lib/api";
import type {
  DownloadResult,
  ExportPreview,
  MemoryCard,
  CodeplugProgramReport,
  RadioIdent,
  SettingsWriteReport,
  CallsignDbReport,
  CardSettingsWritten,
} from "../../lib/types";
import { FooterClose, Modal } from "../overlays";
import { OperatorStepBox } from "../OperatorStepBox";
import { ExperimentalWriteNotice } from "../Verification";
import { PortSelect, usePortChoice } from "../radioPort";
import { WarningList } from "./ReportWarnings";
import { Button, Spinner } from "../ui";
import { DmrUserPicker, useDmrUserPick } from "./DmrUserPicker";
import { PayloadPicker, type Payload, type PayloadOption } from "./PayloadPicker";
import {
  driverKeyOf,
  isProgrammable,
  mediaWriteFor,
  useDriverCapabilities,
  type ProgramDialogProps,
  usbPortFor,
  profileWriteBlocked,
  savedSettingsEmpty,
} from "../../lib/radioProgramming";

// Shown on every exit the dialog refuses while a radio operation is running —
// the ✕ and the footer Close both.
const LOCKED_HINT =
  "Closing now would hide the write, not stop it — the radio is still being written to.";

/**
 * The generic, capability-driven program dialog — the default any radio gets
 * (Chunk 3.7), and what every radio but the AnyTones uses.
 *
 * Read: identify + download a full backup image. Write: `program_radio`
 * always downloads + backs up the radio first, then writes only the channel +
 * name regions and reads them back to verify. Settings/aux memory are
 * round-tripped untouched.
 *
 * Some radios are programmed by writing a file onto their own memory card
 * rather than over a cable (`mediaWriteFor`). That is still programming, so it
 * appears here as a "Write to SD card…" action; a radio with no cable path at
 * all simply gets no port picker and no cable actions.
 *
 * It names no radio: the driver comes from `model.driver_key`, the offered
 * actions from that driver's capability flags, and the media path from the
 * `export_format` map, so registering a new driver is enough to make this
 * dialog work for it.
 */
export function ProgramRadioDialog({
  open,
  onClose,
  codeplugId,
  codeplugName,
  model,
  profileId,
}: ProgramDialogProps) {
  const driverKey = driverKeyOf(model);
  const caps = useDriverCapabilities(driverKey || null);
  const modelName = model?.display_name ?? "this radio";
  // How this radio takes a codeplug from removable media, if it does.
  const media = mediaWriteFor(model);
  // Programmable at all? Export-only models (no driver) get the "not
  // supported" message instead of buttons that would fail at the port.
  const isSupported = isProgrammable(model) || media != null;
  // Anything that actually talks over the port. `program_codeplug` writes from
  // the database, `program_image` clones whole images, `write_channels` is the
  // channel-only path; a driver with none of them has no cable path at all.
  const cableCapable =
    caps != null &&
    (caps.program_image || caps.program_codeplug || caps.write_channels);
  // Only media radios can lack a cable path, so gate on `media` first: that
  // way the cable UI never flashes on for a radio that will hide it once the
  // capabilities land, and a normal radio never waits on them.
  const showCable = isProgrammable(model) && (media == null || cableCapable);
  // ⚠ `showCable` says a PORT section belongs here; it does NOT say anything
  // may be written. Every registered driver implements `identify`, so a cable
  // radio always earns the port picker — but the write affordances have to ask
  // `cableCapable` separately.
  //
  // The two were one flag until the TM-D710 (#113): the first driver registered
  // with a cable modality and NO capability trait, deliberately, because
  // nothing had been written to that radio yet. `media == null` was standing in
  // for "has a cable path", which had been true of every non-media radio until
  // then — so seeding the model turned "Program radio" into a button that
  // confirmed a destructive write and then failed at the backend with "cannot
  // be programmed over the cable". Same shape as #65: the gate existed, the
  // button just never consulted it.
  const canWriteOverCable = showCable && cableCapable;
  // The Profile payload: the driver writes settings on its own (SettingsWriter).
  const canWriteProfileOverCable = showCable && caps?.write_settings === true;
  // Its card counterpart: the radio's own card file takes the profile's
  // settings with the memories left as they are.
  const canWriteProfileToCard = media != null && caps?.write_card_settings === true;
  const canWriteProfile = canWriteProfileOverCable || canWriteProfileToCard;
  // The User DB payload: the radio keeps a caller-ID database of its own,
  // written from the DMR Contacts library (the MD-380 on md380tools firmware).
  const canWriteUserDb = showCable && caps?.write_callsign_db === true;
  // Cable or card — anything at all that ends with a codeplug on the radio.
  const canWriteAnything = canWriteOverCable || media != null;
  const [preview, setPreview] = useState<ExportPreview | null>(null);
  const [busy, setBusy] = useState<
    null | "identify" | "download" | "program" | "restore" | "picture" | "media" | "settings" | "userdb"
  >(null);
  // What the write sends: the codeplug's channels, or the profile's settings.
  // The same choice the AnyTone dialog offers, for every radio that takes its
  // settings on their own, over the cable or on its card — so no radio's settings live only in the
  // profile editor while its channels live here.
  const [payload, setPayload] = useState<Payload>("channels");
  const [settingsResult, setSettingsResult] = useState<SettingsWriteReport | null>(null);
  const [callsignResult, setCallsignResult] = useState<CallsignDbReport | null>(null);
  const profileMode = canWriteProfile && payload === "profile";
  const userDbMode = canWriteUserDb && payload === "userdb";
  const channelsMode = !profileMode && !userDbMode;
  const dbPick = useDmrUserPick(open, userDbMode);
  // Channel set: also fill the codeplug's spare contacts with library users —
  // on a stock MD-380 its contact list is the only caller ID there is. Capped
  // at the radio's 1000; the talkgroups come first and the planner drops (and
  // reports) whatever does not fit after them.
  const contactCapacity = showCable ? (caps?.codeplug_contact_capacity ?? null) : null;
  const canFillContacts = contactCapacity != null;
  const [fillContacts, setFillContacts] = useState(false);
  // The contacts the codeplug's own talkgroups take, from the programmer's
  // preview, so the cap and the confirm quote the users that will really fit.
  const [talkgroupContacts, setTalkgroupContacts] = useState<number | null>(null);
  useEffect(() => {
    if (!open || !canFillContacts) return;
    setTalkgroupContacts(null);
    api
      .programAnytonePreview(codeplugId)
      .then((p) => setTalkgroupContacts(p.contacts))
      .catch(() => setTalkgroupContacts(0));
  }, [open, canFillContacts, codeplugId]);
  const contactRoom =
    contactCapacity == null ? 0 : Math.max(0, contactCapacity - (talkgroupContacts ?? 0));
  const fillPick = useDmrUserPick(
    open,
    canFillContacts && channelsMode && fillContacts && talkgroupContacts != null,
    contactRoom,
  );
  // The Profile payload writes the SAVED profile, so the profile page's rule
  // applies here too (`profileWriteBlocked`): a never-saved or empty profile
  // has nothing to send, and must not open a radio session to change nothing.
  // Unsaved edits live in the profile editor, out of this dialog's sight; the
  // explanation below says it is the saved profile that goes out.
  const [profileBlocked, setProfileBlocked] = useState<string | null>(null);
  useEffect(() => {
    if (!profileMode || profileId == null) {
      setProfileBlocked(null);
      return;
    }
    api
      .getRadioProfile(profileId)
      .then((p) =>
        setProfileBlocked(
          profileWriteBlocked(
            {
              neverSaved: !p.non_channel_settings,
              dirty: false,
              nothingSet: savedSettingsEmpty(p.non_channel_settings),
            },
            canWriteProfileOverCable ? "radio" : "card",
          ),
        ),
      )
      .catch(() => setProfileBlocked(null));
  }, [profileMode, profileId, canWriteProfileOverCable]);
  const [ident, setIdent] = useState<RadioIdent | null>(null);
  const [download, setDownload] = useState<DownloadResult | null>(null);
  const [program, setProgram] = useState<CodeplugProgramReport | null>(null);
  const [confirming, setConfirming] = useState(false);
  const [mediaWritten, setMediaWritten] = useState<{
    count: number;
    path: string;
    /// The file took the profile's settings along with the channels.
    withSettings: boolean;
  } | null>(null);
  const [cardSettings, setCardSettings] = useState<CardSettingsWritten | null>(null);
  const [cards, setCards] = useState<MemoryCard[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  // What came of the last operation is at the end of the body, under lists that
  // may fill it: bring it into view, or a finished or failed write looks like
  // nothing happened.
  const results = useRef<HTMLDivElement>(null);
  const hasResult =
    [error, ident, download, program, settingsResult, callsignResult, mediaWritten, cardSettings].some(
      (r) => r !== null,
    );
  useEffect(() => {
    if (busy === null && hasResult) results.current?.scrollIntoView({ block: "start" });
  }, [busy, hasResult]);

  // A radio that IS the USB device (the MD-380) has no port to pick. The
  // driver finds it by id; the token still keys the backend's one-operation-
  // at-a-time lock.
  const usbDirect = caps?.usb_direct === true;
  const choice = usePortChoice(usbDirect && driverKey ? usbPortFor(driverKey) : null, setError);
  const { port } = choice;

  useEffect(() => {
    if (!open) return;
    setIdent(null);
    setDownload(null);
    setProgram(null);
    setPayload("channels");
    setSettingsResult(null);
    setCallsignResult(null);
    setFillContacts(false);
    setConfirming(false);
    setMediaWritten(null);
    setCardSettings(null);
    setError(null);
    setBusy(null);
    setCards(null);
    choice.refresh();
    if (media) {
      api
        .findMemoryCards(model?.export_format ?? "")
        .then(setCards)
        .catch(() => setCards([]));
    }
    if (isSupported) {
      api.exportPreview(codeplugId).then(setPreview).catch(() => setPreview(null));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const run = async (
    kind: "identify" | "download" | "program" | "restore" | "picture" | "media" | "settings" | "userdb",
    fn: () => Promise<void>,
  ) => {
    setError(null);
    // A settings result belongs to the Profile write that produced it. Any
    // other action leaves it stale — and a green "verified ✓" above a failed
    // program is the worst kind of stale — so every other run clears it.
    if (kind !== "settings") setSettingsResult(null);
    if (kind !== "userdb") setCallsignResult(null);
    // A card takes the channels or the settings per write, so the last one's
    // result goes with it.
    setMediaWritten(null);
    setCardSettings(null);
    setBusy(kind);
    try {
      await fn();
    } catch (e) {
      setError(typeof e === "string" ? e : String(e));
    } finally {
      setBusy(null);
    }
  };

  const doIdentify = () =>
    run("identify", async () => {
      setDownload(null);
      setProgram(null);
      setIdent(await api.identifyRadio(driverKey, port));
    });

  const doDownload = () =>
    run("download", async () => {
      setProgram(null);
      setDownload(await api.downloadImage(driverKey, port));
    });

  const doWriteSettings = () =>
    run("settings", async () => {
      setConfirming(false);
      setDownload(null);
      setIdent(null);
      setProgram(null);
      if (profileId == null) {
        throw "This codeplug has no radio profile — attach one under Codeplugs first.";
      }
      setSettingsResult(await api.writeRadioSettings(port, profileId));
    });

  const doWriteUserDb = () =>
    run("userdb", async () => {
      setConfirming(false);
      setDownload(null);
      setIdent(null);
      setProgram(null);
      setCallsignResult(
        await api.writeCallsignDb(codeplugId, port, dbPick.maxCount, dbPick.priority),
      );
    });

  const filling = canFillContacts && fillContacts;
  const doProgram = () =>
    run("program", async () => {
      setConfirming(false);
      setDownload(null);
      setIdent(null);
      // A failed write must not leave the last one's "verified" on screen.
      setProgram(null);
      setProgram(
        await api.programRadio(
          codeplugId,
          port,
          filling ? { max_count: fillPick.maxCount, priority_countries: fillPick.priority } : null,
        ),
      );
    });

  /// Patch the codeplug — or, for the Profile payload, only the profile's
  /// settings — into the file the radio reads off its own memory card.
  /// The picker runs before `run` so cancelling it is not an error and leaves
  /// no spinner behind.
  const doMediaWrite = async (target?: string) => {
    if (!media) return;
    let path = target;
    if (!path) {
      const { open: pick } = await import("@tauri-apps/plugin-dialog");
      const picked = await pick({
        title: media.pickTitle,
        multiple: false,
        directory: false,
        // Open ON the card when one was found, so picking a file by hand still
        // does not mean navigating to it.
        defaultPath: cards?.[0]?.path,
        filters: [{ name: media.filterName, extensions: media.extensions }],
      });
      if (typeof picked !== "string") return;
      path = picked;
    }
    const to = path;
    await run("media", async () => {
      if (profileMode) {
        if (profileId == null) {
          throw "This codeplug has no radio profile — attach one under Codeplugs first.";
        }
        setCardSettings(await api.writeCardSettings(profileId, to));
        return;
      }
      // Report the path the exporter WROTE, not the one we asked it to write:
      // handed a card folder it creates the file and names it, and that name is
      // what the operator has to find on the radio's own Load screen.
      const profile = profileId == null ? null : await api.getRadioProfile(profileId);
      const written = await api.generateCodeplug(codeplugId, to);
      setMediaWritten({
        count: written.channels,
        path: written.path,
        // An empty profile writes none, and a memory CSV has nowhere to put them.
        withSettings:
          !savedSettingsEmpty(profile?.non_channel_settings) &&
          !written.path.toLowerCase().endsWith(".csv"),
      });
      // Settings left out of the file because they are outside the range the
      // schema declares — the card was still written (#87).
      if (written.note) {
        const { toast } = await import("sonner");
        toast.warning(written.note, { duration: 12000 });
      }
    });
  };

  const doRestore = async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const defaultPath = await api.backupsDir().catch(() => undefined);
    const picked = await open({
      title: "Choose a backup .img to restore",
      multiple: false,
      defaultPath,
      filters: [{ name: "Radio backup image", extensions: ["img"] }],
    });
    if (typeof picked !== "string") return;
    await run("restore", async () => {
      setConfirming(false);
      setDownload(null);
      setProgram(null);
      setIdent(null);
      const res = await api.restoreImage(driverKey, port, picked);
      const { toast } = await import("sonner");
      toast.success(
        `Restored ${res.bytes.toLocaleString()} bytes to the radio. Power-cycle it to check.`,
      );
    });
  };

  const doStartupPicture = async () => {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({
      title: "Choose a startup picture",
      multiple: false,
      filters: [{ name: "PNG picture", extensions: ["png"] }],
    });
    if (typeof picked !== "string") return;
    await run("picture", async () => {
      setConfirming(false);
      setDownload(null);
      setProgram(null);
      setIdent(null);
      const backup = await api.writeStartupPicture(driverKey, port, picked);
      const { toast } = await import("sonner");
      toast.success(
        `Startup picture written and verified. Switch the radio off and on to see it. Backup: ${backup}`,
        { duration: 12000 },
      );
    });
  };

  // Radios whose zones are fixed memory blocks (the BT-9000) get one channel
  // list per zone, and a channel that is in two lists is programmed in each —
  // so the memories written is the zone map's total, not the deduped
  // `included_count`. Empty for every other model, which keeps `writeCount`
  // exactly what it was.
  // ⚠ `fixed_zones`, not `zones.length > 0`. A fixed-zone radio whose channel
  // lists were ALL refused has no zones either, and falling back to
  // `included_count` there quoted a channel count for a write that would have
  // placed nothing and blanked the radio. The backend refuses that write; this
  // stops the dialog describing it in the first place.
  const zoned = preview?.fixed_zones ?? false;
  const zones = preview?.zones ?? [];
  const zoneNotes = preview?.zone_notes ?? [];
  const zoneTotal = zones.reduce((n, z) => n + z.channels, 0);
  const writeCount = zoned ? zoneTotal : (preview?.included_count ?? 0);
  // ⚠ From the MODEL, not a constant. This was hard-coded to 128 for the UV-5R
  // and TD-H3, and this is the GENERIC dialog — the TH-D72 holds 1000, so the
  // confirm for a destructive write quoted a number that was simply wrong for
  // it. Falling back to the write count says "clears nothing extra" rather than
  // inventing a figure for a model that declares none.
  const clearCount = Math.max(0, (model?.memory_channels ?? writeCount) - writeCount);
  const skipped = (preview?.rows ?? []).filter((r) => !r.included);
  // Programmed, but the radio cannot transmit there — a memory the operator can
  // only listen on. Worth saying out loud before the write, not after.
  const receiveOnly = (preview?.rows ?? []).filter(
    (r) => r.included && r.receive_only,
  );

  // Why the card write cannot run in the mode chosen, for both card buttons.
  const mediaBlocked = profileMode
    ? profileId == null
      ? "Attach a radio profile to this codeplug first"
      : profileBlocked
    : writeCount === 0
      ? "This codeplug has no channels to program"
      : null;

  // Which writes take the settings along. A card file always does; the cable only
  // when the driver says so, and a radio with both has to say which is which.
  const cableWithSettings = caps?.programs_settings === true;
  const channelsDetail =
    media != null && canWriteOverCable && !cableWithSettings
      ? "This codeplug's channels — full replace. The card write includes the profile's settings; the cable write leaves the radio's settings alone."
      : cableWithSettings || media != null
        ? "This codeplug's channels, with the profile's settings — full replace."
        : "This codeplug's channels — full replace; the radio's settings are left alone.";
  // On a card radio one file carries both, and "Channel set | Profile" read as
  // either/or — as if the settings could not go along (ID-52, 2026-12-25). The
  // combined name is used only when EVERY write this dialog offers takes them.
  const channelsLabel =
    media != null && (!canWriteOverCable || cableWithSettings)
      ? "Channels + settings"
      : "Channel set";
  const profileLabel = media != null ? "Settings only" : "Profile";
  const payloads: PayloadOption[] = [
    {
      id: "channels",
      label: channelsLabel,
      detail: channelsDetail,
    },
  ];
  if (canWriteUserDb) {
    payloads.push({
      id: "userdb",
      label: "User DB",
      detail: "Caller-ID database from your DMR Contacts library — channels untouched.",
    });
  }
  if (canWriteProfile) {
    payloads.push({
      id: "profile",
      label: profileLabel,
      detail: "Radio menu settings from the profile — channels untouched.",
    });
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={`Program Radio — ${codeplugName}`}
      width="max-w-2xl"
      footer={
        // ⚠ Pinned, NOT in the scrolling body. These used to sit at the
        // bottom of the body, so a codeplug with long receive-only and
        // skipped lists pushed them below the fold — and pressing "Program
        // radio" then revealed the confirm step further down still, so the
        // write button had to be found by scrolling. Tim hit that on a
        // TH-D72. The buttons an operator must reach at any moment, and the
        // confirm that answers them, belong in the footer.
        <>
              {/* An experimental radio: said above every write button, in every
                  mode, before the operator reaches any of them. */}
              <ExperimentalWriteNotice driverKey={driverKey} className="mb-3" />

              {/* What to do at the radio, mid-session. Pinned: while it is up it
                  is the only thing that moves the session on, and a long
                  receive-only list pushed it, and its Continue, below the fold. */}
              <OperatorStepBox active={busy !== null} className="mb-3" />

              {/* Confirm a user DB write (the User DB payload) */}
              {confirming && userDbMode && (
                <div className="mb-3 rounded-md border border-amber-300 bg-amber-50 p-3 text-xs dark:border-amber-900/50 dark:bg-amber-950/40">
                  <div className="mb-2 flex items-center gap-1.5 font-semibold text-amber-800 dark:text-amber-300">
                    <AlertTriangle size={14} /> Confirm user database write to {modelName}
                  </div>
                  <p className="text-amber-800 dark:text-amber-200">
                    This replaces the radio&rsquo;s caller-ID database with{" "}
                    <strong>{(dbPick.preview?.will_export ?? 0).toLocaleString()}</strong>{" "}
                    users from your DMR Contacts library, then reads it back to check it.
                    Channels, contacts and settings are not touched. No backup is taken:
                    the database is rebuilt from the library, so there is nothing in it
                    to lose. A large database takes several minutes — keep the radio
                    connected until it finishes.
                  </p>
                  <div className="mt-3 flex justify-end gap-2">
                    <Button variant="ghost" onClick={() => setConfirming(false)}>
                      Cancel
                    </Button>
                    <Button variant="primary" onClick={doWriteUserDb}>
                      <Upload size={14} /> Write user DB
                    </Button>
                  </div>
                </div>
              )}

              {/* Confirm a settings write (the Profile payload) */}
              {confirming && profileMode && (
                <div className="mb-3 rounded-md border border-amber-300 bg-amber-50 p-3 text-xs dark:border-amber-900/50 dark:bg-amber-950/40">
                  <div className="mb-2 flex items-center gap-1.5 font-semibold text-amber-800 dark:text-amber-300">
                    <AlertTriangle size={14} /> Confirm settings write to {modelName}
                  </div>
                  <p className="text-amber-800 dark:text-amber-200">
                    This writes the radio profile&rsquo;s saved settings to the radio.
                    Channels, zones and contacts are not touched. A backup is saved
                    first.
                    {caps?.after_write && <strong> {caps.after_write}</strong>}
                  </p>
                  <div className="mt-3 flex justify-end gap-2">
                    <Button variant="ghost" onClick={() => setConfirming(false)}>
                      Cancel
                    </Button>
                    <Button variant="primary" onClick={doWriteSettings}>
                      <Upload size={14} /> Write settings
                    </Button>
                  </div>
                </div>
              )}

              {/* Confirm write */}
              {confirming && channelsMode && (
                <div className="mb-3 rounded-md border border-amber-300 bg-amber-50 p-3 text-xs dark:border-amber-900/50 dark:bg-amber-950/40">
                  <div className="mb-2 flex items-center gap-1.5 font-semibold text-amber-800 dark:text-amber-300">
                    <AlertTriangle size={14} /> Confirm write to {modelName}
                  </div>
                  <p className="text-amber-800 dark:text-amber-200">
                    This will write <strong>{writeCount}</strong> channel
                    {writeCount === 1 ? "" : "s"}{" "}
                    {/* Not "slots 1–N" on a fixed-zone radio: each list starts
                        at its own zone, so 5 channels in two lists land in
                        memories 1–3 and 100–101. The deliberate gaps are the
                        whole point of the layout, and this is the sentence
                        somebody reads before a destructive write. */}
                    {zones.length > 0
                      ? `into ${zones.length} zone${zones.length === 1 ? "" : "s"}`
                      : `to slots 1–${writeCount}`}{" "}
                    {caps?.clears_unused_slots === false ? (
                      <>
                        and <strong>leave the other {clearCount}</strong> memor
                        {clearCount === 1 ? "y" : "ies"} as the radio holds them — {modelName}{" "}
                        cannot erase a memory over the cable, so any it still holds are named
                        afterwards. A full backup is saved first.
                      </>
                    ) : (
                      <>
                        and <strong>clear the remaining {clearCount}</strong> memor
                        {clearCount === 1 ? "y" : "ies"} so the radio matches “
                        {codeplugName}”. A full backup is saved first.
                      </>
                    )}
                  </p>

                  {filling && (
                    <p className="mt-2 text-amber-800 dark:text-amber-200">
                      The spare contacts are filled with up to{" "}
                      <strong>{(fillPick.preview?.will_export ?? 0).toLocaleString()}</strong>{" "}
                      DMR users after this codeplug&rsquo;s talkgroups, replacing the
                      contacts the radio has now.
                    </p>
                  )}

                  {(skipped.length > 0 || receiveOnly.length > 0) && (
                    <p className="mt-2 text-amber-800 dark:text-amber-200">
                      {[
                        skipped.length > 0 &&
                          `${skipped.length} channel${skipped.length === 1 ? " is" : "s are"} being skipped`,
                        receiveOnly.length > 0 &&
                          `${receiveOnly.length} ${receiveOnly.length === 1 ? "is" : "are"} receive-only`,
                      ]
                        .filter(Boolean)
                        .join(" and ")}{" "}
                      — listed above.
                    </p>
                  )}

                  <div className="mt-3 flex justify-end gap-2">
                    <Button variant="ghost" onClick={() => setConfirming(false)}>
                      Cancel
                    </Button>
                    <Button variant="primary" onClick={doProgram}>
                      <Upload size={14} /> Write to radio
                    </Button>
                  </div>
                </div>
              )}
              {/* Actions */}
              <div className="flex flex-wrap items-center gap-2">
                {/* Gated exactly like the ✕: the overlay cannot reach a button
                    the dialog draws itself, and this one stayed live through a
                    write. (#65)

                    ⚠ In the FOOTER, not the body. Left in the scrolling content
                    it became a SECOND stacked bar under the pinned actions, and
                    Close turned into the one control that scrolled away. Here
                    it also keeps the footer from ever being empty, so a model
                    with no driver does not get a blank bar. */}
                <FooterClose
                  onClose={onClose}
                  dismissible={busy === null}
                  lockedHint={LOCKED_HINT}
                />
                {showCable && (
                <Button onClick={doIdentify} disabled={!port || busy !== null}>
                  {busy === "identify" ? <Spinner className="h-3.5 w-3.5" /> : <Search size={14} />}
                  Identify
                </Button>
                )}
                {/* Backup/restore are whole-image operations, so they exist only
                    on clone radios. A driver that programs from the database
                    (the AnyTone) takes its own backups inside the program run.
                    The two are separate capabilities: taking a backup does not
                    mean the driver can put one back, and this button used to
                    appear for any clone radio while the command behind it spoke
                    UV-5R only. */}
                {showCable && caps?.download_image && (
                  <Button onClick={doDownload} disabled={!port || busy !== null}>
                    {busy === "download" ? <Spinner className="h-3.5 w-3.5" /> : <DownloadCloud size={14} />}
                    Download backup
                  </Button>
                )}
                {showCable && caps?.restore_image && (
                  <Button
                    onClick={doRestore}
                    disabled={!port || busy !== null}
                    title="Flash a previously-saved backup .img back to the radio"
                  >
                    {busy === "restore" ? <Spinner className="h-3.5 w-3.5" /> : <Undo2 size={14} />}
                    Restore backup…
                  </Button>
                )}
                {showCable && caps?.startup_picture && (
                  <Button
                    onClick={doStartupPicture}
                    disabled={!port || busy !== null}
                    title="Show a 240 × 180 PNG of yours while the radio starts. A backup is saved first; channels are not touched."
                  >
                    {busy === "picture" ? <Spinner className="h-3.5 w-3.5" /> : <ImageIcon size={14} />}
                    Startup picture…
                  </Button>
                )}
                <div className="ml-auto flex flex-wrap items-center gap-2">
                  {media && (
                    <>
                      {/* One detected card is the whole point: write to it
                          directly. Browse stays available for the awkward cases
                          (card copied to disk, several radios, no card yet). */}
                      {cards?.length === 1 && (
                        <Button
                          variant="primary"
                          onClick={() => doMediaWrite(cards[0].path)}
                          disabled={busy !== null || mediaBlocked !== null}
                          title={mediaBlocked ?? cards[0].path}
                        >
                          {busy === "media" ? (
                            <Spinner className="h-3.5 w-3.5" />
                          ) : (
                            <MemoryStick size={14} />
                          )}
                          {profileMode ? "Write settings to" : "Write to"} “{cards[0].volume}”
                        </Button>
                      )}
                      <Button
                        variant={
                          showCable || cards?.length === 1 ? undefined : "primary"
                        }
                        onClick={() => doMediaWrite()}
                        disabled={busy !== null || mediaBlocked !== null}
                        title={
                          mediaBlocked ??
                          (profileMode
                            ? "Patch the profile’s settings into the file on the radio’s memory card"
                            : "Patch this codeplug into the backup file on the radio’s memory card")
                        }
                      >
                        {busy === "media" && cards?.length !== 1 ? (
                          <Spinner className="h-3.5 w-3.5" />
                        ) : (
                          <MemoryStick size={14} />
                        )}
                        {cards?.length === 1 ? "Choose a file…" : media.action}
                      </Button>
                    </>
                  )}
                  {profileMode && canWriteProfileOverCable && (
                    <Button
                      variant="primary"
                      onClick={() => setConfirming(true)}
                      disabled={!port || busy !== null || profileId == null || profileBlocked !== null}
                      title={
                        profileId == null
                          ? "Attach a radio profile to this codeplug first"
                          : (profileBlocked ?? undefined)
                      }
                    >
                      {busy === "settings" ? <Spinner className="h-3.5 w-3.5" /> : <Upload size={14} />}
                      Write settings
                    </Button>
                  )}
                  {userDbMode && (
                    <Button
                      variant="primary"
                      onClick={() => setConfirming(true)}
                      disabled={
                        !port || busy !== null || !dbPick.preview || dbPick.preview.will_export === 0
                      }
                      title={
                        dbPick.preview?.will_export === 0
                          ? "No DMR users to write — refresh the DMR Contacts library"
                          : undefined
                      }
                    >
                      {busy === "userdb" ? <Spinner className="h-3.5 w-3.5" /> : <Upload size={14} />}
                      Write user DB
                    </Button>
                  )}
                  {canWriteOverCable && channelsMode && (
                    <Button
                      variant="primary"
                      onClick={() => setConfirming(true)}
                      disabled={
                        !port ||
                        busy !== null ||
                        writeCount === 0 ||
                        (filling && (!fillPick.preview || fillPick.preview.will_export === 0))
                      }
                      title={writeCount === 0 ? "This codeplug has no channels to program" : undefined}
                    >
                      {busy === "program" ? <Spinner className="h-3.5 w-3.5" /> : <Upload size={14} />}
                      Program radio
                    </Button>
                  )}
                </div>
              </div>

        </>
      }
      // A radio operation is in flight. The Tauri command runs to completion
      // whatever this dialog does, so dismissing it would leave the radio being
      // written while the operator looks at an ordinary page — no spinner, no
      // "keep the radio on", no backup path. (#65)
      dismissible={busy === null}
      lockedHint={LOCKED_HINT}
    >
      <div className="flex flex-col">
        {!isSupported ? (
          <div className="px-5 py-10 text-center">
            <RadioTower size={32} className="mx-auto mb-2 text-slate-400" />
            <p className="text-sm font-medium text-slate-700 dark:text-slate-200">
              Direct programming isn’t available for {modelName}.
            </p>
            <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
              No cable driver is compiled in for this model. Use the Export
              button and program it in CHIRP instead.
            </p>
          </div>
        ) : (
          <>
            {/* Safety banner. Gated on the WRITE capability, not on
                `showCable`: promising a backup-then-write-then-verify run for a
                radio that cannot be written is worse than saying nothing. */}
            {canWriteOverCable && channelsMode && (
              <div className="flex items-start gap-2 border-b border-sky-200 bg-sky-50 px-5 py-2.5 text-xs text-sky-800 dark:border-sky-900/50 dark:bg-sky-950/40 dark:text-sky-300">
                <ShieldCheck size={15} className="mt-px shrink-0" />
                <span>
                  Programming <strong>downloads a full backup first</strong>, then
                  writes the channels and names
                  {caps?.programs_settings
                    ? " and your profile’s radio settings"
                    : ""}
                  , and reads the channels back to verify.{" "}
                  {caps?.programs_settings
                    ? "Only the values your profile defines change — everything else is written back as it was read."
                    : "Everything else on the radio is left as it is."}
                  {caps?.programs_settings === false && caps?.write_settings && (
                    <>
                      {" "}
                      This radio’s settings are written separately — choose{" "}
                      <strong>{profileLabel}</strong> below.
                    </>
                  )}
                  {caps?.after_write && (
                    <>
                      {" "}
                      <strong>{caps.after_write}</strong>
                    </>
                  )}
                </span>
              </div>
            )}

            {media && (
              <div className="flex items-start gap-2 border-b border-sky-200 bg-sky-50 px-5 py-2.5 text-xs text-sky-800 dark:border-sky-900/50 dark:bg-sky-950/40 dark:text-sky-300">
                <MemoryStick size={15} className="mt-px shrink-0" />
                <span>
                  {cards?.length === 1 ? (
                    <>
                      <strong>
                        Found the radio’s card mounted as “{cards[0].volume}”.
                      </strong>{" "}
                      {media.found}{" "}
                    </>
                  ) : (
                    <strong>{media.before} </strong>
                  )}
                  {profileMode
                    ? "Only the settings this profile sets are changed; the memories already in the file stay as they are."
                    : media.preserves}
                </span>
              </div>
            )}

            {/* Payload picker, for any radio whose driver writes settings, or a
                caller-ID database, on its own. */}
            {payloads.length > 1 && (
              <PayloadPicker
                options={payloads}
                value={payload}
                disabled={busy !== null}
                onChange={(id) => {
                  setPayload(id);
                  setConfirming(false);
                }}
              />
            )}

            {userDbMode && (
              <div className="mx-5 mt-3 flex flex-col gap-3">
                <div className="rounded-md border border-slate-200 p-3 text-xs text-slate-600 dark:border-slate-700 dark:text-slate-300">
                  Writes a caller-ID database from your local{" "}
                  <strong>DMR Contacts</strong> library to the {modelName}, so an
                  incoming call shows the operator&rsquo;s callsign, name and location.
                  Choose a size cap and a country/continent priority — the
                  highest-priority users fill the space first. Refresh the library from
                  the DMR Contacts page if it looks empty.
                  {caps?.callsign_db_requirement && (
                    <span className="mt-1 block text-amber-700 dark:text-amber-400">
                      {caps.callsign_db_requirement}
                    </span>
                  )}
                </div>
                <DmrUserPicker
                  pick={dbPick}
                  maxLabel="Max users (blank = as many as fit)"
                  maxPlaceholder="e.g. 50000 — a full database takes several minutes to write"
                  noun="users"
                />
              </div>
            )}

            {canFillContacts && channelsMode && (
              <div className="mx-5 mt-3 flex flex-col gap-3 rounded-md border border-slate-200 p-3 text-xs text-slate-600 dark:border-slate-700 dark:text-slate-300">
                <label className="flex items-start gap-2">
                  <input
                    type="checkbox"
                    className="mt-0.5"
                    checked={fillContacts}
                    disabled={busy !== null}
                    onChange={(e) => {
                      setFillContacts(e.target.checked);
                      setConfirming(false);
                    }}
                  />
                  <span>
                    <strong>Fill spare contacts with DMR users</strong> — the {modelName}
                    &rsquo;s contact list is its caller ID on stock firmware: a private
                    call from a user in it shows their name. This codeplug&rsquo;s
                    talkgroups come first; up to {contactCapacity?.toLocaleString()} contacts
                    in all
                    {talkgroupContacts != null &&
                      `, so room for ${contactRoom.toLocaleString()} users`}
                    .
                  </span>
                </label>
                {fillContacts && (
                  <DmrUserPicker
                    pick={fillPick}
                    maxLabel="Max users (blank = fill the list)"
                    maxPlaceholder={`up to ${contactRoom.toLocaleString()}`}
                    noun="users"
                  />
                )}
              </div>
            )}

            {profileMode && (
              <div className="mx-5 mt-3 rounded-md border border-slate-200 p-3 text-xs text-slate-600 dark:border-slate-700 dark:text-slate-300">
                Writes this profile&rsquo;s saved radio settings (the ones from{" "}
                <strong>
                  {canWriteProfileOverCable ? "Download from radio" : "Load from microSD"}
                </strong>{" "}
                in the profile editor) to the {modelName}
                {canWriteProfileToCard && (canWriteProfileOverCable ? " or its card" : "’s card")}. A setting left blank in the profile is left as the radio
                has it, and the channel set is not touched.
                {profileId == null && (
                  <strong> This codeplug has no radio profile — attach one first.</strong>
                )}
                {profileBlocked && (
                  <span className="mt-1 block text-amber-700 dark:text-amber-400">
                    {profileBlocked}
                  </span>
                )}
              </div>
            )}

            {/* No port to pick: the radio is found on the USB bus by its id. */}
            {showCable && usbDirect && (
              <div className="px-5 py-4 text-xs text-slate-600 dark:text-slate-300">
                Connect the programming cable and switch {modelName} on normally. It
                connects over USB directly; there is no port to choose.
              </div>
            )}

            {/* Port picker */}
            {showCable && !usbDirect && (
              <div className="px-5 py-4">
                <span className="mb-1 block text-[11px] font-medium uppercase tracking-wide text-slate-500 dark:text-slate-400">
                  Serial port
                </span>
                <PortSelect usbPort={null} modelLabel={modelName} choice={choice} />
                {caps?.connection_hint && (
                  <p className="mt-1.5 text-[11px] text-slate-500 dark:text-slate-400">
                    {caps.connection_hint}
                  </p>
                )}
              </div>
            )}

            {/* What this codeplug will actually do to the radio. Shown before
                the buttons, not behind a confirmation step: the SD-card path
                writes as soon as you click, so a "3 DMR channels are being
                dropped" warning that only appears in the cable confirmation
                never reaches half the radios. */}
            {preview && channelsMode && (
              <div className={`space-y-2 px-5 ${showCable ? "" : "pt-4"}`}>
                <div className="text-xs text-slate-600 dark:text-slate-300">
                  {/* The breakdown below is worth showing even for a radio
                      nothing can be written to — it is the codeplug's FIT
                      against this model, and the receive-only count is the
                      part an operator most needs before buying a cable. Only
                      the verb has to change: "Programming 62 channels" is a
                      promise, and this dialog cannot keep it. */}
                  {canWriteAnything ? "Programming " : "This codeplug holds "}
                  <strong>{writeCount}</strong> channel
                  {writeCount === 1 ? "" : "s"}
                  {canWriteAnything ? " into " : " for "}
                  {modelName}
                  {receiveOnly.length > 0 && (
                    <>
                      {" "}
                      · <strong>{receiveOnly.length}</strong> receive-only
                    </>
                  )}
                  {skipped.length > 0 && (
                    <>
                      {" "}
                      · <strong>{skipped.length}</strong> skipped
                    </>
                  )}
                  {zones.length > 0 && (
                    <>
                      {" "}
                      · <strong>{zones.length}</strong> zone
                      {zones.length === 1 ? "" : "s"}
                    </>
                  )}
                </div>

                {/* The zone map. Not decoration: most of these radios store no
                    zone names, so after the write the radio can only tell the
                    operator "zone 2" — this is the only place that says zone 2
                    is their GMRS list. */}
                {zones.length > 0 && (
                  <div className="rounded-md border border-slate-200 dark:border-slate-700">
                    <div className="border-b border-slate-200 px-3 py-1.5 text-[10px] font-medium uppercase tracking-wide text-slate-500 dark:border-slate-700 dark:text-slate-400">
                      Zones on the radio
                    </div>
                    <ul className="divide-y divide-slate-100 dark:divide-slate-800">
                      {zones.map((z) => (
                        <li
                          key={z.number}
                          className="flex items-baseline justify-between gap-3 px-3 py-1 text-[11px] text-slate-700 dark:text-slate-200"
                        >
                          <span>
                            <span className="font-mono text-slate-500 dark:text-slate-400">
                              Zone {z.number}
                            </span>{" "}
                            {z.list_name}
                            {z.stored_name && z.stored_name !== z.list_name && (
                              <span className="text-slate-500 dark:text-slate-400">
                                {" "}
                                · stored as “{z.stored_name}”
                              </span>
                            )}
                          </span>
                          <span className="shrink-0 text-slate-500 dark:text-slate-400">
                            {z.channels} channel{z.channels === 1 ? "" : "s"}
                          </span>
                        </li>
                      ))}
                    </ul>
                    <p className="border-t border-slate-200 px-3 py-1.5 text-[10px] text-slate-500 dark:border-slate-700 dark:text-slate-400">
                      {preview?.fixed_zone_name_len
                        ? `${modelName} stores these names, up to ${preview.fixed_zone_name_len} characters. Older firmware shows only the zone number.`
                        : `${modelName} names no zones of its own — it shows them by number, in this order.`}
                    </p>
                  </div>
                )}

                {zoneNotes.length > 0 && <WarningList warnings={zoneNotes} />}

                {receiveOnly.length > 0 && (
                  <ChannelNotice
                    tone="sky"
                    title={`${receiveOnly.length} channel${receiveOnly.length === 1 ? " is" : "s are"} receive-only on ${modelName}`}
                    rows={receiveOnly}
                    footer={
                      receiveOnly.every((r) => r.reason?.endsWith("does not transmit AM"))
                        ? `The ${modelName} can listen to these but cannot transmit AM, so they are programmed with no transmit frequency.`
                        : `The radio hears these but its transmitter does not reach them, so a stock ${modelName} will refuse to key up — they are programmed anyway, and a radio whose transmit range has been opened up will use them exactly as written.`
                    }
                  />
                )}

                {skipped.length > 0 && (
                  <ChannelNotice
                    tone="amber"
                    title={`${skipped.length} channel${skipped.length === 1 ? "" : "s"} will be skipped — ${modelName} cannot use ${skipped.length === 1 ? "it" : "them"}`}
                    rows={skipped}
                    footer={
                      zones.length > 0
                        ? "These are dropped and the rest of their channel list closes up behind them, inside its own zone."
                        : "These are dropped and the remaining channels close up with no gaps."
                    }
                  />
                )}
              </div>
            )}


            {/* Progress note while programming */}
            {busy === "program" && (
              <div className="mx-5 mb-4 flex items-center gap-2 rounded-md border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-600 dark:border-slate-700 dark:bg-slate-800/50 dark:text-slate-300">
                <Spinner className="h-3.5 w-3.5" />
                <span>
                  Backing up → writing channels → verifying… keep the radio on and
                  the cable connected.
                  {caps?.after_write && <strong> {caps.after_write}</strong>}
                </span>
              </div>
            )}
            {busy === "settings" && (
              <div className="mx-5 mb-4 flex items-center gap-2 rounded-md border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-600 dark:border-slate-700 dark:bg-slate-800/50 dark:text-slate-300">
                <Spinner className="h-3.5 w-3.5" />
                <span>
                  Backing up → writing settings → verifying… keep the radio on and
                  the cable connected.
                  {caps?.after_write && <strong> {caps.after_write}</strong>}
                </span>
              </div>
            )}
            {busy === "restore" && (
              <div className="mx-5 mb-4 flex items-center gap-2 rounded-md border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-600 dark:border-slate-700 dark:bg-slate-800/50 dark:text-slate-300">
                <Spinner className="h-3.5 w-3.5" />
                <span>
                  Writing the backup back to the radio… keep the radio on and the
                  cable connected.
                  {caps?.after_write && <strong> {caps.after_write}</strong>}
                </span>
              </div>
            )}
            {busy === "picture" && (
              <div className="mx-5 mb-4 flex items-center gap-2 rounded-md border border-slate-200 bg-slate-50 px-3 py-2 text-xs text-slate-600 dark:border-slate-700 dark:bg-slate-800/50 dark:text-slate-300">
                <Spinner className="h-3.5 w-3.5" />
                <span>
                  Backing up → writing the picture → verifying… keep the radio on and the
                  cable connected.
                </span>
              </div>
            )}

            {/* Status / results */}
            <div ref={results} className="px-5 pb-5 pt-3">
              {error && (
                <div className="flex items-start gap-2 rounded-md border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-600 dark:border-red-900/50 dark:bg-red-950/40 dark:text-red-300">
                  <XCircle size={14} className="mt-px shrink-0" />
                  <span className="min-w-0 whitespace-pre-wrap break-words">{error}</span>
                </div>
              )}

              {mediaWritten && media && (
                <div className="space-y-1.5 rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs text-emerald-700 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-300">
                  <div className="flex items-center gap-2">
                    <CheckCircle2 size={14} className="shrink-0" />
                    <span>
                      Wrote {mediaWritten.count} channel
                      {mediaWritten.count === 1 ? "" : "s"}
                      {mediaWritten.withSettings ? " and your profile’s settings" : ""} into{" "}
                      <span className="font-mono">
                        {mediaWritten.path.split("/").pop()}
                      </span>
                      .
                      {!mediaWritten.withSettings &&
                        " No profile settings were written."}
                    </span>
                  </div>
                  <div className="pl-6 text-emerald-800 dark:text-emerald-200">
                    {media.after}
                  </div>
                </div>
              )}

              {cardSettings && media && (
                <div className="space-y-1.5 rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs text-emerald-700 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-300">
                  <div className="flex items-center gap-2">
                    <CheckCircle2 size={14} className="shrink-0" />
                    <span>
                      Wrote {cardSettings.fields_written} setting
                      {cardSettings.fields_written === 1 ? "" : "s"} into{" "}
                      <span className="font-mono">{cardSettings.path.split(/[\\/]/).pop()}</span>
                      ; its memories are unchanged.
                    </span>
                  </div>
                  <div className="pl-6 text-emerald-800 dark:text-emerald-200">{media.after}</div>
                  {cardSettings.note && (
                    <div className="pl-6 text-amber-700 dark:text-amber-300">{cardSettings.note}</div>
                  )}
                </div>
              )}

              {ident && !download && !program && (
                <div className="flex items-center gap-2 rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs text-emerald-700 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-300">
                  <CheckCircle2 size={14} className="shrink-0" />
                  <span>
                    Radio responded ({ident.matched_magic}). Ident:{" "}
                    <span className="font-mono">{ident.ident_hex}</span>
                  </span>
                </div>
              )}

              {download && !program && (
                <ResultBlock
                  ok
                  heading={`Read ${download.image_bytes.toLocaleString()} bytes · ${download.channel_count} programmed channel${download.channel_count === 1 ? "" : "s"}`}
                  backupPath={download.backup_path}
                  backupLabel="Backup saved"
                  channels={download.channels}
                />
              )}

              {settingsResult && (
                <ResultBlock
                  ok={settingsResult.verified === true}
                  heading={
                    settingsResult.verified === true
                      ? `Wrote ${settingsResult.fields_written} setting${settingsResult.fields_written === 1 ? "" : "s"} · verified ✓`
                      : settingsResult.verified === null
                        ? `Wrote ${settingsResult.fields_written} setting${settingsResult.fields_written === 1 ? "" : "s"} — this radio cannot read back in the same session`
                        : `Wrote ${settingsResult.fields_written} setting${settingsResult.fields_written === 1 ? "" : "s"} — verification warning`
                  }
                  note={settingsResult.note ?? undefined}
                  backupPath={settingsResult.backup_path}
                  backupLabel="Pre-write backup"
                  channels={[]}
                />
              )}

              {callsignResult && (
                <div className="flex flex-col gap-1 rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs text-emerald-700 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-300">
                  <div className="flex items-center gap-2 font-medium">
                    <CheckCircle2 size={14} className="shrink-0" />
                    Wrote {callsignResult.entries_written.toLocaleString()} user
                    {callsignResult.entries_written === 1 ? "" : "s"}
                    {callsignResult.verified && " · verified ✓"}
                  </div>
                  <div className="pl-6 text-emerald-800 dark:text-emerald-200">{callsignResult.note}</div>
                </div>
              )}

              {program && (
                <ResultBlock
                  ok={program.verified === true}
                  heading={
                    (program.verified === true
                      ? `Programmed ${program.channels_written} channel${program.channels_written === 1 ? "" : "s"} · verified ✓`
                      : `Wrote ${program.channels_written} channel${program.channels_written === 1 ? "" : "s"} — verification warning`) +
                    (program.settings_written != null
                      ? ` · ${program.settings_written} setting${program.settings_written === 1 ? "" : "s"}`
                      : "") +
                    // The zone map is shown BEFORE the write; without this the
                    // result never confirmed that the zones it promised are the
                    // zones that went out. `zones_written` was set by the
                    // command layer and read by nothing on this screen.
                    (program.zones_written > 0
                      ? ` · ${program.zones_written} zone${program.zones_written === 1 ? "" : "s"}`
                      : "") +
                    (program.banks_written > 0
                      ? ` · ${program.banks_written} bank${program.banks_written === 1 ? "" : "s"}`
                      : "") +
                    (program.contacts_written > 0
                      ? ` · ${program.contacts_written} contact${program.contacts_written === 1 ? "" : "s"}`
                      : "")
                  }
                  note={program.note ?? undefined}
                  warnings={program.warnings}
                  backupPath={program.backup_path}
                  backupLabel="Pre-write backup"
                  channels={program.channels}
                />
              )}
            </div>
          </>
        )}

      </div>
    </Modal>
  );
}

/// A labelled list of channels the write is going to treat specially, with the
/// per-channel reason the backend gave. Amber warns (dropped); sky informs
/// (programmed, but listen-only).
function ChannelNotice({
  tone,
  title,
  rows,
  footer,
}: {
  tone: "amber" | "sky";
  title: string;
  rows: ExportPreview["rows"];
  footer: string;
}) {
  const palette =
    tone === "amber"
      ? {
          box: "border-amber-300/70 bg-amber-50 dark:border-amber-800/60 dark:bg-amber-950/30",
          head: "text-amber-900 dark:text-amber-200",
          body: "text-amber-800 dark:text-amber-200",
          chip: "bg-amber-200/70 dark:bg-amber-800/60",
        }
      : {
          box: "border-sky-300/70 bg-sky-50 dark:border-sky-800/60 dark:bg-sky-950/30",
          head: "text-sky-900 dark:text-sky-200",
          body: "text-sky-800 dark:text-sky-200",
          chip: "bg-sky-200/70 dark:bg-sky-800/60",
        };
  return (
    <div className={`rounded border p-2 text-xs ${palette.box}`}>
      <div className={`mb-1 flex items-center gap-1.5 font-semibold ${palette.head}`}>
        {tone === "amber" ? <AlertTriangle size={13} /> : <Ear size={13} />}
        {title}
      </div>
      <div className="max-h-32 overflow-auto">
        <ul className="space-y-0.5">
          {/* Not keyed by channel_id alone: on a DMR radio one repeater
              expands into a row per talkgroup, so several rows share an id
              (the MD-380, #42, was the first DMR radio on this dialog). */}
          {rows.map((r, i) => (
            <li
              key={`${r.channel_id}-${i}`}
              className={`flex flex-wrap items-baseline gap-x-1.5 ${palette.body}`}
            >
              <span className="font-medium">{r.name || "—"}</span>
              <span className="font-mono text-[10px]">
                {r.rx_freq.toFixed(4)} MHz
              </span>
              {r.mode && (
                <span
                  className={`rounded px-1 text-[10px] font-semibold uppercase ${palette.chip}`}
                >
                  {r.mode}
                </span>
              )}
              {r.reason && (
                <span className="text-[10px] opacity-80">— {r.reason}</span>
              )}
            </li>
          ))}
        </ul>
      </div>
      <div className={`mt-1.5 text-[10px] opacity-80 ${palette.body}`}>{footer}</div>
    </div>
  );
}

function ResultBlock({
  ok,
  heading,
  note,
  warnings,
  backupPath,
  backupLabel,
  channels,
}: {
  ok: boolean;
  heading: string;
  note?: string;
  /// Things the write did differently from what was asked — a settings value
  /// outside its schema's range and left behind, for one. The command layer
  /// fills these for every driver; only the AnyTone dialog was reading them.
  warnings?: string[];
  backupPath: string;
  backupLabel: string;
  channels: {
    index: number;
    name: string;
    rx_mhz: number;
    tone: string;
    power: string;
    shift?: string | null;
    mode?: string | null;
  }[];
}) {
  // Columns a driver does not decode stay hidden (the UV-5R reports neither).
  // On an all-mode radio the mode is what tells a USB memory from an FM one.
  const showShift = channels.some((c) => c.shift != null);
  const showMode = channels.some((c) => c.mode != null);
  return (
    <div className="space-y-3">
      <div
        className={
          ok
            ? "flex items-center gap-2 rounded-md border border-emerald-200 bg-emerald-50 px-3 py-2 text-xs text-emerald-700 dark:border-emerald-900/50 dark:bg-emerald-950/40 dark:text-emerald-300"
            : "flex items-start gap-2 rounded-md border border-amber-300 bg-amber-50 px-3 py-2 text-xs text-amber-800 dark:border-amber-900/50 dark:bg-amber-950/40 dark:text-amber-200"
        }
      >
        {ok ? (
          <CheckCircle2 size={14} className="shrink-0" />
        ) : (
          <AlertTriangle size={14} className="mt-px shrink-0" />
        )}
        <span>{heading}</span>
      </div>

      {note && (
        <p className="text-[11px] text-amber-700 dark:text-amber-300">{note}</p>
      )}

      {warnings && warnings.length > 0 && <WarningList warnings={warnings} />}

      <div className="text-[11px] text-slate-500 dark:text-slate-400">
        {backupLabel}:{" "}
        <span className="font-mono break-all text-slate-700 dark:text-slate-200">
          {backupPath}
        </span>
      </div>

      {channels.length > 0 && (
        <div>
          <div className="mb-1 flex items-center gap-1.5 text-[11px] font-medium uppercase tracking-wide text-slate-500 dark:text-slate-400">
            <Usb size={12} /> Channels on the radio ({channels.length})
          </div>
          <div className="max-h-72 overflow-auto rounded-md border border-slate-200 dark:border-slate-700">
            <table className="w-full text-left text-[11px]">
              <thead className="sticky top-0 bg-slate-100 text-[10px] uppercase tracking-wide text-slate-500 dark:bg-slate-900 dark:text-slate-400">
                <tr>
                  <th className="px-3 py-1.5 font-semibold">#</th>
                  <th className="px-3 py-1.5 font-semibold">Name</th>
                  <th className="px-3 py-1.5 font-semibold">RX (MHz)</th>
                  {showShift && <th className="px-3 py-1.5 font-semibold">Shift</th>}
                  <th className="px-3 py-1.5 font-semibold">Tone</th>
                  {showMode && <th className="px-3 py-1.5 font-semibold">Mode</th>}
                  <th className="px-3 py-1.5 font-semibold">Power</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-800">
                {channels.map((c) => (
                  <tr key={c.index} className="text-slate-700 dark:text-slate-200">
                    <td className="px-3 py-1 font-mono">{c.index}</td>
                    <td className="px-3 py-1">{c.name || "—"}</td>
                    <td className="px-3 py-1 font-mono">{c.rx_mhz.toFixed(4)}</td>
                    {showShift && <td className="px-3 py-1 font-mono">{c.shift || "—"}</td>}
                    <td className="px-3 py-1">{c.tone}</td>
                    {showMode && <td className="px-3 py-1">{c.mode || "—"}</td>}
                    <td className="px-3 py-1">{c.power}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </div>
  );
}
