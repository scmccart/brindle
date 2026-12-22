//! The Reasoning page.

use crate::*;

impl Gallery {
    pub(crate) fn reasoning_section(&self, cx: &mut Context<Self>) -> Div {
        let toggled = cx.weak_entity();
        let thought = Reasoning::new("demo-thought", self.thought_open)
            .when(!self.thought_open, |thought| {
                thought.running(self.motion_step % SPINNER_STEPS, (self.motion_step % 40) as f32)
            })
            .on_toggle(move |open, _, cx| {
                toggled
                    .update(cx, |gallery, cx| {
                        gallery.thought_open = open;
                        cx.notify();
                    })
                    .ok();
            })
            .child("The workflow names fxc.exe; the SDK path moved with 10.0.26100.0.");
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Reasoning", cx))
            .child(thought)
    }
}
