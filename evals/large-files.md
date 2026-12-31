# Large files

Spec: docs/specs/large-files.md

## Start

Two files with many lines, a small one, and one with a very long line. To make them:

On Linux or macOS, in a terminal:

```bash
seq 1 600000 > big.txt
seq 1 550000 > second.txt
seq 1 10 > small.txt
seq 1 100000 | tr '\n' ' ' > long.txt
```

On Windows, in PowerShell:

```powershell
1..600000 > big.txt
1..550000 > second.txt
1..10 > small.txt
(1..100000) -join ' ' > long.txt
```

The app is open, next to a window that shows the folder.

## Steps

1. Open `small.txt`.
2. Open `big.txt`, but do not go on when the app asks.
3. Drop `big.txt` and `second.txt` on the window together.
4. Open the one that is named first, and not the other.
5. Go to the last line of the open file, and type a word there.
6. Go back to `small.txt`. Outside the app, make it as long as `big.txt`: use the command for
   `big.txt` with the name `small.txt`. Let the app show the new text, but do not go on when the app
   asks.
7. Ask for the new text once more, and leave the question open. Outside the app, write `small.txt`
   again, this time with the numbers from 100 to 600100. Then go on in the app.
8. Open `long.txt`, and go on when the app asks. Type a word at the start of the text.

## Expected

1. The file opens at once, and the app asks nothing.
2. The app names the file and how many lines it has, and says that working in it may be slow.
   After cancelling, nothing has changed and `small.txt` is still shown.
3. The question is about one of the two files, and says that 1 more is waiting.
4. The first file opens in about a second. Then the same question comes for the other one, and after
   cancelling it does not open.
5. The last line is shown, and the word appears as it is typed.
6. The app says that the file changed on disk. When you ask for the new text, it says how many lines
   the file has now and that working in it may be slow. After cancelling, the ten lines are still
   there, and the app says again that the file changed.
7. The first line is 100, as it is in the file now. The app does not say any more that the file
   changed.
8. The app says that the file has a very long line. After going on, the numbers are shown in one line, and
   each letter that is typed appears within half a second.
