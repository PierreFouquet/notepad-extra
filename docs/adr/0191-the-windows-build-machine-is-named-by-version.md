# ADR-0191: Windows packages are built on a machine named by its version

Status: superseded by ADR-0282
Date: 2026-05-31
Issue: none
Governs: .github/workflows/release.yml, .github/workflows/packaging.yml

## Context

GitHub's name `windows-latest` moves to a newer Windows whenever GitHub decides so. A release build
would then run on another machine than the one before it, without any change of ours.

## Decision

The workflows that build and test the packages ask for `windows-2025` and `windows-11-arm`.

## Consequences

- A newer machine is a separate change, which the package tests then check.
- We have to notice ourselves when GitHub retires one.
- This covers Windows only. The Linux machine is named by version for another reason (ADR-0086), and
  the `.dmg` for Apple silicon is built on `macos-latest`.
