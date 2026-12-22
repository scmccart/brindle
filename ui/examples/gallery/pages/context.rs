//! The Context page.

use crate::*;

impl Gallery {
    pub(crate) fn context_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Context", cx))
            .child(
                div().pt(px(180.)).flex().justify_end().child(
                    ContextUsage::new(
                        "demo-context",
                        ContextValues {
                            trigger: "7% context".into(),
                            warning: false,
                            counts: Some("29.8k / 400k".into()),
                            share: Some(0.07),
                            cost: Some("$0.20".into()),
                            limits: vec![ContextLimit {
                                name: "Week".into(),
                                label: "81% · resets 2d".into(),
                                share: 0.81,
                                warning: true,
                            }],
                        },
                    )
                    .open(true),
                ),
            )
    }
}
