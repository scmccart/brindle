//! The Radio Group page.

use crate::*;
use crate::check::*;

impl Gallery {
    pub(crate) fn radio_group_section(&self, cx: &mut Context<Self>) -> Div {
        // A login questionnaire, as an agent zone's (G1): a radio group of
        // the methods, a disabled one with its reason, then `Log in`, a
        // press logged as `login:KEY`.
        let row = |key: &str, label: &str, description: Option<&str>, disabled: bool| RadioItem {
            key: key.to_string().into(),
            label: label.to_string().into(),
            description: description.map(|text| text.to_string().into()),
            disabled,
        };
        let chooser = cx.weak_entity();
        let group = RadioGroup::new(
            "demo-login-group",
            "Login method",
            &self.handle("login-group"),
            vec![
                row("google", "Log in with Google", None, false),
                row("key", "API Key", Some("Use an API key"), false),
                row("terminal", "Log in from the terminal", Some("the login can't be run through `cmd /c`"), true),
            ],
        )
        .chosen(self.login_choice.clone())
        .on_choose(move |key, _, cx| {
            let key = key.clone();
            chooser
                .update(cx, |gallery, cx| {
                    gallery.login_choice = Some(key);
                    cx.notify();
                })
                .ok();
        });
        let logged = cx.weak_entity();
        let chosen = self.login_choice.clone();
        let submit = Button::new("demo-login-submit", "Log in")
            .size(ButtonSize::Sm)
            .disabled(chosen.is_none())
            .focus(&self.handle("login-submit"))
            .on_click(move |_, _, cx| {
                let Some(key) = chosen.clone() else { return };
                logged
                    .update(cx, |gallery, cx| {
                        gallery.permission_log.push(format!("login:{key}"));
                        cx.notify();
                    })
                    .ok();
            });
        let login = Confirmation::new("demo-login", "Log in to continue", ConfirmationState::Requested)
            .child(group)
            .child(div().flex().child(submit));
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Radio Group", cx))
            .child(recorded(login, "login-choices", &self.records))
    }
}

/// The spec's "Radio groups": the login questionnaire's group is one
/// stop; down chooses API Key, up wraps past the disabled row to Log in
/// with Google, down again to API Key; tab reaches `Log in`, and enter
/// asks for the chosen method.
pub(crate) async fn radio_group_login(c: &mut Checker) -> Check {
    c.focus("login-group").await?;
    c.key("down").await?;
    let chosen = c.with(|gallery, _, _| gallery.login_choice.clone())?;
    ensure!(chosen.as_ref().map(|key| key.as_ref()) == Some("key"), "down chose {chosen:?}");
    c.key("up").await?;
    c.key("up").await?;
    let chosen = c.with(|gallery, _, _| gallery.login_choice.clone())?;
    ensure!(chosen.as_ref().map(|key| key.as_ref()) == Some("key"), "up twice wrapped past the disabled row to {chosen:?}");
    c.key("tab").await?;
    let submit = c.handle("login-submit")?;
    let focused = c.with(move |_, window, _| submit.is_focused(window))?;
    ensure!(focused, "tab from the group didn't reach Log in");
    c.key("enter").await?;
    let log = c.with(|gallery, _, _| gallery.permission_log.clone())?;
    ensure!(log == ["login:key"], "enter on Log in asked {log:?}");
    Ok(())
}
