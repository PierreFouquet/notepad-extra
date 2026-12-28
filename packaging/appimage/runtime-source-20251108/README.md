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
| `alpine/` | the patches of [Alpine Linux](https://alpinelinux.org) 3.21 for musl and mimalloc |

The licence of each part is in its archive, and a patch is under the licence of the part it changes.

The published program was built with Alpine's packages of those last four. Their recipes are not in
here, because Alpine names no licence for them:
[musl](https://github.com/alpinelinux/aports/tree/efd4d5df7be0ea48d98512671f676fc5ceb14899/main/musl),
[zlib](https://github.com/alpinelinux/aports/tree/4c2722e7ecc1c5e3ba882429044a101497121223/main/zlib),
[zstd](https://github.com/alpinelinux/aports/tree/5c2ddf18f193dafdd25ae7391d96c7e30766eecd/main/zstd) and
[mimalloc](https://github.com/alpinelinux/aports/tree/5a1a5dc3216a69e3cd66a57ee07cb5ef01b8be39/community/mimalloc2).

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
