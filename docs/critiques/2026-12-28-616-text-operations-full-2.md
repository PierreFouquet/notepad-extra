# Second full review of the text operations in their own file

- **Issue:** #616
- **Reviewed:** `dfb5e3db` against `86870062`, the part that this one builds on, also in place of the
  reviews by part
- **Ran:** Architect, Tester, Simplifier, Plain-language editor, Performance, Data guardian, New
  contributor
- **Skipped:** the user personas, because nothing changes for users
- **Not tried:** the running app, a measurement, the lint, the coverage and the tests of the shell

No findings. A script compared the lines that `app.rs` lost with the new file, and they are all there in
the same order.

The reviewer broke the code in 5 ways, one at a time. A test of the core noticed three. The other two turn a
selection round that was made backwards. By reading, `rewrites_in_place_keep_the_scroll_position` in the
shell holds those.
