# `now` answers within its bound, with or without the process table

`hostvitals now` answers within `--seconds` plus `NOW_COLLECTION_SECONDS` (5) seconds: 8 seconds for Guild's `--seconds 3`. The bound is counted from the process's own start, read with libproc's `PROC_PIDTBSDINFO`, so a caller's clock, which also counts a slow start on a crowded host, agrees with it. Every CLI read it starts is stopped `NOW_FINISH_MILLISECONDS` (500 ms) before that deadline, the time kept to stop the reads and write the answer.

The nettop and ioreg Windows each run in their own thread, and each Window's wait ends at the deadline at the latest: a Window that cannot close is skipped with the bound as its reason, never shortened. The first process table is read beside the Window, and the machine-wide readings taken at the Window's end run beside the second.

A process table that cannot be read by the deadline, or is missing or malformed, leaves `processes`, `apps`, `window_seconds` and every Ranking in `rankings` null with one `processes` skipped entry; `rankings` stays an object, so a caller that reads it as one, such as afkconvoy, keeps the rest of the answer. The machine-wide readings and their Findings are still answered, and `now` exits zero. A partial process table is never answered.

The cause was Studio64 on 2026-11-15 ([sunfmin/control#1083](https://github.com/sunfmin/control/issues/1083)): about 3,058 Processes, many of them iOS Simulator daemons booting, at a load average of 450–550. `ps` took past its 8-second bound, so every `now` refused, and Guild, which reads its machine only through `now` (ADR-0008), refused every start for over 20 minutes.

`ps` stays the table's source (ADR-0002): libproc's task information fails for root Processes such as fseventsd. libproc's `proc_listallpids` only counts them: `hostvitals doctor`'s `ps` check reads the whole table, times it, and when it takes `NOW_COLLECTION_SECONDS` or more names the time and that count. Its fix names the users with the most Processes, since root does not make ps faster.

Under 400 busy loops (load 268–445, no idle CPU), `now --seconds 3` answered in 7.69–7.85 s with the Windows side by side, where it had taken 8.9–10.5 s with them in sequence.

## Considered options

- **A ps bound that scales with the process count.** The whole answer then has no bound. Rejected.
- **The process table from libproc.** It cannot read root Processes without root (ADR-0002). Rejected.
- **Keep the final table when only the first fails.** Resident without CPU; a crowded host fails both. Rejected.
