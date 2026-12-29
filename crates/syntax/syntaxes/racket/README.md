# The language Racket

- **From:** `resources/Racket.sublime-syntax` of
  [17451k/sublime-racket](https://github.com/17451k/sublime-racket), commit
  `1abb984c981d5accbfd99a65ff3b46b04329816b`. The project was `follesoe/sublime-racket` before, and
  `bat` still calls it that.
- **Licence:** MIT, Copyright (c) 2026 Ilya Shchepetkov. The text is in [LICENSE](LICENSE).
- **Our changes:** none. The project makes this file with `tools/gen_syntax.rkt` from
  `tools/syntax_template.yaml`, so it takes changes only there.

It takes the place of the older version in `two-face`, which has no licence (ADR-0286).

For a newer version, copy that file and `LICENSE` here again, and write the new commit above and in
`THIRD-PARTY.md`. Then run the tests of `notepad-syntax`. One of them fails if the text of the licence
has changed. Then change it in `packaging/licences/syntaxes-and-themes-by-hand.txt` too, and its
copyright line above and in `THIRD-PARTY.md`, and run
`LICENSE_AUDIT_ONLINE=1 bash scripts/license-audit.sh --write`.
