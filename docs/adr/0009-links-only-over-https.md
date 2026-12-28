# ADR-0009: Links open only over https, in the user's browser

Status: accepted
Date: 2026-07-03
Issue: #40
Governs: crates/core/src/io.rs, crates/core/src/app/about.rs

## Context

The About window has links. The app itself never uses the network (ADR-0001), so it can only ask the
system to open them. A link handed to the system can do more than show a page: `file:` and
`javascript:` addresses do other things, and `https://github.com@evil.example` looks like GitHub but
leads to `evil.example`.

## Decision

A link opens only if it starts with `https://`, names a host, has nothing before an `@` in front of
the host, and holds no spaces or control characters. The core checks this and drops everything else.
A link that passes goes to the system's own program for links, which opens the user's browser.

## Consequences

- An unsafe link never reaches the system, and the tests prove it without opening a browser.
- The check looks only at the shape of the address. That is enough because every link in the app
  today is written into the program.
- If links from a document ever become clickable, this check is not enough. They need a real URL
  parser and a check of the host or a list of allowed hosts first.
- The app does not wait for the browser, so a slow one cannot hold up the editor.
