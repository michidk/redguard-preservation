# Book menu

The menu renders textured models from `fxart/MENU.ROB` and paints configured text directly into their TEXBSI surfaces.
Texture filtering combines the encoded eight-bit interface-palette channels,
without an sRGB-to-linear conversion before interpolation. The
[Glide texture filter](sky.md) applies to the painted surfaces as
well as the unpainted book and table textures.

## Data and scene

[`MENU.INI`](../config/menu-ini.md) supplies ordered labels, texel positions, alignment, selectable/default/grayed flags, texture references, and action IDs. Labels do not identify actions. `import::menu_ini::MenuPage::parse` exposes a requested page also exposes widget output positions/alignment and inclusive slider bounds.

The model scene uses these placements in original engine coordinates, with positive Y down. Each model turns half a revolution around Y. The default view faces positive Z at the origin.

| Model | X | Y | Z |
|---|---:|---:|---:|
| MENUA001 | 384 | 28 | 396 |
| MB_PG01 | 384 | 28 | 390 |
| MB_TABLE | 150 | -72 | 550 |
| MB_PG02 | 384 | 28 | 392 |
| MB_PG03 | 384 | 28 | 394 |

All four book/page models have nine uncompressed frames. The settled main menu uses frame zero. Entry context `1` moves the cover from its last authored frame to zero, with a one-update turn delay; the page models remain at zero. Its camera begins at `(408, 0, 0)`, moves to `(172, 204, -152)` with a pitch change of -116 angle units, holds that position, then moves to the origin with a +116 pitch change. All three requests use fractional step `0.15`. A revolution is 2048 angle units. Other main-page entry contexts, including death context `3`, keep frame zero and move the camera from `(-4, -100, 240)` to the origin with fractional step `0.15`. Contexts `5` through `9` instead enter Save, Load, Display, Sound and Controls respectively through their page handlers.

The Glide viewport has horizontal half-field tangent `0.788`. At 640 by 480, screen coordinates for camera-space `(x, y, z)` are `(320 + 320*x/(0.788*z), 240 + 320*y/(0.788*z))`. Texture UVs follow the model format's cumulative 1/16-texel coordinates. The initial book palette is `REDGUARD.COL` through the [world-palette upload](../formats/COL.md#glide-world-palette-conversion): each channel is rounded down to a multiple of four before texture filtering, and entry zero is black. The separate direct-RGB palette table retains the file bytes but is not the active palette for the startup book. Game/save context can replace the image on the main page with a gameplay snapshot. That snapshot is runtime content, not static book artwork.

Book surfaces are single-sided. With positive screen Y down, visible triangles have negative signed area; the opposite winding is culled. Each main, Movies, Options, and Controls page surface has sixteen projected triangles. Turning the page reverses their winding and exposes its other surface, rather than a mirrored copy of the previous page.

The software Voodoo renderer stores book fragments in an RGB565 framebuffer with
the configured four-by-four ordered dither, then expands the stored channel bits
for presentation. Texture filtering precedes this [framebuffer conversion](fog.md#integer-precision-and-framebuffer-dithering).

## Text

At width 640 the menu uses `FONTS/FONTNORM.FNT` for normal and grayed text, and `FONTS/FONTSEL.FNT` for the current selection. At other widths it can select the smaller `FONTNORS.FNT` and `FONTSELS.FNT` glyphs. `hi_res_menu` affects that font-switch path. The `HINORMAL`/`HISELECT` files are not these book-menu fonts.

Each enabled glyph advances by its width plus one texel. Space also adds the width of the next glyph. Center/right alignment subtracts half/all of that accumulated width before painting; glyph left/top offsets still apply. Zero pixels are transparent.

Large normal book labels use alpha 140. The small normal font used for Save/Load rows instead inherits the configured normal-font alpha from `SYSTEM.INI` `[3dfx] font_norm`, whose default is 255. Selected fonts inherit the configured `font_sel` alpha, also 255 by default. Grayed and nonselectable book-font copies use alpha 50 and 20 respectively.

For indexed page-texture painting, alpha selects the blitter rather than continuous transparency: values 200..255 copy the glyph index, 100..199 add five to it, 40..99 add four to the destination page index, and 0..39 use the glyph index's low four bits plus 144. Consequently the default small normal and selected text keeps its glyph indices, while large normal labels receive the five-index shift. These rules use the shared page palette, not the font's own palette; the font colour factor does not modulate these indexed writes.

## Selection and actions

Entries form a circular ordered list. Up selects the previous eligible entry, Down selects the next. Eligibility requires selectable, not grayed, and a nonempty label. The first configured default establishes selection. Disabling the selected entry moves it to the next entry. Startup and in-game contexts apply additional Save/Continue restrictions; a menu with no resumable game cannot activate Continue. Enter or the configured primary action activates the selection. The engine's held-direction repeat delay comes from `SYSTEM.INI` `[dialog] menu_traverse_delay`, in BIOS timer ticks.

Action `-2` begins a closing-book/camera sequence and exits the game. It does not ask for confirmation. Action `-1` resumes; positive IDs dispatch the configured submenu or game function. Those functions must be implemented separately from rendering their labels.

Action 10 starts New Game. Before loading world zero at marker zero, the engine
calls `LockoutPlayer(0)`, clearing the retained lockout and applying its
[actor and HUD cleanup](hud.md#shared-rules). The returned New Game transition resets game state, plays movie zero
(the Introduction), then loads world zero at marker zero. Movie playback
finishes or follows its configured skip points before map loading begins.

The New Game transition and the first entry after engine startup run the same
session initializer, so a second New Game rebuilds the state a first launch
builds. In order, it re-reads the script flag definitions from `SOUP386.DEF`,
opens the item system from `ITEMS` (the player's starting item list and
selection), deletes the per-world saved map files (`MAPS\*.TSG`), reads the
menu and movie settings from `MENU.INI`, deletes `LOGBOOK.TXT`, and then resets
a fixed set of engine globals. Ten of those scalars are also cleared by every
player placement (the routine that sets the player's position and heading when a
world is entered), so New Game and world entry share that part of the reset. A plain
world replacement does not run the initializer.

The player's health is retained outside the world. Every health change stores
the selected player's health attribute (attribute 3) in a retained value, world
entry copies that value into attribute 3 of both player records, and the session
initializer sets it to 100. A plain world replacement therefore keeps the damage
the player has taken, and New Game restores full health.

The New Game transition also tears the running session down before the
initializer: it stops and releases every entry of the active-sound list
(stopping the entry's channel when it is playing), stops all 16 sound channels,
applies `LockoutPlayer(0)`, and replaces the actor message queues with 256 empty
queues of eight 12-byte entries.

Opening the book in any entry context, including the in-game pause book,
the function keys and the death book, begins with the same sound teardown: it
stops and releases every entry of the active-sound list and stops all 16 sound
channels. Sound effects and speech therefore do not continue under the open
book; the engine stops them and does not pause them for resumption.

`WonGame` ends the world loop with a won result (see
[session requests](SOUP.md#session-requests-loadworld-wongame-pushplayer-and-popplayer)).
The engine then runs the ending instead of showing a menu page: sound effects
stop, the CD pauses, movie 4 plays under the [movie rules](movies.md) (`WIN.SMK`
in the installed MENU.INI, with its configured skip point), and the credits
scroll plays (see [Credits scroll](#credits-scroll)). The credits stop the CD when they end or when Escape is pressed.
When `CREDITS.TXT` cannot be loaded the credits are skipped and the paused
world track resumes. F10 in a world plays the same credits scroll without the
movie.

The credits play CD track 2 at the `redbook_volume` setting. After them the engine opens the
book menu in its ending mode, which starts no CD audio (only the ordinary in-game book plays
track 2), so the page that follows the credits is silent.

### Version information

F1 during gameplay suspends the world and displays a centered version dialog.
The dialog is composited over the retained world view, including the player's
current model pose. Its interior is translucent; the scene and actors remain
visible through it. Confirming and releasing Enter returns to gameplay.

### Credits scroll

The credits come from `CREDITS.TXT` in the game directory. The engine reads the whole
file in text mode (carriage returns are dropped and a Ctrl-Z ends the data) and splits it at line feeds into at most 2000 records. A line is
`[-]x,align,style,text`:

- A leading `-` marks the line as continuing the previous one: it is drawn at the
  same height and adds no line advance.
- `x` is the decimal horizontal position (shipped: 320).
- `align` is the first letter after the second comma: `L` or `l` left, `C` or `c`
  centered on `x`, `R` or `r` right-aligned to `x`; other letters leave the record left-aligned.
- `style` is a decimal font-table index with the [reader style table](hud.md#reader-style-table),
  except that style 5 uses the table's entry 9 (`FONTSEL`). Shipped styles are 0, 3 and 5.
- `text` is the rest of the line, drawn with the same text routine as the reader.
- A line with no fields keeps the previous record's style and draws nothing; it still occupies
  a line.

The scroll uses the 640 × 480 menu resolution, switching to it first when the world resolution
differs. It first sets the glyph shadow to (2, 2). Text starts below the bottom edge and moves up one
pixel per displayed frame. Each frame first waits a 2 ms calibrated busy delay (the startup
calibration counts DOS time calls over one clock second), then redraws and swaps buffers; there is no other timer. Graphics initialization sets the buffer swap interval to one, so
each swap waits for the next vertical retrace of the display: the scroll moves one pixel per display refresh. The Glide window is opened with the 60 Hz refresh setting, so a display that honours it scrolls 60 pixels per second. A line advances by the line height of the engine's
menu font record. Every frame redraws the visible records, then covers the first line height at the
top and the last line height at the bottom of the screen with black. The scroll ends when the first visible record
index passes the record count. Escape ends it earlier and waits for its release. During this wait, the last displayed frame stays fixed and credits music cleanup has not yet run. The CD plays track 2
for the duration (see [music](music.md)).

The menu inherits the current engine lighting and environment state. The default
book menu has no pointer hover or click selection. Pointer coordinates do not
determine the selected entry. Mouse buttons and motion have input codes in
KEYS.INI, but the shipped menu bindings use keyboard and joystick logical
actions. Controls key capture accepts the left and right mouse button codes on
release.

The main page disables both Save and Continue while the selected player's
[death override](animation.md#dead-actor-default-selection) is active. This
restriction uses the retained death override, not a direct health comparison.
The installed main-page entries are addressed by ordered index: Save is entry
zero and Continue is entry five. Disabling an entry sets its grayed flag and
moves selection away from it when necessary.

The startup entry context (`1`) also disables Save. Entry context `2` disables
Continue. These context checks run independently of the selected-player death
restriction.

Escape is processed after the key is released. On the main page, the selected
player's death override also prevents Escape from resuming gameplay. This
restriction applies to leaving the main page; Escape can still return from a
submenu to its parent while the death override is active.

## Gameplay book shortcuts

With `SYSTEM.INI` `[debug] final_version` enabled, gameplay samples fixed book
shortcuts in this order:

| Key | Destination page |
| --- | --- |
| F2 | Save, page 1 |
| F3 | Load, page 2 |
| F4 | Display, page 5 |
| F5 | Sound, page 6 |
| F6 | Controls, page 7 |

Escape takes priority and requests the main page. Otherwise, the shortcut
sampler chooses the first held key in the table and clears that key's state.
It returns no request when none is held. The retained request is consumed near
the start of the following gameplay update. Escape enters the ordinary in-game
book context; the five shortcuts enter their destination pages directly.

Escape from any of these five shortcut-entry contexts returns directly to the
world after key release, rather than navigating through the page's parents.
The ordinary Escape-entry book retains its hierarchical Back behavior.

## Save and load pages

Existing saves are ordered by the filesystem modification time of `SAVEGAME.SAV`, newest first. Equal timestamps retain ascending save-directory number order.

Catalog construction reads each `SAVEGAME.SAV` for its description, world identity and thumbnail. It does not read the per-world `TSG` snapshots; their runtime state is needed only when restoring a save.

Main action 1 opens Save on page 1. Its camera moves directly to `(336, 0, 0)` with fractional step `0.15`, without turning a page. Action 100 returns directly to the origin. Main action 2 opens Load on page 2 using the three-part camera sweep to the origin and a forward MB_PG01 turn delayed by four updates. Action 200 reverses that turn and repeats the sweep to the origin.

Save displays `<NEW SAVE GAME>` as its first selectable row on the first list page, followed by eight existing saves. Subsequent list pages contain nine existing saves. Load displays nine existing saves per list page. Rows are addressed by their ordered entry index and list-page offset, not by action alone: existing Save rows share action 102, and Load rows share action 202. Missing saves produce empty, disabled rows. The `<NEW SAVE GAME>` row and the existing-save rows on both pages draw with the small font pair (`FONTNORS.FNT` normal, `FONTSELS.FNT` selected) even at width 640; the page titles and every other entry keep the normal pair. Slot descriptions are copied into menu labels with a limit of forty characters.

Left and Right change list pages while a save/load row is selected. They do not change the list page while `MAIN PAGE` is selected. Save and Load have independent current list pages, retained when returning through the main page. The first Load list page selects its first populated row, or `MAIN PAGE` if empty. Other page changes retain the selected row when it has a label; otherwise selection traverses backward to an eligible row. List navigation stops at its first and last populated pages.

Previous/next markers are `<` and `>` drawn with the selected normal font on the heading's texture. Their vertical pen coordinate is zero. The previous-page pen is at horizontal texel 20; the next-page pen is at texel 236 minus the width of the selected-font `>` glyph. A marker is present only when a page exists in that direction. These markers are runtime paint, not `MENU.INI` entries.

Action 101 asks for `Game Description` before creating a save. Action 102 opens the same input dialog with the existing description before overwriting that save. The input accepts at most 64 characters, requires nonempty text to confirm, and permits Escape to cancel. New manual saves use the first free directory number from 2 through 299. The Save list excludes the slot numbered zero; Load may include it. Delete on an existing save opens a `DELETE GAME?` confirmation that includes its description.

Newly typed ASCII lowercase letters become uppercase; prefilled text retains its case. Without Shift, Backspace deletes the preceding character and Enter confirms nonempty text. With Shift, Backspace and Enter append character codes 13 and 11 respectively, without deleting or confirming.

The description display wraps a copy of the edited text. It scans for spaces starting at zero-based character 13, excluding the final character. Each encountered space becomes a newline, and scanning resumes fourteen characters after that replacement. This preparation uses character positions without measuring font width; the edited value retains its spaces.

The delete confirmation presents `Yes` first and `No` second, with `Yes` initially selected. Enter confirms the current selection before simultaneous directional selection is applied.

Mini-menu confirmations load `SYSTEM/MINIMENU.GXA` and capture the current
background. Each redraw restores that capture, draws the backing panel, then
the image and text. At the canonical 640-by-480 viewport, the image starts at
`(175, 140)`. The backing panel uses RGB `(10, 10, 10)` and alpha 120, blended
with source alpha and one minus source alpha. Its right and bottom coordinates
include the image width and height respectively; rectangle rasterization
includes those boundary pixels.

Confirmation text uses `FONTS/REDSEL.FNT`. The selected copy uses `[3dfx]
font_sel`; the normal copy uses `font_norm`. The prompt uses the selected copy.
Both use a `(2, 2)` glyph-shadow offset and the shared font colour/alpha rules.
The last-game prompt is centered at `(320, 160)`, with subsequent prompt lines
one font line height apart. The first option is centered four line heights
below y = 160, and the second five line heights below it, independently of the
number of prompt lines. The options use the selected or normal copy according
to the current choice. Text centering truncates the half-width toward zero.

The last-game prompt starts with `Load Last Game?` and a newline, followed by
a formatted copy of the retained save description. Formatting starts at
zero-based character offset 13. A space becomes a newline, then scanning resumes
14 characters after that replacement. The final character is never replaced.
Long runs without spaces remain intact; this is character-offset formatting,
not font-width wrapping.

The last-game confirmation presents `Yes` first and `No` second, initially
selecting `Yes`. The configured `KEY_UP` action selects `Yes`; `KEY_DOWN`
selects `No`. If both directions are active, Up takes priority. Enter or the
configured `KEY_D` action confirms the current selection before a simultaneous
direction can change it. The dialog waits until both confirmation inputs are
released before returning. Escape has no separate cancellation path.

If the retained book entry context is three, the confirmation's first display
waits 72 BIOS timer ticks, then drains held `KEY_D` and Enter input before
accepting a choice. Later redraws in that dialog do not repeat this delay.
Other retained contexts skip this entry delay.

Centered dialog text starts at `x + trunc((available_width - text_width) / 2)`, where `trunc` rounds toward zero. A zero available width centers the measured text around `x`.

The reserved quick-save slot is zero, with description `Quick Save Game`.
The reserved automatic-save slot is one, with description `Redguard AutoSave`. It is not listed on the manual Save or Load pages.
When Quit closes the menu outside the startup context, the menu prepares this
automatic save. With the selected-player death override active, preparation
removes the reserved slot's `SAVEGAME.SAV` instead of writing it. Otherwise it
calls the save writer only when the retained gameplay-thumbnail buffer exists.
This path runs before the menu returns to its caller. Startup Quit skips it.
Quick Save reads scan code 67, F9, directly rather than an action binding. It
clears that key state when latching a request near the end of the world loop.
With `[debug] final_version` enabled, the following loop consumes the pending
request before ordinary world processing, calls Quick Save, then clears the
request. Menu requests and the Quick Save request are latched independently, so
both can be pending together. The next loop handles the menu request first. If
the menu returns without ending the world loop, Quick Save is consumed afterward.

Quick Save presents `Game Saved.` in the installed confirmation frame over the
retained world image, with centered selected GUI text and no
confirmation choices. After writing reserved slot zero it waits 500 milliseconds,
then restores the retained view and resumes gameplay without an acknowledgement.

Before preparing a slot, the save writer requires at least 10 MiB of available
disk space. Below that threshold it displays the failure message and returns
without preparing the slot or writing `SAVEGAME.SAV`. Equality passes the check.

### Retained last-save selection

The retained last-save selection starts absent. Admitting the startup autosave
selects slot one and copies its `Redguard AutoSave` description. Admission requires
final-version mode, `ignore_autosave` equal to zero, an existing file and an accepted
save header. Rejecting admission leaves the previous last-save selection and its
description unchanged.

After the disk-space check passes, the save wrapper prepares the destination path,
removes the previous save file, then retains the requested slot and a copy of its
description before calling the save writer. The selection does not depend on the
writer's return value. The insufficient-space path leaves the previous selection
unchanged.

Selecting an existing Load row retains its slot and a copy of its description,
then publishes the pending load selection before the menu's exit presentation.
The selected list index is the row's ordered index minus one plus the current
list-page offset. A missing list record leaves both retained and pending selections
unchanged. The retained selection supplies the
[death completion prompt](SOUP.md#death-completion-dispatch); consuming a pending
load clears that pending selection independently.

The main page and the second surface of each save/load page receive runtime gameplay snapshots. The image begins at texel row 33, spans the 256-texel surface width and is 192 rows high. Save's new-save row shows the current gameplay snapshot; existing rows show their stored snapshot. Load previews the selected save, and selecting it also replaces the main-page snapshot before leaving the menu.

## Options and settings pages

Main action 4 opens page 4. Actions 405, 406, and 407 open Display, Sound, and Controls on pages 5, 6, and 7. Actions 500, 600, and 700 return to Options; 400 returns to Main. Escape returns from a settings page to Options and from Options or Movies to Main. Each page retains its selection while the menu stays open.

The Glide executable omits actions 501, 502, and 503 when constructing Display entries. These are Screen Size, Resolution, and Gamma. Subtitles, action 504, establishes the Display selection. Pages 4, 5, and 6 each define only texture slot zero.

Options turns MB_PG01 and MB_PG02 to their last frames. MB_PG01 moves four units farther along Z when passing its middle frame. The settled camera is at the origin. Display uses camera `(336, -128, 0)` and Sound uses `(336, 176, 0)`, retaining those page frames. Controls additionally turns MB_PG03 to its last frame, moving it four units nearer along Z; the camera returns to the origin. Returning reverses those changes. Camera pitch changes during the transition cancel at the settled endpoint.

Left and Right subtract or add one within the installed slider bounds without wrapping. Enter or the primary activation key toggles actions 504, 505, and 603. These preferences map to SYSTEM.INI `[dialog] dialog_print_text`, `[screen] smk_interlace`, and `[dialog] dialog_use_speech`. Sound and Music actions 601 and 602 initialize from `[system] volume` and `redbook_volume`, divided by 12.8 and truncated toward zero. Updates multiply the menu value by 12.8 and truncate to the engine volume. The shipped configuration gives Sound a range from zero to twenty and these engine volumes:

| Slider | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15 | 16 | 17 | 18 | 19 | 20 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Volume | 0 | 12 | 25 | 38 | 51 | 64 | 76 | 89 | 102 | 115 | 128 | 140 | 153 | 166 | 179 | 192 | 204 | 217 | 230 | 243 | 256 |

The shipped `volume=255` opens at 19, not 20, and `redbook_volume=200` at 15. Initializing these displayed slider values does not update the engine volumes. The reverse conversion applies when a setting is updated. Because both directions truncate, most values reopen one notch lower (slider 1 writes 12, which reads back as 0). The Sound volume becomes the master volume of [positional sound](sound.md#starting-a-sound); the Music value is described in [music](music.md).

Checkboxes use MM_CHECK.GXA frames indexed by the toggle value. Sound sliders use MM_SLIDE.GXA, selecting the rounded product of the value and `(frame_count - 1) / (slider_max - slider_min)`, clamped at the endpoints. Widgets paint at output coordinates; their labels retain normal text without a numeric suffix.

Controls actions 710 through 717 map to up, down, left, right, A, B, C, D. Actions 718 through 724 map to inventory, sword, health, map, log, next, previous. Output names come from KEYS.INI `[defined] key[code]`. While capturing, the book alternates `<prompt>` and `>prompt<` in the selection font. Its prompt buffer initializes to `WAITING` and uses KEYS.INI `[misc] waiting_message` when configured; the shipped configuration displays `HIT KEY`. Key names and the configured prompt are uppercased and limited to fifteen characters before display. Escape cancels capture. Tab, Enter, F1 through F10, F11 and F12 are rejected during capture; Minus and Equal are also rejected by binding validation. Rebinding a used code clears the first conflicting binding. Zero displays the installed name for an empty binding. A binding name is drawn glyph by glyph from the value column at x=120 of the 256-pixel page surface and stops at the first glyph whose pen position is 247 or more, so `NUM MINUS`, `LEFT MOUSE` and `RIGHT MOUSE` display as `NUM MINU`, `LEFT MOUS` and `RIGHT MOU`. A glyph that starts at pen 246 is drawn whole, and narrower names such as fifteen `i` characters fit entirely. Mouse/joystick input shares the original code table but requires separate device handling.

Movies action 3 turns MB_PG01 to its last frame with the same four-unit depth change, and uses camera `(336, 0, 0)`. Page 3 action 300 returns to Main; actions 301 through 305 select movie definitions zero through four. MM_MOVIE.GXA supplies the corresponding preview images. Runtime unlock flags gate movie entries. MENU.INI `[general] force_movies=1` initializes every movie as unlocked. Playing a cinematic sets its unlock flag. The startup game path plays movie zero, so Introduction is visible at the first settled menu. MM_MOVIE.GXA preview data begins at row 33 of the second Movies page texture. The preview copies every indexed pixel into the page, including zero; its black pixels are opaque, unlike transparent widget pixels.

Configuration lookup matches section/key names without case and returns the first matching occurrence. Settings outside the requested section do not override that section.

## Frame and camera transitions

Page turns use the authored frame arrays, not an independent hinge rotation. A turn request supplies an initial frame, a target frame, and an update delay. The delay counts down first; at zero it selects the initial frame. Later menu updates move one integer frame toward the target. There is no geometric interpolation between those authored frames in this path. Forward turns and the Quit cover turn target the model's frame count, one past its last authored frame. That final forward step adds an update but does not change the displayed pose. A later reverse turn starts from that index, so its frame stepping takes one update more than the number of authored frames minus one. Placing a page directly on a submenu, without a turn, sets the last authored frame instead.

MB_PG01 changes Z by +4 when a forward turn reaches frame four, and by -4 when a reverse turn reaches frame four. MB_PG03 applies the opposite depth changes. These shifts happen at the middle-frame crossing, not at the final frame. Returning to Main reverses the appropriate page turns. Cover motion and delayed page-turn starts dispatch the effects listed below.

The startup camera move to the origin uses a fractional step of `0.15`.

Continue and selecting an existing Load row move the camera to `(-4, -100, 240)`
with no angle change and fractional step `0.15`. The active page frames are
retained during this move. The camera approaches the gameplay snapshot before
the menu returns to its caller. Load retains the selected slot and replaces the
main-page snapshot before this exit; the saved full-screen image then supplies
the world-loading background.

Camera requests form an ordered queue. Each request specifies a target position, angle changes, and a fractional step. Position interpolates linearly from the previous settled position; angles interpolate from their previous values by the supplied changes. The first rendered sample uses the request's fractional step, rather than zero. Each update samples the current fraction, then adds that same step. If the incremented value is greater than one, that update replaces the sample with the settled target and advances to the next request. Camera coordinates and angle samples truncate toward zero to engine integers before rendering.

The submenu requests use these camera paths. Each row's targets execute in order. Angle values are changes in the first camera angle, in 2048 units per revolution; the other two angles do not change.

| Navigation | Ordered camera targets | Angle changes | Fractional steps |
|---|---|---|---|
| Main to Movies | `(192, 284, -96)`, `(192, 284, -96)`, `(336, 0, 0)` | `-152`, `0`, `+152` | `0.15`, `0.12`, `0.15` |
| Main to Options, Movies or Options to Main, Options to Controls, Controls to Options | `(192, 284, -96)`, `(192, 284, -96)`, `(0, 0, 0)` | `-152`, `0`, `+152` | `0.15`, `0.12`, `0.15` |
| Options to Display | `(336, -128, 0)` | `0` | `0.15` |
| Options to Sound | `(336, 176, 0)` | `0` | `0.15` |
| Display or Sound to Options | `(0, 0, 0)` | `0` | `0.15` |
| Quit | `(232, 284, -96)`, `(232, 284, -96)`, `(408, 0, 0)` | `-152`, `0`, `+152` | `0.15`, `0.12`, `0.15` |

The repeated target holds the position while the request fraction advances. Main to Movies and its return delay the first page turn by four menu updates. Main to Options delays MB_PG01 by three and MB_PG02 by five; its return delays them by five and three respectively. Options to Controls and back delay MB_PG03 by four. Quit delays the cover turn by two. Outside the startup context, Quit then fades the closed book to black before the menu returns. Each fade update with a nonzero [whole nominal-tick increment](player.md#whole-nominal-ticks) redraws the book, clamping each page frame to its last authored frame, and raises a black overlay by 12 times that increment, out of 256, until the overlay is opaque. Startup-context Quit returns without this fade. Normal menu direction, activation, and Escape handling wait until the camera queue and page turns finish, including the update that settles their final targets.

For these paths, only the first camera angle changes. Subtract the camera position from a world point to obtain `(x, y, z)`, then apply the view rotation before viewport projection:

```text
angle = (first_angle & 2047) * 6.2831852 / 2048
view_x = x
view_y = y * cos(angle) - z * sin(angle)
view_z = y * sin(angle) + z * cos(angle)
```

The sine and cosine samples use the shared [rotation table](water.md#wave-lookup-table), with cosine starting one quarter revolution after sine. The coordinates keep positive Y down. A negative first angle rotates positive-depth points downward on the screen.

## Sound cues

Book motion dispatches these zero-based `MAIN.SFX` effect indices:

| Model | Event | Effect |
|---|---|---:|
| MENUA001 | Forward turn reaches frame 7 | 65 |
| MENUA001 | Reverse turn reaches frame 0 | 64 |
| MB_PG01 | Nonzero turn delay counts down to zero and selects the initial frame | 66 |
| MB_PG02 | Nonzero turn delay counts down to zero and selects the initial frame | 67 |
| MB_PG03 | Nonzero turn delay counts down to zero and selects the initial frame | 68 |

Page cues occur in either direction, once at delayed start, before later frame stepping. A turn without a nonzero delay does not dispatch that page cue. MB_TABLE has no turn cue. The short main-page camera entry, including death context `3`, leaves the cover at frame zero and does not dispatch a cover cue. Context `1` requests the delayed cover turn. Display and Sound camera moves do not turn a page.

These are [FlatSound](sound.md#soup-functions) requests: centered pan 64, zero volume offset, zero rate offset, and no owner or positional attenuation. Playback uses the effect header's base volume and sample rate with the saved master volume.

Successful directional selection or widget adjustment plays effect 13. Accepted control rebinding also plays effect 13; rejected capture plays effect 18.
