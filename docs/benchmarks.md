# Measured performance

Stillshift 1.0.0 was sampled for 20 minutes after a rotation and opening/closing Settings and the native folder picker, following a 60-second settle. Private memory ranged from **3.73–3.85 MB**, below the 5,000,000-byte target in this capture. A 100× memory reduction was not reached: median private memory was 54.7× lower than the DisplayFusion baseline. The downloadable GitHub build is about 509 KB. Memory and CPU were measured on a 505,344-byte local build of the same source.

Results depend on the collection, codecs and machine.

## Comparison

MB means 1,000,000 bytes. Ratios divide the unrounded DisplayFusion baseline by the measured Stillshift value. DisplayFusion figures are approximate and describe its earlier four-process set, not a simultaneous comparison.

| Metric | Stillshift 1.0.0 | DisplayFusion | Difference |
|---|---:|---:|---|
| Idle private memory (median) | 3.73 MB | ≈203.88 MB | 54.7× lower |
| Idle working set (median) | 19.14 MB | ≈198.22 MB | 10.4× lower |
| Idle CPU | below measurement resolution (no CPU time recorded in 20 minutes) | ≈1.2% of one core | too low to quantify |
| Executable size | 0.51 MB | ≈13.44 MB (main executable) | 26.4× smaller |
| Processes running | 1 | 4 | 3 fewer |

Both captures used the same Windows 11 x64 PC, two monitors, local collection and hourly schedule. Stillshift was measured on 2026-12-22 UTC. Ordinary desktop use was permitted and activity was uncontrolled. No build or test ran during Stillshift's capture; DisplayFusion's baseline was measured earlier, at a different time, and included ordinary desktop and development activity. DisplayFusion Pro 9.8 does much more than wallpapers. Its figures combine four original processes; Stillshift's app-only figures exclude the retained DisplayFusion service.

## Exact 1.0.0 idle counters

| Counter | Stillshift app | Retained DisplayFusion service | Original DisplayFusion combined |
|---|---:|---:|---:|
| Private bytes, median | 3,727,360 | 38,400,000 | ≈203,882,496 |
| Private bytes, min–max | 3,727,360–3,854,336 | 38,400,000–38,428,672 | ≈203,653,120–204,181,504 |
| Working set bytes, median | 19,144,704 | 47,415,296 | ≈198,221,824 |
| Private working set bytes, median | 2,314,240 | 8,224,768 | ≈52,566,016 |
| CPU seconds, endpoint delta | none recorded | 0.265625 | ≈15.218750 |
| Provider window, seconds | 1198.679942 | 1198.679942 | ≈1266.008369 |
| Complete samples | 242 | 242 | 254 |

The capture ran from 2026-12-22T20:11:27.9831847Z to 2026-12-22T20:31:28.1231595Z. It used the installed Windows x64 MSVC executable after installer takeover, Settings use/close, native picker open/cancel, and a posted Next rotation without focus or input injection. API readback confirmed distinct images and Fill. Sampling began after a 60-second settle, with five-second snapshots over 20 minutes. The same resident identity remained throughout, and only one Stillshift process was running. Normal PC use was permitted and activity was uncontrolled. No build or test ran during sampling; no working-set trim or target-memory manipulation was used.

The CPU counter stores time in nominal 100-nanosecond units, but it advances in much coarser steps: the smallest increment observed in this capture, on the retained service, was 15.625 ms (about 0.0013% of one core over the window). Stillshift recorded no increment, so its CPU use was below what this method can resolve, not proven to be zero.

The original DisplayFusion baseline spans 1,266.008 seconds and 254 complete snapshots across four processes. Its mean CPU was approximately 1.202105% of one core; a sensitivity check excluding an expensive observer probe gave 1.1881%.

The retained DisplayFusion service was not changed. It remains additional system cost: Stillshift plus that service had median combined private bytes of 42,127,360 (42.13 MB), a 4.8× reduction against the earlier four-process baseline. The process-count comparison excludes this retained service. Summed working sets can double-count shared pages.

The downloadable GitHub executable is 508,928 bytes. The exact size can differ slightly between build machines; the local build used for memory and CPU measurements was 505,344 bytes. DisplayFusion's original main executable was approximately 13,443,008 bytes; its four executable files totaled approximately 25,661,712 bytes, excluding DLLs and installation assets. The table compares only the main executable.

Live checks at 100%, 175% and 200% DPI, the light taskbar theme, physical monitor hotplug and real sleep/wake were not performed. Native settings were checked at 150% DPI; geometry tests cover 100–200%, and the icon previews cover both themes at 100%, 150% and 200%.

## Presentation limits

Windows applies per-monitor wallpapers sequentially. API completion does not establish when DWM presented pixels, and transitions are not atomic. No 1.0.0 rotation-speed comparison was measured. Synthetic borderless fullscreen deferral and event-driven resume passed on Windows; an actual foreground-game sample was not obtained.

## Reproduce the method

The rotation script changes wallpapers and requires explicit consent through `-AllowDesktopChanges`. Back up desktop state and close fullscreen applications before using it. Keep output outside the repository.

Run the same sampler for each process set from Windows PowerShell, allowing at least 60 seconds to settle after picker use and rotation:

```powershell
.\scripts\Measure-Processes.ps1 -ProcessName DisplayFusion,DisplayFusionHookApp32,DisplayFusionHookApp64,DisplayFusionService -DurationSeconds 1200 -IntervalSeconds 5 -OutputDirectory "$env:TEMP\df-baseline"
.\scripts\Measure-Processes.ps1 -ProcessName stillshift,DisplayFusionService -DurationSeconds 1200 -IntervalSeconds 5 -OutputDirectory "$env:TEMP\stillshift-baseline"
python .\scripts\summarize-benchmarks.py "$env:TEMP\stillshift-baseline\samples.csv"
.\scripts\Measure-Rotation.ps1 -AllowDesktopChanges -Rotations 3 -OutputPath "$env:TEMP\rotation.json"
```

The sampler reads `Win32_PerfRawData_PerfProc_Process`. CPU seconds are the cumulative raw processor-time numerator divided by 10,000,000; percentages use provider timestamp deltas. **100% means one fully occupied logical core.** Private bytes are committed private memory; working set includes shared pages; private working set is its resident private subset. Keep PID identities separate across restarts. Five-second samples miss short allocation peaks. Rotation CPU stops before final COM cleanup; Windows decoding, composition and presentation may also consume resources in Explorer or DWM outside the process set. These counters do not establish total system energy, GPU cost or performance on another machine.

Raw captures can contain personal paths, image names and monitor identifiers; keep them private. The exact aggregate counters above and the committed [sampler](../scripts/Measure-Processes.ps1), [summarizer](../scripts/summarize-benchmarks.py) and [rotation measurement script](../scripts/Measure-Rotation.ps1) document the calculation without publishing that data. No telemetry or application networking is used.
