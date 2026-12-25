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
7. With a regular expression, turn `10 euro` into `EUR 10` and `25 euro` into `EUR 25`.
8. Search for something that is not in the text.

## Expected

1. The number of matches is shown, and which of them is selected. After the last one comes the first
   again.
2. The number is smaller: `category` and `cats` no longer count.
3. The number is smaller again: `Cat` no longer counts.
4. The first change happens alone, and the next place is selected. Then all others change together.
5. All the places that changed together change back together.
6. The cursor is at the start of `Price: 10 euro`.
7. Both prices are changed, for example with `(\d+) euro` and `EUR $1`.
8. The app says that there are no matches, and the text stays as it is.
