# ADR-0279: All the source of the AppImage's runtime is on the release page

Status: accepted
Date: 2026-12-28
Issue: #572
Governs: packaging/appimage/runtime-source-20251108/files.txt, packaging/appimage/runtime-source-20251108/build.sh, packaging/appimage/fetch.sh, packaging/appimage/build-appimage.sh, .github/workflows/release.yml

## Context

Every AppImage starts with a small program of the AppImage project, the type2-runtime, with libfuse
linked into it statically. libfuse is under the LGPL-2.1. What follows is our reading of its
section 6, and no legal advice. The licence text has to go with the program, which it does since
#204. The source can be offered at the same place as the program (6 d). It is the source of libfuse
with its changes, and what uses libfuse as source or object code, so that somebody can change
libfuse and link the program again (6 a). That includes what is needed for making the program from
it. What normally comes with a main part of the system, such as the compiler, can be left out, unless
that part goes out with the program.

Linked into the runtime are libfuse, squashfuse, zstd, zlib, musl and mimalloc, and its own code.
libfuse, squashfuse and the runtime are built from source by the runtime's scripts. The other four
are ready-made packages of Alpine Linux 3.21, some with patches of Alpine's.

The ways not taken:

- Each file on its own on the release page. That would be 16 files.
- A plain `.tar.gz` of the app, without the runtime. No libfuse would be passed on, but the download
  would no longer be one file that opens by itself.
- Building the runtime ourselves for every release. The source would fit by construction, but every
  release would build Alpine's packages, and we would have a runtime of our own to look after.
- A written promise in the licence file. It needs no new file, but the maintainer would have to send
  the source to anybody who asks, for at least three years.
- Only a link to the other projects' pages. Section 6 does not name it.
- The source inside the `.AppImage.tar.gz`. It would travel with every copy, but everybody's
  download would grow by about 11 MB.

## Decision

A release made from now on offers `source-of-appimage-runtime-<release>.tar` next to the AppImage,
about 11 MB. It holds the original archives of the seven parts, Alpine's patches for musl and
mimalloc (zlib and zstd have none), a script that builds the runtime from them, and a short
description. Alpine's recipes are not in it: Alpine names no licence for them
(<https://gitlab.alpinelinux.org/alpine/aports/-/issues/9074>, open on 2026-12-28), and the script does
not need them. The description links to them.
`packaging/appimage/runtime-source-<release>/files.txt` lists every file with its sum and address.
The same files give the same bytes.

The AppImage build makes the archive before it builds anything else, also in the package checks of a
pull request. Without it there is no AppImage. `release.yml` uploads an AppImage only after the
archive, and never deletes an archive that is already on the release page.

The package checks keep the AppImages that they build for 90 days, and they can be downloaded from
the page of the run. So `packaging.yml` uploads the archive there too, for each chip.

Releases 0.1.1 to 0.6.1 stay as they are, with their AppImages and without this source.

Some code of GCC is in the program and not in the archive: a little start-up code (`crtstuff.c`), and
on aarch64 also 24 object files of libgcc, for floating-point numbers and atomic operations. All of
it is under the GPL or the LGPL with an exception that lets it be part of a program under any
licence. It comes with the compiler, so as we read section 6 its source can be left out. The script
gets it from Alpine, with the compiler.

The headers of the Linux kernel are used to compile, and are not a library that is linked. No code of
eudev or gettext, which the runtime's build installs too, is in the program.

## Consequences

What was shown: on 2026-12-28, the runtime of release 20251108 was built for x86_64 in a fresh
`alpine:3.21` container from the files of the archive. Only the compiler and the build tools came
from Alpine. Alpine's static zstd, zlib and mimalloc were not installed, and musl's static files were
deleted before ours went in. The result, put into an AppImage, opened its window in Debian 13 on X11
and Wayland, both mounted with FUSE and unpacked.

Compared with the published program, it was built from source files of the same 342 names by the
same compilers, and every function outside zstd has the same size. zstd's code is larger,
304 KB instead of 175 KB, because the script uses zstd's Makefile and not Alpine's recipe for it.
The whole file is 1.08 MB instead of 0.94 MB. Built once with that recipe instead, the file had the
published size, 944,632 bytes, but not the same bytes. The recipe runs zstd's tests first, to see
which code is used most. That takes about seven minutes more, so the script leaves it out.

Not shown: that the result is byte for byte the published one, which it is not, and that it builds on
aarch64, which was not tried.

- The release page has one more file. The text of the release says that it is not for installing.
- A new runtime needs a new folder with its list, script and description. The build fails without
  it. It also fails if the runtime's build script downloads a file that is not in the list. What
  Alpine's packages changed is not checked by anything: whoever raises the runtime looks that up
  again and repeats the build.
- If an upload of the archive breaks off and leaves a half entry on the release page, no AppImage
  goes up until somebody deletes that entry and runs the job again.
- A wrong sum shows on the pull request and not first at a release. For that, every build of an
  AppImage on GitHub downloads about 11 MB more, from GitHub and from Alpine's server of source
  files. On one's own computer only the first build does.
- For the runtime and squashfuse we take the archive that GitHub makes of a tag on demand. GitHub
  says it gives at least six months' notice before it changes how it packs these archives. If the
  bytes change all the same, the sum fails and there is no AppImage until we have compared the files
  in the new archive with the tag and pinned the new sum. The same holds if a server no longer has a
  file.
