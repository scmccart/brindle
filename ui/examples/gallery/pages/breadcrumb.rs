//! The Breadcrumb page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn breadcrumb_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Breadcrumb", cx))
            // Breadcrumbs: an agent zone's directory alone, a
            // link back and the current page, and a deep
            // trail with an ellipsis.
            // Straight in a flex column, as a zone's dock
            // places one: each trail's bounds by its place.
            .child({
                let records = self.records.clone();
                // An element after an item's text (G26 widened): badges
                // after the directory, and alone in a slot, as an agent
                // zone's git badges are.
                let badges = |name: &'static str| {
                    recorded(div().flex().gap_1().child(Badge::outline("main")).child(Badge::outline("↑2")), name, &self.records)
                };
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(Breadcrumb::new("trail-alone", [BreadcrumbItem::page("~/src/api")]))
                    .child(Breadcrumb::new("trail-link", [
                        BreadcrumbItem::link("~/src/api", |_, _| {}),
                        BreadcrumbItem::page("code-reviewer"),
                    ]))
                    .child(Breadcrumb::new("trail-deep", [
                        BreadcrumbItem::link("~/src/api", |_, _| {}),
                        BreadcrumbItem::Ellipsis,
                        BreadcrumbItem::link("code-reviewer", |_, _| {}),
                        BreadcrumbItem::page("security-review"),
                    ]))
                    // A conversation that waits, its item
                    // badged (G26).
                    .child(
                        Breadcrumb::new("trail-waiting", [
                            BreadcrumbItem::link("~/src/api", |_, _| {}),
                            BreadcrumbItem::page("code-reviewer"),
                        ])
                        .badge(0, Badge::destructive("waiting")),
                    )
                    // A menu item (G41) in a trail that stays one row:
                    // the conversation's button, as a zone's line draws it.
                    .child(
                        Breadcrumb::new("trail-menu", [
                            BreadcrumbItem::link("~/src/api", |_, _| {}),
                            BreadcrumbItem::Menu(self.crumb_menu.clone()),
                        ])
                        .one_line(),
                    )
                    .child(
                        Breadcrumb::new("trail-after", [BreadcrumbItem::page("~/src/api"), BreadcrumbItem::page("code-reviewer")])
                            .after(0, badges("crumb-after"))
                            .one_line(),
                    )
                    .child(
                        Breadcrumb::new("trail-slot", [BreadcrumbItem::Slot, BreadcrumbItem::page("code-reviewer")])
                            .after(0, badges("crumb-slot-after"))
                            .one_line(),
                    )
                    .on_children_prepainted(move |bounds, _, _| {
                        let mut records = records.borrow_mut();
                        let names = [
                            "breadcrumb:alone",
                            "breadcrumb:link",
                            "breadcrumb:deep",
                            "breadcrumb:waiting",
                            "breadcrumb:menu",
                            "breadcrumb:after",
                            "breadcrumb:slot",
                        ];
                        for (name, bounds) in names.into_iter().zip(bounds) {
                            records.insert(name.to_string(), bounds);
                        }
                    })
            })
    }
}

/// Short trails placed straight in a flex column, and the login
/// choices: their text is painted where their boxes are, on one line,
/// not a letter a line spilling below. Reads painted pixels: a box can
/// be right while its text was laid out at another width.
pub(crate) async fn text_paints_inside_its_box(c: &mut Checker) -> Check {
    for (name, page) in [
        ("breadcrumb:alone", Page::Breadcrumb),
        ("breadcrumb:link", Page::Breadcrumb),
        ("breadcrumb:deep", Page::Breadcrumb),
        ("breadcrumb:waiting", Page::Breadcrumb),
        ("login-choices", Page::RadioGroup),
    ] {
        c.open_page(page).await?;
        c.reveal(name).await?;
        let bounds = c.recorded(name)?;
        // The row just below the box, in the column's 12px gap: ink
        // there is text that spilled out of the box.
        let below = bounds.bottom() + px(6.);
        let bg = c.pixel(point(bounds.right() - px(2.), below)).await?;
        let row: Vec<_> = (0..100).map(|i| point(bounds.left() + px(2. + i as f32 * 3.), below)).collect();
        let spilled = c.pixels(&row).await?.into_iter().filter(|p| *p != bg).count();
        ensure!(spilled == 0, "{name} {bounds:?}: {spilled} inked pixels just below its box, its text spilled out");
        if name.starts_with("breadcrumb") {
            // Its first item's text reaches across, not down: ink 40px
            // in from its start on the middle line.
            let middle = bounds.top() + bounds.size.height / 2.;
            let across: Vec<_> = (0..12).map(|i| point(bounds.left() + px(28. + i as f32 * 2.), middle)).collect();
            let inked = c.pixels(&across).await?.into_iter().filter(|p| *p != bg).count();
            ensure!(inked > 0, "{name} {bounds:?}: no ink 28-50px along its middle line, its text isn't across");
        }
    }
    Ok(())
}

/// G26 widened (`agents-git-in-breadcrumb`): an element given with `after`
/// is painted after its item's text, inside the trail and before the
/// separator, and in a slot it starts the trail with no gap before it.
pub(crate) async fn crumb_after_follows_the_text(c: &mut Checker) -> Check {
    let trail = c.reveal("breadcrumb:after").await?;
    let after = c.recorded("crumb-after")?;
    ensure!(
        after.left() - trail.left() > px(40.) && after.right() <= trail.right(),
        "the badges {after:?} aren't after the directory's text inside the trail {trail:?}"
    );
    let slot = c.reveal("breadcrumb:slot").await?;
    let alone = c.recorded("crumb-slot-after")?;
    ensure!(close_to(alone.left(), slot.left()), "the slot's element {alone:?} doesn't start the trail {slot:?}");
    Ok(())
}

/// The menu item's button label: a conversation's name, as the line shows it.
pub(crate) const CRUMB_MENU_LABEL: &str = "code-reviewer";

/// The key of the last row, which lists the finished ones (G47) and then
/// hides them.
pub(crate) const CRUMB_FINISHED: &str = "finished";

/// The breadcrumb's menu: Main, a label, then a subagent and its child,
/// each a level further in (`MenuItem::indent`, G40), and a last row that
/// keeps the menu open when chosen (G47). `all` is the list with the
/// finished one shown, the row then reading `Hide finished`.
pub(crate) fn crumb_entries_with(all: bool) -> Vec<MenuEntry> {
    let mut entries: Vec<MenuEntry> = vec![
        MenuItem::new("Main conversation").checked(true).into(),
        MenuEntry::Label("Subagents".into()),
        MenuItem::new("Explore").description("running").into(),
        MenuItem::new("Explore").indent(1).description("running").into(),
        MenuItem::new("Explore").indent(2).description("running").into(),
    ];
    if all {
        entries.push(MenuItem::new("Lint").key("lint").description("completed").into());
    }
    entries.push(MenuEntry::Separator);
    let label = if all { "Hide finished" } else { "Show 1 finished" };
    entries.push(MenuItem::new(label).key(CRUMB_FINISHED).keeps_open(true).into());
    entries
}

/// The menu as it opens.
pub(crate) fn crumb_entries() -> Vec<MenuEntry> {
    crumb_entries_with(false)
}

/// The breadcrumb menu's button is as wide as the helper an owner fits a
/// row by says, for the font in use: `Button::trailing_icon_width` (the
/// text system's measure) against the width the button was drawn at.
pub(crate) async fn crumb_button_width_is_measured(c: &mut Checker) -> Check {
    c.reveal("breadcrumb:menu").await?;
    let measured = c.with(|_, window, cx| {
        Button::trailing_icon_width(CRUMB_MENU_LABEL, ButtonVariant::Ghost, ButtonSize::Sm, window, cx)
    })?;
    let trigger = dropdown_trigger(c, Which::Crumb)?;
    ensure!(
        close_to(trigger.size.width, measured),
        "the menu's button is drawn {:?} wide, the measure says {measured:?}",
        trigger.size.width
    );
    // The trail's own join and text measure the other parts of a row.
    let join = c.with(|_, window, _| brindle_ui::breadcrumb_join_width(window))?;
    let link = c.with(|_, window, cx| brindle_ui::breadcrumb_text_width("~/src/api", window, cx))?;
    // The trail sits in a column that stretches it; where the menu's
    // button starts is what the link and the join measured say.
    let trail = c.recorded("breadcrumb:menu")?;
    let start = trigger.left() - trail.left();
    let measured_start = link + join;
    ensure!(
        (start - measured_start).abs() <= px(2.),
        "the button starts {start:?} into the trail, the link and the join measured {measured_start:?}"
    );
    Ok(())
}

/// Enter, space and down on the menu item's button open its menu below
/// it, highlighting nothing; escape closes it and gives focus back.
pub(crate) async fn crumb_menu_keys(c: &mut Checker) -> Check {
    c.reveal("breadcrumb:menu").await?;
    let handle = c.handle("crumb-menu-trigger")?;
    let trigger = dropdown_trigger(c, Which::Crumb)?;
    for key in ["enter", "space", "down"] {
        c.focus("crumb-menu-trigger").await?;
        c.key(key).await?;
        ensure!(c.layers()? == 1 && open_menu(c, Which::Crumb)?.is_some(), "{key} on the button didn't open the menu");
        c.tick().await;
        let highlight = menu_highlight(c, Which::Crumb)?;
        ensure!(highlight.is_none(), "{key}: the menu opened highlighting {highlight:?}");
        let bounds = menu_bounds(c, Which::Crumb)?;
        ensure!(
            close_to(bounds.left(), trigger.left()) && bounds.top() > trigger.bottom(),
            "{key}: the menu {bounds:?} isn't below the button {trigger:?}, aligned to its start"
        );
        c.key("escape").await?;
        ensure!(c.layers()? == 0, "escape after {key} didn't close the menu");
        ensure!(c.focused(&handle)?, "escape after {key} didn't give focus back to the button");
    }
    Ok(())
}

/// Each level of a nested item starts further in by the step the item
/// says, for the root size in use: the first inked column of the same
/// word at levels 0, 1 and 2 is `indent_padding` rems further each time.
pub(crate) async fn crumb_menu_indents_by_depth(c: &mut Checker) -> Check {
    c.reveal("breadcrumb:menu").await?;
    c.focus("crumb-menu-trigger").await?;
    c.key("enter").await?;
    ensure!(open_menu(c, Which::Crumb)?.is_some(), "enter didn't open the menu");
    // Pixels are read once the menu has faded in.
    c.faded_in().await;
    let rem = c.with(|_, window, _| window.rem_size())?;
    let mut starts = Vec::new();
    for ix in [2usize, 3, 4] {
        let row = entry_bounds(c, Which::Crumb, ix)?;
        // The row's first line: its text's ink starts where its padding ends.
        // Several lines across the label's text, an x-height among them
        // whatever the font; the least first inked column is the start.
        let mut first = None;
        for dy in [14., 17., 20.] {
            let line = row.top() + px(dy);
            let bg = c.pixel(point(row.right() - px(2.), line)).await?;
            let points: Vec<_> = (0..120).map(|i| point(row.left() + px(4. + i as f32), line)).collect();
            let pixels = c.pixels(&points).await?;
            if let Some(at) = pixels.iter().position(|p| *p != bg) {
                first = Some(first.map_or(at, |least: usize| least.min(at)));
            }
        }
        let Some(first) = first else {
            fail!("no ink on entry {ix} {row:?}'s first lines");
        };
        starts.push(px(first as f32));
    }
    let step = rem * (brindle_ui::indent_padding(2) - brindle_ui::indent_padding(1));
    for pair in starts.windows(2) {
        let moved = pair[1] - pair[0];
        ensure!((moved - step).abs() <= px(2.), "a level starts {moved:?} further in, the step is {step:?} ({starts:?})");
    }
    c.key("escape").await?;
    Ok(())
}

/// G47: a keep-open item tells the owner and leaves the menu open with
/// focus in it. The owner replaces the entries, and the item, now `Hide
/// finished`, stays highlighted by its key, so enter folds the list again.
/// A plain item still closes the menu.
pub(crate) async fn crumb_menu_keeps_open(c: &mut Checker) -> Check {
    c.reveal("breadcrumb:menu").await?;
    let before = menu_log(c)?.len();
    c.focus("crumb-menu-trigger").await?;
    c.key("enter").await?;
    ensure!(open_menu(c, Which::Crumb)?.is_some(), "enter didn't open the menu");
    let rows = crumb_entries().len();
    c.key("end").await?;
    ensure!(menu_highlight(c, Which::Crumb)? == Some(rows - 1), "end didn't reach the last row");
    c.key("enter").await?;
    c.tick().await;
    ensure!(c.layers()? == 1 && open_menu(c, Which::Crumb)?.is_some(), "choosing the row closed the menu");
    let log = menu_log(c)?;
    ensure!(log[before..] == ["crumb:Show 1 finished"], "the owner heard {:?}", &log[before..]);
    let menu = the_menu(c, Which::Crumb)?;
    let (held, highlight) = c.read(&menu, |menu, _| (menu.entries().len(), menu.highlighted()))?;
    ensure!(held == rows + 1, "the owner's entries didn't replace the menu's: {held} rows, not {}", rows + 1);
    ensure!(highlight == Some(held - 1), "the row isn't highlighted by its key: {highlight:?}");
    // The pixel truth: the highlighted row is painted, inside the panel.
    let (panel, row) = (menu_bounds(c, Which::Crumb)?, entry_bounds(c, Which::Crumb, held - 1)?);
    ensure!(panel.contains(&row.center()), "the row {row:?} is outside the menu {panel:?}");
    c.key("enter").await?;
    c.tick().await;
    ensure!(c.layers()? == 1, "the second enter closed the menu");
    let held_now = c.read(&menu, |menu, _| menu.entries().len())?;
    ensure!(held_now == rows, "the second enter didn't fold the list again: {held_now} rows");
    // A plain item closes the menu, as before.
    c.key("home").await?;
    c.key("enter").await?;
    ensure!(c.layers()? == 0, "a plain item left the menu open");
    ensure!(c.focused_name("crumb-menu-trigger")?, "focus didn't go back to the button");
    Ok(())
}
