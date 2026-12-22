//! The Breadcrumb page.

use crate::*;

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
