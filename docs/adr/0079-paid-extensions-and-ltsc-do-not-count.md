# ADR-0079: Paid extensions, LTS add-ons and LTSC do not count

Status: accepted
Date: 2026-10-10
Issue: #135
Governs: packaging/support-floors.toml, docs/supported-systems.md

## Context

ADR-0078 follows the vendor's standard support. Several vendors sell or offer more time after that:
Windows Extended Security Updates, Debian LTS, which volunteers and a company run, and Ubuntu
Expanded Security Maintenance. Microsoft also has a Long-Term Servicing Channel (LTSC). Windows 10
Enterprise LTSC 2021 has mainstream support until 2027-01-12, and the IoT edition until 2032-01-13.
Counting it would have kept Windows 10 on the list for years.

## Decision

Paid or opt-in extensions do not count as support. An LTSC release does not count either: Microsoft
reserves that channel for devices with a fixed purpose, not for general PCs.

## Consequences

- Windows 10 left the list with its standard support, although extended updates for consumers run
  until 2027-10-12.
- Debian leaves with its regular security support, about a year after the next stable release.
- An LTSC release that is new enough still works. Windows 11 Enterprise LTSC 2024 is build 26100,
  like every 24H2, and the installer accepts it.
- The weekly check (ADR-0083) must read the matching field of its database: the end of regular
  security support for Debian, not the end of Debian LTS.
