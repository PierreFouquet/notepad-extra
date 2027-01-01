//! How the window looks, as far as a test can tell (#673, ADR-0292). The sizes and gaps in the
//! code are the ones of `docs/design/app.md`, no label is cut off, and edges line up. For everything
//! else there are pictures, which `WRITE_PICTURES=<folder>` makes for a reviewer.
//!
//! A new state of the window goes into [`states`], or nobody measures it.

use super::test_support::ui::{checked, send};
use super::test_support::{
    changed_meta, close_tab, code_of, file_read, file_saved, open_file, paste, read_as, sources,
};
use super::*;
use crate::large_file::tests::many_lines;
use crate::prefs_file::PrefsFile;
use crate::waiting::Waited;
use iced::advanced::text::{self, Paragraph as _};
use iced::widget::{button, text_input};
use iced::{Padding, Rectangle, Size};
use iced_test::selector::Candidate;
use iced_test::simulator::{Simulator, Snapshot};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Debug;
use std::sync::LazyLock;

// ---- The numbers in the code and on the design list ----

const LIST: &str = include_str!("../../../docs/design/app.md");

/// What stands for the file of a part that keeps the size iced gives it.
const ICED: &str = "iced";

/// Which files set the text size or the padding of the parts on the design list. A part is found by
/// the start of its name, because one name has a number in it.
const SET_IN: [(&str, &[&str]); 17] = [
    ("Buttons, labels, tabs, status bar", &[ICED]),
    ("Dropdowns and their menus", &["chrome.rs"]),
    ("Pills", &["status_bar.rs"]),
    ("The heading of a panel", &["about.rs"]),
    ("The message over the whole window", &["opening.rs"]),
    ("Buttons, dropdowns, tabs", &[ICED, "tab_bar.rs"]),
    ("The button `▾ N more`", &["tab_bar.rs"]),
    ("Zoom buttons, inside an outline", &["toolbar.rs"]),
    ("Text fields", &[ICED]),
    ("The editor", &["text_editor.rs"]),
    ("Toolbar", &["toolbar.rs"]),
    ("Controls bar", &["controls_bar.rs"]),
    ("Status bar", &["status_bar.rs"]),
    ("Questions, find bar", &["questions.rs", "find_bar.rs"]),
    ("The right-click menu", &["context_menu.rs"]),
    ("The list of further tabs", &["tab_bar.rs"]),
    ("About", &["about.rs"]),
];

/// What the code gives instead of a number: the user picks the size of the editor's text, and
/// `wrap_items` gets its gap from its caller.
const NO_NUMBER: [&str; 2] = ["f32::from(self.core.preferences().font_size)", "spacing"];

/// A text size or a padding, with the file that sets it, or a gap, which can be in any file.
type Value = (String, String);

/// The words between `before` and the next `after`.
fn between<'a>(text: &'a str, before: &str, after: &str) -> &'a str {
    let rest = text.split_once(before).map(|(_, rest)| rest);
    let words = rest.and_then(|rest| rest.split_once(after));
    let Some((words, _)) = words else {
        panic!(
            "look.rs reads what is between {before:?} and {after:?}, and that is not there any more. If \
             docs/design/app.md or the code has new words, change them in look.rs too"
        )
    };
    words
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
                _ => panic!("{row:?} needs one number for a text size, or two for a padding"),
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

/// The values in `sources`, and those that iced has where our code sets none, each with a file that
/// has it. What a file does not set is not noticed, and neither is a place given as a `Vector`.
fn in_the_code(sources: &[(String, String)]) -> BTreeMap<Value, String> {
    let from_iced =
        |padding: Padding| padding_value(ICED, &padding.top.to_string(), &padding.left.to_string());
    let size = iced::Settings::default().default_text_size.0;
    let mut values = BTreeMap::from([
        ((ICED.into(), format!("text {size}")), ICED.into()),
        // Dropdowns have it too.
        (from_iced(button::DEFAULT_PADDING), ICED.into()),
        (from_iced(text_input::DEFAULT_PADDING), ICED.into()),
    ]);
    for (file, source) in sources {
        // Here the calls are only named.
        if file == "look.rs" {
            continue;
        }
        let code = code_of(source);
        let read = |argument: &str| {
            number(&code, argument).unwrap_or_else(|| {
                panic!(
                    "{file}: {argument:?} is neither a number nor an `f32` constant of this file"
                )
            })
        };
        let mut add = |value| {
            values.entry(value).or_insert_with(|| file.clone());
        };
        // This is iced's file (ADR-0068), which only passes on what our code gives it.
        if file == "text_editor.rs" {
            let padding = read(between(&code, "padding: Padding::new(", ")"));
            add(padding_value(file, &padding, &padding));
            continue;
        }
        for call in [
            ".size(",
            ".text_size(",
            ".spacing(",
            ".vertical_spacing(",
            ".horizontal_spacing(",
        ] {
            for argument in arguments(&code, call) {
                // `size()` without a number asks for a size.
                if argument.is_empty() || NO_NUMBER.contains(&argument) {
                    continue;
                }
                let value = read(argument);
                if call.ends_with("size(") {
                    add((file.clone(), format!("text {value}")));
                } else if value != "0" {
                    add((String::new(), format!("gap {value}")));
                }
            }
        }
        for argument in arguments(&code, ".padding(") {
            let pair = argument.trim_matches(['[', ']']).split_once(',');
            add(if let Some((above, left)) = pair {
                padding_value(file, &read(above.trim()), &read(left.trim()))
            } else if let Some(above) = argument.strip_prefix("iced::padding::top(") {
                padding_value(file, &read(above.trim_end_matches(')')), "0")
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
    let new = in_the_code
        .iter()
        .filter(|(value, _)| !listed.contains(value));
    let new: Vec<_> = new.map(|((_, value), file)| (file, value)).collect();
    assert!(
        new.is_empty(),
        "docs/design/app.md does not have these for their file: {new:#?}\n\
         Use a value that it has. If iced uses that value anyway, remove the call. A new value has to be \
         accepted by the maintainer. Then add it to the list, and a new part to SET_IN too. `iced` stands \
         for what iced sets where our code sets nothing. If nothing uses that any more, take it out of \
         in_the_code()."
    );
    let gone = listed
        .iter()
        .filter(|value| !in_the_code.contains_key(value));
    let gone: Vec<_> = gone.collect();
    assert!(
        gone.is_empty(),
        "these are in docs/design/app.md, but not in the code: {gone:#?}"
    );
}

#[test]
fn the_numbers_are_read_from_a_list_and_from_code() {
    let list = "
| Pills | 99 px |
## Text sizes and spacing
| Pills | 11 px |
| The editor | The user's choice, 6 to 96 pt |
- Gaps are 2, 4 or 16 px: 2 between controls.
| Status bar | 4 px | 12 px |
| Questions, find bar | 10 px | 10 px |
| Zoom buttons, inside an outline of 3 px | 4 px | 9 px |
The find bar stands 8 px from the sides, and the list of further tabs 5 px below the tabs.
## Elements
| Pills | 98 px |";
    let values = |values: &[(&str, &str)]| -> BTreeSet<Value> {
        let owned = |(file, value): &(&str, &str)| (file.to_string(), value.to_string());
        values.iter().map(owned).collect()
    };
    let expected = values(&[
        ("status_bar.rs", "text 11"),
        ("", "gap 2"),
        ("", "gap 4"),
        ("", "gap 16"),
        ("status_bar.rs", "padding 4 and 12"),
        ("questions.rs", "padding 10 and 10"),
        ("find_bar.rs", "padding 10 and 10"),
        ("toolbar.rs", "padding 4 and 9"),
        ("toolbar.rs", "padding 3 and 3"),
        ("find_bar.rs", "padding 0 and 8"),
        ("tab_bar.rs", "padding 5 and 0"),
    ]);
    assert_eq!(listed(list), expected);

    let one = "
const GAP: f32 = 6.0;
// A comment with .size(99) in it.
row![a.size(11), b.text_size(14)].spacing(GAP).padding([4, 12]);
c.spacing(0).padding(8).size();
mod tests {
d.size(98)";
    let other = "
row![].wrap().vertical_spacing(5).horizontal_spacing(7);
e.spacing(6.0).padding(iced::padding::top(GAP_ABOVE));
const GAP_ABOVE: f32 = 3.0;";
    let editor = "Self { padding: Padding::new(5.0) }";
    let sources = [
        ("one.rs", one),
        ("other.rs", other),
        ("text_editor.rs", editor),
    ];
    let read = in_the_code(&sources.map(|(file, source)| (file.into(), source.into())));
    let expected = values(&[
        ("iced", "text 16"),
        ("iced", "padding 5 and 10"),
        ("iced", "padding 5 and 5"),
        ("one.rs", "text 11"),
        ("one.rs", "text 14"),
        ("", "gap 6"),
        ("one.rs", "padding 4 and 12"),
        ("one.rs", "padding 8 and 8"),
        ("", "gap 5"),
        ("", "gap 7"),
        ("other.rs", "padding 3 and 0"),
        ("text_editor.rs", "padding 5 and 5"),
    ]);
    assert_eq!(read.keys().cloned().collect::<BTreeSet<_>>(), expected);
    let gap_in = |gap: &str| &*read[&(String::new(), gap.to_owned())];
    assert_eq!([gap_in("gap 6"), gap_in("gap 7")], ["one.rs", "other.rs"]);
}

// ---- The window in its states ----

/// The widths of the window that are measured.
const WIDTHS: [f32; 4] = [1920.0, 1024.0, 800.0, 600.0];

const HEIGHT: f32 = 768.0;

/// The states of the window that are measured and drawn, each with its name. Those about a file
/// come with a short name of the file and with a long one.
fn states() -> Vec<(String, Shell)> {
    let after = |messages: Vec<Message>| {
        let (mut shell, _) = Shell::new();
        send(messages, &mut shell);
        shell
    };
    let menu = Message::ContextMenuOpened(Point::new(100.0, 50.0));
    let typed = || Message::Edit(paste("some text"));
    let quit = Message::Core(core::Message::QuitRequested);
    let search = |text: &str| Message::FindQueryChanged(text.into());
    let pattern = Message::Core(core::Message::FindOptionToggled(core::FindOption::Regex));
    let mut failed = after(vec![]);
    let full = "Could not save the file. The disk is full.";
    failed.show_error("/tmp/notes.txt".into(), full.into());
    let mut states = vec![
        ("new tab".to_owned(), after(vec![])),
        ("About".into(), after(vec![Message::ToggleAbout])),
        ("right-click menu".into(), after(vec![menu])),
        ("files over it".into(), after(vec![Message::FilesHovered])),
        ("error".into(), failed),
        ("offering to quit, settings".into(), {
            let mut shell = after(vec![]);
            let dir = std::env::temp_dir().join("never written");
            shell.prefs_file = PrefsFile::at(Some(dir));
            let zoom = Message::Core(core::Message::ZoomIn);
            send([zoom, quit.clone()], &mut shell);
            let _ = shell.update(shell.timer(Waited::Offer));
            shell
        }),
        ("quitting".into(), after(vec![typed(), quit])),
        (
            "find bar".into(),
            after(vec![typed(), Message::ToggleFind, search("e")]),
        ),
        (
            "find bar, no match".into(),
            after(vec![typed(), Message::ToggleFind, search("z")]),
        ),
        (
            "find bar, wrong pattern".into(),
            after(vec![Message::ToggleFind, pattern, search("(")]),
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
        let after_a_check = |(mut shell, _): (Shell, TabId), meta| {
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
        let (mut cut_off, id) = open(vec![typed()]);
        let _ = cut_off.update(Message::Core(core::Message::SaveRequested));
        let failed = notepad_core::io::NotSaved::Partly {
            message: "Failed to save file: the disk is full".into(),
            what: "The disk is full".into(),
        };
        let _ = cut_off.update(file_saved(id, &path, "xhello", Err(failed)));
        let (mut unread, _) = open(vec![]);
        let gone = "Failed to read file: No such file or directory (os error 2)";
        unread.show_error(path.clone().into(), gone.into());
        let waiting = |tab: bool, waited: Waited| {
            let mut shell = open(vec![]).0;
            let _ = shell.update(Message::Core(core::Message::SaveRequested));
            let close = if tab {
                close_tab(&shell, shell.core.active)
            } else {
                Message::Core(core::Message::QuitRequested)
            };
            let _ = shell.update(close);
            let _ = shell.update(shell.timer(waited));
            shell
        };
        let large = file_read(&path, read_as(many_lines()));
        let twelve = (0..12).map(|i| file_read(format!("/tmp/{i} {name}.txt"), read_as("text")));
        let twelve = twelve.chain([Message::ToggleTabsMenu]).collect();
        for (state, shell) in [
            ("open file", open(vec![]).0),
            (
                "changed file",
                after_a_check(open(vec![]), Some(changed_meta())),
            ),
            (
                "changed and edited file",
                after_a_check(open(vec![typed()]), Some(changed_meta())),
            ),
            ("deleted file", after_a_check(open(vec![]), None)),
            ("cut off file", cut_off),
            ("error about a file", unread),
            ("waiting to quit", waiting(false, Waited::Card)),
            ("offering to quit", waiting(false, Waited::Offer)),
            ("waiting to close a tab", waiting(true, Waited::Card)),
            ("closing", closing),
            ("overwriting", overwriting),
            ("large file", after(vec![large])),
            ("twelve files", after(twelve)),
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
    /// Whether all of it can be seen in the list it is in, and nothing of it is scrolled out.
    in_view: bool,
    /// Whether it begins in the part of a menu that can be seen. Only menus can scroll, apart from
    /// the text.
    in_menu: bool,
}

/// What a selector finds in `ui`, in the order in which it is drawn. Dropdowns are not there,
/// because iced does not tell where they are.
fn things(ui: &mut Simulator<'_, Message>) -> Vec<Thing> {
    let mut things = Vec::new();
    let mut menu = None;
    let _ = ui.find(|found: Candidate<'_>| {
        if let Candidate::Scrollable { bounds, .. } = &found {
            menu = Some(*bounds);
        }
        let says = match &found {
            Candidate::Text { content, .. } if !content.is_empty() => (*content).to_owned(),
            Candidate::TextInput { .. } => String::new(),
            _ => return None::<()>,
        };
        let height = found.bounds().height;
        things.push(Thing {
            says,
            words: found.bounds(),
            in_view: found
                .visible_bounds()
                .is_some_and(|seen| seen.height > height - 0.5),
            in_menu: menu.is_some_and(|menu| menu.contains(found.bounds().position())),
        });
        None
    });
    things
}

fn simulator<'a>(shown: impl Into<Element<'a, Message>>, width: f32) -> Simulator<'a, Message> {
    Simulator::with_size(iced::Settings::default(), Size::new(width, HEIGHT), shown)
}

/// The things in the window in one state and width.
struct Measured {
    state: String,
    width: f32,
    things: Vec<Thing>,
}

impl Measured {
    fn place(&self) -> String {
        format!("{}, {} px", self.state, self.width)
    }
}

/// Each state in each width. The tests share them, because it takes long to lay out a window: the
/// two dropdowns for fonts measure the name of every font on the computer.
static WINDOWS: LazyLock<Vec<Measured>> = LazyLock::new(|| {
    let mut windows = Vec::new();
    for (state, mut shell) in states() {
        for width in WIDTHS {
            // The message about a new width would close an open menu.
            shell.window_width = width;
            windows.push(Measured {
                state: state.clone(),
                width,
                things: things(&mut simulator(shell.view(), width)),
            });
        }
    }
    windows
});

/// Each of `found` once, with the first place that has it and how many more do.
fn once<T: Ord + Debug>(found: impl IntoIterator<Item = (T, String)>) -> Vec<String> {
    let mut places = BTreeMap::<T, Vec<String>>::new();
    for (what, place) in found {
        places.entry(what).or_default().push(place);
    }
    let line = |(what, places): (&T, &Vec<String>)| match &places[..] {
        [place] => format!("{what:?} in: {place}"),
        places => format!("{what:?} in: {}, and {} more", places[0], places.len() - 1),
    };
    places.iter().map(line).collect()
}

// ---- Labels that are cut off ----

/// All of [`WIDTHS`] but the widest.
const NARROW: [f32; 3] = [1024.0, 800.0, 600.0];

/// The labels that are cut off today, with the state and the widths of the window. All of them are
/// #244.
const CUT_OFF: &[(&str, &[&str], &[f32])] = &[
    // With a very long name of the file, the tab has no room for its × at 800 px.
    ("twelve files, long name", &["▾ 11 more", "×"], &NARROW),
    ("open file, long name", &["×"], &[800.0]),
    ("changed file, long name", &["×"], &[800.0]),
    ("cut off file, long name", &["×"], &[800.0]),
    ("changed and edited file, long name", &["×"], &[800.0]),
    ("deleted file, long name", &["×"], &[800.0]),
    ("closing, long name", &["×"], &[800.0]),
    ("overwriting, long name", &["×"], &[800.0]),
    ("error about a file, long name", &["×"], &[800.0]),
    ("waiting to quit, long name", &["×"], &[800.0]),
    ("offering to quit, long name", &["×"], &[800.0]),
    ("waiting to close a tab, long name", &["×"], &[800.0]),
];

/// The sizes that `label` has on its own if its rows may be `width` wide, one for each text size on
/// the design list. A word that is longer than that makes it wider.
fn needs(label: &str, width: f32) -> Vec<Size> {
    let sizes = listed(LIST).into_iter();
    let sizes = sizes.filter_map(|(_, value)| value.strip_prefix("text ")?.parse::<f32>().ok());
    let alone = |size: f32| {
        <iced::Renderer as text::Renderer>::Paragraph::with_text(text::Text {
            content: label,
            bounds: Size::new(width, f32::INFINITY),
            size: size.into(),
            line_height: Default::default(),
            font: fonts::resolve(fonts::BUNDLED_FAMILY),
            align_x: Default::default(),
            align_y: iced::alignment::Vertical::Top,
            shaping: Default::default(),
            wrapping: Default::default(),
        })
    };
    sizes.map(|size| alone(size).min_bounds()).collect()
}

/// Whether `label` may break into several rows, as a sentence and a very long name may.
fn may_break(label: &str) -> bool {
    // An error of the system ends with its number.
    label.contains("a long name") || label.ends_with(['.', '?']) || label.contains("(os error ")
}

#[test]
fn every_label_has_the_room_it_needs() {
    let mut cut_off = Vec::new();
    let mut known_sizes = HashMap::new();
    for window in WINDOWS.iter() {
        for thing in window.things.iter().filter(|thing| !thing.says.is_empty()) {
            let has = thing.words.size();
            let inside = window.width - thing.words.x;
            let room = if may_break(&thing.says) {
                has.width.ceil()
            } else {
                f32::INFINITY
            };
            let sizes = known_sizes
                .entry((&*thing.says, room as u32))
                .or_insert_with(|| needs(&thing.says, room));
            // The height tells which text size it has, and that no row is missing or too many.
            let fits = sizes.iter().any(|needs| {
                has.width.min(inside) > needs.width - 0.5 && (has.height - needs.height).abs() < 0.5
            });
            if !fits {
                cut_off.push((&*thing.says, window.place()));
            }
        }
    }
    let known = CUT_OFF.iter().flat_map(|(state, labels, widths)| {
        let at = move |label| {
            widths
                .iter()
                .map(move |w| (label, format!("{state}, {w} px")))
        };
        labels.iter().copied().flat_map(at)
    });
    let mut known: BTreeSet<_> = known.collect();
    let new = cut_off.iter().filter(|label| !known.contains(label));
    let new = once(new.cloned());
    assert!(
        new.is_empty(),
        "these labels do not have the room they need: {new:#?}\n\
         If it was like this before your change, open an issue and add them to CUT_OFF"
    );
    known.retain(|label| !cut_off.contains(label));
    let gone = once(known);
    assert!(
        gone.is_empty(),
        "these are not cut off any more, so take them off CUT_OFF: {gone:#?}"
    );
}

/// Whether a line of `text` is laid out from right to left.
fn turned_around(text: &str) -> bool {
    use iced::advanced::graphics::text::Paragraph;
    let paragraph = Paragraph::with_text(text::Text {
        content: text,
        bounds: Size::new(f32::INFINITY, f32::INFINITY),
        size: 13.0.into(),
        line_height: Default::default(),
        font: fonts::resolve(fonts::BUNDLED_FAMILY),
        align_x: Default::default(),
        align_y: iced::alignment::Vertical::Top,
        shaping: Default::default(),
        wrapping: Default::default(),
    });
    paragraph.buffer().layout_runs().any(|run| run.rtl)
}

#[test]
fn an_arabic_or_hebrew_name_turns_no_sentence_and_no_tab_around() {
    for name in ["مذكرة", "שלום"] {
        let path = format!("/tmp/{name}.txt");
        // Each state, with the number of texts that have the name.
        let open = |bytes: &[u8]| {
            let (mut shell, _) = Shell::new();
            let _ = shell.update(file_read(&path, read_as(bytes)));
            shell
        };
        let mut states = Vec::new();
        let mut closing = open(b"hello");
        send(vec![Message::Edit(paste("!"))], &mut closing);
        let _ = closing.update(close_tab(&closing, closing.core.active));
        states.push(("closing", closing, 2));
        let mut changed = open(b"hello");
        let _ = changed.update(checked(&changed, Some(changed_meta())));
        states.push(("changed", changed, 2));
        let mut deleted = open(b"hello");
        let _ = deleted.update(checked(&deleted, None));
        send(vec![Message::Edit(paste("!"))], &mut deleted);
        states.push(("deleted and edited", deleted, 2));
        let mut overwriting = open(b"hello");
        let _ = overwriting.update(checked(&overwriting, Some(changed_meta())));
        send(
            vec![Message::Core(core::Message::SaveRequested)],
            &mut overwriting,
        );
        states.push(("overwriting", overwriting, 2));
        states.push(("large file", open(many_lines().as_bytes()), 1));
        states.push(("unreadable bytes", open(b"\xEF\xBB\xBFa\xFFb\n"), 2));

        for (state, shell, expected) in states {
            // A large file has no tab before the answer.
            let title = shell.title();
            let named = shell.core.active_doc().path.is_some();
            assert!(
                !named || (title.contains(name) && !turned_around(&title)),
                "{state}: the window title {title:?}"
            );
            let things = things(&mut simulator(shell.view(), 1920.0));
            let texts: Vec<_> = things.iter().filter(|t| t.says.contains(name)).collect();
            assert_eq!(texts.len(), expected, "{state}: {texts:#?}");
            for thing in texts {
                assert!(!turned_around(&thing.says), "{state}: {:?}", thing.says);
            }
        }
    }
}

#[test]
fn a_question_about_a_name_without_spaces_keeps_its_words_and_answers_in_the_window() {
    let (mut shell, _) = Shell::new();
    let path = format!("/tmp/{}.txt", "a_long_name_".repeat(20));
    open_file(&mut shell, &path, "hello");
    send(vec![Message::Edit(paste("!"))], &mut shell);
    let _ = shell.update(close_tab(&shell, shell.core.active));
    for width in WIDTHS {
        shell.window_width = width;
        let things = things(&mut simulator(shell.view(), width));
        let of_the_question = things.iter().filter(|thing| {
            thing.says.ends_with("has unsaved edits.")
                || ["Don’t Save", "Cancel"].contains(&&*thing.says)
        });
        let of_the_question: Vec<_> = of_the_question.collect();
        assert_eq!(of_the_question.len(), 3, "{width} px: {of_the_question:#?}");
        for thing in of_the_question {
            let end = thing.words.x + thing.words.width;
            assert!(end <= width, "{width} px: {thing:#?}");
            // A name that runs out of the window does not show in the bounds, but the text
            // then has too few rows.
            let row = thing.words.height;
            let in_one = needs(&thing.says, f32::INFINITY).into_iter();
            let in_one = in_one.filter(|size| (size.height - 20.8).abs() < 0.5);
            let in_one = in_one.map(|size| size.width).fold(0.0, f32::max);
            assert!(
                thing.says.len() < 20 || row / 20.8 * thing.words.width >= in_one - 1.0,
                "{width} px: {in_one} px of words in {thing:#?}"
            );
        }
    }
}

// ---- Rows and edges ----

#[test]
fn the_answers_to_a_question_stay_in_one_row() {
    const ANSWERS: [&str; 10] = [
        "Save",
        "Don’t Save",
        "Cancel",
        "Save all",
        "Discard all",
        "Reload",
        "Keep mine",
        "Keep in editor",
        "Overwrite",
        "Save As…",
    ];
    for window in WINDOWS.iter() {
        // The toolbar has a "Save As…" too, above the tabs and the questions.
        let answers = window.things.iter().filter(|thing| thing.words.y > 60.0);
        let answers = answers.filter(|thing| ANSWERS.contains(&&*thing.says));
        let rows: BTreeSet<_> = answers.map(|thing| thing.words.y as u32).collect();
        assert!(rows.len() <= 1, "{}: rows at {rows:?}", window.place());
    }
}

#[test]
fn what_is_in_one_row_has_the_same_middle() {
    let mut off = Vec::new();
    let mut further_tabs_are_off = false;
    for window in WINDOWS.iter() {
        let in_view = window.things.iter().filter(|thing| thing.in_view);
        let in_view: Vec<_> = in_view.collect();
        for (i, a) in in_view.iter().enumerate() {
            for b in &in_view[i + 1..] {
                let (above, below) = if a.words.y < b.words.y {
                    (a, b)
                } else {
                    (b, a)
                };
                let in_one_row = below.words.y < above.words.y + above.words.height;
                let apart = (a.words.center_y() - b.words.center_y()).abs();
                if !in_one_row || apart < 0.5 {
                    continue;
                }
                if !b.says.starts_with('▾') {
                    off.push(((&*a.says, &*b.says), window.place()));
                } else if apart > 1.5 {
                    // A tab has a line of 2 px on top, so its name is always 1 px lower.
                    further_tabs_are_off = true;
                }
            }
        }
    }
    let off = once(off);
    assert!(off.is_empty(), "these pairs are not in line: {off:#?}");
    assert!(
        further_tabs_are_off,
        "the button of the further tabs is in line now. Report it here from now on, like the others, if \
         it is more than 1.5 px off (#252)"
    );
}

#[test]
fn what_is_below_each_other_begins_at_the_same_edge() {
    const MENU: &str = "a menu, or what else can scroll";
    const CLOSE_IN_MENU: &str = "the × of a menu";
    let mut columns = BTreeSet::new();
    for window in WINDOWS.iter() {
        // `edge` is where a thing begins, if it is in the column.
        let mut lined_up = |column: &'static str, edge: &dyn Fn(&Thing) -> Option<f32>| {
            let things = window.things.iter();
            let edges = things.filter_map(|thing| Some((&*thing.says, edge(thing)?)));
            let edges: Vec<_> = edges.collect();
            let same = edges
                .iter()
                .all(|(_, edge)| (edge - edges[0].1).abs() < 0.5);
            assert!(
                same,
                "{}: these do not begin at the same edge in {column}: {edges:#?}",
                window.place()
            );
            if edges.len() > 1 {
                columns.insert((&*window.state, column));
            }
        };
        let begins = |thing: &Thing| thing.words.x;
        lined_up(MENU, &|thing| {
            (thing.in_menu && thing.says != "×").then(|| begins(thing))
        });
        lined_up(CLOSE_IN_MENU, &|thing| {
            (thing.in_menu && thing.says == "×").then(|| begins(thing))
        });
        lined_up("About", &|thing| match &*thing.says {
            // The first button begins before its words.
            "Homepage" => Some(begins(thing) - button::DEFAULT_PADDING.left),
            says if says.starts_with("Notepad Extra ") || says.starts_with("GPL") => {
                Some(begins(thing))
            }
            _ => None,
        });
    }
    let expected = BTreeSet::from([
        ("About", "About"),
        ("right-click menu", MENU),
        ("twelve files", MENU),
        ("twelve files", CLOSE_IN_MENU),
    ]);
    let missing: Vec<_> = expected.difference(&columns).collect();
    assert!(missing.is_empty(), "these were not measured: {missing:?}");
}

// ---- Pictures ----

fn picture(shell: &mut Shell, width: f32, dark: bool) -> Snapshot {
    if dark != (shell.core.preferences().theme == core::ThemeMode::Dark) {
        let _ = shell.update(Message::Core(core::Message::ToggleTheme));
    }
    shell.window_width = width;
    let picture = simulator(shell.view(), width).snapshot(&shell.theme());
    picture.expect("a picture")
}

/// Writes a picture of each state into the folder `WRITE_PICTURES` names, in both themes and in each
/// of [`WIDTHS`]. Without it, it only checks that another state and the other theme give another picture.
#[test]
fn a_picture_can_be_made_and_is_not_empty() {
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
        assert_eq!(
            is_the_same, same,
            "whether the picture of {state}, dark: {dark}, is the one of a new tab, dark: false"
        );
    }

    let Some(folder) = std::env::var_os("WRITE_PICTURES") else {
        return;
    };
    let write = |(state, shell): &mut (String, Shell)| {
        for (dark, theme) in [(false, "light"), (true, "dark")] {
            for width in WIDTHS {
                let name = state.replace(", ", "-").replace(' ', "-");
                let file = PathBuf::from(&folder).join(format!("{name}-{theme}-{width}.png"));
                let written = picture(shell, width, dark).matches_image(&file);
                assert!(
                    written.expect("a file"),
                    "a picture of {state} is there already and shows something else. Use an empty folder"
                );
            }
        }
    };
    // Drawing takes longer than laying out, so it is worth doing side by side.
    std::thread::scope(|scope| {
        for state in &mut states {
            scope.spawn(|| write(state));
        }
    });
}
