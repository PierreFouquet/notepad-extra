# The bundled font: where it comes from and its licence

Notepad Extra works fully offline (#25), so it has to be able to show text on a computer without any
fonts. For that, one font family is part of the program. Its files are in this folder and are
registered with iced at the start (`src/fonts.rs`). All other fonts in the two pickers (#61) are the
ones installed on the user's computer.

## DejaVu Sans Mono

| Files | Styles | Licence | Source |
| --- | --- | --- | --- |
| `dejavu-sans-mono/DejaVuSansMono*.ttf` | Book, Bold, Oblique, Bold Oblique | DejaVu Fonts Licence, based on Bitstream Vera's, see `dejavu-sans-mono/LICENSE` | Debian's `fonts-dejavu-core` |

Why this font (ADR-0061):

- All its letters have the same width, and the editor is where that matters most.
- Its licence is permissive and fits the GPL-3. Unlike many fonts under the Open Font License, it has
  no Reserved Font Name. Such a name may not be used for a changed copy, which makes bundling
  several fonts awkward for packagers.
- Debian (`fonts-dejavu-core`) and Fedora (`dejavu-sans-mono-fonts`) both ship it. We embed the files
  for the Windows, macOS and AppImage builds, and a Debian or Fedora package can use the system's
  copy instead (#17, #7, #8).

The files are exactly as published. They have not been cut down or edited.

## The other fonts

Besides DejaVu Sans Mono, the pickers for the editor font and the interface font list every font
family installed on the computer.

- We do not bundle or pass on these fonts, so they bring us no licence duties.
- They work only while they are installed. DejaVu Sans Mono stays the default and always works.

## Updating the font

Replace the files in `dejavu-sans-mono/` with the files of the same name from Debian's
`fonts-dejavu-core` package or from DejaVu itself, unchanged. Update `LICENSE` with them.
