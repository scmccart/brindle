# Spec Delta

## ADDED Requirements

### Requirement: Sent pictures in the dump
In an agent zone's dump, a sent image's `--- sent` line SHALL add its type, its dimensions, and its thumbnail's state (`waiting`, `loading`, `shown`, or `failed`), and the line of a file being shown in its folder SHALL add `showing=downloading|failed`. No line SHALL hold a file's bytes. `--wait-for` SHALL match these lines.

#### Scenario: A thumbnail
- **WHEN** an agent sent `a.png`, a PNG of 640 by 480 pixels, its thumbnail shows, and the dump is taken
- **THEN** its `--- sent` line has `type=png width=640 height=480 thumbnail=shown`

### Requirement: The image view in the dump
While an agent zone's image view is open, the dump SHALL print `--- image-view entry=N index=N at=N of=N state=loading|shown|failed name="NAME"`. The pointer steps SHALL take a thumbnail as `@sent:ENTRY.INDEX`, and the view's buttons as `@image-view:previous`, `@image-view:next`, `@image-view:show`, and `@image-view:close`.

#### Scenario: The view is open
- **WHEN** the user opened the second of three sent images, `b.png`, and the dump is taken once it shows
- **THEN** the dump has a line `--- image-view entry=N index=1 at=2 of=3 state=shown name="b.png"`
