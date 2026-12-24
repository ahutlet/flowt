# Installing Flowt

On Linux or a Mac, paste this into a terminal:

```sh
curl -fsSL https://raw.githubusercontent.com/ahutlet/flowt/main/install.sh | sh
```

It puts everything into `~/.flowt` and a link into `~/.local/bin`, so you can
start it as `flowt`. It never asks for a password. If your terminal doesn't find
`flowt` afterwards, the installer says which line to add.

Flowt uses `clang` to build programs. If that is missing, get it with

| System | Command |
|---|---|
| Ubuntu, Debian | `sudo apt install clang` |
| Fedora | `sudo dnf install clang` |
| Arch | `sudo pacman -S clang` |
| Mac | `xcode-select --install` |

On Windows, do all of this inside
[WSL](https://learn.microsoft.com/windows/wsl/install).

## Try an example

One of the examples is a chess game with an engine of its own:

```sh
cd ~/.flowt
flowt run examples/chess/chess.flowt
```

Open http://localhost:8090. Ctrl+C in the terminal ends the game.

Then open `~/.flowt/examples/chess/values.flowt` in an editor. It says what every
piece and every idea is worth, in hundredths of a pawn. Change a number, start
the game again, and it plays differently.

## Teach your agent

```sh
flowt skills
```

Now Claude Code, Codex, Cursor and others can write Flowt.
[Skills for your agent](/agents/skills) says more, and has other ways.

## Manual installation

To install without the script, take the file for your computer from the
[releases](https://github.com/ahutlet/flowt/releases), compare it with `SHA256SUMS`, unpack
it, and start `flowt/bin/flowt`.

## Updating and removing

The same command again updates Flowt. Examples that you changed stay, in a folder
beside the new ones. To remove Flowt, delete `~/.flowt` and `~/.local/bin/flowt`.
