# ADR-0319: We carry a copy of syntect that stops where it gets no further

Status: accepted
Date: 2027-01-01
Issue: #716
Governs: vendor/syntect, Cargo.toml, crates/syntax/Cargo.toml, crates/iced/Cargo.toml

## Context

syntect works out the colours (ADR-0062). The rules of a language can send it back and forth between two of them while
it stays at the same letter. It has a guard against that, but not for every case. Then it never comes back: the window
freezes for good, and what was not saved is lost. For some texts, the app also takes about 460 MB more memory each
second. The file `xman.help`, which comes with X11, is enough, and so are an empty `.help` file and a line such as
`mail: me@-` in Scala.

The app cannot stop it from outside, because syntect only returns once it is done with the line.

Sublime Text, which these rules are written for, has a limit. After 33 such steps at one place, it leaves the rest of
the line alone. syntect has had the same limit on its main branch since December 2026, in a change of 14,000 lines. It
will be in syntect 6, which has no date yet, and `two-face` has to be ready for that one too.

We tried the limit with the languages of the app. In 1.1 million lines from 7,440 files, in 87 languages, no place ever
took more than 8 such steps, apart from the first two lines of `xman.help`. The most that we found in a short text is
10, in a `.csv` file with a single word in its first line. Two million random texts in all languages came to an end.

Not taken:

- Only change the rules of the three languages when the app is built, as with Bash (ADR-0303). There would be no copy to
  look after, but it helps only with the texts that we know of.
- A limit for the steps of a whole line, or for the time it takes. An ordinary line takes up to 2.5 steps for each
  letter, and a slow computer needs longer. So the limit would have to be high, and the window would stand still until
  it is reached.
- Wait for syntect 6. Until then, a file can cost somebody their work.

## Decision

`vendor/syntect` is 5.3.0 with one change, the limit from its main branch. If the rules take more than 33 steps at one
place without reading a letter, the rest of the line is not read. The next line goes on from there.

The copy is kept and checked like the others (ADR-0098). Besides the limit, only a missing `<'_>` goes in, which changes
nothing in the app but stops a warning in every build. The copy leaves out the languages and themes of syntect itself,
because the app has its own.

## Consequences

- syntect comes to an end in every line, because each place now takes a limited number of steps. A line can still
  take long if the search for one pattern does (ADR-0303), if it needs very many steps, such as 7 s for 16,000 `*` in
  VimL, or if very much is still open from the lines before it (#728).
- In such a line, everything behind that place has one colour. The next line goes on from there, so the lines behind it
  can have other colours than without it. After such a line in Scala, for example, the `foo` of `foo = 1` has the colour
  of a type.
- A test tries the known texts, an empty line, and random short ones in every language.
- It is the third copy, with 420 KB.
- Nine crates go, among them `plist` and `time`. syntect needs them to read theme files, and the app has none.
- `yaml-rust`, which nobody maintains any more, is needed only to build and to test. The app goes without it.
- The fuzz targets use the release, because they are a workspace of their own. They colour nothing.
- The copy goes when we take a release of syntect with this limit. The test stays.
