# Sacred Saver

A dark, slow sacred-geometry screensaver for the COSMIC desktop on Pop!_OS
(Wayland), with 11 scenes and a settings window. It is an independent project,
not made or endorsed by System76. It was built with AI assistance.

![Preview of some of the scenes](docs/preview.gif)

*Six of the 11 scenes, at full brightness (the default is much dimmer).*

**Status: early (alpha).** It has been run on one computer: Pop!_OS 24.04,
COSMIC 1.12.0, two monitors at 100% scale. Not yet tested: Pop!_OS 26.04,
plugging monitors in and out, and clicking through every control in the
settings window.

It draws over COSMIC's lock screen but never locks, unlocks or takes input
there.

## Build

You need Rust 1.93 or newer and these packages:

    sudo apt install cargo pkg-config libwayland-dev libegl-dev libgles-dev libxkbcommon-dev

`playerctl` is optional. With it, the desktop screensaver stays away while media
is playing.

    cargo build --release
    cargo build --release -p sacred-saver-settings

## Install

For the current user, without `sudo`:

    bash install.sh

It starts right away and again at each login. `bash install.sh remove`
uninstalls it and keeps your settings.

## If it gets stuck

Press **Ctrl+Alt+F3**, log in, and run `pkill -x sacred-saver`.

## Use

Open **Screensaver** from the app launcher to choose scenes, brightness and
timing. The settings are stored in `~/.config/sacred-saver.conf`.

    sacred-saver preview    show it now; any key, click or mouse move closes it
    sacred-saver check      report what this desktop supports
    sacred-saver scenes     list the scenes

These are installed in `~/.local/bin`.

To use your own artwork, put a shader in
`~/.local/share/sacred-saver/custom.glsl`. Start from `assets/sacred.glsl`.

## Testing and feedback

Reports are welcome, especially from Pop!_OS 26.04, scaled displays, several
monitors, and after suspend or unplugging a monitor. Please open an issue and
include the output of `~/.local/bin/sacred-saver check`, your Pop!_OS version,
and what happened. This is a spare-time project, so fixes may be slow.

## License

GPL-3.0-only, see [LICENSE](LICENSE). The protocol file in `protocols/` is by
System76 and carries its own notice.
