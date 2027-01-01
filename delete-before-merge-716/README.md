# DELETE THIS FOLDER BEFORE THE MERGE

It holds tools for the work on #716, so that somebody on another computer can go on with it. It is not part of
the app. The last commit before the pull request is ready removes it: `git rm -r delete-before-merge-716`.

Run everything from the root of the repository.

## `opens.py`: does the finished app survive a file?

```bash
cargo build --release --package notepad-iced
python3 delete-before-merge-716/opens.py target/release/notepad-extra /usr/share/X11/xman.help
```

It needs Linux with `xvfb` and `python3-xlib`. `xman.help` is in the package `x11-apps`. An empty file called `x.help`
freezes the app too.

Before the fix (the code of `main` at 7c85f4a7):

| File | Processor | Memory | Page Down |
| --- | --- | --- | --- |
| `xman.help` | 100 %, without end | 354, 702, 1050, 1376 MB after 1, 2, 3, 4 s | nothing happens |
| `AGENTS.md` | 0 % | 47 MB | works |

With the fix, `xman.help` has to look like `AGENTS.md`.

## `speed.rs`: is colouring as fast as before, and are the colours the same?

Run it with the code of `main` and with that of the branch, on the same computer and with the same files.
`speed.rs` itself was tried, but these steps as a whole were not run to the end yet:

```bash
git worktree add ../before-716 7c85f4a7
git -C ../before-716 ls-files '*.rs' '*.toml' '*.yml' '*.sh' '*.md' | sed "s|^|$(realpath ../before-716)/|" > /tmp/files-716.txt
for folder in ../before-716 .; do
  cp delete-before-merge-716/speed.rs "$folder/crates/syntax/tests/tmp_speed.rs"
  (cd "$folder" && FILES=/tmp/files-716.txt cargo test --release -p notepad-syntax --test tmp_speed -- --nocapture)
  rm "$folder/crates/syntax/tests/tmp_speed.rs"
done
git worktree remove --force ../before-716
```

Each of the four passes prints the time and a number. The number has to be the same in both, because it stands for
the scopes of every line. The times should be as far apart as those of two passes. Without the fix, one computer
took 10.8 to 11.7 s for 132,024 lines.

## `make-patch.sh`: the patch file of the copy

It writes `vendor/syntect/notepad-extra.patch` after a change in `vendor/syntect`. Then
`bash scripts/vendored-crates.sh check` has to pass.
