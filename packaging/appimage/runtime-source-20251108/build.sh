#!/bin/sh
# Builds the start program of the AppImage (type2-runtime 20251108) from the files beside this
# script. Run it as root in a fresh container of alpine:3.21, because it replaces the files of
# the C library that programs are linked with:
#
#   docker run --rm -v "$PWD":/source:ro -v "$PWD/out":/out alpine:3.21 sh /source/build.sh /out
set -eux

SRC="$(cd "$(dirname "$0")" && pwd)"
OUT="$(cd "${1:-.}" && pwd)"
WORK="$(mktemp -d)"
cd "$WORK"

# The compiler and the build tools come from Alpine. What the runtime's own Dockerfile also
# installs of zstd, zlib and mimalloc is left out here.
apk add --no-cache bash build-base clang file autoconf automake libtool xz meson ninja cmake \
  samurai linux-headers eudev-dev gettext-dev

# The flags Alpine builds its packages with.
ALPINE_CFLAGS="-Os -fstack-clash-protection -Wformat -Werror=format-security -fno-plt"
jobs="$(nproc)"

# patches <recipe>: applies the patches of an Alpine recipe to the source in this folder.
patches() {
  for patch in "$SRC/alpine/$1"/*.patch; do patch -p1 <"$patch"; done
}

# musl, the C library. Its static files replace those of Alpine's package.
tar -xzf "$SRC/musl-1.2.5.tar.gz"
(
  cd musl-1.2.5
  patches musl
  echo 1.2.5 >VERSION
  CFLAGS="$(echo "$ALPINE_CFLAGS" | sed 's/-Os //')" ./configure --prefix=/usr --sysconfdir=/etc --enable-debug
  make -j"$jobs"
  cc $ALPINE_CFLAGS -c "$SRC/alpine/musl/__stack_chk_fail_local.c"
  ar r libssp_nonshared.a __stack_chk_fail_local.o
  rm -f /usr/lib/libc.a /usr/lib/libssp_nonshared.a /usr/lib/*crt1.o /usr/lib/crti.o /usr/lib/crtn.o
  make install-headers
  install -m 644 lib/*.a lib/*.o libssp_nonshared.a /usr/lib/
)

# None of the other three may be there from Alpine.
for library in libz.a libzstd.a libmimalloc.a; do
  [ ! -e "/usr/lib/$library" ]
done

tar -xzf "$SRC/zlib-1.3.1.tar.gz"
(
  cd zlib-1.3.1
  CFLAGS="$ALPINE_CFLAGS -O2" ./configure --prefix=/usr --static
  make -j"$jobs" install
)

tar -xzf "$SRC/zstd-1.5.6.tar.gz"
CFLAGS="$(echo "$ALPINE_CFLAGS" | sed 's/-Os/-O3/')" make -C zstd-1.5.6/lib -j"$jobs" PREFIX=/usr install-static install-includes

tar -xzf "$SRC/mimalloc-2.1.7.tar.gz"
(
  cd mimalloc-2.1.7
  patches mimalloc2
  # Alpine's libmimalloc.a is the secure build.
  CFLAGS="$(echo "$ALPINE_CFLAGS" | sed 's/-Os //') -D__USE_ISOC11" cmake -B out -G Ninja \
    -DCMAKE_BUILD_TYPE=Release -DMI_SECURE=ON -DMI_INSTALL_TOPLEVEL=ON -DCMAKE_INSTALL_PREFIX=/usr .
  cmake --build out
  cmake --install out
  ln -sf libmimalloc-secure.a /usr/lib/libmimalloc.a
  # The runtime has to get the static one.
  rm -f /usr/lib/libmimalloc*.so*
)

# libfuse, squashfuse and the runtime are built by the runtime's own scripts. They get the two
# archives from here instead of from the network.
tar -xzf "$SRC/type2-runtime-20251108.tar.gz"
mkdir bin
cat >bin/wget <<WGET
#!/bin/sh
case "\$1" in
  */fuse-3.15.0.tar.xz) cp "$SRC/fuse-3.15.0.tar.xz" . ;;
  */0.5.2.tar.gz) cp "$SRC/squashfuse-0.5.2.tar.gz" 0.5.2.tar.gz ;;
  *) echo "no source for \$1" >&2; exit 1 ;;
esac
WGET
chmod +x bin/wget
cd type2-runtime-20251108
PATH="$WORK/bin:$PATH" bash scripts/common/install-dependencies.sh
# The release says which commit it was built from.
echo https://github.com/AppImage/type2-runtime/commit/dd6cebe >src/runtime/version
bash scripts/build-runtime.sh
cp out/runtime-* "$OUT"/
