import { useCallback, useEffect, useState } from "react";
import { FlaskConical } from "lucide-react";
import type { RadioModel } from "../lib/types";
import {
  mediaWriteFor,
  useDriverCapabilities,
  useDriverCapabilitiesState,
} from "../lib/radioProgramming";
import { Modal } from "./overlays";
import { Badge, Button } from "./ui";

/**
 * Two classes of radio support (Tim, 2026-11-29): **Hardware verified** (the
 * norm, so it draws nothing) and **Experimental**, a driver built from
 * published research and CHIRP that nobody has yet run the hardware ladder on.
 * The flag is the driver's own `hardware_verified`, read through the cached
 * capabilities, so any list can render one of these per row.
 *
 * Text and an icon carry the meaning, never colour alone: Tim is red-green
 * colour blind.
 */
const EXPERIMENTAL_TIP =
  "Built from published research and the open-source CHIRP project; not yet tested on a real radio by CodePlug Magic.";

/** "Experimental" label for a model, or nothing. No driver (export-only) = nothing. */
export function ExperimentalBadge({ driverKey }: { driverKey: string | null | undefined }) {
  const caps = useDriverCapabilities(driverKey ?? null);
  if (!caps || caps.hardware_verified) return null;
  return (
    <span title={EXPERIMENTAL_TIP} className="inline-flex">
      <Badge className="gap-1 border border-slate-400 bg-white text-slate-700 dark:border-slate-500 dark:bg-slate-800 dark:text-slate-200">
        <FlaskConical size={11} className="shrink-0" />
        Experimental
      </Badge>
    </span>
  );
}

/**
 * The standing notice above the buttons of any write to an experimental radio,
 * for every visit after the popup has been acknowledged. Draws nothing for a
 * hardware-verified radio, or before the capabilities arrive.
 */
export function ExperimentalWriteNotice({
  driverKey,
  className,
}: {
  driverKey: string | null | undefined;
  className?: string;
}) {
  const caps = useDriverCapabilities(driverKey ?? null);
  if (!caps || caps.hardware_verified) return null;
  return (
    <div
      className={
        "rounded-md border border-slate-400 bg-slate-50 px-3 py-2.5 text-sm text-slate-800 dark:border-slate-500 dark:bg-slate-800/60 dark:text-slate-100 " +
        (className ?? "")
      }
    >
      <div className="flex items-start gap-2">
        <FlaskConical size={16} className="mt-0.5 shrink-0" />
        <div>
          <span className="font-semibold">Experimental radio.</span> Support for this radio was
          built from published research and the open-source CHIRP project, and CodePlug Magic
          has not tested it on a real radio. Save a backup from the radio before you write to it.
        </div>
      </div>
    </div>
  );
}

/**
 * Where the popup is being shown from. Each is acknowledged once per radio
 * model, so a user sees it when they first open a profile for the radio, and
 * again before their first write to it.
 */
export type ExperimentalStage = "profile" | "program";

const ackKey = (stage: ExperimentalStage, driverKey: string) =>
  `experimental-ack:${stage}:${driverKey}`;

function readAck(stage: ExperimentalStage, driverKey: string): boolean {
  try {
    return localStorage.getItem(ackKey(stage, driverKey)) === "1";
  } catch {
    return false;
  }
}

function writeAck(stage: ExperimentalStage, driverKey: string) {
  try {
    localStorage.setItem(ackKey(stage, driverKey), "1");
  } catch {
    // Storage unavailable: the popup just comes back next time. Safe direction.
  }
}

/**
 * Whether `model` still needs the Experimental popup at `stage`. `needed` is
 * false for hardware-verified and export-only radios. `ready` is false while
 * the radio's capabilities are still loading: until then nobody knows whether
 * the popup is owed, so a caller must wait rather than read "not needed" as
 * consent (or render the thing the popup guards and then tear it down).
 */
export function useExperimentalAck(
  model: RadioModel | null | undefined,
  stage: ExperimentalStage,
): { needed: boolean; ready: boolean; acknowledge: () => void } {
  const driverKey = model?.driver_key ?? null;
  const { caps, loading } = useDriverCapabilitiesState(driverKey);
  const [acked, setAcked] = useState(() => (driverKey ? readAck(stage, driverKey) : true));
  useEffect(() => {
    setAcked(driverKey ? readAck(stage, driverKey) : true);
  }, [driverKey, stage]);
  const acknowledge = useCallback(() => {
    if (driverKey) writeAck(stage, driverKey);
    setAcked(true);
  }, [driverKey, stage]);
  const needed = !!caps && !caps.hardware_verified && !acked;
  return { needed, ready: !loading, acknowledge };
}

/**
 * The Experimental radio popup. Wording approved by Tim, 2026-11-29. Continue
 * stays disabled until "I understand the risk" is ticked.
 */
export function ExperimentalRadioDialog({
  open,
  model,
  onCancel,
  onContinue,
}: {
  open: boolean;
  model: RadioModel | null | undefined;
  onCancel: () => void;
  onContinue: () => void;
}) {
  const [understood, setUnderstood] = useState(false);
  useEffect(() => {
    if (open) setUnderstood(false);
  }, [open]);
  const name = model?.display_name ?? "this radio";
  // A card radio is programmed by changing the file the radio wrote, so its
  // backup is that file rather than a download over the cable.
  const backupLine = mediaWriteFor(model ?? null)
    ? "Keep a copy of the radio’s own file before you change it. Restoring that file is also untested on this model."
    : "Save a backup from the radio before your first write. Restoring that backup is also untested on this model.";
  return (
    <Modal
      open={open}
      onClose={onCancel}
      title="Experimental radio"
      width="max-w-lg"
      footer={
        <div className="flex items-center justify-between gap-3">
          <label className="flex items-center gap-2 text-sm text-slate-700 dark:text-slate-200">
            <input
              type="checkbox"
              checked={understood}
              onChange={(e) => setUnderstood(e.target.checked)}
            />
            I understand the risk
          </label>
          <div className="flex gap-2">
            <Button variant="ghost" onClick={onCancel}>
              Cancel
            </Button>
            <Button variant="primary" onClick={onContinue} disabled={!understood}>
              Continue
            </Button>
          </div>
        </div>
      }
    >
      <div className="space-y-3 px-5 py-4 text-sm text-slate-700 dark:text-slate-200">
        <div className="flex items-start gap-2">
          <FlaskConical size={18} className="mt-0.5 shrink-0" />
          <p>
            Support for the <strong>{name}</strong> is experimental. It was built from published
            research and the open-source CHIRP project, and CodePlug Magic has not tested it on a
            real radio.
          </p>
        </div>
        <p>
          Programming it may write wrong channels or settings. In the worst case, the radio could
          reset or stop working.
        </p>
        <ul className="list-disc space-y-1 pl-5">
          <li>{backupLine}</li>
          <li>After programming, check frequencies, offsets, tones and power levels on the radio.</li>
          <li>Please report what works and what doesn’t on GitHub.</li>
        </ul>
      </div>
    </Modal>
  );
}
