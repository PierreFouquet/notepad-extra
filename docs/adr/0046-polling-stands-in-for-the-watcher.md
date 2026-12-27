# ADR-0046: Polling stands in where the system's file watcher cannot

Status: accepted
Date: 2026-12-15
Issue: #171, #175
Governs: crates/iced/src/watch.rs

## Context

The folders of ADR-0045 are watched by the system itself, through the `notify` crate. That can fail
in two ways:

- The system refuses a folder because a limit is reached. On macOS, notify 9 lets one process watch
  as many folders as a twelfth of its limit on open files: 21 under the usual limit of 256. When the
  set of folders changes, the old watcher may still count for a moment while the new one starts.
  Linux has a limit per user, `max_user_watches`.
- The watcher cannot start at all. On Linux that happens once all programs of the user together hold
  as many inotify instances as `max_user_instances` allows, 128 by default.

Either way, the open files in the folders concerned got no notice of changes, and nothing said so.

## Decision

A folder that the system refuses because of a limit is polled instead, every two seconds, with
notify's `PollWatcher`. If the system's watcher cannot start, all folders are polled. Any other
failure, such as a folder that no longer exists, is left alone, because polling would fail there
too.

## Consequences

- No open file goes unwatched because of a limit. In a polled folder a change is noticed up to about
  two seconds later than elsewhere.
- Only refused folders are polled. Each round lists the folder and reads the details of its entries,
  in a separate thread, so polling every folder would be wasteful.
- A refused folder stays polled until the set of watched folders changes, even if there is room
  again earlier. Moving it back sooner would need a timer. Each change of the set tries the system's
  watcher first again.
- `PollWatcher` cannot start with a folder that is missing. The app looks for that one itself, also
  every two seconds (#414, ADR-0045).
- The two seconds are this project's own choice, not a recommendation of notify.
