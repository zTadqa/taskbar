# Changes

What is under a version here becomes the text of its release, and what the program shows before it updates. So it is written for
those who use Smooth: what they will notice, in plain words.

## 0.8.3

- Tap Alt+Tab to switch without flashing the window list. Hold Alt to see the list and previews together. A second Tab skips the wait.
- Click the background of a desktop in Win+Tab to open it. Moving between desktops and dragging windows now follows the pointer more closely.
- Start keeps PowerShell variants and secondary shortcuts out of the app grid. You can still search for them. Recent files are off by default for new settings.
- Search puts relevant Windows settings higher and skips generated build files. Try typing "reso" for Display resolution.
- Smooth keeps animations on even if Windows effects are off. Set `animate = false` under `[look]` in Smooth to reduce motion.
- Taskbar highlights center on unopened apps and expand when a running mark appears. Square icons have more space around them.
- The battery and percentage turn green on external power, even when charging pauses.

## 0.8.2

- Smooth takes far less memory while it rests. A minute and a half after Start, Win+Tab and Quick settings were open it holds 17 MB,
  where 0.8.1 held 56. That is one computer, and it counts what the Task Manager leaves out.
- A second `smooth.exe` shows up for a moment while Smooth brings in icons, your apps, files or notifications. It ends by itself ten seconds after.
- The pictures of your desktops for Win+Tab are kept in files next to your settings instead of in memory, some 8 MB for each wallpaper.

## 0.8.1

- Win+Tab: drag a window onto another desktop to send it there. The icons on a folded desktop can be dragged too, to the open desktop
  or to another fold. This needs Windows 11 24H2 or later.
- While you drag a window in Win+Tab, it swings along with the pointer and a Close button comes up at the bottom. Drop the window on it
  to close it, also from a folded desktop.
- Smooth takes less memory while it rests: the large wallpapers of Win+Tab are put away soon after you close it.
- Click the name of a desktop to rename it. Enter keeps the new name, Esc drops it.
- Win+Tab has the whole screen now: the bar steps aside while it is open. The desktop you are on has an Open button too.
- The frame of the chosen window no longer stays behind in the first row when you move on to another one.
- The search field and the button that takes you to a desktop are frosted glass now, take their colours from your wallpaper and light up
  under the pointer. The button just says Open.
- Desktops count their windows as tabs.
- Win+Tab opens and closes more smoothly. Pointing at another desktop no longer makes it jump.
- Going to another desktop no longer flashes, loses the shortcut or leaves the keyboard stuck.
- The plus button no longer blinks.

## 0.8.0

- Win+Tab draws your desktop back and unfolds the others beside it. Click a fold or press Ctrl+Left or Ctrl+Right to look around. Type to find windows on any desktop.
- Enter opens a window. Ctrl+Enter goes to the desktop you are looking at. The plus button creates a desktop. Press Esc or Win+Tab to go back, even while the windows are moving.
- Alt+Tab puts the two windows you used last side by side, with smaller windows below. The pictures stay in place as you move the choice.
- Both switchers put the name and icon at the bottom of each picture. The thin edge takes its colour from the app and lights up under the pointer.

- The Vietnamese keyboards of Windows, Telex and number keys, now type straight into the search of Start and every other field. The word used
  to stand in a white box, and nothing was found until it was finished.
- UniKey no longer goes on with a word begun in another app. "a" there, then the Windows key and "settings" gave "áettings".
- An app is found even if the input method turned its name into something else: "ửod" finds Word and "ễcl" finds Excel. Names with
  Vietnamese letters are found without them.
- Letters typed right after the Windows key are no longer lost, however quickly they come.
- Input methods that select a letter to replace it, or paste with Shift+Insert, work as well.
- Click the × or middle-click a window in Alt+Tab or Win+Tab to close it and keep the switcher open.
- The slit shows the new picture when the wallpaper changes, and so does everything else that takes its colours from it.
- When an app opens or closes, its icon no longer sticks out past the end of the row, behind the slit.
- Start finds the settings of Windows by what you call them, in English or Vietnamese: "resolution", "refresh rate", "dark mode", "độ phân giải".
  The older tools, such as Device Manager, are there too.
- A notification appears once, from Smooth. Windows keeps its own banner to itself, and gets it back when Smooth ends. You can switch this
  off in Settings → Notifications. The very first notification of a newly installed app may still appear twice.
- Alt+Tab and Win+Tab keep clear of the bar, however many windows there are.
- Minimised windows show their last picture in Alt+Tab and Win+Tab instead of a logo.
- Pictures in the switcher fill their tile down to the caption, without gaps at the lower corners.
- Win+Tab keeps its movement even when one window has no picture, and the keys come back sooner after Windows has taken them.

## 0.7.4

- An app called back from the slit no longer flashes black: it is painted out of sight, and then what was there closes into the slit.
- The apps in the slit lie straight on the desktop, without a dark card behind each, and are a little larger.

## 0.7.3

- New versions come from github.com/zTadqa/taskbar, which is now public. The other page is gone.

## 0.7.2

- A red dot shows the way to a new version: beside Wi-Fi on the bar, on the settings button in Quick settings, and at *About*.
- New versions now come from a public page, github.com/zTadqa/smooth. Everyone can update from there without signing in.
- A new installation looks for new versions by itself. Nothing is installed until you say so.

## 0.7.1

- Lists glide while you turn the wheel. Every notch used to stop them for a moment. Dragging the scroll bar of Start is smoother too.
- Call one app back from the slit and the others stay in it behind the frosted glass. A click around them brings them back as well.
- After Win+D the apps wait in the slit too, not only after a click on it.

## 0.7.0

- A slit at the end of the bar opens the desktop: click it to put every window away, hold it to look for a moment. While the
  desktop is out your apps wait in it behind frosted glass. Point at it and they come forward: click one to call back only that app,
  or click around them to bring everything back. Switch it off in *Settings → Bar*.
- Start has a scroll bar. Drag it, or click anywhere along it.
- Start shows the picture of your Windows account instead of a letter.
- The button that calls the bar back answers to a click at once. A click right after the pointer arrived used to be lost.
- AI limits is a ring beside the clock.
- Windows in Alt+Tab, in Win+Tab and above the bar are sharp.
- *Settings → Tidy this PC*: what starts with Windows, what keeps the computer busy, quieter background apps during games, and
  leftover files. It asks before it ends or deletes anything, and one button puts the settings back.
- Start closes in one even movement and turns around where it is when you press again. Other panels fade evenly too.
- Opening a panel again within a minute no longer waits for memory that was just given back.
- Automatic memory cleaning waits until you have not touched anything for five seconds, and leaves programs with a window alone.
- Weather is off unless you switch it on in *Settings → Weather and accounts*. Off, nothing is asked for.
- AI limits are not asked for during full-screen games and films.

## 0.6.2

- Much less work at rest. Smooth asked Windows for all its notifications every 1.5 seconds; now only after one has come or gone. With 50 of
  them waiting that took 2 % of a processor core, and now nothing that can be measured.
- The program file is a tenth smaller.

## 0.6.1

- `Smooth-Setup.exe`: open it and Smooth is installed, with the settings of this version, and starts with Windows.
- *Settings → About → Remove* takes Smooth off the computer with everything it keeps: settings, notes, lists and the start with
  Windows. It asks once. Uninstalling from Windows does the same; until now it left the settings unless told otherwise.

## 0.6.0

- Discord and other programs that keep quiet during full-screen apps show their notifications again. Smooth no longer looks like one.
- Settings → Notifications has a Discord filter: choose the servers that may notify you, also while Discord is on Do Not Disturb.
- A new installation starts with the look and the settings of the maker of this version. Existing settings stay as they are.
- AI limits shows the logos of Claude and Codex, also without their apps.
- New versions come from this project instead of the original one.
- The button that calls the bar back is almost twice as long, easier to hit with a trackpad.
- Dark glass is brighter and easier to read, closer to clear liquid glass.
- Panels open, close and follow the pointer without hitches, also while other programs keep the computer busy. On battery saver, over
  Remote Desktop and on slow graphics cards the glass takes its blur from the wallpaper, which is easier to draw.
- Icons now move gently when you point at them and play their full movement when you click or use the keyboard.
- Quick settings takes less room, icons sit in the middle and coloured controls look like gently raised glass.
- The bar can hide under windows: rest the pointer at the middle of the edge and click the small button to bring it back.
  It then stays, whatever you click or open, until you click the button above it. Turn on
  "Hide under windows" in Settings → Bar. Games never see the button; add your own under Settings → General.
- Days in the calendar sit in the middle of their highlight.
- Alt+Tab and Win+Tab show the chosen window larger, without a frame. Previews above the bar lose their pale edges too.
- Win+Tab keeps the Alt+Tab switcher open. Turn it off in Settings → Shortcuts to use Task View.
- Click the memory percentage beside the battery to see the five largest apps. Clean one or several, choose what Deep clean
  clears, or set up automatic cleaning and Ctrl+F1. The app in front is left alone.
- When the login of Claude Code has ended, AI limits says so and offers Sign in, instead of quietly showing old numbers.

## 0.5.0

### New

- Icons of programs in the background can be pinned to the bar. Choose "Pin icons" in quick settings, or go to Settings → Bar → Tray
  icons.
- With a bar on every screen, each can show only the apps that have a window there. It is "Open apps" under Settings → Bar.
- Panels can float beside the bar, so nothing on it moves when they open. Turn on "Floating panels" under Settings → Bar.
- The preview of a player has buttons for previous, pause and next, and they reach that player and no other.
- The volume of each app is one click away: the arrow next to the volume in quick settings.
- The size of the app icons on the bar can be chosen, from 16 to 32 pixels.
- A middle click can close an app instead of opening a new window. There is a switch for it under Settings → Bar.
- The disk island can show how busy the disk is instead of the free space.
- The accent can be the one of Windows. That also follows programs with moving wallpapers when they set it.
- The brightness of a screen that shows HDR can be changed.

### Better

- Search finds files on all disks when Windows is set to index them.
- New programs show up in Start within seconds, and uninstalled ones leave it.
- A click on a notification opens what it is about when the program says where that is.
- The bar steps aside for more games, not only those from Steam.
- Another tab or another page of the settings changes only what is new, and the rest no longer blinks. Changing a colour or a size no
  longer takes you back to the top of the page.
- Icons in the notification area are sharp.
- A picture of the wallpaper stands in for the glass on Windows 10, and the icons there are no longer empty boxes. Smooth is still made
  for Windows 11.

### Fixed

- SourceTree and other programs that show their progress on the taskbar no longer crash at their start.
- Menus of icons in the background stay open, and the bar no longer covers their last entries.
- Pinned profiles of Chrome and Brave have their own icon, open, and keep their windows to themselves.
- The bar comes back over maximized windows that draw their own title bar.
- Programs that dim the screen or draw on it no longer make the bar go away.
- Alt+Tab goes to the previous window even when the pointer lies over another one.
- Turning off the bar on other screens no longer crashes Smooth when the settings are open on one of them.
- A laptop beside a bigger screen has its brightness back, and a screen that cannot be dimmed no longer dims another one.
- Events made in other time zones show at the right time. Events on weekdays stay away from the weekend, and those that give their length
  have one.
- "timer 1.5h" runs for an hour and a half, not for fifteen hours.
- A screenshot flies into the pill once, not twice.
- The preview of a colour stays in sight while you pick it.

Most of this was made by people who joined in since the last version. Thank you @yanexx01, @W4L0KI, @marotherwise, @ardakrt, @till-tus,
@AetherLapse, @usopp-sama, @VitorAf0nso, @desmonub, @juminai, @MihCWats, @samu-el, @Kukzze, @yrCodem, @uqruu8, @arex6240,
@Jnyananjan, @dlndaii, @n3vzery, @electr0x0 and everyone who wrote down what went wrong!

## 0.4.1

### Fixed

- Maximized windows end where the bar begins. The space for the bar was not kept before, so it covered their edge.
- Pinned programs like Steam and Proton VPN have their icon back, and open with a click.
- Icons of programs in the background stay in the list. Some of them, Proton VPN for one, were gone after a moment.
- Windows of programs that run as administrator come back when you click them on the bar.
- Pins keep the order they have on the Windows taskbar, also when some of the programs are open already.
- Smooth no longer closes right after its start on some versions of Windows when there are a few notifications.
- The bar no longer waits for the Windows taskbar to answer. That could make it hang, most of all on older versions of Windows 11.
- Events that repeat every month show all their dates, and "the second Tuesday" or "the last working day" are understood.

### Better

- Win+B goes to the icons of programs in the background. The arrow keys move between them, and Shift+F10 or the menu key opens their
  menu.

Most of this comes from people who found the cause or sent the fix. Thank you @sakazux, @sh-ayu, @pyrosensei, @pabloescobar-reborn,
@sivasaiboggu and @MortezaFp!

## 0.4.0

### New

- Win+V opens what you copied: texts, links, colours, files, and pictures large enough to see. Type to search, and Enter puts it
  right where you were typing. What you need often can be kept for good.
- A screenshot flies into the pill and waits there for a few seconds. Drag it into a chat or a folder, or point at it for a closer
  look and draw on it. It goes away by itself and stays in the list. If you would rather not see it, there is a switch under
  *Settings → Notifications*.
- Everything in the list can be dragged out into any program.

### Better

- The bar no longer comes out over a game or a video in full screen when the pointer gets to the edge of the screen.

## 0.3.1

### Better

- A program started from Start, from search or from the bar has the keyboard at once. Before, you often had to click into it first,
  most of all with browsers.

## 0.3.0

### New

- The menu of an app in Start and in search opens the location of its file, and uninstalls it after a question. Apps from the Store
  also have a way to their settings there.
- The menu of an app on the bar opens the location of its file too.

### Better

- Menus over a panel are frosted, so that the text under them no longer shines through.

## 0.2.0

The first version to download, and the first that can replace itself with the next one.

### New

- Smooth looks for new versions. The pill says when there is one, a click shows what is new, and one more click brings it. If the
  new version does not start, the old one takes its place again.
- Windows can be moved by dragging their preview out of the bar, also to another screen.
- The agents of T3 Code can speak up in the pill when they need an answer. It is off until you switch it on under Notifications.
- Apps found by searching can be pinned to Start.

### Better

- Alt+Tab lays windows out wider than tall, so two or three of them are next to each other.
- A bar that hides comes back faster, and spreads out from where the pointer is.
- AI limits take less room: small rings on the bar, everything else after a click.
