# Measured performance

Stillshift's goals are near-zero idle CPU and under **5,000,000 private bytes** at idle. These are performance targets, not guarantees. A 100× efficiency improvement is an aspiration, not an established result.

## Method

Measurements use an existing Windows 11 x64 multi-monitor desktop and the same local image collection before and after migration. DisplayFusion Pro 9.8 was already running; Stillshift uses an optimized Rust/MSVC x64 build with a static CRT. No process working-set trimming, cache flushing, service elevation or display-mode change is used. These are measurements during ordinary desktop/development activity, not a controlled laboratory workload.

Run the same sampler for each process set, from Windows PowerShell:

```powershell
.\scripts\Measure-Processes.ps1 -ProcessName DisplayFusion,DisplayFusionHookApp32,DisplayFusionHookApp64,DisplayFusionService -DurationSeconds 1200 -IntervalSeconds 5 -OutputDirectory "$env:TEMP\df-baseline"

# After migration and at least 60 seconds of settling:
.\scripts\Measure-Processes.ps1 -ProcessName stillshift,DisplayFusionService -DurationSeconds 1200 -IntervalSeconds 5 -OutputDirectory "$env:TEMP\stillshift-baseline"

python .\scripts\summarize-benchmarks.py "$env:TEMP\stillshift-baseline\samples.csv"
Get-Item .\target\x86_64-pc-windows-msvc\release\stillshift.exe | Select-Object Length
```

The sampler reads `Win32_PerfRawData_PerfProc_Process`. CPU seconds are the cumulative raw processor-time numerator divided by 10,000,000; CPU percentages use provider timestamp deltas. **100% means one fully occupied logical core.** Private bytes are committed private memory; working set includes shareable pages; private working set is the resident private subset. Summed working sets can double-count shared DLL pages. Keep PID identities separate across restarts.

Five-second snapshots miss short allocation peaks and cannot measure a short rotation. `Measure-Rotation.ps1` explicitly requests visible changes and records the app's elapsed rotation and per-monitor call-completion timestamps. The process CPU delta covers preflight and Shell calls up to the reporting point, before final COM cleanup. The memory counters are **process lifetime** peak commit/working set, not isolated per-rotation peaks. API completion times do not establish when DWM presented pixels. No visible-synchronization guarantee is claimed.

Reports belong outside the repository and may contain local paths.

## DisplayFusion baseline

A 1,200-second run plus a short confirmation covered 1,266.008 provider seconds and 254 complete snapshots across four unchanged process identities. Median combined private bytes were **194.438 MiB** (194.219–194.723 MiB range); median summed working set **189.039 MiB**, and median private working set **50.131 MiB**. The four processes accumulated **15.218750 CPU seconds**, averaging **1.2021% of one core**. A sensitivity check excluding an expensive observer probe averaged 1.1881% of one core.

The main executable was 13,443,008 bytes; the four resident executable files totaled 25,661,712 bytes, excluding DLLs and other installation assets. The service alone used approximately 33 MiB of private memory. It requires administrator rights to stop/disable and remains running after migration; that memory must not be counted as eliminated.

A separate one-second capture observed one natural DisplayFusion rotation. The 5.992-second surrounding provider window accumulated **2.093750 CPU seconds** across the four processes, with a sampled combined private peak of **313.785 MiB**. This window includes background activity. A file observer watching one old cache path stopped when DisplayFusion alternated its generated cache name; the new cache timestamp corroborated the event, but precise request-to-display latency remains **unmeasured**. No rotation was forced. These counters must not be compared as equivalent endpoints to Stillshift's synchronous API timings.

For natural-rotation observations, use the same sampler with `-IntervalSeconds 1` around the next expected scheduled change. Generated cache names can alternate. Keep raw paths and timestamps private, and correlate counter timestamps with the observed event before selecting a CPU window.

## Stillshift game-hold diagnostic

The first installed build was sampled for 1,200.268 sampler seconds (1,198.775 provider seconds), with 241 snapshots. A fullscreen application was running, the wallpaper schedule was deliberately paused, and the process had freshly restarted without loading the collection or opening the folder picker. These conditions differ from the DisplayFusion baseline: **this is not the final normal-use result**.

| Process | Median private bytes | Median working set | CPU seconds over provider window |
|---|---:|---:|---:|
| Stillshift, paused | 2,723,840 (2.598 MiB) | 12,447,744 (11.871 MiB) | 0.000000 |
| Retained DisplayFusion service | 37,044,224 (35.328 MiB) | 45,649,920 (43.535 MiB) | 0.109375 |

Stillshift private bytes ranged from 2,719,744 to 2,822,144. There was no observed CPU-time increment at the counter's resolution. The under-5-MB target was met in this paused state; no CPU speedup ratio is inferred from zero increments. A normal-state comparison after rotation and opening the folder picker is still pending safe desktop verification.

The last measured optimized x64 build was **309,760 bytes**; later tray-handling changes have not been remeasured. An earlier installed build completed a two-monitor rotation in 57 ms, with per-monitor API calls completing 1,839 and 3,719 microseconds after the first call began. Those are preliminary operation measurements, not final-build presentation timings. No visual skew or general rotation-speedup ratio is claimed.

Read-only fullscreen testing found Windows returning `QUNS_ACCEPTS_NOTIFICATIONS` while a fullscreen application was visible but unfocused. The additional all-monitor window inspection in an earlier build correctly reported fullscreen in that situation. The window classification has since been rewritten; the current version has unit tests but still needs live verification. No focus was moved to obtain a foreground-game sample, so that specific case remains unmeasured.

## Interpretation

DisplayFusion provides much more than wallpaper rotation. Comparing its whole process set to a narrow wallpaper manager is useful for this migration, but is not a feature-equivalent product comparison. Some image decoding, composition and presentation work occurs in Windows processes, outside the measured set. These numbers do not establish total system cost, energy use, GPU use or a general speedup for other machines. Zero observed CPU-time increments indicate the measurement resolution, not literally zero instructions.
