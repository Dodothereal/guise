# Design notes

Guise's interface is built on the **Fluid** design system (the "fluid agent kit"). The kit is the
source of truth: every colour, size, radius, duration and curve comes from its tokens
(`crates/fluid/src/tokens.rs`, copied from the kit unchanged), the icons are the kit's own 24 px
icons (converted to vector paths by `scripts/icons.py`), and the typefaces are the kit's four
families (converted to static instances by `scripts/fonts.py`).

## Blueprint

A combination of the kit's **Dashboard** blueprint (nav rail, header with title and one primary
action, a table that owns its toolbar: search, filters and bulk actions directly above the rows) and
**Settings and forms** (section list and one form column, changes saved and confirmed in one quiet
line). Side tasks (editing a profile) use a **Drawer**; decisions use a **Dialog** that grows from
its trigger; background events use **Toasts**.

## From the kit

Ported from the kit's `egui` widgets (egui 0.29 → 0.38): button (spring press), field (focus bar),
switch (bouncy thumb), checkbox (drawn tick), segmented control (sliding pill), badge, progress,
spinner, card, and the `eased`/`sprung` motion helpers.

## Derived (not in the kit's egui set), and what each is derived from

| Component | Derived from |
| --- | --- |
| Icon button | Button (ghost) + Tooltip |
| Select and its list popup | Select (HTML kit) / Menu |
| Menu, menu rows, context menu | Menu, Context menu |
| Underline tabs | Underline tabs (Elements page) |
| Filter chips | Filter chips |
| Tag chip (removable) | Filter chips |
| Stepper | Number field / Stepper |
| Colour swatches | Colour picker swatches |
| Avatar (rounded, tinted initials) | Avatar |
| Keyboard key | Keyboard key (`kbd`) |
| Callout | Callout |
| Empty state | Empty state |
| Dialog (grows from its trigger) | Dialog |
| Drawer | Drawer |
| Toasts (rise, pause on hover) | Toast |
| Command palette | Command palette |
| Sortable, virtualised table with selection | Sortable table + Long list |
| Profile cards | Card |
| Sidebar with sliding highlight | App shell / Sidebar |
| Brand mark | New; two offset masks in the accent colour on the kit's surfaces |

## Rules followed (from the kit's CHECKLIST)

- Dark and light themes, seven accents; text on the accent keeps at least 3:1 contrast (tested).
- One primary button per view; destructive actions confirmed in a dialog with the consequence.
- Reduced motion: the system setting (or the Settings switch) makes every change instant.
- Every interactive element has a focus ring and an accessible name (AccessKit).
- No layout shift: fields reserve space for their messages; toasts float.
- Nothing animates on its own except live processes (the starting spinner).
- Sentence case, verbs on buttons, no exclamation marks, errors say what happened and what to do.
