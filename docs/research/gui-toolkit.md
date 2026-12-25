# GUI toolkits for the native app

Date: 2026-07-04
Issue: #26
Decision: ADR-0005, with the renderer in ADR-0006

The app was built on Tauri, which shows a web page in a window. This survey looked for a toolkit in
Rust that could replace it. It was done on 2026-07-03 and 2026-07-04, in the text and the comments
of #26. Versions and licences are from crates.io on 2026-07-04. #26 also planned a small trial app
in one or two toolkits; none is recorded there.

## What was compared

| | Question | Why it matters |
| --- | --- | --- |
| a | Does it work fully offline, and build from vendored crates? | The app never uses the network. No candidate was dropped for this |
| b | Are Windows and macOS first-class, on both chips? | They must not get worse than Linux |
| c | Does it have a real text editing widget? | Building one is a large job of its own |
| d | Does it draw without a graphics card? | Less weight, and it runs on small machines |
| e | Can distributions package it? | That was the reason for the rewrite: few crates, no C libraries |
| f | Can the app's behaviour be tested without a window? | The tests need a core without interface code |
| g | How stable is its interface? | A new release should not break the app |
| h | Does its licence fit GPL-3.0-or-later? | All that were rated fit |

## The two that remained

| | iced 0.14.0 (2025-12-07), MIT | fltk-rs 1.5.23, MIT over LGPL-2.1 with a static linking exception |
| --- | --- | --- |
| Windows and macOS | First-class | First-class, also on ARM |
| Editor widget | `text_editor`, on cosmic-text | `Fl_Text_Editor`, with undo and coloured text; weaker with complex scripts and input methods |
| Renderer | Software renderer (tiny-skia); the default one needs a graphics card | Its own software renderer |
| Packaging | Pure Rust | C++ and CMake; the smallest program of all, about 1 MB |
| Testing | Built around state, message and update, as the app's core is | Callbacks; no way to test without a window |
| Stability | Calls itself experimental; releases often break code | Practically frozen |
| Look | Not rated | Dated, and not like the system's own |

FLTK won on size, on drawing without a graphics card and on stability. It lost on the two points
that weighed most: a core that is tested without a window, and a tree that is pure Rust. System76's
editor cosmic-edit showed that iced can carry a real text editor.

## The others

| Toolkit | Why not |
| --- | --- |
| egui / eframe | Mature and light, but its text field is basic, and it lays out all text again on every frame |
| Slint | No code editor widget; its own markup language |
| GTK 4 with GtkSourceView, directly or through relm4 0.11.0 | The best editor and the best packaging on Linux, but Windows and macOS come second, and it is a tree of C libraries |
| Floem | Made by the Lapce editor team, with strong text editing, but young, with an unstable interface and few ready-made widgets |
| GPUI, from Zed | Needs a graphics card, no official Windows builds yet, many crates, frequent breaking changes; Zed's editor is not part of it |
| Makepad | Has a code editor, but needs a graphics card and its own language |
| libcosmic | It is iced with extra widgets, made for the COSMIC desktop |
| Freya | No code editor widget; Skia, its renderer, is a heavy C++ library |
| Vizia 0.4.0, Cushy | No code editor widget, need a graphics card, young |
| Ribir 0.3.0 | Its text editing calls itself rough, it needs a graphics card, and 0.4.0 had been in alpha for about 20 months |
| Xilem / Masonry | Experimental |
| azul 0.1.0 | No release since 2021-08-05 |
| Dioxus desktop, Sciter | They show a web page, which is what the app was moving away from |
| Qt, through qmetaobject-rs | A heavy C++ runtime, and its licensing |
| rinf | The interface is Flutter, not Rust |
| native-windows-gui | Windows only |
| Nuklear and IUP | Thin bindings to old C libraries |
| imgui-rs | Made for tools in games |
| libui, conrod, KAS, Druid, OrbTk, rui | Abandoned or niche |

Staying with Tauri would have cost nothing. But its web view brings bundled web code and hundreds of
crates, the two things that kept the app out of Debian and Fedora (#16, #17).
