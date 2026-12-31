# ADR-0315: A file with many very long lines asks first, too

Status: accepted
Date: 2026-12-31
Issue: #162
Governs: crates/iced/src/large_file.rs

## Context

The app asks before it opens a file of 500,000 lines, of 32 MiB, or with a line of 500,000 bytes (ADR-0298). A line
that is laid out needs many times its size in memory (ADR-0314), and all lines on screen are laid out at once. So a file
of 29 MB with 60 lines of 499,000 bytes opened without a question, and needed 4.4 GB. With the limits from before
ADR-0298, the app asked about such a file from 8 MiB on.

Not taken: a lower limit for the size of every file, or for a single line. Files with ordinary lines are fast up to
32 MiB, and one line of 500 KB needs only 130 to 250 MB.

## Decision

The app also asks if the lines of more than 100,000 bytes are 4 MiB or more together. The reason it gives is
`has many very long lines`. Everything else is as in ADR-0298, to which this adds.

## Consequences

- Without a question, such a file needs about 2 GB when it opens: measured with lines of `a a a`, 8 of them with 499,999
  bytes, and 41 with 102,000. While paging through the second file, it was up to 2.2 GB.
- Lines of up to 100,000 bytes are not counted. 60 of them needed 1.8 GB, and up to 3.1 GB while paging through them.
  335 of them, which is just below 32 MiB, needed 1.8 GB too, and 5.7 to 7.4 GB after paging through them. A
  higher window shows more of them at once, and needs more.
- All of these lines count, although only those on screen are laid out. So the app also asks about a file that has
  them far apart, such as a notebook with many pictures in it.
