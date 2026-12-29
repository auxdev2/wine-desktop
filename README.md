# wine-desktop

Add the Windows programs inside a Wine prefix to your application menu.

Wine installs an application into a prefix and writes nothing to the freedesktop
menu, so those programs only ever start by hunting for an `.exe` in a file
manager. `wine-desktop` walks the prefix, keeps the real applications, takes an
icon when the program carries one, and writes a launcher for each.

**378 KB, no dependencies, no root.**

## Example

```console
$ wine-desktop --list
Found 2 program(s) in /home/you/.wine:

  Notepad++                    /home/you/.wine/drive_c/Program Files/Notepad Plus/notepad++.exe
  SomeGame                     /home/you/.wine/drive_c/Program Files/Some Game/SomeGame.exe

$ wine-desktop
Found 2 program(s) in /home/you/.wine:

  Notepad++                    /home/you/.wine/drive_c/Program Files/Notepad Plus/notepad++.exe
  SomeGame                     /home/you/.wine/drive_c/Program Files/Some Game/SomeGame.exe

  created /home/you/.local/share/applications/notepad.desktop
  created /home/you/.local/share/applications/somegame.desktop
```

## Usage

```
wine-desktop [OPTIONS] [PREFIX]

ARGS:
    <PREFIX>    Wine prefix to scan (default: $WINEPREFIX, then ~/.wine)

OPTIONS:
    -n, --dry-run    Show what would be created without writing anything
    -l, --list       Only list the programs found
    -h, --help       Print the help
    -V, --version    Print the version
```

A prefix somewhere else:

```sh
wine-desktop ~/.local/share/wineprefixes/photoshop
```

When the prefix is not `~/.wine`, the generated wrapper exports `WINEPREFIX`
itself, so the menu entry starts the program in the right prefix.

## What it skips

Installers and maintenance executables are not applications, so they are left
out: `unins000.exe`, `setup.exe`, `vcredist*.exe`, `dxsetup.exe`, crash
handlers, `*_helper.exe`, and anything under `Windows`, `Common Files`,
`Microsoft` or an `InstallShield` folder.

## Icons

If `wrestool` (from `icoutils`) and ImageMagick are installed, the program's own
icon is pulled out of the `.exe` and used. Without them the entry still works
and falls back to the generic Wine icon:

```sh
# Arch Linux
sudo pacman -S icoutils imagemagick
```

## Install

```sh
cargo build --release
install -Dm755 target/release/wine-desktop ~/.local/bin/wine-desktop
```

It runs `wine` from your `PATH`. If you use a different loader, edit the wrapper
in `~/.local/bin/<name>`.

## Tests

```sh
cargo test
```

Four tests cover the installer filtering, the name cleaning, the slug rules and
a full walk of a fake prefix.

## License

MIT. See [LICENSE](LICENSE).
