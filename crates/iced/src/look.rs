//! How the window looks, as far as a test can tell (#673, ADR-0292). The sizes and gaps in the
//! code are the ones of `docs/design/app.md`, no label is cut off, and edges line up. For everything
//! else there are pictures, which `WRITE_PICTURES=<folder>` makes for a reviewer.
//!
//! A new state of the window goes into [`states`], or nobody measures it.

use super::test_support::ui::{after_the_pause, checked, send};
use super::test_support::{
    changed_meta, close_tab, code_of, file_read, open_file, paste, read_as, sources,
};
use super::*;
use crate::large_file::tests::many_lines;
use iced::widget::{button, text_input};
use iced::{Padding, Rectangle, Size};
use iced_test::selector::Candidate;
use iced_test::simulator::{Simulator, Snapshot};
use std::collections::BTreeSet;
use std::sync::LazyLock;

// ---- The numbers in the code and on the design list ----

const LIST: &str = include_str!("../../../docs/design/app.md");

/// What stands for the file of a part that keeps the size iced gives it.
const ICED: &str = "iced";

/// Which files set the text size or the padding of the parts on the design list. A part is found by
/// the start of its name, because one name has a number in it.
const SET_IN: [(&str, &[&str]); 16] = [
    ("Buttons, labels, tabs, status bar", &[ICED]),
    ("Dropdowns and their menus", &["chrome.rs"]),
    ("Pills", &["status_bar.rs"]),
    ("The heading of a panel", &["about.rs"]),
    ("The message over the whole window", &["opening.rs"]),
    ("Buttons, dropdowns, tabs", &[ICED, "tab_bar.rs"]),
    ("The button `▾ N more`", &["tab_bar.rs"]),
    ("Zoom buttons, inside an outline", &["toolbar.rs"]),
    ("Text fields", &[ICED]),
    ("Toolbar", &["toolbar.rs"]),
    ("Controls bar", &["controls_bar.rs"]),
    ("Status bar", &["status_bar.rs"]),
    (
        "Questions, find bar",
        &["questions.rs", "outside_changes.rs", "find_bar.rs"],
    ),
    ("The right-click menu", &["context_menu.rs"]),
    ("The list of further tabs", &["tab_bar.rs"]),
    ("About", &["about.rs"]),
];

/// What the code gives instead of a number: the user picks the size of the editor's text, and
/// `wrap_items` gets its gap from its caller.
const NO_NUMBER: [&str; 2] = ["f32::from(self.core.preferences().font_size)", "spacing"];

/// A text size, a gap or a padding, with the file that sets it.
type Value = (String, String);

/// The words between `before` and the next `after`.
fn between<'a>(text: &'a str, before: &str, after: &str) -> &'a str {
    let (_, rest) = text
        .split_once(before)
        .unwrap_or_else(|| panic!("no {before:?}"));
    rest.split_once(after)
        .unwrap_or_else(|| panic!("no {after:?}"))
        .0
}

fn padding_value(file: &str, above: &str, left: &str) -> Value {
    (file.into(), format!("padding {above} and {left}"))
}

/// The values on the design list `list`.
fn listed(list: &str) -> BTreeSet<Value> {
    let sizes = between(list, "## Text sizes and spacing", "\n## ");
    let mut values = BTreeSet::new();
    for gap in between(sizes, "Gaps are ", " px").split([',', ' ']) {
        if gap.parse::<u32>().is_ok() {
            values.insert((String::new(), format!("gap {gap}")));
        }
    }
    for row in sizes.lines().filter(|line| line.contains(" px |")) {
        let cells: Vec<_> = row.trim_matches('|').split('|').map(str::trim).collect();
        let files = SET_IN.iter().find(|(part, _)| cells[0].starts_with(part));
        let (_, files) = files.unwrap_or_else(|| panic!("add {:?} to SET_IN", cells[0]));
        let numbers: Vec<_> = cells[1..]
            .iter()
            .map(|n| n.trim_end_matches(" px"))
            .collect();
        for file in *files {
            values.insert(match numbers[..] {
                [size] => (file.to_string(), format!("text {size}")),
                [above, left] => padding_value(file, above, left),
                _ => panic!("what are the numbers in {row:?}?"),
            });
        }
    }
    // These are in a sentence, or beside the name of a part.
    let outline = between(sizes, "inside an outline of ", " px");
    let beside = between(sizes, "The find bar stands ", " px from the sides");
    let below = between(sizes, "the list of further tabs ", " px below the tabs");
    values.insert(padding_value("toolbar.rs", outline, outline));
    values.insert(padding_value("find_bar.rs", "0", beside));
    values.insert(padding_value("tab_bar.rs", below, "0"));
    values
}

/// What is in the brackets of each `call` in `code`, such as `.padding(`.
fn arguments<'a>(code: &'a str, call: &str) -> Vec<&'a str> {
    let argument = |(at, _): (usize, &str)| {
        let rest = &code[at + call.len()..];
        let mut open = 1;
        let end = rest.find(|c| {
            open += i32::from(c == '(') - i32::from(c == ')');
            open == 0
        });
        rest[..end.expect("a closing bracket")]
            .trim()
            .trim_end_matches(',')
    };
    code.match_indices(call).map(argument).collect()
}

/// The number that `argument` stands for in `code`. It can be the name of a constant.
fn number(code: &str, argument: &str) -> Option<String> {
    let constant = format!("const {argument}: f32 = ");
    let written = code.split_once(&constant).map_or(argument, |(_, rest)| {
        rest.split(';').next().unwrap_or_default()
    });
    Some(written.parse::<f32>().ok()?.to_string())
}

/// The values in `sources`, and those that iced has where our code sets none.
fn in_the_code(sources: &[(String, String)]) -> BTreeSet<Value> {
    let from_iced =
        |padding: Padding| padding_value(ICED, &padding.top.to_string(), &padding.left.to_string());
    let size = iced::Settings::default().default_text_size.0;
    let mut values = BTreeSet::from([
        (ICED.into(), format!("text {size}")),
        // Dropdowns have it too.
        from_iced(button::DEFAULT_PADDING),
        from_iced(text_input::DEFAULT_PADDING),
    ]);
    for (file, source) in sources {
        // The editor widget is iced's file (ADR-0068), and here the calls are only named.
        if file == "text_editor.rs" || file == "look.rs" {
            continue;
        }
        let code = code_of(source);
        let read = |argument: &str| {
            number(&code, argument).unwrap_or_else(|| panic!("{file}: what is {argument:?}?"))
        };
        for call in [".size(", ".text_size(", ".spacing("] {
            for argument in arguments(&code, call) {
                // `size()` without a number asks for a size.
                if argument.is_empty() || NO_NUMBER.contains(&argument) {
                    continue;
                }
                let value = read(argument);
                if call != ".spacing(" {
                    values.insert((file.clone(), format!("text {value}")));
                } else if value != "0" {
                    values.insert((String::new(), format!("gap {value}")));
                }
            }
        }
        for argument in arguments(&code, ".padding(") {
            let pair = argument.trim_matches(['[', ']']).split_once(',');
            values.insert(if let Some((above, left)) = pair {
                padding_value(file, &read(above.trim()), &read(left.trim()))
            } else if argument.starts_with("iced::padding::top(") {
                padding_value(file, &read(between(argument, "top(", ")")), "0")
            } else {
                padding_value(file, &read(argument), &read(argument))
            });
        }
    }
    values
}

#[test]
fn the_sizes_and_gaps_in_the_code_are_the_ones_on_the_design_list() {
    let (listed, in_the_code) = (listed(LIST), in_the_code(&sources()));
    let only = |a: &BTreeSet<Value>, b| a.difference(b).cloned().collect::<Vec<_>>();
    assert_eq!(
        only(&in_the_code, &listed),
        [],
        "not in docs/design/app.md. Change the code, or the list if the maintainer has accepted it"
    );
    assert_eq!(
        only(&listed, &in_the_code),
        [],
        "in docs/design/app.md, but not in the code"
    );
}

#[test]
fn a_size_or_gap_that_only_one_of_the_two_has_is_noticed() {
    let list = |from: &str, to: &str| {
        assert!(
            LIST.contains(from),
            "{from:?} has changed, so change it here too"
        );
        listed(&LIST.replacen(from, to, 1))
    };
    let on_the_list = listed(LIST);
    for (from, to) in [
        ("| Pills | 11 px |", "| Pills | 12 px |"),
        ("| Pills | 1 px | 9 px |", "| Pills | 1 px | 8 px |"),
        ("| 14 px |", "| 15 px |"),
        ("| 16 px | 28 px |", "| 16 px | 16 px |"),
        ("Gaps are 2, 4, 6, 8 or 16 px", "Gaps are 2, 4, 6 or 16 px"),
        ("an outline of 1 px", "an outline of 2 px"),
        ("bar stands 8 px", "bar stands 10 px"),
        ("tabs 4 px below", "tabs 6 px below"),
    ] {
        assert_ne!(list(from, to), on_the_list, "{to}");
    }

    let sources = sources();
    let in_our_code = in_the_code(&sources);
    for (file, from, to) in [
        ("status_bar.rs", ".padding([4, 12])", ".padding([4, 8])"),
        // The other questions still have the old one.
        ("questions.rs", ".padding(10)", ".padding(16)"),
        (
            "context_menu.rs",
            ".padding(4)",
            ".padding(iced::padding::top(4))",
        ),
        ("about.rs", ".size(20)", ".size(22)"),
        ("chrome.rs", ".text_size(14)", ".text_size(13)"),
        ("toolbar.rs", "SPACING: f32 = 6.0", "SPACING: f32 = 7.0"),
        ("tab_bar.rs", ".spacing(2)", ".spacing(3)"),
    ] {
        let mut changed = sources.clone();
        let source = changed.iter_mut().find(|(name, _)| name == file);
        let (_, source) = source.expect(file);
        assert!(
            source.contains(from),
            "{file}: {from:?} has changed, so change it here too"
        );
        *source = source.replacen(from, to, 1);
        assert_ne!(in_the_code(&changed), in_our_code, "{file}: {to}");
    }
}

// ---- The window in its states ----

/// The widths of the window that are measured.
const WIDTHS: [f32; 3] = [1024.0, 800.0, 600.0];

const HEIGHT: f32 = 768.0;

/// The states of the window that are measured and drawn, each with its name. Those about a file
/// come with a short name of the file and with a long one.
fn states() -> Vec<(String, Shell)> {
    let after = |messages: Vec<Message>| {
        let (mut shell, _) = Shell::new();
        send(messages, &mut shell);
        shell
    };
    let in_the_text = Message::EditorCursorMoved(Point::new(100.0, 50.0));
    let typed = || Message::Edit(paste("some text"));
    let quit = Message::Core(core::Message::QuitRequested);
    let search = Message::FindQueryChanged("e".into());
    let mut failed = after(vec![]);
    failed.error = Some("Could not save \u{201c}notes.txt\u{201d}. The disk is full.".into());
    let mut states = vec![
        ("new tab".to_owned(), after(vec![])),
        ("About".into(), after(vec![Message::ToggleAbout])),
        (
            "right-click menu".into(),
            after(vec![in_the_text, Message::ContextMenuOpened]),
        ),
        ("files over it".into(), after(vec![Message::FilesHovered])),
        ("error".into(), failed),
        ("quitting".into(), after(vec![typed(), quit])),
        (
            "find bar".into(),
            after(vec![typed(), Message::ToggleFind, search]),
        ),
    ];
    for (length, name) in [("", "notes"), (", long name", &"a long name ".repeat(12))] {
        let path = format!("/tmp/{name}.txt");
        let open = |messages: Vec<Message>| {
            let mut shell = after(vec![]);
            let id = open_file(&mut shell, &path, "hello");
            send(messages, &mut shell);
            (shell, id)
        };
        // The file has changed on disk or, without a fingerprint, it is gone.
        let look = |(mut shell, _): (Shell, TabId), meta| {
            let _ = shell.update(checked(&shell, meta));
            shell
        };
        let (mut closing, _) = open(vec![typed()]);
        let _ = closing.update(close_tab(&closing, closing.core.active));
        let (mut overwriting, id) = open(vec![]);
        let question = PendingOverwrite {
            id,
            path: PathBuf::from(&path),
            look: None,
        };
        overwriting.ask(Question::Overwrite(question), false);
        let large = file_read(&path, read_as(many_lines()));
        let ten = (0..10).map(|i| file_read(format!("/tmp/{i} {name}.txt"), read_as("text")));
        let ten = ten.chain([Message::ToggleTabsMenu]).collect();
        for (state, shell) in [
            ("open file", open(vec![]).0),
            ("changed file", look(open(vec![]), Some(changed_meta()))),
            (
                "changed and edited file",
                look(open(vec![typed()]), Some(changed_meta())),
            ),
            ("deleted file", look(open(vec![]), None)),
            ("closing", closing),
            ("overwriting", overwriting),
            ("large file", after(vec![large])),
            ("ten files", after(ten)),
        ] {
            states.push((format!("{state}{length}"), shell));
        }
    }
    states
}

/// Something with words on it, or a field to type into.
#[derive(Debug, Clone)]
struct Thing {
    /// What it says. A field says nothing.
    says: String,
    /// Where its words are, or the field.
    words: Rectangle,
    /// Whether a part of it is in the window and not scrolled out of a list.
    on_screen: bool,
}

/// What a selector finds in `ui`, in the order in which it is drawn. Dropdowns are not there,
/// because iced does not tell where they are.
fn things(ui: &mut Simulator<'_, Message>) -> Vec<Thing> {
    let mut things = Vec::new();
    let _ = ui.find(|found: Candidate<'_>| {
        let says = match &found {
            Candidate::Text { content, .. } if !content.is_empty() => (*content).to_owned(),
            Candidate::TextInput { .. } => String::new(),
            _ => return None::<()>,
        };
        things.push(Thing {
            says,
            words: found.bounds(),
            on_screen: found.visible_bounds().is_some(),
        });
        None
    });
    things
}

fn simulator<'a>(shown: impl Into<Element<'a, Message>>, width: f32) -> Simulator<'a, Message> {
    Simulator::with_size(iced::Settings::default(), Size::new(width, HEIGHT), shown)
}

/// The things in the window in one state and width.
struct Look {
    state: String,
    width: f32,
    things: Vec<Thing>,
    /// The names in the list of further tabs.
    further: Vec<String>,
}

/// Each state in each width. The tests share them, because it takes long to lay out a window: the
/// two dropdowns for fonts measure the name of every font on the computer.
static LOOKS: LazyLock<Vec<Look>> = LazyLock::new(|| {
    let mut looks = Vec::new();
    for (state, mut shell) in states() {
        for width in WIDTHS {
            // The message about a new width would close an open menu.
            shell.window_width = width;
            let further = shell.tab_split().overflow.into_iter();
            let further = further.map(|i| shell.core.docs[i].title().into_owned());
            let further = further.collect();
            looks.push(Look {
                state: state.clone(),
                width,
                things: things(&mut simulator(shell.view(), width)),
                further,
            });
        }
    }
    looks
});

// ---- Labels that are cut off ----

/// The labels that are cut off today, with the state and the widths of the window. All of them are
/// #244.
const CUT_OFF: &[(&str, &[&str], &[f32])] = &[
    ("find bar", &["Go", "×"], &[600.0]),
    ("closing", &["Cancel"], &[600.0]),
    ("changed and edited file", &["Save As…"], &[800.0]),
    (
        "changed and edited file",
        &["Reload", "Keep mine", "Save As…"],
        &[600.0],
    ),
    ("deleted file", &["Keep in editor"], &[800.0]),
    ("deleted file", &["Save As…", "Keep in editor"], &[600.0]),
    // With a very long name of the file, no answer has room, and at 800 px the tab has none for
    // its ×.
    ("changed file, long name", &["Reload", "Keep mine"], &WIDTHS),
    (
        "changed and edited file, long name",
        &["Reload", "Keep mine", "Save As…"],
        &WIDTHS,
    ),
    (
        "deleted file, long name",
        &["Save As…", "Keep in editor"],
        &WIDTHS,
    ),
    (
        "closing, long name",
        &["Save", "Don’t Save", "Cancel"],
        &WIDTHS,
    ),
    ("ten files, long name", &["▾ 9 more"], &WIDTHS),
    ("ten files, long name", &["×"], &[1024.0, 600.0]),
    ("open file, long name", &["×"], &[800.0]),
    ("changed file, long name", &["×"], &[800.0]),
    ("changed and edited file, long name", &["×"], &[800.0]),
    ("deleted file, long name", &["×"], &[800.0]),
    ("closing, long name", &["×"], &[800.0]),
    ("overwriting, long name", &["×"], &[800.0]),
];

/// How the labels begin that are not as large as the others, with their size.
const OTHER_SIZE: [(&str, f32); 3] = [
    ("Plain Text", 11.0),
    ("Notepad Extra ", 20.0),
    ("Drop files to open", 22.0),
];

/// The width and the height that `label` has on its own.
fn needs(label: &str) -> Size {
    let chrome = Chrome::new(fonts::resolve(fonts::BUNDLED_FAMILY), theme::LIGHT);
    let mut text = chrome.text(label.to_owned());
    if let Some((_, size)) = OTHER_SIZE
        .iter()
        .find(|(start, _)| label.starts_with(start))
    {
        text = text.size(*size);
    }
    things(&mut simulator(text, 20_000.0))[0].words.size()
}

/// Whether `label` may break into several rows, as a sentence and a very long name may. Then it only
/// has to stay inside the window.
fn may_break(label: &str) -> bool {
    label.contains("a long name") || label.ends_with(['.', '?'])
}

#[test]
fn every_label_has_the_room_it_needs() {
    let mut cut_off = BTreeSet::new();
    for look in LOOKS.iter() {
        for thing in look.things.iter().filter(|thing| !thing.says.is_empty()) {
            let (has, needs) = (thing.words.size(), needs(&thing.says));
            let inside = look.width - thing.words.x;
            let fits = if may_break(&thing.says) {
                has.width < inside + 0.5
            } else {
                has.width.min(inside) > needs.width - 0.5 && has.height < needs.height + 0.5
            };
            if !fits {
                cut_off.insert(format!("{}, {} px: {}", look.state, look.width, thing.says));
            }
        }
    }
    let known = CUT_OFF.iter().flat_map(|(state, labels, widths)| {
        let at = move |label| {
            widths
                .iter()
                .map(move |w| format!("{state}, {w} px: {label}"))
        };
        labels.iter().flat_map(at)
    });
    let known = known.collect::<BTreeSet<_>>();
    let new: Vec<_> = cut_off.difference(&known).collect();
    let gone: Vec<_> = known.difference(&cut_off).collect();
    assert!(new.is_empty(), "these labels are cut off now: {new:#?}");
    assert!(
        gone.is_empty(),
        "these are not cut off any more, so take them off CUT_OFF: {gone:#?}"
    );
}

// ---- Rows and edges ----

#[test]
fn what_is_in_one_row_has_the_same_middle() {
    let mut off = BTreeSet::new();
    for look in LOOKS.iter() {
        let on_screen = look.things.iter().filter(|thing| thing.on_screen);
        let on_screen: Vec<_> = on_screen.collect();
        for (i, a) in on_screen.iter().enumerate() {
            for b in &on_screen[i + 1..] {
                let (above, below) = if a.words.y < b.words.y {
                    (a, b)
                } else {
                    (b, a)
                };
                let in_one_row = below.words.y < above.words.y + above.words.height;
                if in_one_row && (a.words.center_y() - b.words.center_y()).abs() > 0.5 {
                    off.insert((&*look.state, &*a.says, &*b.says));
                }
            }
        }
    }
    let (known, new): (Vec<_>, Vec<_>) = off.into_iter().partition(|(_, _, b)| b.starts_with('▾'));
    assert_eq!(new, [], "these pairs are not in line");
    assert!(
        !known.is_empty(),
        "the button of the further tabs is in line now, so take it out of this test (#252)"
    );
}

#[test]
fn what_is_below_each_other_begins_at_the_same_edge() {
    let mut columns = BTreeSet::new();
    for look in LOOKS.iter() {
        // `edge` is where a thing begins, if it is in the column.
        let mut lined_up = |column: &'static str, edge: &dyn Fn(usize, &Thing) -> Option<f32>| {
            let things = look.things.iter().enumerate();
            let edges = things.filter_map(|(i, thing)| Some((&*thing.says, edge(i, thing)?)));
            let edges: Vec<_> = edges.collect();
            let same = edges
                .iter()
                .all(|(_, edge)| (edge - edges[0].1).abs() < 0.5);
            assert!(
                same,
                "{}, {} px, {column}: {edges:#?}",
                look.state, look.width
            );
            if edges.len() > 1 {
                columns.insert(column);
            }
        };
        let is_further = |thing: &Thing| look.further.contains(&thing.says);
        let entries = ["Cut", "Copy", "Paste", "Select All"];
        lined_up("right-click menu", &|_, thing| {
            entries.contains(&&*thing.says).then_some(thing.words.x)
        });
        lined_up("names of further tabs", &|_, thing| {
            is_further(thing).then_some(thing.words.x)
        });
        lined_up("× of further tabs", &|i, thing| {
            (i > 0 && is_further(&look.things[i - 1])).then_some(thing.words.x)
        });
        lined_up("About", &|_, thing| match &*thing.says {
            // The first button begins before its words.
            "Homepage" => Some(thing.words.x - button::DEFAULT_PADDING.left),
            says if says.starts_with("Notepad Extra ") || says.starts_with("GPL") => {
                Some(thing.words.x)
            }
            _ => None,
        });
    }
    assert_eq!(columns.len(), 4, "{columns:?}");
}

// ---- Pictures ----

fn picture(shell: &mut Shell, width: f32, dark: bool) -> Snapshot {
    if dark != (shell.core.preferences().theme == core::ThemeMode::Dark) {
        let _ = shell.update(Message::Core(core::Message::ToggleTheme));
    }
    shell.window_width = width;
    let mut ui = after_the_pause(simulator(shell.view(), width));
    ui.snapshot(&shell.theme()).expect("a picture")
}

/// Writes a picture of each state into the folder `WRITE_PICTURES` names, in both themes and in a
/// wide and a narrow window. Without it, it only checks that a picture shows the window.
#[test]
fn pictures_show_the_state_and_the_theme() {
    let mut states = states();
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("new-tab.png");
    // The first one is written, and the others are compared with it.
    for (state, dark, same) in [
        (0, false, true),
        (0, false, true),
        (0, true, false),
        (1, false, false),
    ] {
        let (state, shell) = &mut states[state];
        let picture = picture(shell, 600.0, dark);
        let is_the_same = picture.matches_image(&file).expect("a file");
        assert_eq!(is_the_same, same, "{state}, dark: {dark}");
    }

    let Some(folder) = std::env::var_os("WRITE_PICTURES") else {
        return;
    };
    let write = |(state, shell): &mut (String, Shell)| {
        for (dark, theme) in [(false, "light"), (true, "dark")] {
            for width in [1024.0, 600.0] {
                let name = state.replace(", ", "-").replace(' ', "-");
                let file = PathBuf::from(&folder).join(format!("{name}-{theme}-{width}.png"));
                let written = picture(shell, width, dark).matches_image(&file);
                assert!(
                    written.expect("a file"),
                    "{} is there already and shows something else. Use an empty folder",
                    file.display()
                );
            }
        }
    };
    // Drawing takes longer than laying out, so it is worth doing side by side.
    std::thread::scope(|scope| {
        for part in states.chunks_mut(4) {
            scope.spawn(|| part.iter_mut().for_each(write));
        }
    });
}
