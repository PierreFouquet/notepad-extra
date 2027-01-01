# Find and replace

Spec: docs/specs/find-and-replace.md

## Start

A new document with these six lines:

```text
The cat sat on the mat.
A Cat is not a category.
One cat, two cats.
A cat naps, a cat plays.
Price: 10 euro
Price: 25 euro
```

## Steps

1. Find out how often `cat` occurs, and walk through all the places.
2. Count only the places where `cat` is a whole word. Then type an `s` without clicking anywhere, look at
   the count, and take the `s` away again.
3. Count only those that are also written with small letters.
4. Replace the first of them with `dog`, and then all others at once.
5. Take the last replacement back.
6. Go straight to line 5.
7. Turn on regular expressions, a way to describe a pattern. Replace `(\d+) euro` with `EUR $1`
   everywhere.
8. Search for something that is not in the text.
9. Type `tea` on a new line at the end. Replace it with `teapot`, and take the replacement back.
10. Search for `Price`, with `Cost` as the replacement. Now select the word `naps` in the text with a
    double-click, and then replace all.
11. Press Ctrl+F and type `mat` straight away.
12. With the find bar open, double-click the last `cat` in the text, press Ctrl+H, type
    `cow` and choose `Replace`.
13. Type a new line `it was the the end`. Find every word that is written twice in a row, and replace
    each such pair with one of the two.

## Expected

1. The app shows that there are 7 matches, and which of them is selected. After the last one comes the
   first again.
2. Only 5 are left, because `category` and `cats` no longer count. The `s` goes into the search field, so
   the app now finds `cats`, once. The text stays as it is.
3. Only 4 are left, because `Cat` no longer counts.
4. The first change happens alone, and the next place is selected. Then all others change together,
   and nothing is selected afterwards.
5. All the places that changed together change back together, and the first `dog` stays. The `Undo`
   button and Ctrl+Z do the same, wherever the cursor is.
6. The status bar says `Ln 5, Col 1`, the start of `Price: 10 euro`.
7. The prices are now `EUR 10` and `EUR 25`.
8. The app says that there are no matches, and the text stays as it is.
9. The last line says `tea` again.
10. Two lines begin with `Cost`, and `naps` is still selected.
11. The app searches for `mat` and finds it once. What was in the field before is gone.
12. `cat` is in the search field, and exactly the one that was double-clicked has become `cow`.
13. The user finds the `\1` button, which also switches regular expressions on, and an expression such
    as `\b(\w+) \1\b` finds `the the`. With `$1` as the replacement, the line says `it was the end`.
