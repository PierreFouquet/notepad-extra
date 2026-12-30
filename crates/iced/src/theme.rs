//! The app's colours and styles (#70). Every colour of the interface is defined
//! here, once for the light theme and once for the dark one (ADR-0233). The shell
//! styles its buttons, bars and cards from [`Tokens`]. [`Tokens::iced_theme`] makes an
//! [`iced::Theme`] of the same colours. It covers the rest, such as the boxes behind
//! matching brackets in the editor.
use crate::{APP_NAME, text_editor};
use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Shadow, border};
use notepad_core as core;
use std::sync::OnceLock;

/// The colours of one theme. What each name is for: `docs/design/app.md`. It is
/// `Copy`, so every `.style()` closure can take its own.
#[derive(Debug, Clone, Copy)]
pub struct Tokens {
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_fg: Color,
    pub app_bg: Color,
    pub toolbar_bg: Color,
    pub toolbar_border: Color,
    pub divider: Color,
    pub text: Color,
    pub text_muted: Color,
    pub selection: Color,
    pub btn_bg: Color,
    pub btn_border: Color,
    pub btn_hover: Color,
    pub btn_active: Color,
    pub tabs_bg: Color,
    pub tab_fg: Color,
    /// Always equal to `app_bg`, in both themes, so that the active tab joins the
    /// editor below it (ADR-0233, ADR-0054).
    pub tab_active_bg: Color,
    pub tab_active_fg: Color,
    pub tab_border: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub pill_bg: Color,
    pub popup_bg: Color,
    pub popup_border: Color,
    pub input_bg: Color,
    pub danger: Color,
    pub overlay: Color,
}

/// The colour written as `0xRRGGBB`.
const fn rgb(hex: u32) -> Color {
    Color::from_rgb(
        ((hex >> 16) & 0xff) as f32 / 255.0,
        ((hex >> 8) & 0xff) as f32 / 255.0,
        (hex & 0xff) as f32 / 255.0,
    )
}

/// The colours of the light theme.
pub const LIGHT: Tokens = Tokens {
    accent: rgb(0x2563eb),
    accent_hover: rgb(0x1d4ed8),
    accent_fg: rgb(0xffffff),
    app_bg: rgb(0xffffff),
    toolbar_bg: rgb(0xf6f7f9),
    toolbar_border: rgb(0xdfe3e8),
    divider: rgb(0xe2e6eb),
    text: rgb(0x1f2328),
    text_muted: rgb(0x626a73),
    selection: rgb(0xb8e7ff),
    btn_bg: rgb(0xffffff),
    btn_border: rgb(0xd4d9df),
    btn_hover: rgb(0xeef1f5),
    btn_active: rgb(0xe2e7ee),
    tabs_bg: rgb(0xeceff3),
    tab_fg: rgb(0x5c636b),
    tab_active_bg: rgb(0xffffff),
    tab_active_fg: rgb(0x1a1a1a),
    tab_border: rgb(0xdfe3e8),
    status_bg: rgb(0xf6f7f9),
    status_fg: rgb(0x4b5259),
    pill_bg: rgb(0xe7ecf2),
    popup_bg: rgb(0xffffff),
    popup_border: rgb(0xd4d9df),
    input_bg: rgb(0xffffff),
    danger: rgb(0xc8261d),
    overlay: Color::from_rgba(0.07, 0.09, 0.15, 0.38),
};

/// The colours of the dark theme.
pub const DARK: Tokens = Tokens {
    accent: rgb(0x4a90e2),
    accent_hover: rgb(0x5b9de8),
    accent_fg: rgb(0x000000),
    app_bg: rgb(0x272822),
    toolbar_bg: rgb(0x2f312a),
    toolbar_border: rgb(0x1c1d18),
    divider: rgb(0x3d3f36),
    text: rgb(0xf2f2ea),
    text_muted: rgb(0xa6a89b),
    // Must be darker than `app_bg`, or faint code is too hard to read on it (ADR-0233).
    selection: rgb(0x000058),
    btn_bg: rgb(0x3a3c33),
    btn_border: rgb(0x4a4c40),
    btn_hover: rgb(0x45473c),
    btn_active: rgb(0x4f5144),
    tabs_bg: rgb(0x23241f),
    tab_fg: rgb(0xb0b2a4),
    tab_active_bg: rgb(0x272822),
    tab_active_fg: rgb(0xf8f8f2),
    tab_border: rgb(0x1c1d18),
    status_bg: rgb(0x2f312a),
    status_fg: rgb(0xc3c5b8),
    pill_bg: rgb(0x3d3f36),
    popup_bg: rgb(0x33352d),
    popup_border: rgb(0x14150f),
    input_bg: rgb(0x24251f),
    danger: rgb(0xe5534b),
    overlay: Color::from_rgba(0.0, 0.0, 0.0, 0.5),
};

impl Tokens {
    /// The colours for `mode` (#70). [`Tokens::iced_theme`] takes them from here too, so
    /// both have the same.
    pub fn of(mode: core::ThemeMode) -> Self {
        match mode {
            core::ThemeMode::Light => LIGHT,
            core::ThemeMode::Dark => DARK,
        }
    }

    /// The `iced::Theme` for `mode` (#36, #70), built **once** per mode. Callers get a
    /// clone of its `Arc` (#126, ADR-0162). iced asks the app for its theme on every frame,
    /// and `iced::Theme::custom` mixes dozens of colours, for every state of every widget
    /// (`palette::Extended::generate`).
    pub fn iced_theme(mode: core::ThemeMode) -> iced::Theme {
        static LIGHT_THEME: OnceLock<iced::Theme> = OnceLock::new();
        static DARK_THEME: OnceLock<iced::Theme> = OnceLock::new();
        let cell = match mode {
            core::ThemeMode::Light => &LIGHT_THEME,
            core::ThemeMode::Dark => &DARK_THEME,
        };
        cell.get_or_init(|| {
            let t = Self::of(mode);
            iced::Theme::custom(
                APP_NAME.to_owned(),
                iced::theme::Palette {
                    background: t.app_bg,
                    text: t.text,
                    primary: t.accent,
                    success: t.accent,
                    // We have no colour of our own for a warning, so this is the red for
                    // danger. Nothing in the interface uses `warning`.
                    warning: t.danger,
                    danger: t.danger,
                },
            )
        })
        .clone()
    }
}

// ---- Buttons --------------------------------------------------------------

/// The button style that all the others here start from: a fill, a text colour and
/// an outline of 1 px.
fn button_base(bg: Color, fg: Color, border: Color) -> button::Style {
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: fg,
        border: Border {
            color: border,
            width: 1.0,
            radius: 6.0.into(),
        },
        shadow: Shadow::default(),
        snap: false,
    }
}

/// A solid button, for frequent actions such as New, Open and Save.
pub fn btn(t: Tokens) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| match status {
        button::Status::Hovered => button_base(t.btn_hover, t.text, t.btn_border),
        button::Status::Pressed => button_base(t.btn_active, t.text, t.btn_border),
        _ => button_base(t.btn_bg, t.text, t.btn_border),
    }
}

/// The look of [`ghost`], and of [`toggle`] while it is off.
fn ghost_style(t: Tokens, status: button::Status) -> button::Style {
    match status {
        button::Status::Hovered => button_base(t.btn_hover, t.text, Color::TRANSPARENT),
        button::Status::Pressed => button_base(t.btn_active, t.text, Color::TRANSPARENT),
        _ => button_base(Color::TRANSPARENT, t.text_muted, Color::TRANSPARENT),
    }
}

/// The look of [`accent`], and of [`toggle`] while it is on.
fn accent_style(t: Tokens, status: button::Status) -> button::Style {
    let bg = if matches!(status, button::Status::Hovered) {
        t.accent_hover
    } else {
        t.accent
    };
    button_base(bg, t.accent_fg, t.accent)
}

/// A plain button, for less frequent actions such as Save As. It has no fill and
/// muted text until the pointer is over it.
pub fn ghost(t: Tokens) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| ghost_style(t, status)
}

/// The main button of a question or a panel, such as Save when a tab closes, or
/// Close in About. A [`toggle`] that is on looks the same.
pub fn accent(t: Tokens) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| accent_style(t, status)
}

/// A button for something that is on or off, such as Find or Wrap: like [`accent`]
/// while `on`, like [`ghost`] otherwise.
///
/// `if on { accent(t) } else { ghost(t) }` does not compile, because the two
/// functions return different types.
pub fn toggle(t: Tokens, on: bool) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        if on {
            accent_style(t, status)
        } else {
            ghost_style(t, status)
        }
    }
}

/// The button for an action that loses something, such as Don't Save or Overwrite.
pub fn danger(t: Tokens) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = if matches!(status, button::Status::Hovered) {
            // Let the background show through a little on hover.
            Color {
                a: 0.85,
                ..t.danger
            }
        } else {
            t.danger
        };
        button_base(bg, t.accent_fg, t.danger)
    }
}

/// One of the joined zoom buttons (`A− │ A │ A+`). It has no outline, so that the three
/// touch each other inside [`segment_group`]. `corners` must be [`SEGMENT_CORNER`] where
/// the button lies in a corner of that outline, and 0 everywhere else.
pub fn segment(
    t: Tokens,
    corners: border::Radius,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let bg = match status {
            button::Status::Hovered => t.btn_hover,
            button::Status::Pressed => t.btn_active,
            _ => t.btn_bg,
        };
        button::Style {
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: corners,
            },
            ..button_base(bg, t.text, Color::TRANSPARENT)
        }
    }
}

/// How round a [`segment`] is in a corner of [`segment_group`]: the 6 px of the outline
/// less its width of 1 px.
pub const SEGMENT_CORNER: f32 = 5.0;

/// The rounded outline around the joined zoom buttons. It has no fill of its own,
/// because the [`segment`]s have one. They are drawn on top of it, so the container
/// needs a padding of 1 px, the width of the outline.
pub fn segment_group(t: Tokens) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        border: Border {
            color: t.btn_border,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..container::Style::default()
    }
}

/// The name of a tab, which is a button that selects it. Only the text has a
/// colour. The fill comes from [`tab_body`] behind it.
pub fn tab_label(
    active: bool,
    t: Tokens,
) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    let fg = if active { t.tab_active_fg } else { t.tab_fg };
    move |_, _status| button::Style {
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: 0.0.into(),
        },
        ..button_base(Color::TRANSPARENT, fg, Color::TRANSPARENT)
    }
}

/// The `×` that closes a tab. It turns red under the pointer.
pub fn tab_close(t: Tokens) -> impl Fn(&iced::Theme, button::Status) -> button::Style {
    move |_, status| {
        let (bg, fg) = match status {
            button::Status::Hovered | button::Status::Pressed => (t.danger, t.accent_fg),
            _ => (Color::TRANSPARENT, t.tab_fg),
        };
        button::Style {
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: 6.0.into(),
            },
            ..button_base(bg, fg, Color::TRANSPARENT)
        }
    }
}

// ---- Containers -----------------------------------------------------------

/// What lies behind the whole interface.
pub fn window(t: Tokens) -> iced::theme::Style {
    iced::theme::Style {
        background_color: t.app_bg,
        text_color: t.text,
    }
}

/// The message in the middle of the window while files are dragged over it.
pub fn drop_message(t: Tokens) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(t.accent_fg),
        background: Some(t.accent.into()),
        border: border::rounded(10),
        ..container::Style::default()
    }
}

/// A plain area filled with `bg`, such as the toolbar, the tab strip or a divider.
pub fn bar(bg: Color) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        background: Some(bg.into()),
        ..container::Style::default()
    }
}

/// The thin strip along the top of a tab: `accent` on the active tab, transparent
/// on the others. It is a separate container, because iced's `Border` is always
/// on all four sides.
pub fn tab_top(active: bool, t: Tokens) -> impl Fn(&iced::Theme) -> container::Style {
    let fill = if active { t.accent } else { Color::TRANSPARENT };
    move |_| container::Style {
        background: Some(fill.into()),
        ..container::Style::default()
    }
}

/// The body of a tab, with square corners so that neighbours touch.
///
/// The active tab has the editor's colour and no outline. An outline would draw a
/// line between the tab and the editor below it, and iced's `Border` cannot leave
/// out one side. The other tabs have an outline of 1 px to set them apart.
pub fn tab_body(active: bool, t: Tokens) -> impl Fn(&iced::Theme) -> container::Style {
    let bg = if active { t.tab_active_bg } else { t.tabs_bg };
    let (border_color, border_width) = if active {
        (Color::TRANSPARENT, 0.0)
    } else {
        (t.tab_border, 1.0)
    };
    move |_| container::Style {
        background: Some(bg.into()),
        border: Border {
            color: border_color,
            width: border_width,
            radius: 0.0.into(),
        },
        ..container::Style::default()
    }
}

/// The surface of everything that floats or asks: the find bar, the questions,
/// About, the right-click menu and the menu of tabs that do not fit.
///
/// It must not have a soft shadow: the software renderer smears one over the panel
/// as the pointer moves over its buttons (ADR-0057).
pub fn card(t: Tokens) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(t.text),
        background: Some(t.popup_bg.into()),
        border: Border {
            color: t.popup_border,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..container::Style::default()
    }
}

/// A pill: a short state on a rounded background, such as the language in the status
/// bar.
pub fn pill(t: Tokens) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(t.text),
        background: Some(t.pill_bg.into()),
        border: Border {
            radius: 999.0.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// The status bar. Unlike [`bar`] it also sets the text colour, which is quieter
/// than the toolbar's.
pub fn status_bar(t: Tokens) -> impl Fn(&iced::Theme) -> container::Style {
    move |_| container::Style {
        text_color: Some(t.status_fg),
        background: Some(t.status_bg.into()),
        ..container::Style::default()
    }
}

// ---- Inputs & pickers -----------------------------------------------------

/// The editor. Where the highlighter gives a colour, that is used instead of `value`.
/// The tint of the current line is mixed from `value`.
///
/// It must not have a border: a line along its top edge would separate it from the
/// active tab, which is `app_bg` too (ADR-0054).
pub fn editor(t: Tokens) -> impl Fn(&iced::Theme, text_editor::Status) -> text_editor::Style {
    move |_, _status| text_editor::Style {
        background: Background::Color(t.app_bg),
        border: Border::default(),
        placeholder: t.text_muted,
        value: t.text,
        selection: t.selection,
        line_number: t.text_muted,
    }
}

/// A text field. Its outline turns to the accent colour while it has the focus.
pub fn input(t: Tokens) -> impl Fn(&iced::Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let focused = matches!(status, text_input::Status::Focused { .. });
        text_input::Style {
            background: Background::Color(t.input_bg),
            border: Border {
                color: if focused { t.accent } else { t.popup_border },
                width: 1.0,
                radius: 6.0.into(),
            },
            icon: t.text_muted,
            placeholder: t.text_muted,
            value: t.text,
            selection: t.selection,
        }
    }
}

/// A dropdown, such as the ones for font, language and encoding. It looks like a
/// solid button, with an accent outline under the pointer and while it is open.
pub fn picker(
    t: Tokens,
) -> impl Fn(&iced::Theme, iced::widget::pick_list::Status) -> iced::widget::pick_list::Style {
    use iced::widget::pick_list::Status;
    move |_, status| {
        let border = match status {
            Status::Hovered | Status::Opened { .. } => t.accent,
            Status::Active => t.btn_border,
        };
        iced::widget::pick_list::Style {
            text_color: t.text,
            placeholder_color: t.text_muted,
            handle_color: t.text_muted,
            background: Background::Color(t.btn_bg),
            border: Border {
                color: border,
                width: 1.0,
                radius: 6.0.into(),
            },
        }
    }
}

/// The menu that a [`picker`] opens. It has the colours of a [`card`], with the
/// selected entry in the accent colour.
///
/// Like a [`card`], it must not have a soft shadow (ADR-0057).
pub fn picker_menu(t: Tokens) -> impl Fn(&iced::Theme) -> iced::widget::overlay::menu::Style {
    move |_| iced::widget::overlay::menu::Style {
        background: Background::Color(t.popup_bg),
        border: Border {
            color: t.popup_border,
            width: 1.0,
            radius: 6.0.into(),
        },
        text_color: t.text,
        selected_text_color: t.accent_fg,
        selected_background: Background::Color(t.accent),
        shadow: Shadow::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{code_of, sources};
    use notepad_syntax::ThemeMode;
    use std::collections::BTreeSet;
    use syntect::parsing::Scope;
    use syntect::parsing::syntax_definition::Pattern;

    /// Cards and dropdown menus, which are everything that floats, must not get a
    /// blurred shadow (ADR-0057).
    #[test]
    fn floating_surfaces_cast_no_soft_shadow() {
        for t in [LIGHT, DARK] {
            assert_eq!(
                card(t)(&iced::Theme::Light).shadow.blur_radius,
                0.0,
                "card surfaces must have no soft shadow"
            );
            assert_eq!(
                picker_menu(t)(&iced::Theme::Light).shadow.blur_radius,
                0.0,
                "pick-list dropdown menus must have no soft shadow"
            );
        }
    }

    /// The test reads the sources, so that it also sees what no test builds.
    #[test]
    fn every_style_is_written_in_this_file() {
        for (name, source) in sources() {
            // The editor widget is iced's file (ADR-0068).
            if name == "theme.rs" || name == "text_editor.rs" {
                continue;
            }
            assert_eq!(
                own_styles(&name, &source),
                Vec::<String>::new(),
                "{name}: write the style in theme.rs, as a function that `.style` gets"
            );
        }
    }

    #[test]
    fn a_style_that_is_written_elsewhere_is_noticed() {
        for written in [
            ".style(move |_theme| look)",
            ".style(\n    |theme: &iced::Theme| look,\n)",
            ".style(container::rounded_box)",
            ".style(my_look(t))",
            // Only `chrome.rs` may have this one.
            ".style(style)",
            ".menu_style(my_look)",
            ".class(my_class)",
            "chrome.button(\"Save\", button::primary)",
            "fn look(t: Tokens) -> container::Style {",
            "let look = container::Style::default();",
            "look.border.width = 2.0;",
            "look.background = None;",
            "style.background_color = t.app_bg;",
            "look.text_color = c;",
            "look.shadow.blur_radius = 4.0;",
            "Color::from_rgb(1.0, 0.0, 0.0)",
            "Color { a: 0.5, ..t.accent }",
            "iced::color!(0xff0000)",
            "t.accent.scale_alpha(0.5)",
            "chrome.text(words).color(t.danger)",
            "chrome.text(words).color_maybe(problem.then_some(t.danger))",
        ] {
            assert_eq!(own_styles("main.rs", written).len(), 1, "{written}");
        }
        for fine in [
            ".style(theme::card(t))",
            ".menu_style(\n    theme::picker_menu(t),\n)",
            "match status { button::Status::Hovered => 1 }",
            "use iced::widget::button::{self, Status};",
            "fn label(fg: Color) {",
            "Font { style: font::Style::Italic, ..font }",
            "    // Color::BLACK in a comment",
            "#[cfg(test)]\nmod tests {\n    Color::BLACK\n}",
        ] {
            assert_eq!(own_styles("main.rs", fine), Vec::<String>::new(), "{fine}");
        }
    }

    /// The lines of `source`, above its first test module, that give something a look of its
    /// own: a style that is not a function of this file, a change to one, or a colour that is
    /// not one of [`Tokens`]. `file` is the name of the source, for what only that file may have.
    fn own_styles(file: &str, source: &str) -> Vec<String> {
        let mut code = code_of(source);
        for (of, allowed) in [
            // `Chrome::button` passes on the style that it gets.
            ("chrome.rs", ".style(style)"),
            // The window's style also changes with every message (ADR-0072).
            ("main.rs", ".style(Shell::app_style)"),
            ("main.rs", "-> iced::theme::Style {"),
            ("main.rs", "style.background_color.b -="),
            // The colours of highlighted code come from its own theme.
            ("highlight.rs", "-> Color {"),
            ("highlight.rs", "Color::from_rgba8(c.r"),
        ] {
            if file == of {
                code = code.replace(allowed, "");
            }
        }
        let mut found = Vec::new();
        let mut find = |what: &str, is_fine: fn(&str) -> bool| {
            for (at, _) in code.match_indices(what) {
                if !is_fine(code[at + what.len()..].trim_start()) {
                    let line = code[..at].rfind('\n').map_or(0, |end| end + 1);
                    found.extend(code[line..].lines().next().map(str::to_owned));
                }
            }
        };
        for call in [".style(", ".menu_style(", ".class("] {
            find(call, |style| style.starts_with("theme::"));
        }
        // One of iced's own styles for a button, which `Chrome::button` would take.
        find("button::", |name| !name.starts_with(char::is_lowercase));
        for part in [
            "Style {",
            "Style::default(",
            ".border",
            ".background",
            ".shadow",
            ".text_color",
            ".color(",
            ".color_maybe(",
            ".scale_alpha(",
            "Color::",
            "Color {",
            "color!",
        ] {
            find(part, |_| false);
        }
        found
    }

    /// The corners that `docs/design/app.md` gives controls and cards.
    #[test]
    fn the_cross_of_a_tab_has_the_corners_of_controls_and_the_drop_message_those_of_cards() {
        let any = &iced::Theme::Light; // our styles do not look at it
        for t in [LIGHT, DARK] {
            for status in [button::Status::Active, button::Status::Hovered] {
                assert_eq!(tab_close(t)(any, status).border.radius, 6.0.into());
            }
            assert_eq!(drop_message(t)(any).border.radius, 10.0.into());
        }
    }

    /// `top` as it looks when it is drawn over `below`.
    fn over(top: Color, below: Color) -> Color {
        let mix = |top_part: f32, below_part: f32| top.a * top_part + (1.0 - top.a) * below_part;
        Color::from_rgb(
            mix(top.r, below.r),
            mix(top.g, below.g),
            mix(top.b, below.b),
        )
    }

    /// Text has a contrast of at least 4.5 to 1 with what is behind it, in both themes
    /// and in every state (`docs/design/app.md`). A new style with text, or a new fill
    /// behind text, needs a line here. Another value for a colour does not.
    #[test]
    fn the_text_of_every_style_stands_out_from_its_background() {
        let any = &iced::Theme::Light; // our styles do not look at it
        let mut too_faint = Vec::new();
        for (theme, t) in [("light", LIGHT), ("dark", DARK)] {
            // What a fill can lie on. It matters if the fill lets some of it through. Each
            // style is tried on all of them, also where the app does not use it today.
            let areas = [
                ("toolbar_bg", t.toolbar_bg),
                ("tabs_bg", t.tabs_bg),
                ("tab_active_bg", t.tab_active_bg),
                ("popup_bg", t.popup_bg),
                ("status_bg", t.status_bg),
            ];
            let mut check = |what: &str, text: Color, fill: Background| {
                let Background::Color(fill) = fill else {
                    panic!("{what}: this test only knows plain colours");
                };
                for (area, below) in areas {
                    let drawn = over(fill, below);
                    let contrast = over(text, drawn).relative_contrast(drawn);
                    if contrast < 4.5 {
                        too_faint.push(format!("{theme}, {what}, on {area}: {contrast:.2}"));
                    }
                }
            };

            for status in [
                button::Status::Active,
                button::Status::Hovered,
                button::Status::Pressed,
                button::Status::Disabled,
            ] {
                for (what, style) in [
                    ("btn", btn(t)(any, status)),
                    ("ghost", ghost(t)(any, status)),
                    ("accent", accent(t)(any, status)),
                    ("toggle, on", toggle(t, true)(any, status)),
                    ("toggle, off", toggle(t, false)(any, status)),
                    ("danger", danger(t)(any, status)),
                    ("segment", segment(t, 0.0.into())(any, status)),
                    ("tab_label, active", tab_label(true, t)(any, status)),
                    ("tab_label", tab_label(false, t)(any, status)),
                    ("tab_close", tab_close(t)(any, status)),
                ] {
                    let what = format!("{what}, {status:?}");
                    check(&what, style.text_color, style.background.unwrap());
                }
            }
            for (what, style) in [
                ("card", card(t)(any)),
                ("pill", pill(t)(any)),
                ("status_bar", status_bar(t)(any)),
                ("drop_message", drop_message(t)(any)),
            ] {
                check(what, style.text_color.unwrap(), style.background.unwrap());
            }
            let window = window(t);
            check("window", window.text_color, window.background_color.into());
            // The labels in the controls bar have no colour of their own, so they get this one.
            check("controls bar", window.text_color, t.toolbar_bg.into());
            // The editor looks the same in every state.
            let editor = editor(t)(any, text_editor::Status::Active);
            check("editor", editor.value, editor.background);
            check("line numbers", editor.line_number, editor.background);
            check("editor, selected", editor.value, editor.selection.into());
            // The state of a text field or a dropdown changes only its outline.
            let input = input(t)(any, text_input::Status::Active);
            check("input", input.value, input.background);
            check("input, empty", input.placeholder, input.background);
            check("input, selected", input.value, input.selection.into());
            let picker = picker(t)(any, iced::widget::pick_list::Status::Active);
            check("picker", picker.text_color, picker.background);
            check("picker, empty", picker.placeholder_color, picker.background);
            let menu = picker_menu(t)(any);
            check("picker_menu", menu.text_color, menu.background);
            check(
                "picker_menu, selected",
                menu.selected_text_color,
                menu.selected_background,
            );
        }
        assert!(
            too_faint.is_empty(),
            "less than 4.5 to 1 (docs/design/app.md): {too_faint:#?}"
        );
    }

    /// The boxes behind brackets stand out from the editor, by the same limit of our own as a
    /// selection (`a_selection_can_be_seen_and_code_on_it_can_be_read`). The line under a
    /// bracket without a partner has a contrast of at least 3 to 1 (`docs/design/app.md`): on
    /// the editor, on a selection (#658), on the bracket's own box, right above it (#666), and on
    /// the band of the caret's line, where the red box hardly stands out.
    #[test]
    fn the_box_and_the_line_of_a_bracket_can_be_seen() {
        for (mode, t) in [(ThemeMode::Light, LIGHT), (ThemeMode::Dark, DARK)] {
            // The boxes as `text_editor.rs` draws them.
            let [its_box, box_of_a_pair] = [t.danger, t.accent].map(|colour| {
                let a = text_editor::BRACKET_BOX;
                over(Color { a, ..colour }, t.app_bg)
            });
            for (whose, drawn) in [("without a partner", its_box), ("of a pair", box_of_a_pair)] {
                assert!(
                    drawn.relative_contrast(t.app_bg) > 1.2,
                    "{mode:?}: the box behind a bracket {whose} is too hard to see"
                );
            }
            let editor = editor(t)(&iced::Theme::Light, text_editor::Status::Active);
            let selection = over(editor.selection, t.app_bg);
            let a = text_editor::CARET_BAND;
            let band = over(Color { a, ..editor.value }, t.app_bg);
            for (what, below) in [
                ("the editor", t.app_bg),
                ("the band of the caret's line", band),
                ("a selection", selection),
                ("its box", its_box),
            ] {
                assert!(
                    t.danger.relative_contrast(below) >= 3.0,
                    "{mode:?}: the line under a bracket is too hard to see on {what}"
                );
            }
        }
    }

    /// A selection stands out from the editor, and highlighted code has a contrast of at
    /// least 3 to 1 on it (`docs/design/app.md`). That a selection needs 1.2 is our own
    /// limit, a little below what the two have today.
    ///
    /// The colours left out belong to scopes that no language has (ADR-0284). The one scope
    /// listed here has only blanks, those in a line such as `- - -` in Markdown.
    #[test]
    fn a_selection_can_be_seen_and_code_on_it_can_be_read() {
        let scopes = every_scope();
        for (mode, t, blanks) in [
            (
                ThemeMode::Light,
                LIGHT,
                &["text.html.markdown meta.separator"][..],
            ),
            (ThemeMode::Dark, DARK, &[]),
        ] {
            let editor = editor(t)(&iced::Theme::Light, text_editor::Status::Active);
            let selection = over(editor.selection, t.app_bg);
            assert!(
                selection.relative_contrast(t.app_bg) > 1.2,
                "{mode:?}: the selection is too hard to see"
            );
            let on_selection = |c: syntect::highlighting::Color| {
                let text = Color::from_rgba8(c.r, c.g, c.b, f32::from(c.a) / 255.0);
                over(text, selection).relative_contrast(selection)
            };
            let theme = notepad_syntax::highlight_theme(mode);
            // Code that no entry of the theme is for.
            assert!(
                theme.settings.foreground.map(on_selection) >= Some(3.0),
                "{mode:?}: plain code has less than 3 to 1 while selected"
            );
            let faint: Vec<String> = theme
                .scopes
                .iter()
                .filter(|item| {
                    let colour = item.style.foreground;
                    colour.is_some_and(|c| on_selection(c) < 3.0)
                })
                .flat_map(|item| &item.scope.selectors)
                .map(|selector| &selector.path)
                .filter(|path| {
                    let mut parts = path.as_slice().iter();
                    parts.all(|part| scopes.iter().any(|&scope| part.is_prefix_of(scope)))
                })
                .map(|path| path.to_string().trim_end().to_owned())
                .collect();
            assert_eq!(faint, blanks, "{mode:?}: less than 3 to 1 while selected");
        }
    }

    /// Every scope that some language can give to text.
    fn every_scope() -> BTreeSet<Scope> {
        let mut scopes = BTreeSet::new();
        let languages = notepad_syntax::syntax_set().clone().into_builder();
        for language in languages.syntaxes() {
            scopes.insert(language.scope);
            for context in language.contexts.values() {
                scopes.extend(&context.meta_scope);
                scopes.extend(&context.meta_content_scope);
                for pattern in &context.patterns {
                    if let Pattern::Match(found) = pattern {
                        scopes.extend(&found.scope);
                        let captures = found.captures.iter().flatten();
                        scopes.extend(captures.flat_map(|(_, scopes)| scopes));
                    }
                }
            }
        }
        scopes
    }
}
