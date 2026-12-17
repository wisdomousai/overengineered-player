# overengineered-player

Plays [Sandbox Blues, episode 1](https://overengineered.ch/comics/sandbox-blues-1/) in the terminal as coloured characters.

```
npx overengineered-player
```

The film is about seven minutes long. It streams from overengineered.ch (13 MB).

## Keys

- space: pause
- left and right arrows: previous and next shot
- q or Esc: quit

## Terminal

A large window with a small font gives a sharper picture. The player uses 24-bit colour when `COLORTERM` is `truecolor` or `24bit`, and 256 colours otherwise.

## Source

The player reads `film.json` and `picture.h264` from https://overengineered.ch/film/sandbox-blues-1/terminal/. To play a copy, pass its folder or web address:

```
npx overengineered-player ./sandbox-blues-1
```

## Building

Needs Rust and a C and C++ compiler, because openh264 and ring are built from source.

```
cargo build --release
./target/release/overengineered-player
```

## Releases

Set the same version in `Cargo.toml` and `npm/overengineered-player/package.json`, including its `optionalDependencies`. Then publish a GitHub release named `v<version>`. The release workflow builds the platform binaries and publishes them to npm with the launcher. It needs trusted publishing set up on npmjs.com for each package.

## Licence

MIT
