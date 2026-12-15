# Quick Brushes

Draft for [issue 458](https://github.com/jessolmstead/greycard/issues/458).
This is a design to prototype and refine through use, not an accepted
design or a description of a feature already in greycard.

## Purpose

A quick brush combines a named set of local adjustment settings with
brush settings. A photographer chooses one and starts painting, rather
than creating a mask and setting its sliders each time. The resulting
mask and its settings remain editable.

Built-in and user-defined brushes use the same behavior. The intention is
to make common local edits quick without taking away control of the mask.

## Definition

A quick brush has a descriptive name, default brush properties, and
predefined values for one or more local editing tools. For example:

| Brush | Tool | Illustrative value |
|---|---|---|
| Highlights (recover) | Highlights | -100 |
| Highlights (recover) | Whites | -40 |
| Midtones (-) | Midtones | -2 EV |
| Midtones (+) | Midtones | +2 EV |

These are examples, not chosen defaults. Their names and values need to be
mapped to greycard's available local controls and their actual ranges.

## Activation and editing

On the first activation of a brush on an image, greycard:

1. Creates and selects a mask named for the brush.
2. Activates the brush with its default properties.
3. Initializes the mask's local editing tools from the brush defaults.
4. Records strokes in the mask as the user paints, applying its local
   adjustments immediately.

An image has at most one associated mask for each quick brush.
Reactivating that brush selects the existing mask and restores its
last-used brush properties and local settings. It never resets an
existing mask to the defaults.

When duplicating or pasting a mask would create a second association
with the same brush on an image, the copied mask is kept as an ordinary,
unassociated mask. Its painted area and adjustments are retained.

Brush properties and local settings can be changed at any time,
including while making a mask. Brush property changes affect subsequent
strokes; local setting changes affect the whole masked area, including
previous strokes. These changes belong to the current image, not the
brush defaults.

## Empty masks

Activation creates a mask immediately so its name and settings are
visible before painting. If the user switches away from a newly created
mask without having applied a brush stroke, greycard removes that empty
mask. This also discards any image-specific settings made on that
unused mask. The rule is for newly created quick-brush masks, not a
general rule to remove ordinary empty masks.

## Persistence and defaults

The associated mask, its local settings, and the last-used brush
properties persist per image.

| Settings | Scope |
|---|---|
| Factory defaults | Original settings supplied by greycard for a built-in brush |
| User defaults | Settings used to initialize a new mask for that brush |
| Image settings | Last-used settings of the associated mask on an image |

If a mask already exists, activating its brush restores the image
settings. Otherwise it uses the current defaults. **Save as Default**
saves the current brush properties and local settings as that brush's
user defaults. New defaults affect newly created masks only; existing
masks do not change.

For built-in brushes, **Reset to Factory Defaults** restores the
greycard-supplied defaults. User-defined brushes have the same editing,
activation, and persistence behavior, and can be created, modified, and
deleted. A user can also create a definition from the current brush
properties and local settings.

## Proposed built-in collection

The selection and settings remain to be decided.

**Color**

- Balance (Cool) = Kelvin 5000 (unclear what setting C1 changes for this brush)
- Balance (Warm) = Kelvin 5000 (unclear what setting C1 changes for this brush)

**Enhancements**

- Add Detail = Clarity +60, Detail +40
- Deep Sky = Contrast +14, Highlight -50, White +50, Blue Saturation -20
- Iris Enhance = Contrast +30, Saturation +10, Shadow +75, Clarity +50
- Red Skin Reduction = Red tone selected with Hue +25, Saturation -25 and Lightness +5
- Soft Flare = ??
- Whiten Teeth = Advanced color edit - select yellow tone, reduce saturation -30, Lightness +40.

**Light & Contrast**

- Midtones (-) = Midtones -2 EV, Midtones (+) = Midtones +2 EV
- Burn (darken) = Exposure -0.2, Dodge (brighten) = Exposure +0.2
- Contrast (-), Contrast -50, Contrast (+) = Contrast +50
- Haze (add) = Dehaze -50, Haze (remove) = Dehaze +50
- Highlights (brighten) = Highlights +100 and White -15, Highlights (recover) = Hightlights -100 and White -40
- Shadows (darken) = Shadows -20 and Black -50, Shadows (recover) = Shadows +100 and Black -15

## Interface and scope

All activation paths should select the associated mask and put the
brush in hand with the appropriate settings. The intended paths are a
dedicated toolbar at the top of the editor, configurable shortcuts for
individual brushes, and selection of an existing associated mask.

The work is proposed in two stages:

1. **Core:** definitions for built-in and user brushes; creation and
   reactivation; the one-mask rule; editable settings and per-image
   persistence; saving and restoring defaults; empty-mask cleanup; and a
   basic interface to manage and activate brushes.
2. **Interface enhancements:** the dedicated toolbar, individual icons,
   and configurable shortcuts for individual brushes.

The core behavior should not depend on which activation path invoked it.
The first stage still needs a discoverable way to choose and manage brushes.

### First prototype

Test-drive built-in **Midtones**, **Exposure**, **Highlights**, **Shadows**,
**Saturation**, and **Clarity** brushes, each with a minus and a plus, from
**+ Quick Brush** before implementing user-defined brushes or their management
interface. The Midtones brushes start at -2 and +2 EV and use Ctrl+Shift+B
and Ctrl+Shift+L (Cmd instead of Ctrl on a Mac), respectively. Midtones is
not the same control or scale as Capture One's Brightness. The other starting
values are Exposure ±1 EV, Highlights and Shadows ±2 EV, Saturation ±50%,
and Clarity ±50. These settings and shortcuts are provisional.

**Testing only:** use disposable image copies and sidecars in a test
environment. The prototype will not add sidecar backup or migration
machinery; discard its test sidecars when finished.

The prototype should exercise creating and returning to the same mask,
editing it, and retaining its settings per image. It is not the complete
first stage: user-defined brushes, default management, and a discoverable
management interface remain to be built. The toolbar and individual
icons remain in the later interface stage.

## Implementation considerations

These are starting points to investigate, not decisions:

- An existing local `Adjustment` already owns a `Mask` and a `Look`.
  A brush shape stores strokes, including each stroke's size, feather,
  opacity, and operation. The current brush controls describe the next
  stroke, so last-used properties need their own per-image persistence.
- An association needs a stable brush identity rather than a display
  name: names can change and different brushes can share a name.
  Existing masks and sidecars must continue to work, and any schema
  change needs an explicit compatibility and migration plan.
- User defaults need a persistent store separate from image settings;
  factory defaults need a stable definition. Creating a mask should
  copy values, not keep a live reference to defaults.
- Activation can reuse the existing mask, brush, and local adjustment
  paths. Check the existing limit of 16 masks before creating one and
  give a clear indication if creation is refused. No rendering change is
  assumed merely to apply existing local controls.
- Creation, cleanup, painting, and setting changes need to fit existing
  history, undo, redo, sidecar saving, and frame switching without
  losing work or creating unwanted history entries.

### Feasibility findings

The existing adjustment holds both the local look and the mask; the
existing brush records each stroke's properties. Activating the
prototype can reuse mask selection, shape placement, and the local
Exposure slider. No new rendering operation is expected.

The current brush controls live in the window and set the next stroke.
The last-used values therefore need to be recorded separately from
the strokes, including when a value changes without another stroke.
An association must use an identity independent of the mask's
editable name.

Adding that information to an adjustment's edit state would let history
and virtual copies carry it, but needs integration with sparse
serialization and the sidecar's feature-level write floor. Older builds
that do not know that floor open affected sidecars read-only rather
than overwrite the new fields. Check this with actual round trips and
older-reader compatibility tests; ordinary edits must keep their
existing serialization and floor.

The existing fresh-mask behavior is not this feature's empty-mask rule:
it protects an ordinary new mask once the user changes its settings,
whereas a newly activated quick brush is removed on switching away
without a stroke even if its settings changed. Cleanup must also be
examined at frame and editor transitions, not only mask selection.

The keyboard dispatcher uses a shared binding table and a window handler.
A temporary shortcut should go through that path, respect its existing
focus and view guards, and not be mistaken for the later configurable
individual-brush shortcuts.

## Questions before implementation

- How should identity and last-used properties travel with copied,
  pasted, or synchronized masks when there is no association collision?
  How should replacement and history restoration handle collisions?
- What happens to an associated mask if its user-defined brush is
  renamed or deleted, or its definition is unavailable on another
  computer? The existing edit must remain usable.
- Does "per image" mean each virtual copy and history state separately?
  How should switching frames, closing the editor, undo, and redo treat
  a newly created mask without a stroke?
- If a new brush mask gets another shape, or a stroke is undone or
  erased before switching away, when is it considered unused?
- Which brush properties are saved, including the Add/Subtract/Erase
  mode? How are existing controls and shortcuts restored on activation?
- Which built-in brushes and greycard-local tool settings are useful,
  and how should the management interface, toolbar, icons, and shortcuts
  work?
- In C1 there is a concept of a flow settings which allows a user to gradually
  build up the effect of a brush. greycard appears to have something similar
  with it's opacity setting, but the user would have to lift a brush and then
  brush again to get the same effect, which is not the same as how someone
  would e.g. use a charcoal to create a painting.

## Checks for the eventual implementation

Tests should cover creating and reactivating a brush without resetting
its edits; properties affecting only later strokes; local settings
affecting the painted mask; per-image save and reload; defaults and
factory reset without changing existing masks; the one-mask and
16-mask limits; and empty-mask cleanup. Copy, history, compatibility,
and missing-definition cases need tests once their behavior is agreed.
For the first prototype, also test that a duplicate or pasted mask
that would collide is retained without an association, and that older
builds are protected from overwriting the new sidecar fields.
Manual testing should also cover choosing, painting, returning to a
brush, changing defaults, and switching images.
