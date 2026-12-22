section: Removed

- **Copy from Android to this computer** — Android only releases clipboard text to the focused app (Android 10 and later), so `adb` cannot read it; the reference app uses a scrcpy video stream for this, which Lumen does not embed. The switch did nothing, so it is gone.
- iOS `tap`, `type`, `gesture`, `button`, `rotate` and `ax` fail with `emulator_unsupported`: `xcrun simctl` has no touch or keyboard injection.
