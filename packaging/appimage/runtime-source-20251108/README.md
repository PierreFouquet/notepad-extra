# The source of the start program of Notepad Extra's AppImage

Every AppImage begins with a small program of the AppImage project,
[type2-runtime](https://github.com/AppImage/type2-runtime), release 20251108. It contains libfuse,
which is under the LGPL-2.1, so here is what you need to change libfuse and build the program again.

| File | What it is |
| --- | --- |
| `type2-runtime-20251108.tar.gz` | the program's own source, its patch for libfuse and its build scripts |
| `fuse-3.15.0.tar.xz` | libfuse |
| `squashfuse-0.5.2.tar.gz` | squashfuse |
| `musl-1.2.5.tar.gz`, `zlib-1.3.1.tar.gz`, `zstd-1.5.6.tar.gz`, `mimalloc-2.1.7.tar.gz` | musl, zlib, zstd and mimalloc |
| `alpine/` | the recipes and patches of [Alpine Linux](https://alpinelinux.org) 3.21 for those four |

Each archive and patch is under its own licence, which is inside it or named in the recipe.

## Building it

Unpack this archive, and in its folder run:

```sh
mkdir out
docker run --rm -v "$PWD":/source:ro -v "$PWD/out":/out alpine:3.21 sh /source/build.sh /out
```

The program is then `out/runtime-<processor>`. The compiler and the build tools come from
Alpine's servers. To use your own libfuse, put your `fuse-3.15.0.tar.xz` in its place. Its sum is checked, so
change that too, in `scripts/common/install-dependencies.sh` inside
`type2-runtime-20251108.tar.gz`.

An AppImage is the program followed by the files of the app. This puts yours in front of the
files of the published one:

```sh
offset=$(./notepad-extra.AppImage --appimage-offset)
{ cat out/runtime-x86_64; tail -c +$((offset + 1)) notepad-extra.AppImage; } >new.AppImage
chmod +x new.AppImage
```

The result is not byte for byte the published program. zstd in particular is built with its own
Makefile here, which is not how Alpine builds it.
