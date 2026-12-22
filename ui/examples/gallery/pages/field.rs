//! The Field page.

use crate::*;

impl Gallery {
    pub(crate) fn field_section(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(heading("Field", cx))
            // shadcn's Field parts: a set under its legend, a required
            // field's label, description, input and error, and a checkbox's
            // field in a row.
            .child(
                div().w(px(320.)).child(
                    brindle_ui::FieldSet::new("demo-field-set")
                        .name("Account")
                        .child(brindle_ui::FieldLegend::new("Account"))
                        .child(
                            brindle_ui::Field::new()
                                .child(brindle_ui::FieldLabel::new("Email").required(true))
                                .child(brindle_ui::FieldDescription::new("Where the receipts go"))
                                .child(Input::new(&self.email).invalid(true))
                                .child(brindle_ui::FieldError::new("must be an email address")),
                        )
                        .child(
                            brindle_ui::Field::new()
                                .orientation(brindle_ui::FieldOrientation::Horizontal)
                                .child(brindle_ui::Checkbox::new("demo-field-check", "Send receipts", true))
                                .child(brindle_ui::FieldLabel::new("Send receipts")),
                        ),
                ),
            )
    }
}
