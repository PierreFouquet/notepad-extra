# Supported systems

Why each system on the list has the floor it has, where its dates come from, and how to change one.

The values themselves are in [`packaging/support-floors.toml`](../packaging/support-floors.toml),
and the table for users is in the [README](../README.md#supported-os-versions). If this page and the
file disagree about a value, the file is right and this page is out of date.

## Which releases count

- A release is supported for exactly as long as its vendor's standard support lasts (ADR-0078).
- Paid extensions, LTS add-ons and the Windows LTSC do not count (ADR-0079).
- A Windows version counts while any edition of it is supported (ADR-0080).
- One exception: Ubuntu 22.04 leaves on 2027-04-17 with GitHub's build machine (ADR-0081).
- The `.msi` and the macOS app refuse an older system. Nothing else does (ADR-0188, ADR-0189).

The app's own parts would run on older systems: winit asks for Windows 10, macOS 10.12 (11.0 on
Apple silicon) or glibc 2.17. So the vendors' dates alone decide.

## Changing a floor, a date or a list

Every floor is looked at again at each release and on its review date. The weekly check (ADR-0083)
opens an issue when a date is near, when it has passed, or when a list no longer matches the
vendors' releases. The first warning comes 7 to 13 days ahead.

1. Confirm the date on the vendor's own page. The `*_source` keys name it.
2. Raising a floor is always a separate issue and a separate change. Correcting a date or a list of
   releases is not raising a floor.
3. Change the value in `packaging/support-floors.toml`. In a list, the oldest release comes first,
   and it is the floor.
4. Change the copies that the file lists at its top.
   `declared_os_floors_match_the_support_floors_file` fails until all of them agree.
5. Update the section on this page: what was checked, when, and where.
6. Run the two commands of the check (AGENTS.md §6). CI does not run them on a pull request.

A release that its vendor has dropped leaves the lists too. The tests follow the lists (ADR-0183).

## macOS

Apple publishes security updates for the newest major version and the two before it. It announces no
end dates. A version drops out when the next one ships, each September.

- macOS 27 came out on [2026-09-14](https://support.apple.com/en-us/127257).
- The security updates of September 2026 covered 27, 26 (Tahoe) and 15 (Sequoia, [15.8.1 on
  2026-09-28](https://support.apple.com/en-us/149229)).
- They left out 14 (Sonoma), last updated before them on [2026-08-06 as
  14.8.9](https://support.apple.com/en-us/148172).

So the floor is 15. It runs on Intel and on Apple silicon, so there is a `.dmg` for each. macOS 26
is the last version for Intel, and 27 runs on Apple silicon only.

**Next:** in September 2027 macOS 28 ships and the floor becomes `26.0`. In September 2028 it
becomes `27.0`, and the Intel build can go.

**Adding a version:** wait until GitHub has a [machine for
it](https://github.com/actions/runner-images). `packaging/smoke-matrix.sh` has to know the machine's
name. A job for a machine that does not exist waits instead of failing.

## Windows

All dates are the last day with updates. They were checked on 2026-12-15.

| Version | Build | Home and Pro | Enterprise and Education |
| --- | --- | --- | --- |
| 11 23H2 | 22631 | 2025-11-11 | 2026-11-10 |
| 11 24H2 | 26100 | 2026-10-13 | 2027-10-12 |
| 11 25H2 | 26200 | 2027-10-12 | 2028-10-10 |
| 11 26H1 | 28000 | 2028-03-14 | 2029-03-13 |
| 11 26H2 | 26300 | 2028-10-10 | 2029-10-09 |

- **The floor is 24H2.** 23H2 is out of support in every edition (#174). 24H2 has its Enterprise and
  Education editions left, which is enough (ADR-0080).
- **Windows 10** left standard support on 2025-10-14. What remains does not count (ADR-0079):
  extended updates for consumers until 2027-10-12, Enterprise LTSC 2021 until 2027-01-12 and IoT
  Enterprise LTSC 2021 until 2032-01-13.
- **Windows 11 Enterprise LTSC 2024** is build 26100 and passes the floor like any 24H2.
- **Build numbers do not follow release dates.** 26H1 is above 26H2. The floor's build is therefore
  the lowest one among the supported versions.
- **Arm** has the same dates.
- **Windows Server** is not a Windows for PCs and is not checked (ADR-0189).

**Next:** on 2027-10-13 the floor becomes `11 25H2`, build `26200`. On 2028-10-11 the build becomes
`26300`, which is 26H2; 26H1 passes it.

**Reading the sources:** Microsoft's [release
information](https://learn.microsoft.com/en-us/windows/release-health/windows11-release-information)
gives the dates of the versions in its table. It no longer lists 23H2 and shows no date for 24H2
Home and Pro. Those come from the lifecycle pages for [Home and
Pro](https://learn.microsoft.com/en-us/lifecycle/products/windows-11-home-and-pro) and for
[Enterprise and
Education](https://learn.microsoft.com/en-us/lifecycle/products/windows-11-enterprise-and-education).
The lifecycle pages show each end as 06:59:59 Pacific time on the next morning. For 26H2 they
differ, with 10/10/2028 06:59:59 and 10/9/2029 08:00:00. There the dates of the release information
are used, and both are Patch Tuesdays.

**Testing:** GitHub offers no choice of Windows 11 versions, so the file has no list for Windows.
Windows 11 itself is there only for Arm, where the x86-64 packages run too. In #184 that was build
26200. For x86-64, Windows Server 2025 stands in. It is build 26100, like 24H2.

## Linux

Nothing stops an installation on Linux (ADR-0188). The floors are the releases that the packages are
built for and tested on. What decides is glibc: all packages are built on Ubuntu 22.04 with glibc
2.35, the lowest among the supported releases, so one build runs on all of them (ADR-0086).

### Debian

- Debian 12 (bookworm) left regular security support on
  [2026-07-12](https://www.debian.org/News/2026/20260712).
- Debian 13 (trixie, glibc 2.41) is the stable release and the floor.
- Debian supports the previous stable release for about a year after the next one ships. Debian 14
  is due in the middle of 2027, so the end of 13 is expected in August 2028. Debian announces the
  exact day then.

### Linux Mint Debian Edition

LMDE is Debian 13 with Mint's own packages. Its floor is Debian's, so the file keeps only the list.
Mint announces no end dates. LMDE 6 ended on 2026-01-01, eleven weeks after LMDE 7 came out, so 7
will leave before Debian 13 does.

### Ubuntu

- 22.04 (glibc 2.35) has standard security maintenance until 2027-05-31, but leaves earlier:
  ADR-0081.
- 24.04 (glibc 2.39) and 26.04 (glibc 2.43) are the newer LTS releases.
- 26.10 (glibc 2.44) came out on 2026-10-15. A release between two LTS ones is supported for nine
  months, so this one until July 2027.

**Next:** the review date is the day GitHub retires the build machine. By then the build moves to
24.04 and glibc 2.39, and the floor moves with it.

### Fedora

Fedora supports a release until four weeks after the release two versions later ships. Checked on
2026-12-15:

- Fedora 45 slipped to its second reserve date and shipped on 2026-11-03. So 43 ended on 2026-12-02,
  15 days later than planned (#174). [Fedora's list of ended
  releases](https://docs.fedoraproject.org/en-US/releases/eol/) and Bodhi's entry for 43 both say
  so.
- 44 (glibc 2.43) and 45 are supported.
- Fedora 46 is planned for 2027-04-20, with 2027-04-27 in reserve. That puts the end of 44 at
  2027-05-19 at the earliest. [Bodhi](https://bodhi.fedoraproject.org/releases/F44) provisionally
  gives 2027-06-02, which leaves room for a slip. Fedora announces the exact day when 46 ships.

**Reading the source:** the [schedule of Fedora
46](https://fedorapeople.org/groups/schedule/f-46/f-46-key-tasks.html) names the ending releases two
too low. Its "Fedora Linux 42 EOL auto closure" on 2027-05-19 is the end of 44, and its "Fedora
Linux 44 End of Life" on 2028-05-24 is the end of 46. The schedule of Fedora 45 does the same for 43
and 45, and Bodhi gives 46 that end.

### openSUSE Leap

- Leap 15.6 ended on 2026-04-30.
- Leap 16.0 (glibc 2.40) is maintained until 2027-10-31.
- Leap 16.1 (glibc 2.40) gets the same 24 months, until about November 2028.
- A Leap release leaves when the second release after it ships.

### glibc and the build machine

- The floor is the glibc of Ubuntu 22.04, because the packages are built there.
- GitHub gave notice for its `ubuntu-22.04` machine on 2026-09-17 and retires it on
  [2027-04-17](https://github.com/actions/runner-images/issues/14254). On 2027-03-23, 03-30, 04-06
  and 04-13 its jobs fail on purpose from 14:00 UTC to midnight.
- The floor and the machine move together, by that day, to Ubuntu 24.04 and glibc 2.39 (ADR-0081).
  Neither moves alone.
- GitHub moves `ubuntu-latest` to 26.04 [between 2026-10-19 and
  2026-11-19](https://github.com/actions/runner-images/issues/14748). No package is built on it.
- RHEL 9 is not on the list: its glibc is 2.34.
