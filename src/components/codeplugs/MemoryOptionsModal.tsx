import { useEffect, useMemo, useState } from "react";
import { Search } from "lucide-react";
import { Modal } from "../overlays";
import { TextInput, Select, Spinner } from "../ui";
import { api, withToast } from "../../lib/api";
import type { Channel, MemoryOption } from "../../lib/types";
import { loadCodeplugChannelPool } from "../../lib/codeplugPool";

const channelName = (c: Channel) =>
  c.name_long || c.name_short || c.callsign || `CH ${c.id}`;

const channelMode = (c: Channel) => (c.mode || "FM").toUpperCase();

/** An empty mode list means every mode. */
const takes = (modes: string[], c: Channel) =>
  modes.length === 0 || modes.includes(channelMode(c));

const CLEAR = "__clear";

/**
 * Settings the radio keeps in each memory beyond the channel itself (the
 * FT-891's noise blanker, attenuator, name-or-frequency display…), chosen
 * channel by channel for this codeplug. The radio's driver says which exist.
 */
export function MemoryOptionsModal({
  open,
  onClose,
  options,
  codeplugId,
  channelListIds,
  onChanged,
}: {
  open: boolean;
  onClose: () => void;
  options: MemoryOption[];
  codeplugId: number;
  channelListIds: number[];
  onChanged: () => void;
}) {
  const [channels, setChannels] = useState<Channel[]>([]);
  /// `${channelId}:${optionKey}` → value
  const [chosen, setChosen] = useState<Map<string, string>>(new Map());
  const [loading, setLoading] = useState(true);
  const [search, setSearch] = useState("");
  const [busy, setBusy] = useState(false);
  const listKey = channelListIds.join(",");

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    setSearch("");
    setLoading(true);
    (async () => {
      const loaded = await withToast(
        Promise.all([
          loadCodeplugChannelPool(listKey ? listKey.split(",").map(Number) : []),
          api.getCodeplugChannelOptions(codeplugId),
        ]),
      );
      if (cancelled) return;
      if (loaded) {
        setChannels(loaded[0]);
        setChosen(new Map(loaded[1].map((r) => [`${r.channel_id}:${r.option_key}`, r.value])));
      }
      setLoading(false);
    })();
    return () => {
      cancelled = true;
    };
  }, [open, codeplugId, listKey]);

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return channels;
    return channels.filter(
      (c) =>
        channelName(c).toLowerCase().includes(q) ||
        channelMode(c).toLowerCase() === q ||
        c.rx_freq.toFixed(4).includes(q),
    );
  }, [channels, search]);

  const set = async (batch: Channel[], key: string, value: string | null) => {
    if (batch.length === 0) return;
    setBusy(true);
    const ok = await withToast(
      api.setCodeplugChannelOption(codeplugId, batch.map((c) => c.id), key, value),
    );
    setBusy(false);
    if (ok === undefined) return;
    setChosen((prev) => {
      const next = new Map(prev);
      for (const c of batch) {
        if (value === null) next.delete(`${c.id}:${key}`);
        else next.set(`${c.id}:${key}`, value);
      }
      return next;
    });
    onChanged();
  };

  /// One choice for every channel shown, skipping the ones it does not fit.
  const setAll = (o: MemoryOption, value: string) => {
    const fits = filtered.filter((c) => takes(o.modes, c));
    if (value === CLEAR) return set(fits, o.key, null);
    const choice = o.choices.find((x) => x.value === value);
    if (!choice) return;
    return set(fits.filter((c) => takes(choice.modes, c)), o.key, value);
  };

  return (
    <Modal open={open} onClose={onClose} title="Memory options" width="max-w-6xl">
      <div className="flex min-h-0 flex-col gap-3 p-4">
        <p className="text-xs text-slate-500 dark:text-slate-400">
          What each memory is set to when you program this codeplug. A dash leaves the option as
          the radio has it for that channel, or at the radio&apos;s default for a new one.
        </p>
        <div className="relative">
          <Search
            size={13}
            className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-slate-400"
          />
          <TextInput
            autoFocus
            className="w-full pl-7"
            placeholder="Search by name, frequency or mode…"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
        </div>
        <div className="max-h-[58vh] min-h-[8rem] overflow-auto rounded-md border border-slate-200 dark:border-slate-700">
          {loading ? (
            <div className="flex items-center justify-center py-10">
              <Spinner className="h-5 w-5" />
            </div>
          ) : filtered.length === 0 ? (
            <div className="px-3 py-8 text-center text-xs text-slate-400">
              {channels.length === 0
                ? "This codeplug has no channels yet."
                : "No channels match your search."}
            </div>
          ) : (
            <table className="w-full text-xs">
              <thead className="sticky top-0 z-10 bg-slate-50 text-left text-slate-600 dark:bg-slate-900 dark:text-slate-300">
                <tr>
                  <th className="px-3 py-2 font-medium">Channel</th>
                  {options.map((o) => (
                    <th key={o.key} className="px-1.5 py-2 font-medium">
                      <div className="mb-1 whitespace-nowrap">{o.label}</div>
                      <Select
                        aria-label={`Set ${o.label} on every channel shown`}
                        className="w-full"
                        disabled={busy}
                        value=""
                        onChange={(e) => setAll(o, e.target.value)}
                      >
                        <option value="">Set all…</option>
                        {o.choices.map((x) => (
                          <option key={x.value} value={x.value}>
                            {x.label}
                          </option>
                        ))}
                        <option value={CLEAR}>— (leave)</option>
                      </Select>
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody className="divide-y divide-slate-100 dark:divide-slate-700/60">
                {filtered.map((c) => (
                  <tr key={c.id}>
                    <td className="px-3 py-1.5">
                      <div className="max-w-44 truncate font-medium text-slate-800 dark:text-slate-100">
                        {channelName(c)}
                      </div>
                      <div className="whitespace-nowrap font-mono text-[11px] text-slate-400">
                        {c.rx_freq.toFixed(4)} {channelMode(c)}
                      </div>
                    </td>
                    {options.map((o) => {
                      if (!takes(o.modes, c)) {
                        return (
                          <td key={o.key} className="px-1.5 py-1.5 text-[11px] text-slate-400">
                            n/a
                          </td>
                        );
                      }
                      const choices = o.choices.filter((x) => takes(x.modes, c));
                      const value = chosen.get(`${c.id}:${o.key}`);
                      return (
                        <td key={o.key} className="px-1.5 py-1.5">
                          <Select
                            aria-label={`${o.label} for ${channelName(c)}`}
                            className="w-full"
                            disabled={busy}
                            value={choices.some((x) => x.value === value) ? value : ""}
                            onChange={(e) => set([c], o.key, e.target.value || null)}
                          >
                            <option value="">—</option>
                            {choices.map((x) => (
                              <option key={x.value} value={x.value}>
                                {x.label}
                              </option>
                            ))}
                          </Select>
                        </td>
                      );
                    })}
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </div>
    </Modal>
  );
}
