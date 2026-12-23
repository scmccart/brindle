## ADDED Requirements

### Requirement: Scroll Area
The UI crate SHALL have a Scroll Area that draws its content in a view of at most a given height, following the pinned reference's. Its scrollbar SHALL show as long as the content doesn't fit, and content that fits SHALL have none. It SHALL take the wheel's steps until its content is at its end, then leave them to what is around it, and SHALL leave a scroll that was already going on elsewhere alone. While it scrolls it SHALL be a keyboard stop through its owner's handle, with a focus ring.

#### Scenario: Content that fits
- **WHEN** an area at most 100 pixels tall holds content 80 pixels tall
- **THEN** it is 80 pixels tall, has no scrollbar, and is no stop

#### Scenario: At its end
- **WHEN** the wheel scrolls down over an area whose content is at its end
- **THEN** what is around it gets the step

### Requirement: A code block's long code in a Scroll Area
A code block SHALL be able to draw a code longer than a given number of lines, as they wrap, in a Scroll Area of that height, under a title of its owner's that shows while it scrolls. Its copy button SHALL give the whole code.

#### Scenario: A long log
- **WHEN** a block limited to 8 lines holds 312 lines titled `log, 312 lines`
- **THEN** its header reads `log, 312 lines`, 8 lines are in view with a scrollbar, and its copy button gives all 312
