//! The Plan page.

use crate::*;

impl Gallery {
    pub(crate) fn plan_section(&self, cx: &mut Context<Self>) -> Div {
        // An agent's plan: one line until pressed, its dismiss mark at the
        // end.
        let (plan_flip, plan_gone) = (cx.weak_entity(), cx.weak_entity());
        let steps = [
            (PlanStatus::Completed, false, "Read build-windows.yml"),
            (PlanStatus::Completed, false, "Find where the SDK moved"),
            (PlanStatus::InProgress, true, "Point GPUI_FXC_PATH at fxc.exe"),
            (PlanStatus::Pending, false, "Run the Windows build"),
            (PlanStatus::Cancelled, false, "Pin the SDK version"),
        ];
        let plan = (!self.plan_dismissed).then(|| {
            Plan::new("demo-plan", self.plan_open)
                .progress("2 of 5 done")
                .title("Plan: Point GPUI_FXC_PATH at fxc.exe")
                .on_toggle(move |open, _, cx| {
                    plan_flip
                        .update(cx, |gallery, cx| {
                            gallery.plan_open = open;
                            cx.notify();
                        })
                        .ok();
                })
                .on_dismiss(move |_, cx| {
                    plan_gone
                        .update(cx, |gallery, cx| {
                            gallery.plan_dismissed = true;
                            cx.notify();
                        })
                        .ok();
                })
                .children(steps.map(|(status, high, text)| PlanItem::new(status).high(high).child(text)))
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Plan", cx))
            .children(plan)
    }
}
