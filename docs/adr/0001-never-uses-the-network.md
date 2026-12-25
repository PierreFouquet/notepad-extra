# ADR-0001: The app never uses the network

Status: accepted
Date: 2026-07-03
Issue: #25, #6
Governs: crates/core/src/io.rs

## Context

The first version loaded its whole editor from a web server, so it did not work without a
connection. That was corrected on 2026-05-31. The next day #6 went further: plugins should work
offline, and the app as a whole should not touch the network at all. When the app was rewritten, #25
made this a hard constraint that every choice had to meet.

## Decision

The app never opens a network connection. It has no telemetry, does not look for updates, and loads
no fonts, pictures or language data from elsewhere. Everything it needs is inside the program. It
can also be built without a network, from copies of the crates it uses.

## Consequences

- Fonts, languages and themes are compiled in (ADR-0061, ADR-0063).
- A link opens in the user's own browser; the app does not fetch it (ADR-0009).
- The app cannot tell the user that a newer version exists.
- Plugins have no network either (ADR-0010, ADR-0013).
- A package in a distribution or an app store may not add telemetry or its own updater (#110).
- No crate that can open a connection belongs in `Cargo.lock`. On 2026-07-18 it held none.
