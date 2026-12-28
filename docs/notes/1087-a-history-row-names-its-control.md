# §1087. A history row names its control (2026-12-27)

Compress history ([§996](996-compress-history.md)) leaves a setting one
step, and a section of several controls a step for each control moved
in it. Their rows often read the same. A frame's Film tab touched four
times compresses to "Film", "Film on", "Film", "Film": the paper
chosen, the switch, Halation at none, and a negative chosen. That looks like
a compress that did not finish. Vignette reads the same way:
"Vignette" (the Feather) under "Vignette -2.00". §967 and §996 both
left what a row says as a separate request. This is that request, for
the sections whose controls had no words of their own.

## The words

`history::describe` named one moved control in the light, the color,
the curves, the detail, the grading and the tint. Everywhere else it
named the switch and, in a few sections, the main slider. Any other
control read as the section's name. Now each control of these sections
has its own words, by its label on the panel, its value where the panel
shows one, in the panel's units:

- Film: "Film stock", "Film paper", "Film exposure +0.50", "Film
  halation 150%", "Film grain 25%", "Film filter red". Halation and
  Grain by the amount they act at, so a file's switch off reads 0%. The stocks are
  named by the panel's words and not by their names: the names are the
  film pack's, which `greycard-edit` does not depend on. A stock chosen
  records its grey match (`base`) with it, so that step is the stock's.
- Vignette: "Vignette midpoint 30%", "Vignette feather 75%", "Vignette
  roundness -40", "Vignette style overlay", "Vignette center".
- Grain: "Grain 50%", "Grain size 1.50‰", "Grain roughness 80",
  "Grain type tabular".
- Bloom, Halation, Diffusion: "Halation 40%", "Halation radius 20.0",
  "Halation threshold -1.00", "Halation hue 20°".
- Lens blur: "Lens blur 40", "Lens blur focus", "Lens blur focus auto",
  "Lens blur focus range 30", "Lens blur boost 30".
- Sharpen and Output sharpen: "Sharpen radius 1.25", "Sharpen
  iterations 10", "Sharpen auto threshold off", "Output sharpen radius
  2.00", "Output sharpen threshold 2.5%".
- Color mixer, the picture's or a mask's: one slider of one band,
  "Color mixer red saturation +30%".
- Negative: "Film type slide", "Negative exposure +0.50", and "Negative
  base", "Negative balance" and "Negative points" for the sliders of
  three channels or two ends that act together.

One rule makes all of them (`one_control`): the words of the one
control that moved, or the section's name when two or more moved. A
section whose switch named the step whatever moved with it (Film,
Grain, the effects, Lens blur, Sharpen) still does: a control moved
while the section is off turns it on, and the step is the switch's.

## Left open

- The Lens section and Demosaic still read "Lens" and "Demosaic". Lens
  has a dozen controls of its own (the profile, the corrections, the
  manual sliders, the scale, the defringe), so it is a change of its
  own.
- A row of several controls of one section still reads as the
  section's name. Since §967 that comes only from an act on several
  settings, such as a Reset.
