# Use Apple's entitled tools and narrowly scoped native reads

Each observation's source is the one that can actually observe it, as measured on macOS 27 on 2026-10-25 without root ([sunfmin/control#50](https://github.com/sunfmin/control/issues/50)). A third-party binary's direct reads reach only its user's own Processes; Apple's entitled tools reach other users' Processes, call stacks, memory regions and network accounting. This is an exception to agent-cli's rule to reach everything through a CLI.

| Observation | Source and reason |
| --- | --- |
| Process list, CPU and memory | `ps`, setuid root. Names use `ucomm` (macOS accounting names, potentially truncated), not `comm`, which can hold a mutable title and arguments; an empty or slash-only name is `unknown`. All Processes remain in the snapshot. |
| Own Processes' counters | `proc_pid_rusage` v6; it is not the inventory's source. |
| Host disk activity | `ioreg` plists of `IOBlockStorageDriver`, the one source with both directions (`iostat` is combined only). Only top-level drivers count, once per registry identity; descendant APFS/container/volume Statistics are never added. |
| Volumes | `df -a -l -k -P`. |
| Call stacks, memory regions | `sample`, `vmmap`, `footprint`, which hold task-port entitlements; `task_for_pid` fails even on a child. |
| Network bytes | `nettop`, which sees every user's Processes. |
| Power | IOReport's private Energy Model channels, without root; `powermetrics` needs root. |
| Memory pressure | `kern.memorystatus_vm_pressure_level`, macOS's own judgement, readable by any user. An unreadable or unknown level is Skipped alone, never assumed normal. |
| Thermal pressure, GPU utilization | `notifyutil`'s thermal pressure level and `ioreg`'s IOAccelerator statistics, both without root so that Guild, run under a standard account, reads them ([sunfmin/control#698](https://github.com/sunfmin/control/issues/698)). |
| A Process's App | Private `responsibility_get_pid_responsible_for_pid`. |
| Command arguments | `KERN_PROCARGS2`, parsed only through argc and redacted before leaving the native reader (ADR-0003). `ps` command text loses argument boundaries and is never used to reconstruct argv. |
| Cwd, open files, sockets | `lsof -nP`; reverse names from `dscacheutil`. |
| Files read and written | Root-only `fs_usage`; event-loss/collector diagnostics skip the report. |
| Root Processes' files and sockets | Not readable by a non-root reader or `lsof`; never silently claim otherwise. |

Private symbols are looked up at runtime, so one that disappears is a doctor finding rather than a loader failure.
