# Tabs

Spec: docs/specs/tabs.md

## Start

Three small text files with different content, for example `red.txt`, `green.txt` and `blue.txt`.
The app is open and shows nothing but an empty document.

## Steps

1. Open the three files, one after the other.
2. Go to the first file, add a word in the middle of it, and leave the cursor there.
3. Look at another file, come back to the first, and type a letter without clicking into the text.
4. Start a new, empty document next to the others, and type a word without clicking into it.
5. Open the first file again.
6. In the document named `Untitled`, save under the name of the second file, and agree to replace it.
7. Make the window so narrow that the names no longer fit, and go to a file whose name you cannot
   see.
8. Close one file that you did not change.
9. Using only the keyboard, go through the open files one after the other, forwards and back, and close
   one of them.
10. Close everything that is open.

## Expected

1. Each file has its own tab with its name. The empty document from the start is gone.
2. The name of the first file has a dot after it, which says that it is not saved.
3. The text and the added word are where they were, and the letter appears right after the word.
4. A tab named `Untitled` is at the right end, and it holds only that word.
5. The app goes to the tab the file already has, with the added word and the letter in it. There is no
   second tab with this name.
6. The app goes to the tab of the second file and says that the file is already open, so nothing was
   saved. The file on disk is as before.
7. A button says how many more tabs there are. It opens a list with their names, and a choice in the
   list shows that file.
8. The app asks nothing, the tab is gone, and the other files are still there.
9. The shortcuts you know from a browser change and close tabs. Nothing is typed into a file.
10. A question appears for each changed document before it closes. At the end an empty `Untitled` document
    is left, and the window is still open.
