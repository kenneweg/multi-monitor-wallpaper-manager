# Safe migration and rollback

1. Build, test, and verify a release binary. Keep the existing wallpaper manager running while recording its baseline with the benchmark script.
2. Run Stillshift's dry-run against the intended folder. Keep reports outside the repository: they contain personal paths. Confirm all expected images decode and there are enough for all monitors.
3. Back up the existing manager's settings and startup configuration to a private timestamped folder. For DisplayFusion, export `HKCU\Software\Binary Fortress Software\DisplayFusion` and record the exact startup values, service state and existing wallpaper/slideshow state. Keep copies of generated wallpaper files that another manager could overwrite. Check that exports are readable before changing anything.
4. Wait until no fullscreen application or game is active. Exit DisplayFusion normally using its own menu or its installed command tool's `-CloseAll` option. Disable its user startup entry reversibly. Do not uninstall it or delete settings. A system service may require administrator rights; leave it unchanged if access is denied, and record that limitation.
5. Put Stillshift in `%LOCALAPPDATA%\Programs\Stillshift\stillshift.exe`. Start it, select the local folder, keep 60 minutes, and enable startup. Fill is the default picture fit; Settings also offers Fit, Stretch and Center.
6. Read back each monitor's state with `--inspect` and look at each actual monitor. Verify hotkey, tray, pause/resume, a second launch opening Settings and temporary-folder changes. Test missing/corrupt files with copies, never by modifying the original image collection. Compare measured counters after a settling period.
7. Leave only one wallpaper manager active. Keep DisplayFusion installed until satisfied. Do not change monitor resolutions, refresh rates, scaling, GPU settings or game settings.

## Roll back

- Exit Stillshift through the tray or `stillshift.exe --exit`.
- Remove **only** the `Stillshift` value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (or launch Stillshift once with `--startup off`, then exit).
- Restore the previous manager's exact backed-up startup entries, including its StartupApproved value if changed. Import the private settings export only if settings need restoring. Do not blindly overwrite the entire Run key: other apps may have changed since the backup.
- Launch DisplayFusion from its installed executable. Confirm its original wallpaper profile, interval, monitors and hotkey. If a service was disabled with administrator assistance, restore its recorded configuration with the same assistance.
- If generated wallpaper caches were overwritten, restore the saved images and per-monitor crop/slideshow state from the private backup. Check every monitor visually.
- Keep the Stillshift executable and configuration until rollback is verified; deleting them is unnecessary.

Neither manager should be uninstalled as part of testing. Registry exports may contain license and other sensitive values: never upload them in issues or commits.
