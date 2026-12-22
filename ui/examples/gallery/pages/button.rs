//! The Button page.

use crate::*;
use crate::check::*;

/// The icon-only button sizes, with their side in rems.
const ICON_SIZES: [ButtonSize; 3] = [ButtonSize::Icon, ButtonSize::IconSm, ButtonSize::IconXs];

impl Gallery {
    pub(crate) fn buttons_section(&self, cx: &mut Context<Self>) -> Div {
        let mut section = div().flex().flex_col().gap_3().child(heading("Button", cx));
        for variant in ButtonVariant::ALL {
            let mut row = div().flex().items_center().gap_3().child(label(format!("{variant:?}"), cx));
            for size in ButtonSize::ALL {
                let name = Self::button_name(variant, size);
                let id: SharedString = name.clone().into();
                let button = match size {
                    ButtonSize::Icon | ButtonSize::IconSm | ButtonSize::IconXs => Button::icon_only(id, Icon::Check, "Confirm"),
                    _ => Button::new(id, format!("{size:?}")),
                };
                row = row.child(button.variant(variant).size(size).focus(&self.handle(&name)).on_click(self.count(&name)));
            }
            section = section.child(row);
        }
        section.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(label("States", cx))
                .child(recorded(
                    Button::new("disabled", "Disabled")
                        .disabled(true)
                        .focus(&self.handle("disabled"))
                        .on_click(self.count("disabled")),
                    "disabled",
                    &self.records,
                ))
                .child(recorded(
                    Button::new("icon-label", "Save")
                        .icon(Icon::Check)
                        .variant(ButtonVariant::Outline)
                        .focus(&self.handle("icon-label"))
                        .on_click(self.count("icon-label")),
                    "icon-label",
                    &self.records,
                ))
                .child(Button::icon_only("icon-x", Icon::X, "Close").variant(ButtonVariant::Ghost))
                .child(Button::new("link", "Learn more").variant(ButtonVariant::Link)),
        )
    }

    pub(crate) fn icon_buttons_section(&self, cx: &mut Context<Self>) -> Div {
        let row = |name: &'static str| div().flex().items_center().gap_3().child(label(name, cx));
        let mut sizes = row("Icon sizes");
        for size in ICON_SIZES {
            let name = format!("size:{size:?}");
            sizes = sizes
                .child(recorded(
                    Button::icon_only(SharedString::from(name.clone()), Icon::Plus, "Add")
                        .variant(ButtonVariant::Outline)
                        .size(size),
                    &name,
                    &self.records,
                ))
                .child(
                    Button::icon_only(SharedString::from(format!("size-ghost:{size:?}")), Icon::ArrowDown, "Scroll down")
                        .variant(ButtonVariant::Ghost)
                        .size(size),
                );
        }
        sizes
    }
}

pub(crate) async fn button_mouse_click(c: &mut Checker) -> Check {
    let before = c.clicks("behind")?;
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    let after = c.clicks("behind")?;
    ensure!(after == before + 1, "a press and release ran the click {} times", after - before);
    ensure!(c.focused_name("behind")?, "the clicked button isn't focused");
    ensure!(c.modality()? == Modality::Pointer, "a pointer press left the modality on the keyboard (a ring would show)");
    Ok(())
}

pub(crate) async fn button_space_activates_once(c: &mut Checker) -> Check {
    // A pointer press first, so the key has a modality to change.
    let at = center(c.recorded("behind")?);
    c.press(at).await?;
    ensure!(c.modality()? == Modality::Pointer, "the press didn't set the pointer modality");
    let name = Gallery::button_name(ButtonVariant::Default, ButtonSize::Default);
    c.focus(&name).await?;
    let before = c.clicks(&name)?;
    c.key("space").await?;
    c.key_up("space").await?;
    let after = c.clicks(&name)?;
    ensure!(after == before + 1, "space ran the action {} times", after - before);
    ensure!(c.modality()? == Modality::Keyboard, "space on a button didn't count as keyboard input (no ring would show)");
    c.key("enter").await?;
    c.key_up("enter").await?;
    let after_enter = c.clicks(&name)?;
    ensure!(after_enter == after + 1, "enter ran the action {} times", after_enter - after);
    Ok(())
}

pub(crate) async fn button_disabled_inert(c: &mut Checker) -> Check {
    c.focus("behind").await?;
    let at = center(c.reveal("disabled").await?);
    c.press(at).await?;
    ensure!(c.clicks("disabled")? == 0, "a disabled button ran its action");
    ensure!(c.focused_name("behind")?, "pressing a disabled button moved focus");
    Ok(())
}

/// The icon-only sizes paint as shadcn's `size-9`, `size-8` and `size-6`
/// squares: 2.25, 2 and 1.5 rem.
pub(crate) async fn icon_button_sizes(c: &mut Checker) -> Check {
    let rem = c.with(|_, window, _| f32::from(window.rem_size()))?;
    for (size, rems) in [(ButtonSize::Icon, 2.25), (ButtonSize::IconSm, 2.), (ButtonSize::IconXs, 1.5)] {
        let bounds = c.reveal(&format!("size:{size:?}")).await?;
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let side = rems * rem;
        ensure!(
            (width - side).abs() < 0.5 && (height - side).abs() < 0.5,
            "{size:?} paints {width}x{height}, not {side}x{side} ({rems}rem)"
        );
    }
    Ok(())
}

/// A pointer press shows no ring; the Tab after it moves focus to the
/// control that follows the pressed one (`behind`, after `Save`) and shows
/// that one's ring.
pub(crate) async fn focus_visible(c: &mut Checker) -> Check {
    let at = center(c.recorded("icon-label")?);
    c.press(at).await?;
    ensure!(c.modality()? == Modality::Pointer, "a press didn't set the pointer modality");
    c.key("tab").await?;
    ensure!(c.modality()? == Modality::Keyboard, "a key didn't set the keyboard modality");
    ensure!(c.focused_name("behind")?, "Tab after pressing Save didn't move focus to the next control");
    let (background, ring) = c.with(|_, _, cx| {
        let t = &cx.ui_theme();
        (over(t.background, t.background), over(brindle_ui::focus_ring(t), t.background))
    })?;
    let bounds = c.reveal("behind").await?;
    let above = point(bounds.center().x, bounds.top() - px(1.5));
    let shown = c.pixel(above).await?;
    ensure!(near(shown, ring), "the focused control shows {shown:?} just above it, not the ring {ring:?} (background {background:?})");
    Ok(())
}
