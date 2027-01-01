# Changes from outside

Spec: docs/specs/changes-from-outside.md

## Start

A small text file `notes.txt`, open in the app and also in another text editor, such as the one that
came with the system.

For step 12, a terminal in the folder of `notes.txt`, with one of these lines ready to run. It writes to
a second file there ten times a second, until it is stopped with Ctrl+C.

On Linux or macOS:

```bash
while sleep 0.1; do date >> busy.log; done
```

On Windows, in PowerShell:

```powershell
while ($true) { Get-Date >> busy.log; Start-Sleep -Milliseconds 100 }
```

## Steps

1. Add a line in the other program and save it there. Look at the app.
2. Take over the new text.
3. Add a word in the app without saving. Then change and save the file in the other program again, wait
   until the app says so, and add another word without clicking into the text.
4. Keep the text you have in the app.
5. Change and save the file in the other program once more, and then save in the app.
6. Do not overwrite the file.
7. Close the file and choose to save it, but do not overwrite the version of the other program. Then
   try the same by quitting the app. After that, save and overwrite it.
8. In the app, choose UTF-16 LE as the encoding of the file, and do not save.
9. Close the file in the other program. Now a program that uses the older encoding Windows-1252
   writes to it. For that, open a terminal in the folder of the file. On Linux or macOS, enter
   `printf 'caf\351\n' > notes.txt`. On Windows, in PowerShell, enter
   `[IO.File]::WriteAllBytes("$pwd\notes.txt", [byte[]](99, 97, 102, 233, 10))`. Take over the new
   text.
10. Choose UTF-8 as the encoding and save. Then let the older program write the file once more, with
    the same command as before, and take over the new text.
11. Delete or rename the file outside the app, and find out what happened to your text.
12. Save your text as `notes.txt` again. Run the line from above, and while it runs, change and save
    `notes.txt` in the other program.
13. Only on Linux or macOS, because Windows does not let everyone make links: stop the line, and run
    `mkdir other; echo one > other/real.txt; ln -s other/real.txt link.txt` in the same folder. Open
    `link.txt` in the app, and change and save `other/real.txt` in the other program.
14. On every system again: stop the line if it still runs, go back to `notes.txt` and take over its new
    text. Rename the file outside the app, and wait until the app says so. Then give the file its old
    name back, wait a few seconds, add a word in the app and save.
15. Delete the file outside the app. When the app says so, choose to keep the text in the editor. Make a
    new file with any other name in the same folder, and wait a few seconds. Then save in the app.
16. Make a new folder with a text file in it, and open that file in the app. Run the line from above in
    the new folder, so that it writes next to that file and not next to `notes.txt`. While it runs,
    change and save `notes.txt` in the other program, and within a second open any other file in the
    app. Then go back to `notes.txt`.
17. Stop the line. Make a new folder with a small text file in it, and open that file in the app. Delete
    the whole folder outside the app, and wait until the app says so. Make the folder and the file again
    with the same names and the same text, and wait a few seconds. Then change and save the file in the
    other program.
18. Only on Linux or macOS: run
    `mkdir v1 v2; echo one > v1/text.txt; echo two > v2/text.txt; ln -s v1 now` and open `now/text.txt`
    in the app. Run `ln -sfn v2 now`, and take over the new text when the app says that the file changed.
    Then change and save `v2/text.txt` in the other program.
19. Run the line from above again, and open `busy.log` in the app while it runs. When the app says that
    the file changed, keep the text you have. Type nothing, wait ten seconds, and close the tab.
20. Only on Linux or macOS: run `cp busy.log locked.log`, open `locked.log` in the app, and run
    `rm locked.log; echo secret > locked.log; chmod 200 locked.log`. When the app says that something
    happened to the file, choose to keep the text in the editor. Let the line from above run, run
    `echo more >> locked.log`, and wait ten seconds. Then save.
21. Only on Linux or macOS: run `mkdir -p top/sub; echo one > top/sub/text.txt` and open
    `top/sub/text.txt` in the app. Run `mv top old; mkdir -p top/sub; echo two > top/sub/text.txt`, add a
    word in the app and save. Do not overwrite the file. Then run `rm -r top`, save again, and do not
    overwrite it either.
22. Stop the line from above. Open two other small text files in the app and add a word to each. Then
    change and save both in the other program. Quit the app and choose to save everything. When the app
    asks about the first file, double-click the button that overwrites it.
23. Cancel that question. Open another small text file in the app and add a word. Then change and save it
    in the other program, and when the app says so, keep both versions.

## Expected

1. Within a few seconds the app says that the file changed on disk. The text in the app is still the
   old one.
2. The text in the app is the one from the other program, and the message is gone.
3. The message now also says that there are unsaved edits. Both words are there.
4. The message goes away, and the text stays as it was. The tab still shows that it is unsaved.
5. A question says that the file changed and asks whether to overwrite it.
6. The file still has the text of the other program, and the app still has yours.
7. Both times the question from step 5 comes before anything is written. The file and the app stay
   open, with your text, and the text of the other program is still in the file until you overwrite it.
8. The app names the new encoding, and your text has not changed.
9. The text is `café`, with an `é` and no strange character. The app names the encoding that the file
   has now, and nothing is unsaved.
10. The text is `café` again, with an `é` and no strange character. The app names the older encoding.
11. The app says that the file was deleted or moved and that the text is kept. It offers to save it
    somewhere else.
12. Within a few seconds the app says that the file changed on disk, although the line still runs.
13. Within a few seconds the app says that `link.txt` changed on disk.
14. When the file has its old name back, the message that it was deleted or moved goes away. The save
    asks nothing.
15. The message goes away and stays away. The save asks nothing, and the file is there again with the
    text from the app.
16. The app says that `notes.txt` changed on disk.
17. The message that the file was deleted goes away by itself when the folder is back. After the change
    the app says that the file changed on disk.
18. The app says both times that `text.txt` changed on disk.
19. The message goes away and stays away, and the tab shows that it is unsaved. The app asks before it
    closes the tab.
20. The app says that the file is there but cannot be read. The message goes away and stays away. The save
    asks before it writes over the file.
21. Both saves ask before anything is written. After the first one, `top/sub/text.txt` still says `two`.
    After the second one, there is no folder `top`.
22. The first file has your text. The app is still open and asks about the second file, which still has
    the text of the other program.
23. The file dialog starts in the folder of the file, without its name. Afterwards the old file has the
    text of the other program, and the new one has yours.
