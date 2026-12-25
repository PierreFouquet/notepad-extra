# ADR-0201: A floor is reported 7 to 13 days before its date

Status: accepted
Date: 2026-12-15
Issue: #177
Governs: scripts/os-floors.sh

## Context

The check of the supported systems runs on Mondays (ADR-0083). At first it reported a date that was
a week or less away. A date on a Tuesday, as the ends of Windows releases are, was then announced
one day ahead.

## Decision

A review date or an end is reported from 13 days before it.

## Consequences

- The first warning comes at least a week ahead, whatever weekday the date falls on.
- A floor whose end is that close is reported for its end and not for its review date, so it shows
  up once.
