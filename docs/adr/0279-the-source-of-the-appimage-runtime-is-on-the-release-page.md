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
it, except what normally comes with the compiler or the system and is not part of the program
itself.

Linked into the runtime are libfuse, squashfuse, zstd, zlib, musl and mimalloc, and its own code.
libfuse, squashfuse and the runtime are built from source by the runtime's scripts. The other four
are ready-made packages of Alpine Linux 3.21, some with patches of Alpine's.

The ways not taken:

- Each file on its own on the release page. That would be 25 files.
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
about 11 MB. It holds the original archives of the seven parts, Alpine's recipes and patches for the
four that come from Alpine, a script that builds the runtime from them, and a short description.
`packaging/appimage/runtime-source-<release>/files.txt` lists every file with its sum and address.
The same files give the same bytes.

The AppImage build makes the archive before it builds anything else, also in the package checks of a
pull request. Without it there is no AppImage. `release.yml` uploads an AppImage only after the
archive, and never deletes an archive that is already on the release page.

Releases 0.1.1 to 0.6.1 stay as they are, with their AppImages and without this source.

Two things are in the program and not in the archive. A little start-up code of GCC (`crtstuff.c`)
is under the GPL with the GCC Runtime Library Exception, which lets it be part of a program under
any licence, and it comes with the compiler. No function of GCC's libgcc is in it. The headers of
the Linux kernel are used to compile, and are not a library that is linked. No code of eudev or
gettext, which the runtime's build installs too, is in it.

## Consequences

What was shown: on 2026-12-28, the runtime of release 20251108 was built for x86_64 in a fresh
`alpine:3.21` container from the files of the archive. Only the compiler and the build tools came
from Alpine. Alpine's zstd, zlib and mimalloc were not installed, and musl's static files were
deleted before ours went in. The result, put into an AppImage, opened its window in Debian 13 on X11
and Wayland, both mounted with FUSE and unpacked.

Compared with the published program, it was built from source files of the same 342 names by the
same compilers, and the code of libfuse, squashfuse and mimalloc has the same size. zstd's is larger,
304 KB instead of 175 KB, because the script uses zstd's Makefile and not Alpine's recipe for it.
The whole file is 1.08 MB instead of 0.94 MB.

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
