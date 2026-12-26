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
2. Count only the places where `cat` is a whole word.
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

## Expected

1. The app shows that there are 7 matches, and which of them is selected. After the last one comes the
   first again.
2. Only 5 are left, because `category` and `cats` no longer count.
3. Only 4 are left, because `Cat` no longer counts.
4. The first change happens alone, and the next place is selected. Then all others change together,
   and nothing is selected afterwards.
5. All the places that changed together change back together.
6. The status bar says `Ln 5, Col 1`, the start of `Price: 10 euro`.
7. The prices are now `EUR 10` and `EUR 25`.
8. The app says that there are no matches, and the text stays as it is.
9. The last line says `tea` again.
10. Two lines begin with `Cost`, and `naps` is still selected.
