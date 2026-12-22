//! The Toggle page.

use crate::*;
use crate::check::*;

impl Gallery {
    /// Whether the toggle called `name` is pressed.
    pub fn is_pressed(&self, name: &str) -> bool {
        self.pressed.get(name).copied().unwrap_or(false)
    }

    /// A toggle handler that stores the state asked for under `name` and
    /// counts the request.
    fn press_toggle(&self, name: &str, cx: &mut Context<Self>) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
        let (name, clicks) = (name.to_string(), self.clicks.clone());
        cx.listener(move |this, pressed: &bool, _, cx| {
            *clicks.borrow_mut().entry(name.clone()).or_default() += 1;
            this.pressed.insert(name.clone(), *pressed);
            cx.notify();
        })
    }

    pub(crate) fn toggle_section(&self, cx: &mut Context<Self>) -> Div {
        let mut section = div().flex().flex_col().gap_3().child(heading("Toggle", cx));
        for variant in ToggleVariant::ALL {
            let mut row = div().flex().items_center().gap_3().child(label(format!("{variant:?}"), cx));
            for size in ToggleSize::ALL {
                // No focus handles here: a press flips them and moves focus
                // nowhere.
                let name = format!("toggle:{variant:?}:{size:?}");
                row = row
                    .child(recorded(
                        Toggle::new(SharedString::from(name.clone()), format!("{size:?}"))
                            .variant(variant)
                            .size(size)
                            .pressed(self.is_pressed(&name))
                            .on_click(self.press_toggle(&name, cx)),
                        &name,
                        &self.records,
                    ))
                    .child({
                        let name = format!("toggle-icon:{variant:?}:{size:?}");
                        Toggle::icon_only(SharedString::from(name.clone()), Icon::Check, "Done")
                            .variant(variant)
                            .size(size)
                            .pressed(self.is_pressed(&name))
                            .on_click(self.press_toggle(&name, cx))
                    });
            }
            section = section.child(row);
        }
        let states = div()
            .flex()
            .items_center()
            .gap_3()
            .child(label("States", cx))
            .child(recorded(
                Toggle::new("toggle", "Aa")
                    .size(ToggleSize::Sm)
                    .pressed(self.is_pressed("toggle"))
                    .focus(&self.handle("toggle"))
                    .on_click(self.press_toggle("toggle", cx))
                    .tooltip_for("Match case", Some("alt-c".into())),
                "toggle",
                &self.records,
            ))
            .child(recorded(
                Toggle::new("toggle-off", "Off")
                    .disabled(true)
                    .focus(&self.handle("toggle-off"))
                    .on_click(self.count_toggle("toggle-off"))
                    .tooltip_for("Never shown", None),
                "toggle-off",
                &self.records,
            ))
            .child(Toggle::new("toggle-off-pressed", "On").pressed(true).disabled(true))
            .child(Toggle::new("toggle-icon-label", "Bold").icon(Icon::Check).variant(ToggleVariant::Outline));
        section.child(states)
    }
}

fn pressed(c: &mut Checker, name: &str) -> Result<bool, Failure> {
    let name = name.to_string();
    c.with(move |gallery, _, _| gallery.is_pressed(&name))
}

/// Space and enter on a focused toggle each ask the owner to flip it
/// (Radix's toggle is a button), once per key, as keyboard input.
pub(crate) async fn toggle_space_and_enter(c: &mut Checker) -> Check {
    c.focus("toggle").await?;
    let before = pressed(c, "toggle")?;
    let asked = c.clicks("toggle")?;
    c.key("space").await?;
    c.key_up("space").await?;
    ensure!(pressed(c, "toggle")? == !before, "space didn't ask the owner to flip the toggle");
    ensure!(c.modality()? == Modality::Keyboard, "space on a toggle didn't count as keyboard input");
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(pressed(c, "toggle")? == before, "enter didn't flip it back (or flipped it twice)");
    let asked = c.clicks("toggle")? - asked;
    ensure!(asked == 2, "two keys asked {asked} times");
    Ok(())
}

/// A click flips the toggle and focuses it as a pointer does. A click on
/// a toggle without a focus handle flips it and leaves focus where it
/// was, not on the gallery around it.
pub(crate) async fn toggle_click(c: &mut Checker) -> Check {
    let at = center(c.reveal("toggle").await?);
    let before = pressed(c, "toggle")?;
    c.press(at).await?;
    ensure!(pressed(c, "toggle")? == !before, "a click didn't flip the toggle");
    ensure!(c.focused_name("toggle")?, "the clicked toggle isn't focused");
    ensure!(c.modality()? == Modality::Pointer, "a click left the keyboard modality (a ring would show)");
    let name = format!("toggle:{:?}:{:?}", ToggleVariant::Outline, ToggleSize::Sm);
    let at = center(c.reveal(&name).await?);
    let before = pressed(c, &name)?;
    c.press(at).await?;
    ensure!(pressed(c, &name)? == !before, "a click didn't flip the toggle without a focus handle");
    ensure!(c.focused_name("toggle")?, "a press on a toggle without a focus handle moved focus");
    Ok(())
}

/// A disabled toggle tracks no focus and has no key handler: space with
/// its handle focused asks nothing.
pub(crate) async fn toggle_disabled_keys(c: &mut Checker) -> Check {
    c.focus("toggle-off").await?;
    c.key("space").await?;
    c.key_up("space").await?;
    c.key("enter").await?;
    c.key_up("enter").await?;
    ensure!(c.clicks("toggle-off")? == 0, "a disabled toggle asked for a change from a key");
    Ok(())
}

pub(crate) async fn toggle_disabled_press(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    let at = center(c.reveal("toggle-off").await?);
    c.press(at).await?;
    ensure!(c.clicks("toggle-off")? == 0, "a disabled toggle asked for a change");
    ensure!(c.focused_name("behind")?, "pressing a disabled toggle moved focus");
    Ok(())
}
