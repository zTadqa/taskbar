# How Smooth works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.
  While Win+Tab is open, it takes outside clicks too, to dismiss the switcher and give the keyboard back.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without any window being
resized. With *Floating panels* enabled, the same pair draws the panel separately and leaves the islands in place.
Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`). The switcher and the
previews above the bar crop off the invisible resize edges and visible border when fitting a picture into a tile. Names,
buttons and the pointer light have to fit outside the picture. Painting over it would have no effect.

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency).

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

The glass **inside** a panel is drawn on what is already there. A `Plate` gives Direct2D and the compositor the same
gradient stops and the same faint copies of the shape just below it. The light dies away in the first unit of height,
so it cannot run down the sides. Fields and troughs have only shade at the top. The accent shows through at two strengths,
with the ink chosen for the colour over the panel and wallpaper. Only the islands take the optional rim.

Dark glass is a lighter colour with more body, not a thinner black: it lifts a dark wallpaper and stays as it was over a white
window. White lettering keeps 4.5:1 over anything dark and 3.6:1 over pure white; the tests in `shapes/src/color.rs` hold it there.

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

These things move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is.
- Start grows out of its button and goes back into it on a calmer spring. Every panel pales evenly on its way out: on the curve
  of the entrances most of it would be gone in the first picture, which looks like a dropped frame. Start called back before it is
  gone turns around where it is, too.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click
  and hops.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.
- Each clickable glyph has a small layer while its button is on screen. Start pictures and tray pictures in Quick settings
  use the same path. The view sets the ink aside until it knows every spot. The last spot containing the centre takes it,
  just as for a click. The layer belongs to the painted page, strip or raised selection. A strip owns centres up to its
  bottom edge, so even a picture across a seam appears only once. The rows of Quick settings borrow their icons as they enter.

The layer keeps its whole-pixel origin and the ink keeps the fraction. Two clips on the same pixels let a lid move alone.
A repaint can replace the pixels under an animation. A replacement page can take the moving visual with its own new brush.
When the spot or strip goes so does the layer. There is no wake-up to put it back. Only the time until which to ignore a
second hover is kept. Another click omits the first key so Windows takes it from where the movement has got to.

`ui/moves.rs` gives the keys in ems. Hover plays them once at 38% strength, up to 460 ms. Reveals wait for a click and turns
that land on another tooth make a small excursion and come back. Calm keeps one excursion without the overshoot.
With motion reduced the page paints its own icons as usual.

In Quick settings the parts that move are declared (`Ui::plate`, `Ui::knob`). They share one shape visual under
the painting. Each shadow uses its plate's geometry, so it follows even mid-glide. The gradient stops blend in place.
When the panel opens, slices of the painting come in row by row with their plates. A dragged slider follows without a spring.
On the main page the fill already has a plate. Dragging moves that plate and turns the sun or changes the speaker
when the volume crosses a mark. The spot keeps the current value for screen readers.
The mixer takes the place of the two rows of shortcuts, keeping the volume control and the tray under the pointer.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

Only an explicit `look.animate = false` in Smooth reduces motion. Windows effects are independent.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

`Painter::icon` centres the ink of a glyph. DirectWrite gives the four overhangs of a centred line, from which the
correction is kept in ems, once per glyph. Volume, Wi-Fi and battery levels borrow the full glyph's correction so that
the part that stays visible never moves.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them.
Islands crowded out by a growing panel keep their paint until they return. They remember the bits that came in while
they were away. A change of style drops those islands and rebuilds the visible pages once, at their new sizes.

Long lists are painted in strips sized to the view. Start asks for pictures a strip ahead, but waits for the first
scroll to paint that strip. Each painted strip remembers which picture belongs to which spot. A picture arriving
on its own leaves the captions and the rest of the page alone. Icons in the same row share the gradient at the edges.

In Start the handle beside the list stays and can be dragged; its place comes from `handle` and `scrolled` in `surface.rs`, which undo
each other. Other panels only show for a moment how far they are.

Weather keeps the pixels of a colour glyph at each size, scale and fractional position. The pictures together take
at most half a MiB of pixels. Changing the font releases them. `Gfx::trim` and `Gfx::rest`
do not: nearly every opening comes after one, and drawing them anew would take 35 ms each time instead of 4.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

There are two devices, and most of the time none. The one for the bar paints on the interface's thread: otherwise WARP calls up to 14 threads
even for a new figure on the clock, and keeps 0.9 MB for each. The one for what opens (`Gfx::big`) paints with every core and goes as a
whole 20 seconds after the last panel has closed, because Windows keeps the surfaces of a device that stays.

When nothing was painted for five seconds the bar's device goes too (`Gfx::rest`). First each picture is copied into a swap chain that is
presented once, and its brush shows the handle of that. The change waits for the next tick: a copy that has not arrived yet would be a hole in
the bar. The copy is what Microsoft documents `ICompositionDrawingSurfaceInterop2::CopySurface` for; that the picture outlives swap chain and
device is not documented, only tested. Should the copy fail, the device stays. When the computer wakes up or the display changes, all that
Windows holds is painted again (`Gfx::recover`).

A fresh device paints its first page slowly. So when the Windows key, Alt or a button that opens something goes down, `App::get_ready`
paints that page where nobody sees it, and it is warm by the time the key or the button comes up.

Pictures are brought to their size here (`shapes/filter.rs`, the same curve as Direct2D's best filter). Direct2D does it on the device, with
memory that stays there.

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps. They are kept packed (`compose/pack.rs`), a third of the size.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages. That includes writing the settings and
lists to the disk; only when the program or the session ends does the interface wait for it. Pictures that arrive within 60 ms are
painted together.

Whatever brings a lot along, such as shell extensions, codecs and the notification platform, runs in a second copy of the program,
`smooth --helper` (`shell/helper.rs`), and goes with it after ten seconds without work. If the copy cannot be started or breaks, the same
work is done in the program itself.

A movement starts when the interface's thread is back in `GetMessageW`, so whatever holds that thread up is seen as a hitch. On a busy
computer most of that was waiting for the processor. The process therefore runs one priority class above normal: the threads WARP paints
with belong to Windows and cannot be told apart. Everything started with `util::thread` steps back to what other programs have.

### When the computer has a hard time

While panels open and close the live blur takes about a quarter to a half more of the graphics card than the picture of the wallpaper (`bench live=`).
So *live* glass becomes *wallpaper* glass in battery saver, over Remote Desktop, when `CompositionCapabilities` calls effects slow or
unsupported, and when more than a third of the frames were late in three openings in a row. That last look costs 300 ms of `DwmFlush` on a
thread of its own per opening, and its verdict holds until the program ends. The other three are asked again when Windows
reports a change of power or session.

## Memory

The status percentage reuses the sampler when it is running. On its own it reads physical memory every five seconds
while the bar is visible and repaints only on a whole percentage change. The panel groups private working sets by
executable path. The input window remembers which window had the keyboard so the worker can spare that app.

Light cleaning runs on a worker. Deep cleaning uses a demand-only scheduled task whose protected copy in Program Files
accepts one decimal byte. The bits select the eight steps in execution order. The exit byte identifies failed steps.
Smooth measures physical memory on either side. Automatic runs omit the modified and full standby lists.

A program whose working set was emptied fetches it back when it next runs, so an automatic run is felt afterwards. It waits until
nobody has touched the computer for five seconds, which also keeps it away from a bar that is just coming in, and a light one spares
every program that has a window. Deep ones cannot: the task takes no list.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.

Windows never says that it has removed the hook. So it is put in place again when another window comes to the front, at most every 30 seconds,
and after the lock screen and sleep. When keys start going elsewhere (lock screen, a program of an administrator), what was held is forgotten.

In front of an administrator's program no key reaches us at all, and Explorer holds Alt+Tab as a hotkey, so nobody else can register it. The
switcher of Windows opens then. It is an ordinary window in front, so we notice, close it with Esc, take the keyboard and show ours (`Board` in
`platform/keys.rs`, `App::replace_switcher`). If that fails three times, Windows keeps its own. A swipe on the touchpad opens the same window
without Alt, and is left alone.

Alt+Tab stays on the current desktop. Activation history supplies the order, with front-to-back order for windows
Smooth has yet to see in use. The first two share a taller row. The number of rows below depends on the room left
after the names and the filter have taken their share (`core/tiles.rs`). Only Alt+Tab listens for the release of Alt.
A single Tab prepares a detached sheet at 60 ms and presents it with pictures at 90 ms if Alt is still down.
Repeating Tab skips the remaining wait. Releasing Alt or cancelling discards a pending sheet.

Win+Tab opens on the screen with the pointer. The desktop draws back into a sheet of blurred wallpaper. With up
to five windows the previous one gets the large place in the middle. More windows and search results go in rows.
The rest of the desktops fold out beside the sheet. Each hinge starts where the last one ends, alternately
25 and 40 degrees from the front, seen from 2400 units away (`core/fold.rs`). Pointing opens a fold a little.
The sheet, its neighbours and the plus button all fit beside the bar, even when the bar is hidden.

Clicking a neighbour, Ctrl+Left or Right and Page Up or Down turn the page in 280 ms. A click on the current
desktop unfolds it in 240 ms. A turn starts and ends at rest. Reversals inherit the current velocity and
brake for up to 20 ms. The first window rises 12 units with its caption starting 54 ms into the turn.
The rise lasts 190 ms. Each subsequent window adds 6 ms of delay, capped at 90 ms. Typing matches the start of each word across desktops. A fold shows the number
of matches or goes dim. If the open sheet has none, Enter takes you to the first desktop that does.

A worker reads Explorer's desktop IDs and ignores names and pictures left behind by deleted desktops. A sharp and
two blurred copies of each wallpaper are in a file in `desktops` beside the settings, some 8 MB for each, until the wallpaper
changes. They are mapped into memory while Win+Tab is open. Only Win+Tab asks for windows the shell
has hidden on other desktops. `IVirtualDesktopManager::GetWindowDesktopId` tells us where each belongs.
The ordinary window list, the bar and Alt+Tab never see them.

Browsing leaves Windows where it was. Enter brings the chosen window forward. Clicking the open wallpaper or pressing Ctrl+Enter uses
Ctrl+Win+Left or Right, one step at a time. The plus button uses Ctrl+Win+D. Our hook passes those keys on.
For a change of desktop Smooth starts to unfold the wallpaper while Explorer confirms the new ID.
The live windows stay in place until then. If Windows refuses, the wallpaper returns along the same curves. If the change fails,
the wait ends after 2.2 seconds and the chooser takes the keyboard back. Esc or Win+Tab cancels.

Both switchers take the colour of a tile from the app icon. The chosen window grows into the gap. Its close
button takes the place of its number. That button, a middle click or Delete closes the window. Arrows use the
centres of the final tiles, even before the first paint. Tab cycles through the list.

The first frame of Win+Tab uses whole windows at their physical coordinates, clipped to their visible frames.
A live picture of the desktop underneath hides the real windows while their pictures are away. They fly straight
to their tiles in 240 ms. The wallpaper and folded sides are painted separately (`shell/rack.rs`). Live pictures
belong only to the open sheet because nothing painted can cover them.

In `compose/thumbs/stack.rs` each picture moves and scales inside a changing clip. Minimized windows show
the last picture DWM kept (`Shape::of`). A missing picture leaves the caption in place and the others keep moving.
The lower corners are square where a picture meets its caption. At rest one commit exchanges the moving pictures
for smaller copies. A reversal samples the position and speed of the curves in `motion/lift.rs`. Choosing puts the
window in front on the way back. Dismissing keeps the original order. Only the end of a movement and a slow
handoff need a timer. With reduced motion the view fades in and out. The setting `look.animate = true` keeps
full movement even when Windows has animations turned off.

What is typed between the key that opens a panel and the moment the panel has the keyboard would go to the window in front. The hook keeps
those keys (`Early`), and the shell gives them to the panel, in order, once it has the keyboard (`App::catch_up`). If nothing opened they are
pressed again for the window they were meant for.

## Input methods

There are two kinds, and both are used for Vietnamese.

- UniKey, EVKey and OpenKey have a keyboard hook, as we do. They take a letter back with Backspace, or with Shift+Left, and send another one. All of
  that can arrive in one go, so the modifiers are read when a message arrives (`Held`) and not when it is dealt with. They notice a new word by the
  keys. Win is kept from them, so after it a key that means nothing is pressed (`mask_key`), or they would go on with the word begun elsewhere.
- The keyboards of Windows itself keep a word to themselves until it is over, and let the window show it. The input window does so
  (`WM_IME_COMPOSITION`, `Ev::Word`): the word is in the field while it is written, as `TextBox::loose`, and is searched for with every key.

Either may take letters of an English name for marks: "word" becomes "ửod". Search knows what Telex and VNI do (`retyped_score`).

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## What was copied

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Pictures are saved the way they were copied, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things; what is kept for good does not count.

Pasting is a short wait rather than an action. The thing goes on the clipboard, the window from before gets the keyboard back, and Ctrl+V is only
pressed once that window has had it for a moment and *every key is up*. An Enter still held down would repeat in the other window, and in a chat that
sends the message. If the window does not come, or runs as administrator, it stays with copying, and the pill says so.

A picture counts as a screenshot if it comes from a program that takes them, or right after the keys for one. It then flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `smooth --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

The bar reserves its strip as an ordinary app bar, so maximised windows end above it. A bar that hides by itself reserves nothing.

With `hide = "button"` nothing of ours lies at the edge, not even an invisible strip: the first click there may belong to a game.
`smooth_core::button` decides, and the pointer is followed by a copy of raw mouse input (`win::watch_mouse`), asked for only while a
window covers the bar and no game does. Each move costs a look at where the pointer is; only near the button does it wake anything.
The input window gets the place of the button as soon as the pointer is on it: a button that can be seen takes the click. A drag that
arrives there stays with the app, and the button is ready 150 ms after it ends.
A bar that was called back stays until its button is clicked again (`Overlay::called`), also when nothing covered it or a game hid it in between.
A second copy of the program (`--strip`, gone at once) says where the strip is: Windows hands the rectangle over in shared memory, but only
between two processes, and the first `Shell_TrayWnd` it finds is our own.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- The islands are one row in the middle of the screen. A pill that comes out alone takes the middle itself, and slides to its place in the row
  if the rest of the bar follows.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly.
- The input window keeps a thread of two pixels along the edge. Touching it lights up the place at once, and 30 ms later the bar comes out
  from there. It leaves once the pointer is 80 units away.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Smooth listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Smooth has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Smooth ends. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

Most programs send 16 pixels. If the file an icon was loaded from, or the program itself, has the same drawing in a larger size, that one is shown.
It has to be the same everywhere: a dot for news or a number makes it different, and then what was sent is shown in its own pixels, never stretched.

## Limits and faces

Plan limits are read, never asked for. `core/usage.rs` turns each source into the same accounts: the files T3 Code refreshes in
`~/.t3/caches` (only the limits; the rest of those files is left alone), the sessions Codex writes down, what Claude Code hands to its status
line, and files or addresses in a format of our own. The same account from two sources is one account, with the newer numbers. An
account T3 Code has not refreshed for a day longer than the others is a leftover and is not shown. When Claude Code gives no
answer, `claude auth status` tells whether nobody is signed in; only then is *Sign in* offered, and Claude Code does it in its own window. Numbers, bars and rings say what is left, unless the settings ask for what is used.

The agents of T3 Code come from its database, `userdata/statev2.sqlite`. It is opened read-only and only for the length of one query (3 ms on a
database of 1.2 GB), because T3 Code replaces the file when it tidies up, and only after its write-ahead log has changed. The query asks for
titles and states, never for messages. `core/agents.rs` decides what they mean, by the rules T3 Code applies itself. A database this does not
understand is the same as none.

New notifications are cards in the upper right corner of the main screen, three at most (`Overlay::corner`), unless the settings put them in the pill.
They wait while the pointer is on one, and are not shown over anything full-screen.

So that nothing is told twice, `platform/banners.rs` sets `ShowBanner` to 0 for each sender Windows lists. Nothing else: the other switches there
would keep the notification from arriving at all. What was there before goes to `banners.json` first and is given back at the end, by the guard after a
crash. Alarms and headphones that want to connect keep their banner, because our cards have no buttons.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`; it is opened read-only, with the SQLite that comes with Windows, and only when there is a new notification. If that ever stops working, the icon of the app
is shown instead.

The helper lists the notifications, and only when `wpndatabase.db-wal` was written, when one of them runs out, or after ten minutes.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is not guessed at, and the app
comes forward instead. A message never puts a window away, as a click on the icon does.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, games by Steam, and the rest by their own uninstaller. Quite a few of those ask nothing, so Smooth does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Updating

`shell/update.rs` does it, `core/release.rs` reads what GitHub says. Smooth looks 40 seconds after it starts and every six hours, and tells about each
version once. It never installs anything by itself.

A release counts if it is neither a draft nor a preview, its number is higher, and it has a file `smooth.exe` in this repository with a
SHA-256 sum. The sum is the one GitHub works out for every uploaded file, and nothing is run before it matches. It guards against a broken download, not
against somebody who can publish releases here; that would take a signature.

A running program cannot be overwritten, but it can be renamed. So:

1. The download goes next to the program as `smooth.new.exe`, and has to answer `--version` with `Smooth x.y.z`, the version it was announced as.
   A file for another processor, or one that a virus scanner took away, fails here, while nothing has changed yet.
2. The program is renamed to `smooth.old.exe`, the new one to `smooth.exe`.
3. `smooth.old.exe --handover` waits for the running copy to end, starts the new one and watches it for 20 seconds. If it ends badly or has no
   windows by then, the names are changed back, the old version starts, and says what happened.
4. The new copy deletes `smooth.old.exe` once that is over.

So two things have to stay as they are, because older versions rely on them: the name of the file in a release, and the answer to `--version`.

GitHub answers “not found” for a repository that is not public. In that case Smooth asks `gh`, GitHub's own command line tool, if it is installed;
it signs in by itself, and Smooth never sees a token.

## Files

In `%LOCALAPPDATA%\Smooth` (or the folder in `SMOOTH_HOME`):

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `todos.json`, `events.json`, `stash.json`, `screen.json` | your data |
| `stash` | the pictures that were copied |
| `taskbar.txt` | there only while the taskbar is hidden |
| `timer.json` | there only during an update: the timer that was running |
| `update.json` | which version ran last, and which one you have been told about |
| `claude.json` | the last plan limits Claude Code reported |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `smooth --try` starts beside the taskbar and takes no keys.
- `smooth --render <view> out.png [light] [pl] [scale=1.5] [wall=picture.jpg]` paints one view with made-up data and no window: `bar`, `memory`, `memory-clean`, `memory-deep`, `home`,
  `month`, `notes`, `start`, `search`, `clips`, `clips-pictures`, `shot`, `quick`, `wifi`, `sound`, `weather`, `switcher`, `wintab-1`, `wintab-2`, `wintab-4`, `button`, `button-ready`, `button-up`, `toast`, `toasts`, `settings-look`, `widget-ai`, `pill-timer`, `update`, `updating`…
- `smooth --render icons out.png scale=1.25` shows each glyph at rest, 30%, 60% and rest again, from the same keys.
- `smooth --render bench [cores=1] [busy=2]` times the interface thread in hidden windows. `pump1` and `pump50`
  give the first and median time handing work to Windows. `sumDraw` counts paints across all tries. The compositor's
  frame times on screen are outside this measurement.
- `smooth --render bench live=blur|wallpaper|solid|plain|hop` opens and closes panels on the real screen for ten seconds and prints the time between
  frames. It only starts when nobody has touched the computer for five minutes, and stops when somebody does.
- `smooth --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`. Pictures and the film are put together from these.
- `SMOOTH_HOME` is the data folder. Two copies with different folders can run at once.
- `SMOOTH_SCREEN=1` uses that monitor only, counted from 0; `1,2` uses both. `SMOOTH_TEST=1` is for automatic checks: the program takes neither the focus nor the clipboard.
- `cargo run -p smooth-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- An assistant to chat with: not before 1.0. It needs keys, a renderer for answers, and a good reason to be in a shell.
- Updates that install themselves: a shell should not restart in the middle of something.
- Moving another program’s windows between desktops stays with Windows. Turn off Win+Tab in Settings → Shortcuts for Task View.
