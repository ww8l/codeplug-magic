import { ListChecks, Settings2, Users } from "lucide-react";

/// What a write sends: the codeplug's channels, the caller-ID database, or the
/// profile's menu settings.
export type Payload = "channels" | "userdb" | "profile";

const ICONS = { channels: ListChecks, userdb: Users, profile: Settings2 };

export interface PayloadOption {
  id: Payload;
  label: string;
  detail: string;
}

/**
 * The boxes at the top of every Program dialog. One component for all of them,
 * so a radio with a dialog of its own (the AnyTone) cannot drift from the rest.
 */
export function PayloadPicker({
  options,
  value,
  onChange,
  disabled,
}: {
  options: PayloadOption[];
  value: Payload;
  onChange: (id: Payload) => void;
  disabled: boolean;
}) {
  return (
    <div
      className={`grid gap-2 px-5 pt-4 ${options.length === 3 ? "grid-cols-3" : "grid-cols-2"}`}
    >
      {options.map((p) => {
        const Icon = ICONS[p.id];
        const selected = value === p.id;
        return (
          <button
            key={p.id}
            type="button"
            disabled={disabled}
            aria-pressed={selected}
            onClick={() => onChange(p.id)}
            title={p.detail}
            className={
              selected
                ? "flex flex-col rounded-md border-2 border-sky-500 bg-sky-50 p-[11px] text-left dark:border-sky-400 dark:bg-sky-950/40"
                : "flex flex-col rounded-md border border-slate-200 p-3 text-left hover:border-sky-300 dark:border-slate-700 dark:hover:border-sky-700"
            }
          >
            <div className="mb-1 flex items-center gap-1.5 text-xs font-semibold text-slate-700 dark:text-slate-200">
              <Icon size={14} className={selected ? "text-sky-600 dark:text-sky-400" : ""} />
              {p.label}
            </div>
            <div className="text-[10px] leading-snug text-slate-500 dark:text-slate-400">
              {p.detail}
            </div>
          </button>
        );
      })}
    </div>
  );
}
