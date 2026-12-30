# ByteVC2 decoder

The patch is from https://github.com/wxyzh/ffmpeg-bvc2 at commit
`04f87d26d67162c0f73c3d9bd1870fd5900f3aee`, originally adapted from
librempeg by Paul B Mahol. It applies to jellyfin-ffmpeg commit
`f6e945886e17c2cf882143bd98222b1bd66ffe28`. The resulting FFmpeg build
is GPL version 3 or later. Its source and build instructions are available
from the linked repositories and `scripts/bytevc2.rs`. The builder also
pins x264 source from https://github.com/mirror/x264 and builds it statically.

Run `cargo xtask bytevc2` from the workspace. On Linux x86_64 it writes the optional
binary and source archives to `dist/bytevc2/`. The source archive includes
both pinned upstream tarballs. To rebuild offline, run these commands at the
root of the extracted source archive with a Rust 2024 toolchain. The builder
uses only the Rust standard library and the native build tools.

```sh
rustc --edition=2024 scripts/rebuild.rs -o rebuild
./rebuild
```

Place `yingke-bvc2-ffmpeg` alongside `yingke`, or set `YINGKE_BVC2_FFMPEG`
to the executable path. The main application can be built independently.
