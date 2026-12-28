# ADR-0279: The source of the AppImage's runtime and libfuse is on the release page

Status: accepted
Date: 2026-12-27
Issue: #572
Governs: packaging/tool-versions.env, packaging/appimage/build-appimage.sh, packaging/appimage/fetch.sh, .github/workflows/release.yml

## Context

Every AppImage starts with a small program of the AppImage project, the type2-runtime, with libfuse
linked into it statically, and squashfuse, which calls it. libfuse is under the LGPL-2.1. As we read
its section 6, which is our reading and no legal advice, whoever gets the program must be able to
change libfuse and build the program again. So the licence text has to go with it, which it does
since #204, and the source has to be offered at the same place as the program (6 d), or promised in
writing for at least three years (6 c).

Three other ways were not taken:

- A written promise in the licence file. It needs no new files, but the maintainer would have to
  send the source to anybody who asks, for at least three years.
- Only a link to the other project's pages. It is the least work, but section 6 does not name it.
- The source inside the `.AppImage.tar.gz`. It would travel with every copy and need no upload of
  its own, but the download would grow from 6.5 to 11.2 MB for everybody.

## Decision

A release made from now on offers three archives next to the AppImage: the runtime's own source at
the tag we use, which holds its patch for libfuse and its build scripts, the source of the libfuse
it is built with, and the source of squashfuse, which calls libfuse. Their sums are pinned in
`packaging/tool-versions.env`.

The runtime also links zstd, zlib, musl and mimalloc. Their source is not offered, because none of
them calls libfuse. Releases 0.1.1 to 0.6.1 stay as they are, without source next to their
AppImage.

The AppImage build fetches and checks the three before it builds, also in the package checks of a
pull request. Without them it builds no AppImage. `release.yml` uploads an AppImage only after them,
and never deletes a source file that is already on the release page.

## Consequences

- The release page has three more files, 4.7 MB together. The text of the release says that they
  are not for installing.
- A new runtime needs a new sum for its source, and perhaps another libfuse or squashfuse. The
  build fails until all fit.
- If an upload of a source file breaks off and leaves a half entry on the release page, no AppImage
  goes up until somebody deletes that entry and runs the job again.
- A wrong sum shows on the pull request and not first at a release. For that, every build of an
  AppImage on GitHub downloads 4.7 MB more, from GitHub, where its tools come from already. On
  one's own computer only the first build does.
- For the runtime and squashfuse we take the archive that GitHub makes of a tag on demand: the
  runtime has no other file with its source, and the runtime's build script uses that archive of
  squashfuse. GitHub says it gives at least six months' notice before it changes how it packs these
  archives. If the bytes change all the same, the sum fails and there is no AppImage until we have
  compared the files in the new archive with the tag and pinned the new sum. A release made just
  then has no AppImage.
