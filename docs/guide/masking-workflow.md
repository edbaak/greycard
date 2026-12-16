# Editing with the combined panel

Start with the whole picture, then give a face a little more light or
take the edge off a bright sky. The combined panel keeps those edits
in one place: choose **Global** or a mask at the top, then use the
sections underneath.

This chapter walks through the new layout, Quick Brushes, and the
quieter masking controls. For the individual shape types and the
rest of masking, see [Masks](masks.md).

The screenshots are detail views rendered from the current UI
components, with example mask names and settings. They show the
controls, not an editing session or the effect on a photograph.
Menus and key names may look a little different on your system.

## 1. Set up the panel and start with Global

Open **Settings > Interface** and turn on **Combine Develop and
Masks**. The separate layout remains the default; you can turn the
preference off to bring it back.

In the combined layout, the separate Masks button is gone. The
**ADJUSTMENTS** list above the Develop sections holds **Global** and
your masks instead.

Choose **Global** for edits to the whole picture. Choose a mask for
edits to just that area. Switching rows keeps the edits you made to
the previous one; it changes what the sections below control.

The selected row identifies the editing target, so the adjustment
headings no longer repeat the mask's name. Before moving a slider,
a quick glance at the list tells you whether you are editing the
picture or, say, the face.

![The pinned adjustment list, with Face selected, and its compact MASK section](images/masking-workflow/mask-panel.png)

*Face is selected. Its row holds the shape-creation + and the bin;
the MASK heading below names it and holds whole-mask inversion.*

The list stays put while the adjustment sections scroll underneath.
With several masks, scroll inside the list to reach the others. In
a short window it shows fewer rows to leave room for the sliders.
Click **ADJUSTMENTS** to fold it to a line naming the current target.

## 2. Make a local adjustment

There are two useful starting points: a Quick Brush when you already
know the adjustment you want, or an empty mask when you want to
build an area first.

### Take the quick route

Click **+ Quick Brush** below the list. Each choice creates a named
mask with an adjustment ready to paint:

| Quick Brush | Starting adjustment |
|---|---|
| Exposure (-) / (+) | -1 / +1 EV |
| Highlights (-) / (+) | -2 / +2 EV |
| Midtones (-) / (+) | -2 / +2 EV |
| Shadows (-) / (+) | -2 / +2 EV |
| Saturation (-) / (+) | -50% / +50% |
| Clarity (-) / (+) | -50 / +50 |

For a bright face, try **Midtones (-)** and paint gently over the
area to pull it back. For a face in shadow, try **Midtones (+)**.
These two also have shortcuts:

- **Ctrl+Shift+B**: Midtones (-).
- **Ctrl+Shift+L**: Midtones (+).
- On a Mac, use **Command** instead of Ctrl.

A new Quick Brush starts at **3% Flow**, so the adjustment builds
gradually as you paint. In Automatic mask-display mode, it starts
without the red overlay: you see the photograph change instead.
You can show the mask whenever you want, as described below.

Returning to the same Quick Brush on that picture restores its mask,
brush settings, and local adjustments rather than creating another
associated mask. Choose it from the menu or use its shortcut again.
Those settings belong to this picture, not the starting settings
for the next one.

If you choose a new Quick Brush and leave without painting, its
unused mask is removed. No need to tidy up a mask you never used.

### Build the area first

Click **+ Mask** for an empty mask. Its name is selected, ready for
you to type. Press **Enter**, or click elsewhere, to finish naming.
Then use the **+** on its selected row to choose the first shape.

You can rename a mask later by double-clicking its name, focusing
the row and pressing **F2**, or choosing **Rename mask** from its
right-click menu. There is no separate name field in the combined
MASK section.

## 3. Add, subtract, or intersect a shape

The **+** beside the selected mask's bin opens one chooser for both
the operation and the shape. The old row of shape buttons and the
separate operation controls are no longer needed.

![The shape chooser, with Add, Subtract, and Intersect above the shape choices](images/masking-workflow/shape-chooser.png)

*Choose the operation at the top, then the shape below. Paint is
the Brush choice while a brush is already selected.*

The chooser starts on **Add** each time you open it. The first shape
always adds; once there is a shape to work with, choose:

| Operation | Use it to |
|---|---|
| **Add** | Include another area in the mask. |
| **Subtract** | Cut an area out of what is already there. |
| **Intersect** | Keep only the overlap with the next shape. |

For example, start with a Radial over a face. Add a Brush to include
an area the ellipse missed, or subtract a Brush to cut away some
background. To limit a gradient to brighter tones, add a Linear,
then intersect it with a Luminance shape.

The chooser keeps the existing shape types, including People and
Landscape choices. **(download)** appears only when the required
model is missing. People opens its part choices; Landscape offers
the areas found in the picture. Scroll the chooser if a choice is
below the visible list.

Selecting a shape row shows its controls. Selecting another shape
puts the active brush down; selecting the existing **Brush** row
brings that brush back without adding a new shape. Clicking an
already active Brush row leaves it active.

## 4. Choose how to see the mask

Mask viewing now lives in the toolbar above the picture, not in
each mask's section. With a mask selected, the text dropdown names
the current mode: **Mask: Automatic**, **Off**, **Overlay**, or
**Grayscale**.

![The Mask display menu with Automatic, Off, Overlay, and Grayscale](images/masking-workflow/mask-display.png)

*The menu controls how you inspect the mask, not how it edits the
photograph.*

| Mode | What you see |
|---|---|
| **Automatic** | The existing editing behavior: new, unedited masks and shape tools show their coverage; local adjustment sliders hide it so you can judge the edit. Hovering a mask or shape row gives a temporary preview. Quick Brushes start with coverage hidden. |
| **Off** | The photograph without mask previews, including hover previews. |
| **Overlay** | The selected mask in red, kept visible while you change adjustments. |
| **Grayscale** | The photograph's grayscale detail showing through the selected mask, fading toward black where coverage is weaker. |

Grayscale is not a white silhouette of the mask. Fully covered areas
retain the photograph's detail in gray tones; partial coverage
reveals less of it, and uncovered areas are black. The mask's own
**Opacity** also scales that visibility.

Overlay and Grayscale follow the selected mask, not whichever row
the pointer happens to pass over. Explicit modes stay chosen when
you switch masks or adjust sliders.

**O** is still the mask-view shortcut. In Overlay or Grayscale, it
switches to Off; press it again to restore the last visible mode.
In Automatic, it keeps the existing Show mask toggle behavior.

These are viewing choices only. Grayscale does not make the edit
black and white, and none of the modes changes an export.

## 5. Paint without leaving the picture

With a Brush selected, ordinary dragging adds to the mask by
default. For a quick correction, hold a modifier before starting
the next stroke:

| Stroke | Mac | Linux / Windows |
|---|---|---|
| Add, with the default brush operation | Drag | Drag |
| Temporarily subtract | Option+drag | Alt+drag |
| Temporarily erase | Command+drag | Ctrl+drag |

**Subtract** cuts coverage contributed by earlier shapes, such as
the Radial under your brush. **Erase** removes this brush's own
contribution, whether it added or subtracted. If the brush spilled
over an edge, erase that spill; if the Radial itself covers too much
background, subtract it.

The operation is captured when the stroke starts. Letting go of a
modifier halfway through does not change that stroke; the next
stroke uses the current keys and selected operation. If both
modifiers are held, Erase wins.

On Windows, prefer Ctrl by itself for Erase; Ctrl+Alt can also be
the keyboard's AltGr chord.

The cursor color and toolbar readout follow the effective operation,
so you can check what the next stroke will do.

![The toolbar readout beside the Mask dropdown, showing brush settings and modifier hints](images/masking-workflow/brush-toolbar.png)

*The readout appears only while a Brush is active. In a narrow
toolbar its text is shortened rather than covering other controls.*

The readout shows **Size**, **Feather**, **Opacity**, **Flow**, the
operation, and your platform's modifier hints. Select Radial or
another shape and it disappears; select Brush again and it returns.
Putting the brush down also hides it. The separate status line at
the bottom of the picture is unchanged.

### Adjust the brush when you need to

Click the **Brush settings** sliders icon beside the selected
brush's invert icon. It opens a small panel beside the sidebar;
the settings icon is also available before the first stroke makes
the brush row.

![Brush settings, including clickable operations and Size, Feather, Opacity, and Flow](images/masking-workflow/brush-settings.png)

*Keep painting with Brush settings open, or close it and use the
toolbar readout.*

The settings are non-modal: you can paint without closing them.
Close them with the icon again, the **×**, or **Esc**. Closing the
settings leaves the brush active.

| Setting | What it changes |
|---|---|
| **Size** | The radius of the brush, as a percentage of the picture's width. |
| **Feather** | How softly the brush fades at its edge. |
| **Opacity** | The maximum contribution of one stroke at a spot. |
| **Flow** | How much each brush application contributes while you move. Lower Flow builds the stroke more gradually, up to its Opacity. |

Lifting and starting another stroke can build coverage further.
Quick Brushes start at 3% Flow; an ordinary Brush starts at 100%.
The two keep separate Flow settings. Changes to brush settings
affect later strokes, not strokes already painted.

The **Add**, **Subtract**, and **Erase** choices remain here if you
prefer clicking to modifiers. A temporary modifier overrides that
selected operation for the stroke; afterwards the selected
operation returns.

There is one useful special case: choosing **Subtract** when adding
a new Brush starts that brush in Subtract until you put it down.
Do not assume an unmodified stroke adds while that operation is
selected; check the readout.

The existing navigation gestures are unchanged: **Shift+drag**,
**Space+drag**, and a middle-button drag pan; **Shift+click** extends
a straight stroke from the last endpoint. The wheel still changes
Size, and Shift with the wheel changes Feather.

## 6. Refine the area and judge the result

The compact **MASK** heading names the selected mask. The
half-filled-circle icon at its right now inverts the **entire
mask**. It highlights when inversion is on, and its tooltip says
**Invert entire mask**. You can use it with the section folded;
clicking it does not open or close the section.

The same icon on a shape row still inverts **only that shape**.
The location matters: the header changes the whole result, the row
changes one ingredient.

**Refine edge** and the mask's **Opacity** remain below the heading.
Use the mask's Opacity to pull back the whole local adjustment;
do not confuse it with the brush's per-stroke Opacity.

Choose **Off**, or use **O** from an explicit visible mode, to judge
the photograph without mask coverage. Return to **Global** for
another whole-picture adjustment, or select another mask for the
next local edit. The list is still at the top, even if you have
scrolled far down the sliders.

## A short check while trying the new layout

On a picture you know well:

- Switch between Global and a mask, and check that each keeps its
  own adjustments.
- Start a Quick Brush, paint, then return to it without creating
  another associated mask.
- Rename a mask in the list and add a shape from its row's **+**.
- Try Add, Subtract, and Intersect in the shape chooser.
- Paint, temporarily subtract, and erase; check the toolbar's
  operation and the difference between Subtract and Erase.
- Open Brush settings and paint with them still open.
- Select Brush, then Radial, then Brush again; the readout should
  disappear and return.
- Compare Automatic, Off, Overlay, and Grayscale. Check grayscale
  detail at soft edges, and use O to hide and restore it.
- Compare whole-mask inversion with shape inversion.
- Turn the combined-layout preference off and check that the
  separate Develop and Masks layout returns.

The change is the workflow and where its controls live. Existing
mask shapes, their adjustments, and picture exports remain the
same; the [Masks chapter](masks.md) covers those in detail.
