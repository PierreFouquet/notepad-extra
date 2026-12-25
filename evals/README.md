# First-contact checks

Can someone who has never seen the app do this, using only what is on screen? There is one file per
feature a user can see.

A user persona from [`../docs/reviewers/`](../docs/reviewers/README.md) runs a check on the built app
when a change touches that feature. The critique says how it went. CI does not run them.

- Do the steps as written. They say what to achieve, not where to click.
- Do not look anything up. If you have to, the check has failed at that step; write down what was
  missing.
- Compare with what is expected, and keep a screenshot of anything that differs.

A new one starts from [`TEMPLATE.md`](TEMPLATE.md).
