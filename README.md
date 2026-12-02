# Sunset

A menu bar app that warms your screen's colour temperature on a schedule you write yourself, like f.lux but with exact times instead of sunrise/sunset.

## Usage

```sh
cargo run --release            # start the menu bar app
sunset --edit                  # open the schedule editor window
sunset --preview               # print the scheduled temperature across the day
sunset --set 3400              # hold a fixed temperature until Ctrl-C
sunset --reset                 # restore normal colours
sunset --print-config-path
```

The menu has a status line, Pause, Edit Schedule, Open Config File, Reload Config, Start at Login and Quit.

Edit Schedule opens a window where you can add, remove and adjust stages (start time, temperature, fade) and see the resulting curve across the day. It saves to the config file below. Saving rewrites the file, so any comments you added by hand are lost; the standard header comment is kept.

## Config

The config file is at `~/Library/Application Support/sunset/config.toml` (Windows: `%APPDATA%\sunset\config.toml`). A commented default is created on first run. The app reloads it automatically whenever you save it.

```toml
update_interval_secs = 5

[[point]]
time = "07:00"   # HH:MM or HH:MM:SS
temp = 6500      # Kelvin, 1000-10000; 6500 is neutral
fade = "30m"     # fade starts at `time`; "0" = instant
```

Each point takes effect at its `time`. Over `fade`, the temperature moves from the previous point's value to this one. A fade has to finish before the next point starts.

## Notes

- **macOS:** turn off Night Shift, otherwise the two tints stack. macOS resets the colour tables when the app exits, and sometimes after sleep or display changes. Sunset re-applies them on every tick.
- **Windows:** there is a `SetDeviceGammaRamp` backend in `src/gamma/win.rs`. It is untested and only handles the primary display.

## License

Copyright © 2026 Daniel Grayling. All rights reserved. This is proprietary software: see [LICENSE](LICENSE). It is provided as is, without warranty, and the author accepts no liability for its use.
