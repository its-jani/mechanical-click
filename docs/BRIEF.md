# BRIEF: Mechanical Click

**Self-authored, not interviewed.** The user delegated the direction ("build a
landing page for this project, in a docs folder"). Every decision below is
authored from the repository itself: `README.md`, `src/ui/theme.rs`,
`assets/`, and the 29 shipped WAV samples. Nothing here is a user quotation.

Scope: one marketing landing page, shipped at the root of `docs/` so GitHub
Pages can serve it. No framework, one HTML file, one stylesheet, one script.

---

## 1. The eight topics

**1. Vibe in three to five words.** Late-night workbench. Cold steel. One blue
signal. References, not sites: the app's own dark palette in
`src/ui/theme.rs`; the Geist type specimen the app ships; the quick-start card
that comes in a hardware box (mono labels, a real command, no adjectives).

**2. The scroll journey, in the author's words.**

1. A board you can press, over a laptop you cannot hear.
2. What silence cost: feedback gone.
3. One process, four real numbers, no drivers.
4. Press a key. The page answers with the actual sample file.
5. Fifteen packs, side by side, each one playable.
6. One line to install it.

**3. The energy curve.** Calm open (one object, one lamp). Quiet in the second
beat, quieter than the open. Flat and information-dense in the third. Loudest
in the fourth, where the visitor's own keyboard is the input. Lateral and
browsable in the fifth. Resolved and still in the sixth.

**4. Feeling, stage by stage; the one moment.**

| # | Feeling | Cause on screen |
|---|---|---|
| 1 | Recognition | A tilted keyboard deck under a single light, keys unlit, a status bar that says it is armed |
| 2 | Small loss | Four lines arrive while the deck recedes, naming what the laptop removed |
| 3 | Clarity | A flat ledger of real facts: hook name, buffer range, 15 packs, 29 samples, 0 drivers |
| 4 | Delight | The visitor presses a key and the page plays that switch's real press sample, then names the file |
| 5 | Appetite | The pack rail travels sideways, every card playable |
| 6 | Resolve | A command field with a cursor in it and a copy button that actually copies |

**The one moment:** *"I pressed a key and the site told me it had just played
cherry-mx-blue-press.wav."*

**5. One thing no site has done.** The page is a working instrument, not a
preview of one: it intercepts the visitor's real keystrokes, plays the
product's own bundled samples through the product's own volume, key-up and
auto-repeat settings, and prints the filename and duration of the sample it
just used. The failure mode it avoids is a "play sample" button next to a
screenshot.

**6. How far from premium-minimal.** Not a dark marketing page with one accent
and air. A technical product surface: mono labels, hairlines, dense ledger
rows, a real status bar. Closest family in `uniqueness.md §5`: dense, with the
restraint of premium-minimal and none of the photography.

**7. One unbroken world, or distinct scenes?** Distinct scenes. Six states of
one surface, not a flight through one place. `worldflight` is explicitly not
used.

**8. Assets on hand.** The app icon (`assets/icons/app256.rgba`), the Geist
family (Regular, Medium, SemiBold, Geist Mono), and 29 WAV samples across 15
packs, 0.54 MB in total. No photographs, no footage, no brand kit beyond that.
No `KIE_AI_API_KEY` is set, so no imagery is generated: none is needed, because
the grammar forbids full-bleed photography and the hero object is built from
markup.

---

## 2. Grammar: live surface

`uniqueness.md §2.3`. The page behaves like the product: a status bar instead
of a nav, panels that compute, a real input as the ending. The honesty rule
applies, and is met: the audio is the app's own 44.1 kHz mono samples, the
controls change what is heard, and the numbers (15 packs, 29 samples, 4 to
40 ms, 200 percent) are read off the repository rather than invented.

**Why the other seven lost.**

- **Filmic one-shot.** There is no film to watch. The product is a 40-pixel
  tray icon; a continuous camera move would be decoration over a utility.
- **Chaptered editorial.** The substance here is four facts and one sound. A
  folio, chapter numbers and a colophon would be costume on a 13-viewport page.
- **Continuous world.** Requires geography. A keyboard utility has states, not
  places, and this build has no footage to fly through.
- **Typographic poster.** Type is not the asset. The asset is a sound, and this
  grammar would throw away the one thing the product actually does.
- **Gallery / catalog.** The 15 packs are a real collection, and that is why
  the rail keeps a catalogue's label schema. As the *whole* grammar it would
  answer "what are the options" while never answering "why would I run it".
- **Split stage.** The honest tension (silent laptop, clicking board) is one
  beat, not a page-long structure. Stretching it would invent a second side.
- **Rhythmic cutlist.** Bans `pin` and `dwell`, and the peak needs both: the
  moment the visitor types has to be held, not cut away from.

---

## 3. Signature move: the deck listens

One bespoke interaction, coded in the page, engine untouched.

The visitor's **physical keyboard** drives the page. Every keydown plays that
pack's real press sample and depresses the matching keycap in the CSS-3D deck;
every keyup plays the release sample and lifts it. The panel prints the exact
file and its decoded duration. Pointing and tapping the deck does the same
thing, so the move exists on touch.

It reads the page's own state: pack selected in the rail, master volume
(0 to 200 percent), key-up on or off, auto-repeat filtering. Selecting a pack
in the rail changes what the visitor's next keystroke sounds like. That is the
approved-collection lesson (selected state carries into the demo) applied to
sound.

Not a kit device: no `data-sc-*` attribute produces it, and the engine has no
audio, no key interception and no keycap geometry.

---

## 4. The score

| Beat | Device | Why this one |
|---|---|---|
| 1 Recognition | natural-flow hero + bespoke scroll choreography | The object has to be pressable before anything is claimed. A pinned open would spend three viewports before the visitor can touch it |
| 2 Loss | `pin` + cues | Four statements need the frame to hold still. The deck recedes as the copy advances: the pin is the argument |
| 3 Clarity | `flow` + `in` + `count` | Information, not experience. Two counters on the only two numbers that are countable |
| 4 Delight (peak) | `pin` (largest span) + live surface | The peak is the visitor's own keyboard. It needs the most room and the panel has to stay on screen while they use it |
| 5 Appetite | `pan` | Lateral travel reads as breadth. This is the one beat where the answer is "which one" |
| 6 Resolve | `pin` (short) + real input | The page stops moving and hands over a command |

Families used: bespoke progress, `pin`, `flow` + `in`, `count`, `pan`, real
input. No family repeats consecutively. Total: 6 beats, about 12.7
viewport-heights, outside the 6 to 7 acts at 13.6 to 13.8 vh band.

---

## 5. Hero layer contract

| Plane | What it is | Independent movement | Contact / occlusion |
|---|---|---|---|
| Far | Faint engineering grid and a pool of light on the desk | 0.15x of the hero travel | Behind everything; never crosses the copy |
| Mid | The keyboard deck (markup + CSS 3D, 56 keycaps) | 1x, rotation 56 to 30 degrees over the travel | Sits on the desk shadow; the front row stays the anchor |
| Near | The desk's front edge, cut to rise at the centre | 1.35x, overtakes the deck | Occludes the deck's front lip; never crosses the copy panel |
| Type and controls | The copy panel and the CTA | 1x | In front of the mid plane, behind the near plane |

## 6. Authored silence

Beat 3 is the quiet before the peak: no pinned stage, no pointer response, no
motion past a 14px rise. It is short on purpose. If the harness reports it as
static, that is correct and intended; the dead-scroll checks only cover acts
with a stage.

## 7. Fingerprint gate

First build against this workspace: the registry
(`.scrollcraft/FINGERPRINTS.md`) was seeded empty, so there is nothing to
clear. Recorded after shipping: grammar, nav, hero, act sequence, close and
signature move.

## 8. Verification plan

`shoot.mjs` at 1440x900, at 390x844, and with reduced motion. Then read the
contact sheet for composition, measure the rail's real overflow, tab through
for focus order on the peak panel and the rail, exercise the copy button, the
pack select, and the mute toggle, and diff the felt curve against section 1.
Headless Chrome cannot prove the sound is audible on a real phone; that limit
is reported rather than papered over.
