# Measured performance

The results below describe the pre-1.0 build. **Stillshift 1.0.0 has not yet completed its final desktop/memory validation.** Its settings/picker children, rule collections and icon resources require a fresh capture before these baseline numbers can describe it. The release target is under 5,000,000 private bytes after a rotation and after opening/closing both Settings and the folder picker, with a 60-second settle and 20-minute sample. No 100× claim is made.

The current 1.0.0 candidate Windows x64 static-CRT executable is **503,808 bytes**, up **114,688 bytes (29.5%)** from the prior 389,120-byte source build. This is a file-size measurement only; the idle table remains historical until the new capture completes.

The build with the picker fix met the **under 5,000,000 private bytes at idle** target in this capture. It did **not** meet the 100× memory aspiration: app-only private memory was 52.2× lower than the measured DisplayFusion process set. These observations are not guarantees for other collections, codecs or machines.

## Comparison

MB means 1,000,000 bytes. The README rounds these exact counters; each displayed ratio divides the unrounded DisplayFusion value by the Stillshift value.

| Metric | Stillshift | DisplayFusion | Difference |
|---|---:|---:|---|
| Idle private memory (median) | 3.90 MB | ≈203.88 MB | 52.2× lower |
| Idle working set (median) | 21.18 MB | ≈198.22 MB | 9.4× lower |
| Idle CPU | 0.0026% of one core | ≈1.2% of one core | ≈1.20 percentage points lower |
| Executable size | 0.389 MB | ≈13.44 MB (main executable) | 34.5× smaller |
| Processes running | 1 | 4 | 3 fewer |

Windows 11 Pro x64, 2026-12-22 UTC, same local collection, two attached monitors and an hourly schedule. The apps were measured at different times. Stillshift was sampled after native picker acceptance/cancellation, actual tray and hotkey use, and repeated rotations. The desktop was available for normal use; interaction was not controlled or recorded. No build or additional test ran during Stillshift's 20-minute capture. DisplayFusion's baseline included ordinary desktop/development activity. DisplayFusion Pro 9.8 provides much more than wallpaper rotation, so this is a migration comparison, not a feature-equivalent comparison.

## Exact idle counters

| Counter | Stillshift app | Retained DisplayFusion service | Original DisplayFusion combined |
|---|---:|---:|---:|
| Private bytes, median | 3,903,488 | 37,314,560 | 203,882,496 |
| Private bytes, min–max | 3,813,376–4,067,328 | 37,154,816–37,511,168 | 203,653,120–204,181,504 |
| Working set bytes, median | 21,180,416 | 46,026,752 | 198,221,824 |
| Private working set bytes, median | 2,433,024 | 6,823,936 | 52,566,016 |
| CPU seconds, endpoint delta | 0.031250 | 0.109375 | 15.218750 |
| Provider window, seconds | 1198.401901 | 1198.401901 | 1266.008369 |
| Complete samples | 241 | 241 | 254 |

The Stillshift capture ran from 2026-12-22T17:36:41.7663023Z to 2026-12-22T17:56:41.7230532Z. An accidentally opened second Stillshift process showing a usage dialog ran approximately 17:38:46–17:41 UTC. Its rows were excluded by PID, retaining the same resident identity throughout. The resident showed no CPU increment or persistent memory step across that interval, so the full window was retained rather than restarted. Raw captures were preserved unchanged; the summary used a filtered copy. The original baseline spans 1,266.008 seconds and 254 complete snapshots across four unchanged PIDs. Its mean CPU was 1.202105% of one core; a sensitivity check excluding an expensive observer probe gave 1.1881%. Stillshift CPU is reported from the same provider counters.

The protected DisplayFusion service could not be stopped without administrator rights and remains running. It is **not eliminated memory**. Stillshift plus that service had median combined private bytes of 41,279,488 (41.28 MB), a 4.9× reduction versus the original four-process set. The process-count row compares Stillshift alone with the original four-process DisplayFusion set; it excludes the retained service. Summed working sets can double-count shared pages.

The pre-1.0 source executable was **389,120 bytes** (optimized Windows x64, static CRT). The memory, CPU and rotation captures used the preceding 389,632-byte build; the only later code change is how folder picker failures are reported. DisplayFusion's main executable was **13,443,008 bytes**; all four executable files totaled **25,661,712 bytes**, excluding DLLs and installation assets. The table compares the main executable only.

## Picker memory regression and fix

Each stage used a fresh process with the same folder and first rotation, then the named action, ten seconds of settling and five one-second snapshots. The table shows median private bytes from those snapshots. The harness used native messages and controls, **not UI Automation**. No working-set trim or process-memory manipulation was used.

| Stage | Before: in-process picker | After: temporary picker child |
|---|---:|---:|
| Startup and first rotation | 3,268,608 (3.27 MB) | 3,276,800 (3.28 MB) |
| Ten additional rotations | 3,551,232 (3.55 MB) | 3,870,720 (3.87 MB) |
| Open and close tray menu | 3,616,768 (3.62 MB) | 3,506,176 (3.51 MB) |
| Open and cancel folder picker | 12,333,056 (12.33 MB) | 3,833,856 (3.83 MB) |

All eight five-second settled CPU windows measured no increment. In-process cancellation retained Shell libraries and exceeded the idle memory target. Moving only the native picker into a short-lived child of the same executable removes those libraries when it exits. The resident stays responsive to monitor messages and the hotkey while the picker is open; choosing a Unicode folder and cancel-without-change were verified on Windows. There is one Stillshift process at idle and a second only while choosing a folder. Image validation and wallpaper calls remain in the resident because the rotation stages stayed below the target.

## Rotation cost and presentation limits

Three two-monitor requests took **30–43 ms** inside the application (median 37 ms). External dispatch-to-observed-completion measurements were 77.978, 78.035, 63.569 ms; their 50-ms observation interval adds latency. Process CPU deltas up to the reporting point were 46.875, 31.250, 31.250 ms. Per-monitor API completion times, in microseconds from the first call's start, were 1783,3078; 1643,3035; 1349,2572. The resident's lifetime peak commit after the measured rotations was 4,218,880 bytes, and lifetime peak working set 25,542,656 bytes. These are not isolated per-rotation allocation peaks.

An earlier one-second capture observed a natural DisplayFusion rotation. Its surrounding 5.991580-second provider window accumulated **2.093750 CPU seconds** across four processes, with a sampled combined private peak of **313.785 MiB**. It includes background activity. A file observer lost the old generated cache name when DisplayFusion alternated names; the new cache timestamp corroborated the event, but precise request-to-display latency was not measured. No DisplayFusion rotation was forced. The endpoints are not comparable to Stillshift's synchronous API timings, so no rotation-speed ratio appears in the README.

Actual monitor screenshots and API readback confirmed distinct images and fill cropping. Windows exposes sequential per-monitor calls, not an atomic transition; call completion does not establish when DWM presented pixels. No visual-synchronization guarantee is claimed. Physical monitor hotplug and real sleep/wake were not forced; handlers were exercised with native messages and pure tests. Focused and unfocused synthetic borderless fullscreen deferral and event-driven resume passed on Windows. An actual foreground-game sample was not obtained.

## Reproduce the method

Run the same sampler for each process set from Windows PowerShell, allowing at least 60 seconds to settle after picker use and rotation:

```powershell
.\scripts\Measure-Processes.ps1 -ProcessName DisplayFusion,DisplayFusionHookApp32,DisplayFusionHookApp64,DisplayFusionService -DurationSeconds 1200 -IntervalSeconds 5 -OutputDirectory "$env:TEMP\df-baseline"
.\scripts\Measure-Processes.ps1 -ProcessName stillshift,DisplayFusionService -DurationSeconds 1200 -IntervalSeconds 5 -OutputDirectory "$env:TEMP\stillshift-baseline"
python .\scripts\summarize-benchmarks.py "$env:TEMP\stillshift-baseline\samples.csv"
.\scripts\Measure-Rotation.ps1 -Rotations 3 -OutputPath "$env:TEMP\rotation.json"
```

The sampler reads `Win32_PerfRawData_PerfProc_Process`. CPU seconds are the cumulative raw processor-time numerator divided by 10,000,000; percentages use provider timestamp deltas. **100% means one fully occupied logical core.** Private bytes are committed private memory; working set includes shared pages; private working set is its resident private subset. Keep PID identities separate across restarts. Five-second samples miss short allocation peaks. Rotation CPU stops before final COM cleanup; Windows decoding, composition and presentation may also consume resources in Explorer or DWM outside the process set. These counters do not establish total system energy, GPU cost or performance on another machine.

Raw captures, screenshots, local configuration and monitor identifiers remain private because they can contain personal paths. The exact aggregate counters above and the committed [sampler](../scripts/Measure-Processes.ps1), [summarizer](../scripts/summarize-benchmarks.py) and [rotation measurement script](../scripts/Measure-Rotation.ps1) document the calculation without publishing that data. No telemetry or application networking is used.
