# ADR-0279: The source of the AppImage's runtime and libfuse is on the release page

Status: accepted
Date: 2026-12-27
Issue: #572
Governs: packaging/tool-versions.env, packaging/appimage/build-appimage.sh, .github/workflows/release.yml

## Context

Every AppImage starts with a small program of the AppImage project, the type2-runtime, with libfuse
linked into it statically. libfuse is under the LGPL-2.1. As we read its section 6, which is our
reading and no legal advice, whoever gets the program must be able to change libfuse and build the
program again. So the licence text has to go with it, which #204 adds, and the source has to be
offered at the same place as the program (6 d), or promised in writing for at least three years (6 c).

Three other ways were not taken:

- A written promise in the licence file. It needs no new files, but the maintainer would have to
  send the source to anybody who asks, for at least three years.
- Only a link to the other project's pages. It is the least work, but section 6 does not name it.
- The source inside the `.AppImage.tar.gz`. It would travel with every copy and need no upload of
  its own, but the download would grow from 6.5 to 11.2 MB for everybody.

## Decision

A release made from now on offers two archives next to the AppImage: the runtime's own source at the
tag we use, which holds its patch for libfuse and its build scripts, and the source of the libfuse
it is built with. Their sums are pinned in `packaging/tool-versions.env`. The other parts of the
runtime, such as squashfuse, are not in them: its build script downloads them.

The AppImage build fetches and checks both before it builds, also in the package checks of a pull
request. Without them it builds no AppImage. `release.yml` uploads an AppImage only after them, and
never deletes a source file that is already on the release page.

## Consequences

- The release page has two more files, 4.6 MB together. The text of the release says that they are
  not for installing.
- A new runtime needs a new sum for its source, and perhaps another libfuse. The build fails until
  both fit.
- If an upload of a source file breaks off and leaves a half entry on the release page, no AppImage
  goes up until somebody deletes that entry and runs the job again.
- A wrong sum shows on the pull request and not first at a release. For that, every build of an
  AppImage on GitHub downloads 4.6 MB more, from where its tools come already. On one's own computer
  only the first build does.
- The runtime has no release file with its source, only the archive that GitHub makes of the tag on
  demand. GitHub says it gives at least six months' notice before it changes how it packs these
  archives. If the bytes change all the same, the sum fails and
  there is no AppImage until we have compared the files in the new archive with the tag and pinned
  the new sum. A release made just then has no AppImage.
