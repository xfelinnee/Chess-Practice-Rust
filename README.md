# Chess Practice Rust

An offline chess trainer for Windows. Play bots, get coached on your mistakes, learn openings and solve puzzles.

Made by [xfelinnee](https://github.com/xfelinnee).

![A coached game after a blunder](docs/screenshot.png)

## Download

Get `Chess-Practice.exe` from the [latest release](https://github.com/xfelinnee/Chess-Practice-Rust/releases/latest) and double-click it. It is one file with nothing to install. It needs 64-bit Windows 10 or 11.

The first time you open it, Windows may say "Windows protected your PC". That happens because the program isn't signed. If you downloaded it from this page and want to run it, click **More info**, then **Run anyway**. You can also build it yourself with the steps below.

## Features

- **Play**: bots at 200, 500, 1000, 1500, 2000, 2200 and 2500.
  - *With coach*: stops you on a mistake, says what went wrong, and lets you take it back and try again. Hints and threat warnings too. Unrated.
  - *Rated, no help*: counts toward your rating.
- **Openings**: seven sharp openings and traps. Each one has a guided lesson, "what if they do this instead" lessons, and practice games where the opponent picks a reply and sometimes goes off script.
- **Puzzles**: about 115,000 of them. Rated puzzles, practice by level and theme, timed Rush, and puzzles made from your own mistakes.
- **Review games**: every move graded, with the better move shown, retry, and "Play from here".
- **Progress** and **Settings**.

Keys: left/right arrows step through moves, F flips the board. An unfinished game is saved and picks up where you left it.

## Build it yourself

You need [Rust](https://rustup.rs) and the Visual Studio C++ Build Tools.

```powershell
git clone https://github.com/xfelinnee/Chess-Practice-Rust.git
cd Chess-Practice-Rust
cargo run --release
```

The program ends up at `target\release\chess-practice.exe`. It is a single file, so you can move it anywhere.

Run the tests with:

```powershell
cargo test --profile fast --lib
```

It needs a 64-bit processor from about 2009 or later.

## Privacy

The app works offline. It has no accounts, no tracking and no network code. The only link out is the optional "Lichess" link on a puzzle, which opens in your browser.

Ratings, games and settings are saved on your own PC in `%APPDATA%\ChessPractice\profile.json`. Copy that file to back them up, or delete it to start over.

## Bot ratings

The 1500, 2000, 2200 and 2500 bots were tested in matches against Stockfish 18 limited to the same rating, and scored about even. The 200, 500 and 1000 bots are estimates, because Stockfish can't be limited below 1320. None of them were measured against people, so expect some difference from online ratings.

## Openings

The moves were checked with the app's own engine. "Common", "Sometimes" and "Rare" are a judgment about beginner games, not measured statistics. The Stafford and Englund gambits are objectively weak and rely on the other player not knowing the answer.

The lessons are plain text in `assets/openings.txt`. Edit them or add your own, then rebuild.

## Building on an exFAT drive

Cargo can't unpack some libraries on exFAT, because exFAT can't store file dates before 1980. If you keep a Rust toolchain in a `.toolchain` folder inside the project, `dev-env.ps1` points the current shell at it and `python -I tools/fetch-crates.py` unpacks the libraries. On a normal NTFS drive you don't need either.

## Credits

- Puzzles: [Lichess puzzle database](https://database.lichess.org/#puzzles), public domain (CC0)
- Window and buttons: [egui](https://github.com/emilk/egui)
- All libraries and their licenses: [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt)
