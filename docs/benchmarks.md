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

Reports belong outside the repository and may contain local paths. The optional context-switch counter mode is expensive and disabled by default. Context switches do not measure timer wakeups.

## DisplayFusion baseline

A 1,200-second run plus a short confirmation covered 1,266.008 provider seconds and 254 complete snapshots across four unchanged process identities. Median combined private bytes were **194.438 MiB** (194.219–194.723 MiB range); median summed working set **189.039 MiB**, and median private working set **50.131 MiB**. The four processes accumulated **15.218750 CPU seconds**, averaging **1.2021% of one core**. A sensitivity check excluding an expensive observer probe averaged 1.1881% of one core.

The main executable was 13,443,008 bytes; the four resident executable files totaled 25,661,712 bytes, excluding DLLs and other installation assets. The service alone used approximately 33 MiB of private memory. It requires administrator rights to stop/disable and remains running after migration; that memory must not be counted as eliminated.

## Interpretation

DisplayFusion provides much more than wallpaper rotation. Comparing its whole process set to a narrow wallpaper manager is useful for this migration, but is not a feature-equivalent product comparison. Some image decoding, composition and presentation work occurs in Windows processes, outside the measured set. These numbers do not establish total system cost, energy use, GPU use or a general speedup for other machines. Zero observed CPU-time increments indicate the measurement resolution, not literally zero instructions.
