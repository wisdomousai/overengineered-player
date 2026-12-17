# overengineered-player

Plays [Sandbox Blues, episode 1](https://overengineered.ch/comics/sandbox-blues-1/) in the terminal as coloured characters.

```
npx overengineered-player
```

The film is about seven minutes long. It streams from overengineered.ch (13 MB).

## Keys

- space: pause
- left and right arrows: previous and next shot, or 10 seconds back and forward in a film without shots
- q or Esc: quit

## Terminal

A large window with a small font gives a sharper picture. The player uses 24-bit colour when `COLORTERM` is `truecolor` or `24bit`, and 256 colours otherwise.

## Source

The player reads `film.json` and `picture.h264` from https://overengineered.ch/film/sandbox-blues-1/terminal/. To play a copy, pass its folder or web address:

```
npx overengineered-player ./sandbox-blues-1
```

## Making a film from a video

A film is a folder with two files: `picture.h264`, the video, and `film.json`. To make one from `movie.mp4`:

```
mkdir my-film
ffmpeg -i movie.mp4 -an \
  -vf "fps=30,scale=320:180:force_original_aspect_ratio=decrease,pad=320:180:(ow-iw)/2:(oh-ih)/2" \
  -c:v libx264 -profile:v baseline -pix_fmt yuv420p -crf 30 \
  -x264-params keyint=60:min-keyint=60:scenecut=0 \
  -f h264 my-film/picture.h264
```

Then write `my-film/film.json`:

```json
{ "title": "My film", "fps": 30, "keyint": 60 }
```

Play it with `npx overengineered-player ./my-film`, or put the folder on a web server and pass its address.

About the settings:

- `fps` and `keyint` in `film.json` must match the ones given to ffmpeg.
- The player decodes the H.264 Baseline profile only.
- The player finds a frame by starting at the keyframe before it, so keyframes have to come every `keyint` frames. `scenecut=0` stops x264 from adding others.
- The picture is shown at 16:9. The pad adds black bars to video of another shape.
- 320×180 is enough for a terminal up to 320 columns wide. A larger picture makes the file bigger without adding much detail.
- The player has no sound, so `-an` leaves it out.
- At these settings the Sandbox Blues film, seven minutes long, is 13 MB.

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
