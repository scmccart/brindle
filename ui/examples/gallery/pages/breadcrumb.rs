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
                    .on_children_prepainted(move |bounds, _, _| {
                        let mut records = records.borrow_mut();
                        let names = ["breadcrumb:alone", "breadcrumb:link", "breadcrumb:deep", "breadcrumb:waiting"];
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
