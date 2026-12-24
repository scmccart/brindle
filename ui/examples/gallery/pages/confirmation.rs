//! The Confirmation page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn confirmation_section(&self, cx: &mut Context<Self>) -> Div {
        let gallery = cx.weak_entity();
        // A pending request is a risk (Brindle's permission rows): the
        // destructive tone while requested, the default tone once answered.
        let permission = Confirmation::new("demo-permission", "Run `cargo test --workspace`?", self.permission.clone())
            .tone(ConfirmationTone::Destructive)
            .action(
                ConfirmationAction::new("Allow once")
                    .key("allow-once")
                    .variant(ButtonVariant::Destructive)
                    .focus(&self.handle("confirm-allow")),
            )
            .action(ConfirmationAction::new("Reject").key("reject").focus(&self.handle("confirm-reject")))
            .hit_targets(|key| format!("permission:{}", key.as_str()).into())
            .on_action(move |key, _, cx| {
                let (label, state): (SharedString, fn(SharedString) -> ConfirmationState) = match key.as_str() {
                    "allow-once" => ("Allow once".into(), |label| ConfirmationState::Accepted { label }),
                    _ => ("Reject".into(), |label| ConfirmationState::Rejected { label }),
                };
                gallery
                    .update(cx, |gallery, cx| {
                        gallery.permission_log.push(label.to_string());
                        gallery.permission = state(label);
                        cx.notify();
                    })
                    .ok();
            });
        // An answered destructive request draws as a plain one.
        let answered = Confirmation::new(
            "demo-permission-answered",
            "Write `.github/workflows/build-windows.yml`?",
            ConfirmationState::Accepted { label: "Allow once".into() },
        )
        .tone(ConfirmationTone::Destructive);
        // A request's long options (OpenSpec change `agents-permission-looks`,
        // G43): Codex's of 198 characters and one of 500, in a row 480
        // pixels wide, with a detail so that the buttons sit in the footer.
        let long = Confirmation::new("demo-permission-long", "Run `Get-Content`?", ConfirmationState::Requested)
            .tone(ConfirmationTone::Destructive)
            .action(ConfirmationAction::new(SHORT_OPTION).key("no"))
            .action(ConfirmationAction::new(CODEX_OPTION).key("allow-always").variant(ButtonVariant::Destructive))
            .action(ConfirmationAction::new("word ".repeat(100)).key("allow-hostile").variant(ButtonVariant::Destructive))
            .hit_targets(|key| format!("long:{}", key.as_str()).into())
            .child(div().h(px(8.)));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Confirmation", cx))
            .child(permission)
            .child(recorded(answered, "permission-answered", &self.records))
            .child(recorded(div().w(px(480.)).child(long), "long-row", &self.records))
    }
}

/// The options of the long request: a short one, and Codex's longest from
/// its captures.
const SHORT_OPTION: &str = "No, and tell Codex what to do differently";
const CODEX_OPTION: &str = "Yes, and don't ask again for commands that start with `Get-Content -LiteralPath \"C:\\Users\\user\\AppData\\Local\\brindle-capture-33aa3211\\cache\\attachments\\20261128-18ec3b74e239dba8\\1\" -Tail 5`";

/// How many lines `text` takes in `width`, shaped in the font the buttons
/// are drawn in: the window's own, in the chrome's medium weight and a
/// button's text size.
fn lines_in(text: &str, width: Pixels, window: &mut Window, cx: &App) -> usize {
    use brindle_ui::ActiveFont as _;
    let style = brindle_ui::button_style(ButtonVariant::Outline, ButtonSize::Sm, &cx.ui_theme());
    let size = style.text_size.to_pixels(window.rem_size());
    let run = gpui::TextRun {
        len: text.len(),
        font: gpui::Font { weight: gpui::FontWeight::MEDIUM, ..gpui::font(cx.ui_font()) },
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let shaped = window.text_system().shape_text(text.to_string().into(), size, &[run], Some(width), None);
    shaped.map(|lines| lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum()).unwrap_or(0)
}

/// OpenSpec change `agents-permission-looks`: a long option wraps inside its
/// button, which is never wider than the row; with the font in use, Codex's
/// 198 characters show whole, in the lines the font needs, and a text of
/// thousands is cut at [`ACTION_LINES`](brindle_ui::ACTION_LINES) lines, so
/// no option is pushed out of reach.
pub(crate) async fn confirmation_long_options_wrap(c: &mut Checker) -> Check {
    use brindle_ui::ACTION_LINES;
    let row = c.reveal("long-row").await?;
    let (short, codex, hostile) = (c.hit_target("long:no")?, c.hit_target("long:allow-always")?, c.hit_target("long:allow-hostile")?);
    for (name, button) in [("short", short), ("Codex's", codex), ("the hostile one", hostile)] {
        ensure!(button.left() >= row.left() - HALF && button.right() <= row.right() + HALF, "{name} option {button:?} runs out of its row {row:?}");
    }
    // What a button's text has room for: its width less the padding and
    // the border of the outline and destructive variants.
    // The cut one is said whole in a line above the buttons, so the row is
    // taller than its buttons (the title and an empty detail are above
    // them too).
    let (needed, cut, line, pad) = c.with(move |_, window, cx| {
        let rem = window.rem_size();
        let inner = |button: Bounds<Pixels>, variant| {
            let style = brindle_ui::button_style(variant, ButtonSize::Sm, &cx.ui_theme());
            button.size.width - style.padding_x.to_pixels(rem) * 2. - if style.border.is_some() { px(2.) } else { px(0.) }
        };
        let needed = lines_in(CODEX_OPTION, inner(codex, ButtonVariant::Destructive), window, cx);
        let cut = lines_in(&"word ".repeat(200), inner(hostile, ButtonVariant::Destructive), window, cx);
        let size = brindle_ui::button_style(ButtonVariant::Outline, ButtonSize::Sm, &cx.ui_theme()).text_size.to_pixels(rem);
        let line = window.text_style().line_height.to_pixels(size.into(), rem);
        (needed, cut, line, px(6.))
    })?;
    ensure!(needed > 1, "Codex's option fits on one line ({needed}) in a button {codex:?} wide: nothing wrapped");
    ensure!(needed <= ACTION_LINES, "Codex's option needs {needed} lines in the font in use, past the {ACTION_LINES} a button shows");
    let tall = |lines: usize| (line * lines as f32 + pad).max(short.size.height);
    ensure!((codex.size.height - tall(needed)).abs() <= line / 2., "Codex's button is {:?} tall, not {:?} for {needed} lines", codex.size.height, tall(needed));
    ensure!(cut > ACTION_LINES, "the 1,000 characters need only {cut} lines, so nothing is cut");
    ensure!((hostile.size.height - tall(ACTION_LINES)).abs() <= line / 2., "the long option's button is {:?} tall, not {:?} for {ACTION_LINES} lines", hostile.size.height, tall(ACTION_LINES));
    Ok(())
}

/// The spec's "Requested" and "Answered": space on the focused Reject
/// asks for it; answered, the outcome shows and the buttons are no
/// stops.
pub(crate) async fn confirmation_space_on_reject(c: &mut Checker) -> Check {
    c.focus("confirm-reject").await?;
    c.key("space").await?;
    let (log, state) = c.with(|gallery, _, _| (gallery.permission_log.clone(), gallery.permission.clone()))?;
    ensure!(log == ["Reject"], "space on Reject asked {log:?}");
    ensure!(
        state == ConfirmationState::Rejected { label: "Reject".into() },
        "the permission is {state:?}, not rejected with Reject"
    );
    let reject = c.handle("confirm-reject")?;
    let listed = c.with(move |gallery, _, cx| {
        use brindle_ui::FocusStops as _;
        gallery.stops(cx).contains(&reject)
    })?;
    ensure!(!listed, "an answered permission's button is still a stop");
    Ok(())
}

/// A double click's second click presses no action: it may have been meant
/// for a request that left the list. A first click does.
pub(crate) async fn confirmation_second_click(c: &mut Checker) -> Check {
    let at = center(c.hit_target("permission:allow-once")?);
    c.click(at, 2).await?;
    let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
    ensure!(log.is_empty(), "a double click's second click asked {log:?}");
    c.click(at, 1).await?;
    let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
    ensure!(log == ["Allow once"], "a click on Allow once asked {log:?}");
    Ok(())
}

/// The spec's "Destructive tone": requested, the frame is the tint with
/// the destructive border and the warning icon; answered, it is the
/// default tone's, and the answered demo row reads the card colour
/// inside its border (a pixel read, on Windows).
pub(crate) async fn confirmation_destructive_answered(c: &mut Checker) -> Check {
    use brindle_ui::{ConfirmationState, ConfirmationTone, confirmation_frame};
    let tokens = c.with(|_, _, cx| cx.window_theme())?;
    let requested = confirmation_frame(ConfirmationTone::Destructive, &ConfirmationState::Requested, &tokens);
    ensure!(
        requested.warning && requested.background == tokens.destructive_tint && requested.border == tokens.destructive,
        "a requested destructive confirmation draws {requested:?}"
    );
    let answered = ConfirmationState::Accepted { label: "Allow once".into() };
    let frame = confirmation_frame(ConfirmationTone::Destructive, &answered, &tokens);
    let plain = confirmation_frame(ConfirmationTone::Default, &answered, &tokens);
    ensure!(frame == plain, "an answered destructive confirmation draws {frame:?}, not the default {plain:?}");
    let bounds = c.reveal("permission-answered").await?;
    // Inside the border, in the padding left of the title.
    let sample = point(bounds.left() + px(4.), bounds.top() + bounds.size.height / 2.);
    match c.pixel(sample).await {
        Ok(shown) => {
            let expected = over(tokens.card, tokens.background);
            ensure!(near(shown, expected), "the answered row at {sample:?} is {shown:?}, not the card {expected:?}");
            Ok(())
        }
        // Where the window's pixels can't be read: the frame's decision is
        // checked.
        Err(Failure::Skip(_)) => Ok(()),
        Err(failure) => Err(failure),
    }
}
