# Large files

Spec: docs/specs/large-files.md

## Start

Two files with many lines, and a small one. To make them:

On Linux or macOS, in a terminal:

```bash
seq 1 60000 > big.txt
seq 1 55000 > second.txt
seq 1 10 > small.txt
```

On Windows, in PowerShell:

```powershell
1..60000 > big.txt
1..55000 > second.txt
1..10 > small.txt
```

The computer has at least 4 GB of free memory. The app is open, next to a window that shows the
folder.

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
   again, this time with the numbers from 100 to 60100. Then go on in the app.

## Expected

1. The file opens at once, and the app asks nothing.
2. The app names the file and how many lines it has, and says that opening can take a while and use
   much memory. After cancelling, nothing has changed and `small.txt` is still shown.
3. The question is about one of the two files, and says that 1 more is waiting.
4. The first file opens after a few seconds. Then the same question comes for the other one, and after
   cancelling it does not open.
5. The last line is shown, and the word appears as it is typed.
6. The app says that the file changed on disk. When you ask for the new text, it says how many lines
   the file has now and that loading it can take a while. After cancelling, the ten lines are still
   there, and the app says again that the file changed.
7. The first line is 100, as it is in the file now. The app does not say any more that the file
   changed.
