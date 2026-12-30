# §1093. Light's Auto under a film (2026-12-27)

**What was wrong.** With Film on, Light's Auto did nothing and said so
only in the log (issue 1081). What the window draws then is the film's
print, a picture already rendered, and Auto took it for a picture that
was no raw. Reading the print would not do either: the Exposure acts on
the scene, on the negative, so a bright print says nothing of how far
to move it.

**Auto reads the scene, which comes with the print.** The film step has
the picture before the film in hand. It takes the histogram of a grid of
it, the grid the window reads with no film, and lays it beside the
regions' plane (`Guide::before_film`), which goes wherever the print
does. Nothing is developed again, and what is kept is a histogram, not a
picture.

**The Exposure is the scene's, the tone sliders the print's.** The film
takes the Exposure as the finish would have, and its grey is matched to
ours, so on most frames Auto's Exposure is the one it sets with Film
off. It can be higher. With Film off, light that Highlights and Whites
cannot bring down at their limits comes off the exposure. A film's
shoulder holds that light, so with Film on the exposure stays.
Highlights, Shadows, and Whites act on the print, so they are aimed by
where the print has the scene's tones. `FilmPrint` had that table up to
mid grey, for the Whites pivot; it now goes on to six stops over it. A
film's shoulder holds the lights under white by itself, so Whites most
often goes up a little, to take the paper's white near the display's,
and is held so that nothing goes over. Blacks stays at zero: the paper's
black is the picture's, and a hundredth or two on the slider already took
fine darks to nothing, which the film's passes print darker than a flat
grey of the same light. The table does not change with the Exposure, so
a second press finds the same sliders.

**Checked.** A raw of a city street at its own exposure, three stops and
one stop under, and one and two over, on Portra 400, Ektar 100, Velvia
100, and Double-X. Auto's Exposure went from +1.88 to -1.91 and
brought every print to a like brightness; at most 0.05% of a print
clipped a channel, where the sliders of Film off clipped up to 0.9%.

**Auto waits for the edit's own film.** Its numbers go into the edit, so
the picture drawn has to be on the edit's film. The histogram carries
what it was printed on: the film, the paper, the filter, and the print's
exposure. Where those are not the edit's, or Film was just switched and
its develop has not landed, Auto sets nothing and says so in the log.
Otherwise a scene's tones would land on a print, or a print's on a
scene. A press over the Original brings the edit back first, as any
change does.

**A refused cut is measured on the print.** A cut in exposure that the
shadows refuse goes to Highlights, as with Film off, but only as what
the cut would have taken off the print. The shoulder has those lights
down already. Whites never goes down over a print, which would only grey
the paper.

**Shadows lifts a slide.** It counts from 5 stops under grey on the
print, as on a scene. A slide's blacks are well under that, so on six
raws of seven Velvia 100 took Shadows to Auto's limit, or near it. A
negative's paper took 0.03 at most.

**Whites stops short on purpose.** The finish counts Whites over a print
from a white 0.8 stop over the one Auto counts from, so a print's top
lands under the aim, a tenth of a stop to a half under white. We tried
the finish's own. The table is of greys, and a film prints a saturated
light's brightest channel over the grey of it, so the room is needed. On
seven raws, printed on Portra 400 and Velvia 100, it took a night street from
no pixel with a channel at white in sRGB to 2.7%, and a frame with a
bright sky from 0.02% to 2.2%. The little that Highlights takes of a
bright print matters too: without it the night street had 1.1%. With both
as they are, at most 0.14% of any print clipped.

**Left.** Auto white balance and the droppers still read the print's
pixels (§1013). A picture that is no raw has no Auto, with Film or
without. Colors far from grey are aimed as greys of their brightest
channel.
