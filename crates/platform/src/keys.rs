//! The keys the shell answers instead of Windows. The hook has a thread to itself: whatever the
//! rest of the program does, typing stays immediate.
use crate::Post;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use windows::Win32::Foundation::*;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    /// The Windows key goes down. Something may open once it, or the next key, is let go.
    Ready,
    /// The Windows key on its own.
    Win,
    Lock,
    /// Win+1…9, counted from 0; with Shift: a new window.
    App(usize, bool),
    Quick,
    Tray,
    Search,
    /// Win+V: what was copied.
    Clips,
    Clean,
    /// Win+Tab toggles the switcher and leaves it open.
    WinTab,
    /// Alt+Tab pressed; true goes backwards.
    Switch(bool),
    /// Alt released: go to the chosen window.
    SwitchDone,
    /// A key pressed while the switcher is open.
    SwitchKey(u16),
    VolumeUp,
    VolumeDown,
    Mute,
    /// Win and this key, meant for Windows, which refuses to be told; with Shift.
    Refused(u16, bool),
}

pub static WIN: AtomicBool = AtomicBool::new(false);
pub static WIN_TAB: AtomicBool = AtomicBool::new(false);
pub static ALT_TAB: AtomicBool = AtomicBool::new(false);
pub static VOLUME: AtomicBool = AtomicBool::new(false);
pub static CLEAN: AtomicBool = AtomicBool::new(false);
pub static CLIPS: AtomicBool = AtomicBool::new(false);
/// Only Alt+Tab routes subsequent keys through the hook.
pub static SWITCHING: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// When keys for a screenshot were pressed last, in milliseconds since the start of Windows; 0 for never.
static SNIP: AtomicU64 = AtomicU64::new(0);

/// A key pressed after the one that opens a panel, before that panel had the keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Early {
    pub vk: u16,
    /// For letters an input method sends as such, the letter.
    pub scan: u32,
    pub ctrl: bool,
    pub shift: bool,
}
/// Until when keys are kept for the panel, in milliseconds since the start of Windows, and those that were.
static EARLY: Mutex<(u64, Vec<Early>)> = Mutex::new((0, Vec::new()));
/// A shell that takes longer than this is stuck, and typing must go on.
const PATIENCE: u64 = 1500;

fn early() -> std::sync::MutexGuard<'static, (u64, Vec<Early>)> {
    EARLY.lock().unwrap_or_else(|e| e.into_inner())
}
/// The panel has the keyboard, or will not get it: what was typed in the meantime. Whatever is pressed after this goes
/// to the window in front, so the order is kept.
pub fn caught_up() -> Vec<Early> {
    let mut e = early();
    e.0 = 0;
    std::mem::take(&mut e.1)
}
/// Is there still time to wait for the keyboard?
pub fn catching() -> bool {
    early().0 > unsafe { GetTickCount64() }
}
/// Nothing opened, so these belong to the window in front after all.
pub fn pass_on(keys: &[Early]) {
    let mut v = vec![];
    for k in keys {
        let with: Vec<VIRTUAL_KEY> = [(k.ctrl, VK_CONTROL), (k.shift, VK_SHIFT)].iter().filter(|m| m.0).map(|m| m.1).collect();
        v.extend(with.iter().map(|m| press(*m, false)));
        for up in [false, true] {
            v.push(if k.vk == VK_PACKET.0 { letter(k.scan as u16, up) } else { press(VIRTUAL_KEY(k.vk), up) });
        }
        v.extend(with.iter().rev().map(|m| press(*m, true)));
    }
    if !v.is_empty() {
        unsafe {
            SendInput(&v, size_of::<INPUT>() as i32);
        }
    }
}

/// Seconds since keys for a screenshot were pressed: Print Screen or Win+Shift+S.
pub fn since_snip() -> Option<u64> {
    let t = SNIP.load(Relaxed);
    (t != 0).then(|| unsafe { GetTickCount64() }.saturating_sub(t) / 1000)
}

/// What to do with one key event. No system calls, so it can be tested.
#[derive(Debug)]
struct Machine {
    win: bool,
    /// Something else was pressed while Win was down, and Windows saw it.
    used: bool,
    /// Something was pressed and we kept it, so Windows thinks Win was pressed alone.
    kept: bool,
    /// Win is down, but Windows was not told.
    held_back: bool,
    alt: bool,
    shift: bool,
    alt_kept: bool,
    down: [bool; 256],
    /// Keys whose press never got to Windows.
    eaten: [bool; 256],
}
impl Default for Machine {
    fn default() -> Self {
        Self { win: false, used: false, kept: false, held_back: false, alt: false, shift: false, alt_kept: false, down: [false; 256], eaten: [false; 256] }
    }
}
#[derive(Debug, PartialEq, Default)]
struct Verdict {
    swallow: bool,
    /// Slip a meaningless key in, so that releasing Win or Alt does not count as pressing it alone.
    mask: bool,
    /// Press Win and this key for Windows, which has seen neither.
    replay: bool,
    /// Keep it for the panel that is opening.
    early: bool,
    key: Option<Key>,
}
struct On {
    win: bool,
    win_tab: bool,
    alt_tab: bool,
    volume: bool,
    clips: bool,
    clean: bool,
    switching: bool,
    /// A panel is opening and has no keyboard yet.
    opening: bool,
}

/// The modifiers as Windows sees them.
struct Held {
    win: bool,
    alt: bool,
    shift: bool,
    ctrl: bool,
}

impl Machine {
    fn win_key(&self) -> VIRTUAL_KEY {
        if self.down[VK_LWIN.0 as usize] {
            VK_LWIN
        } else {
            VK_RWIN
        }
    }

    /// Some releases never arrive: after Win+L they go to the lock screen, and a program
    /// running as administrator keeps its keys to itself. Without this the letters typed next
    /// would be taken for shortcuts.
    fn agree(&mut self, vk: u16, h: Held) {
        if matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN | VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL) {
            // These change with this very event.
            return;
        }
        let win = h.win || self.held_back;
        self.win &= win;
        // Presses get lost the same way, and nobody keeps these two from Windows: it knows. Without this
        // Alt+Tab would go to Windows when Alt went down in front of such a program.
        (self.alt, self.shift) = (h.alt, h.shift);
        self.down[VK_CONTROL.0 as usize] = h.ctrl;
        if !h.ctrl {
            self.down[VK_LCONTROL.0 as usize] = false;
            self.down[VK_RCONTROL.0 as usize] = false;
        }
        if !win {
            self.down[VK_LWIN.0 as usize] = false;
            self.down[VK_RWIN.0 as usize] = false;
        }
    }
    /// A release has to go where the press went. If Windows saw one and not the other, the key
    /// would stay down for every program.
    fn step(&mut self, vk: u16, down: bool, on: &On) -> Verdict {
        let i = vk as usize & 255;
        let was = std::mem::replace(&mut self.down[i], down);
        let mut out = self.decide(vk, down, was, on);
        let modifier = matches!(VIRTUAL_KEY(vk), VK_LWIN | VK_RWIN | VK_LMENU | VK_RMENU | VK_MENU | VK_LSHIFT | VK_RSHIFT | VK_SHIFT | VK_LCONTROL | VK_RCONTROL | VK_CONTROL);
        // What was held before only repeats, and its release goes where its press went.
        if on.opening && down && !modifier && out == Verdict::default() && !self.win && !self.alt && (!was || self.eaten[i]) {
            (out.swallow, out.early) = (true, true);
        }
        if out.replay {
            // From here on Windows knows about both, so it has to see them released as well.
            self.eaten[i] = false;
            self.eaten[self.win_key().0 as usize] = false;
        } else if !down {
            out.swallow = std::mem::take(&mut self.eaten[i]);
        } else if !out.swallow {
            self.eaten[i] = false;
        } else if !was {
            self.eaten[i] = true;
        }
        out
    }
    fn decide(&mut self, vk: u16, down: bool, was: bool, on: &On) -> Verdict {
        let v = VIRTUAL_KEY(vk);
        let mut out = Verdict::default();
        match v {
            VK_LWIN | VK_RWIN => {
                if down {
                    if !was && !self.win {
                        (self.win, self.used, self.kept, self.held_back) = (true, false, false, on.win);
                    }
                    out.swallow = self.held_back;
                } else {
                    if self.down[VK_LWIN.0 as usize] || self.down[VK_RWIN.0 as usize] {
                        return out;
                    }
                    if !std::mem::take(&mut self.win) {
                        // Its press was before we listened, or is forgotten.
                        return out;
                    }
                    if std::mem::take(&mut self.held_back) {
                        out.key = (!self.used && !self.kept).then_some(Key::Win);
                        // Vietnamese input methods listen to the keys as we do. This one was kept from them, so they would go on
                        // with the word begun in the other window: "a" there and "settings" here became "áettings".
                        out.mask = out.key.is_some();
                        return out;
                    }
                    if !self.used && (on.win || self.kept) {
                        out.mask = true;
                        if !self.kept {
                            out.key = Some(Key::Win);
                        }
                    }
                }
                return out;
            }
            VK_LMENU | VK_RMENU | VK_MENU => {
                if !down {
                    if on.switching {
                        out.key = Some(Key::SwitchDone);
                    }
                    out.mask = std::mem::take(&mut self.alt_kept) || on.switching;
                }
                self.alt = down;
                if self.win {
                    self.used = true;
                }
                return out;
            }
            VK_LSHIFT | VK_RSHIFT | VK_SHIFT => {
                self.shift = down;
                return out;
            }
            VK_LCONTROL | VK_RCONTROL | VK_CONTROL => {
                self.used |= self.win && down;
                return out;
            }
            _ => {}
        }
        if v == VK_F1 && on.clean && !self.win && !self.alt && !self.shift && (self.down[VK_LCONTROL.0 as usize] || self.down[VK_RCONTROL.0 as usize]) {
            return Verdict { swallow: !was || self.eaten[vk as usize], key: (down && !was).then_some(Key::Clean), ..out };
        }
        if on.volume && !self.win {
            let k = match v {
                VK_VOLUME_UP => Some(Key::VolumeUp),
                VK_VOLUME_DOWN => Some(Key::VolumeDown),
                VK_VOLUME_MUTE => Some(Key::Mute),
                _ => None,
            };
            if let Some(k) = k {
                return Verdict { swallow: true, mask: false, replay: false, early: false, key: (down && !(was && k == Key::Mute)).then_some(k) };
            }
        }
        if v == VK_TAB && self.alt && !self.win && on.alt_tab {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, replay: false, early: false, key: down.then_some(Key::Switch(self.shift)) };
        }
        if on.switching && self.alt {
            self.alt_kept = true;
            return Verdict { swallow: true, mask: false, replay: false, early: false, key: down.then_some(Key::SwitchKey(vk)) };
        }
        // Win can come up before Tab. Its repeats must not navigate the newly focused panel.
        if v == VK_TAB && was && self.eaten[VK_TAB.0 as usize] {
            return Verdict { swallow: true, ..out };
        }
        if self.win {
            if !self.alt && !self.down[VK_CONTROL.0 as usize] && !self.down[VK_LCONTROL.0 as usize] && !self.down[VK_RCONTROL.0 as usize] {
                let k = match vk {
                    _ if v == VK_TAB && on.win_tab && down && !was => Some(Key::WinTab),
                    0x56 if on.clips && !self.shift => Some(Key::Clips),
                    _ if !on.win => None,
                    0x31..=0x39 => Some(Key::App(vk as usize - 0x31, self.shift)),
                    0x41 if !self.shift => Some(Key::Quick),
                    0x42 if !self.shift => Some(Key::Tray),
                    // Win+Shift+S is a screenshot and stays with Windows.
                    0x53 | 0x51 if !self.shift => Some(Key::Search),
                    _ => None,
                };
                if let Some(k) = k {
                    self.kept = true;
                    let fresh = down && !was;
                    return Verdict { swallow: true, mask: fresh && matches!(k, Key::Search | Key::Clips), replay: false, early: false, key: fresh.then_some(k) };
                }
            }
            // What was held before Win only repeats: that is somebody walking in a game.
            if down && !(self.held_back && was) {
                self.used = true;
                if std::mem::take(&mut self.held_back) {
                    if v == VK_L {
                        return Verdict { swallow: true, key: Some(Key::Lock), ..out };
                    }
                    return Verdict { swallow: true, replay: true, ..out };
                }
            }
        }
        out
    }
}

thread_local! {
    static STATE: RefCell<(Machine, Option<Post<Key>>)> = RefCell::new((Machine::default(), None));
}

const OURS: usize = 0x534d_4f4f;

fn mask_key() {
    const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
    unsafe {
        SendInput(&[press(NOTHING, false), press(NOTHING, true)], size_of::<INPUT>() as i32);
    }
}

fn press(v: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: v, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } } }
}

/// Only release modifiers we pressed. In particular Ctrl+Enter can still be held.
pub(crate) fn desktop(direction: i32) -> bool {
    let key = match direction.cmp(&0) {
        std::cmp::Ordering::Less => VK_LEFT,
        std::cmp::Ordering::Greater => VK_RIGHT,
        _ => VK_D,
    };
    // Always with a Ctrl of its own: the one of Ctrl+Enter may be let go at this very moment.
    let inputs = [press(VK_CONTROL, false), press(VK_LWIN, false), press(key, false), press(key, true), press(VK_LWIN, true), press(VK_CONTROL, true)];
    unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) as usize == inputs.len() }
}
fn letter(c: u16, up: bool) -> INPUT {
    let flags = if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE };
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wScan: c, dwFlags: flags, dwExtraInfo: OURS, ..Default::default() } } }
}
/// The physical release has to match the side we send.
fn replay(win: VIRTUAL_KEY, vk: u16) -> u32 {
    unsafe { SendInput(&[press(win, false), press(VIRTUAL_KEY(vk), false)], size_of::<INPUT>() as i32) }
}
/// Press Ctrl+V for the user.
pub fn paste() {
    unsafe {
        SendInput(&[press(VK_CONTROL, false), press(VK_V, false), press(VK_V, true), press(VK_CONTROL, true)], size_of::<INPUT>() as i32);
    }
}
/// Is something held down that would turn Ctrl+V into something else, or Enter, which would repeat?
pub fn busy() -> bool {
    [VK_LWIN, VK_RWIN, VK_SHIFT, VK_CONTROL, VK_MENU, VK_RETURN, VK_V].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } < 0)
}

unsafe extern "system" fn hook(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code == HC_ACTION as i32 {
            let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if k.dwExtraInfo != OURS {
                let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
                let on = On {
                    win: WIN.load(Relaxed),
                    win_tab: WIN_TAB.load(Relaxed),
                    alt_tab: ALT_TAB.load(Relaxed),
                    volume: VOLUME.load(Relaxed),
                    clips: CLIPS.load(Relaxed),
                    clean: CLEAN.load(Relaxed),
                    switching: SWITCHING.load(Relaxed),
                    opening: catching(),
                };
                let v = STATE.with_borrow_mut(|(m, post)| {
                    let held = |v: VIRTUAL_KEY| GetAsyncKeyState(v.0 as i32) < 0;
                    let v = VIRTUAL_KEY(k.vkCode as u16);
                    let h = Held { win: held(VK_LWIN) || held(VK_RWIN), alt: held(VK_MENU), shift: held(VK_SHIFT), ctrl: held(VK_CONTROL) };
                    if v == VK_SNAPSHOT || down && v == VK_S && h.shift && (m.held_back || h.win) {
                        SNIP.store(GetTickCount64(), Relaxed);
                    }
                    let (alt, ctrl, shift) = (h.alt, h.ctrl, h.shift);
                    m.agree(v.0, h);
                    if on.switching && !m.alt && !alt {
                        // Alt was released where we could not see it.
                        SWITCHING.store(false, Relaxed);
                        if let Some(p) = post.as_ref() {
                            p(Key::SwitchDone);
                        }
                    }
                    if down && matches!(v, VK_LWIN | VK_RWIN) && !m.win && (on.win || on.win_tab) {
                        if let Some(p) = post.as_ref() {
                            p(Key::Ready);
                        }
                    }
                    let v = m.step(k.vkCode as u16, down, &on);
                    if v.early {
                        early().1.push(Early { vk: k.vkCode as u16, scan: k.scanCode, ctrl, shift });
                    }
                    if let (Some(key), Some(p)) = (v.key, post.as_ref()) {
                        if matches!(key, Key::Win | Key::Search | Key::Clips | Key::WinTab) {
                            early().0 = GetTickCount64() + PATIENCE;
                        }
                        // Before the shell gets to it, so the next key already goes to the switcher.
                        if matches!(key, Key::Switch(_)) {
                            SWITCHING.store(true, Relaxed);
                        }
                        p(key);
                    }
                    v
                });
                if v.mask {
                    mask_key();
                }
                if v.replay {
                    let win = STATE.with_borrow(|s| s.0.win_key());
                    let sent = replay(win, k.vkCode as u16);
                    if sent < 2 {
                        STATE.with_borrow_mut(|(m, post)| {
                            m.eaten[k.vkCode as usize & 255] = true;
                            m.eaten[win.0 as usize] = sent == 0;
                            if let Some(p) = post.as_ref() {
                                p(Key::Refused(k.vkCode as u16, m.shift));
                            }
                        });
                    }
                }
                if v.swallow {
                    return LRESULT(1);
                }
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// What to do about the switcher of Windows, which opens whenever no key reached us: a program that runs as
/// administrator was in front, or Windows took the hook away without a word.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Board {
    /// Not ours to replace, or nothing to do.
    Leave,
    /// Close it. It takes Esc.
    Dismiss,
    /// It is on its way out.
    Wait,
    /// Get the keyboard, so that keys reach us again.
    Take,
    /// We have it: show ours.
    Show,
    /// Alt was let go in the meantime: go to the chosen window at once.
    Choose,
    GiveUp,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Front {
    /// The switcher of Windows.
    Board,
    Ours,
    Other,
}
impl Board {
    /// After this many looks Windows keeps its own.
    pub const LOOKS: u8 = 24;
    /// `looks`: how often this was asked since the switcher of Windows opened, 0 for the first time.
    pub fn next(front: Front, alt: bool, looks: u8) -> Board {
        match front {
            // Opened by a swipe on the touchpad, or about to switch by itself.
            Front::Board if !alt => Board::Leave,
            Front::Other if looks == 0 => Board::Leave,
            Front::Ours if looks == 0 => Board::Leave,
            Front::Ours if alt => Board::Show,
            Front::Ours => Board::Choose,
            _ if looks >= Board::LOOKS => Board::GiveUp,
            Front::Board if looks.is_multiple_of(6) => Board::Dismiss,
            Front::Board => Board::Wait,
            // In front of an administrator's program Windows does not say whether Alt is down.
            Front::Other => Board::Take,
        }
    }
}
pub fn alt_held() -> bool {
    unsafe { GetAsyncKeyState(VK_MENU.0 as i32) < 0 }
}
pub fn shift_held() -> bool {
    unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 }
}
/// Press Esc, which closes the switcher of Windows without switching.
pub fn dismiss() {
    unsafe {
        SendInput(&[press(VK_ESCAPE, false), press(VK_ESCAPE, true)], size_of::<INPUT>() as i32);
    }
}

/// Install the hook again. Windows removes one that was too slow once, and nobody can find out.
pub fn renew() {
    tell(RENEW);
}
/// Keys go elsewhere from now on: the lock screen, or a program that runs as administrator. What was
/// held is forgotten, or a Win that is let go there would count as held for ever.
pub fn lost() {
    tell(LOST);
}
const RENEW: u32 = WM_APP;
const LOST: u32 = WM_APP + 1;
fn tell(m: u32) {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, m, WPARAM(0), LPARAM(0));
        }
    }
}

/// Install the hook. Does nothing if it is already there.
pub fn start(post: Post<Key>) {
    if THREAD.load(Relaxed) != 0 {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    crate::util::thread("keys", move || unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        STATE.set((Machine::default(), Some(post)));
        let mut h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0);
        THREAD.store(GetCurrentThreadId(), Relaxed);
        let _ = tx.send(());
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            match m.message {
                // The new one first. No key comes in between: they wait until this thread asks for messages.
                RENEW => {
                    if let Ok(new) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0) {
                        if let Ok(old) = std::mem::replace(&mut h, Ok(new)) {
                            let _ = UnhookWindowsHookEx(old);
                        }
                    }
                }
                LOST => STATE.with_borrow_mut(|s| s.0 = Machine::default()),
                _ => {}
            }
        }
        if let Ok(h) = h {
            let _ = UnhookWindowsHookEx(h);
        }
        THREAD.store(0, Relaxed);
    });
    let _ = rx.recv_timeout(std::time::Duration::from_secs(2));
}
/// Remove the hook entirely, for example while a game runs.
pub fn stop() {
    let t = THREAD.load(Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        for _ in 0..50 {
            if THREAD.load(Relaxed) == 0 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        SWITCHING.store(false, Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ALL: On = On { win: true, win_tab: true, alt_tab: true, volume: true, clips: true, clean: true, switching: false, opening: false };
    fn run(m: &mut Machine, on: &On, keys: &[(u16, bool)]) -> Vec<Verdict> {
        keys.iter().map(|k| m.step(k.0, k.1, on)).collect()
    }
    const LWIN: u16 = VK_LWIN.0;
    const ALT: u16 = VK_LMENU.0;
    const TAB: u16 = VK_TAB.0;

    #[test]
    fn replay_releases_the_same_windows_key() {
        for key in [VK_LWIN, VK_RWIN] {
            let mut m = Machine::default();
            assert!(m.step(key.0, true, &ALL).swallow);
            assert!(m.step(VK_E.0, true, &ALL).replay);
            assert_eq!(m.win_key(), key);
            assert!(!m.step(key.0, false, &ALL).swallow);
            assert!(!m.step(VK_E.0, false, &ALL).swallow);
        }
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (VK_L.0, true), (VK_L.0, false), (LWIN, false)]);
        assert_eq!(v[1].key, Some(Key::Lock));
        assert!(v.iter().all(|v| v.swallow && !v.replay));
    }
    #[test]
    fn what_is_typed_while_a_panel_opens_waits_for_it() {
        let open = On { opening: true, ..ALL };
        let mut m = Machine::default();
        // W was held before and is let go now: the game that got its press gets the release too.
        run(&mut m, &ALL, &[(0x57, true), (LWIN, true), (LWIN, false)]);
        let v = run(&mut m, &open, &[(0x57, true), (0x57, false), (0x4D, true), (0x4D, false), (VK_PACKET.0, true), (VK_PACKET.0, false), (VK_LSHIFT.0, true)]);
        assert_eq!(v.iter().map(|v| v.early).collect::<Vec<_>>(), [false, false, true, false, true, false, false]);
        assert_eq!(v.iter().map(|v| v.swallow).collect::<Vec<_>>(), [false, false, true, true, true, true, false]);
        // A key that goes down before the panel is there and up after.
        m.step(VK_LSHIFT.0, false, &open);
        assert!(m.step(0x4F, true, &open).early);
        assert!(m.step(0x4F, false, &ALL).swallow);
        // Shortcuts are none of its business.
        let v = run(&mut m, &open, &[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false), (ALT, true), (VK_F4.0, true)]);
        assert!(v.iter().all(|v| !v.early) && v[1].replay);
    }
    #[test]
    fn ctrl_f1_once_per_press() {
        let keys = [(VK_RCONTROL.0, true), (VK_F1.0, true), (VK_F1.0, true), (VK_RCONTROL.0, false), (VK_F1.0, false)];
        let v = run(&mut Machine::default(), &ALL, &keys);
        assert_eq!(v.iter().filter_map(|x| x.key).collect::<Vec<_>>(), [Key::Clean]);
        assert_eq!(v.iter().map(|x| x.swallow).collect::<Vec<_>>(), [false, true, true, false, true]);
        assert!(run(&mut Machine::default(), &On { clean: false, ..ALL }, &keys).iter().all(|v| !v.swallow && v.key.is_none()));
    }
    #[test]
    fn win_alone_opens_start_and_hides_it_from_windows() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (LWIN, true), (LWIN, false)]);
        // The mask ends the word an input method is working on.
        assert_eq!(v[2], Verdict { swallow: true, mask: true, replay: false, early: false, key: Some(Key::Win) });
        assert!(v.iter().all(|v| v.swallow));
    }
    #[test]
    fn windows_shortcuts_stay_with_windows() {
        // Win+E, Win+Shift+S
        for keys in [&[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)][..], &[(LWIN, true), (VK_LSHIFT.0, true), (0x53, true), (0x53, false), (VK_LSHIFT.0, false), (LWIN, false)]] {
            let v = run(&mut Machine::default(), &ALL, keys);
            assert_eq!(v.iter().filter(|v| v.replay).count(), 1, "told once");
            assert!(v.iter().all(|v| v.key.is_none()));
            assert!(v.iter().skip_while(|v| !v.replay).skip(1).all(|v| *v == Verdict::default()), "and sees all the rest");
        }
    }
    #[test]
    fn windows_never_sees_win_alone() {
        const W: u16 = 0x57;
        let on = ALL;
        let mut m = Machine::default();
        // Walking, then Win on its own.
        let v = run(&mut m, &on, &[(W, true), (LWIN, true), (LWIN, true), (W, true), (LWIN, false), (W, false)]);
        assert!(v[1].swallow && v[2].swallow && v[4].swallow);
        assert_eq!((v[4].key, v[4].mask), (Some(Key::Win), true));
        assert!([0, 3, 5].iter().all(|i| v[*i] == Verdict::default()));
        // Win+E goes to Windows after all, with both releases.
        let v = run(&mut m, &on, &[(LWIN, true), (0x45, true), (0x45, false), (LWIN, false)]);
        assert!(v[0].swallow && v[1].swallow && v[1].replay);
        assert_eq!((&v[2], &v[3]), (&Verdict::default(), &Verdict::default()));
        // Win+3 is ours, and Windows hears of neither.
        let v = run(&mut m, &on, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| v.swallow && !v.replay && !v.mask));
        assert_eq!((v[1].key, v[3].key), (Some(Key::App(2, false)), None));
        // The keyboard state of Windows says that Win is up: that does not count here.
        run(&mut m, &on, &[(LWIN, true)]);
        m.agree(0x33, Held { win: false, alt: false, shift: false, ctrl: false });
        assert_eq!(m.step(0x33, true, &on).key, Some(Key::App(2, false)));
    }
    #[test]
    fn numbered_apps() {
        let v = run(&mut Machine::default(), &ALL, &[(LWIN, true), (0x33, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, replay: false, early: false, key: Some(Key::App(2, false)) });
        assert_eq!(v[2], Verdict { swallow: true, ..Default::default() }, "holding the key does not repeat");
        assert_eq!(v[4], Verdict { swallow: true, ..Default::default() }, "start must not open afterwards");
    }
    #[test]
    fn what_was_copied() {
        const V: u16 = 0x56;
        let press = [(LWIN, true), (V, true), (V, true), (V, false), (LWIN, false)];
        // With and without the Windows key itself; neither opens the Start menu of Windows afterwards.
        for on in [ALL, On { win: false, ..ALL }] {
            let v = run(&mut Machine::default(), &on, &press);
            assert_eq!(v[1], Verdict { swallow: true, mask: true, replay: false, early: false, key: Some(Key::Clips) });
            assert_eq!((v[2].key, v[2].swallow, v[3].swallow), (None, true, true));
            assert_eq!(v[4], Verdict { swallow: on.win, mask: !on.win, replay: false, early: false, key: None });
        }
        // Otherwise the list of Windows opens, and Win+Shift+V is somebody else's.
        for (on, keys) in [(On { clips: false, ..ALL }, &press[..]), (ALL, &[(LWIN, true), (VK_LSHIFT.0, true), (V, true), (V, false)])] {
            assert_eq!(run(&mut Machine::default(), &on, keys).iter().filter(|v| v.replay && v.key.is_none()).count(), 1);
        }
        // Nothing else is touched when only this is on.
        let v = run(&mut Machine::default(), &On { win: false, ..ALL }, &[(LWIN, true), (0x33, true), (0x33, false), (LWIN, false)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
    #[test]
    fn win_tab_once_until_tab_is_released() {
        for win in [LWIN, VK_RWIN.0] {
            for on in [ALL, On { win: false, alt_tab: false, ..ALL }] {
                for win_first in [false, true] {
                    let mut m = Machine::default();
                    let v = run(&mut m, &on, &[(win, true), (TAB, true), (TAB, true)]);
                    assert_eq!(v[0].swallow, on.win);
                    assert_eq!(v[1], Verdict { swallow: true, key: Some(Key::WinTab), ..Default::default() });
                    let eaten = Verdict { swallow: true, ..Default::default() };
                    assert_eq!(v[2], eaten);
                    let release = Verdict { swallow: on.win, mask: !on.win, ..Default::default() };
                    if win_first {
                        assert_eq!(m.step(win, false, &on), release);
                        assert_eq!(m.step(TAB, true, &on), eaten);
                    }
                    assert_eq!(m.step(TAB, false, &on), eaten);
                    if !win_first {
                        assert_eq!(m.step(win, false, &on), release);
                    }
                    assert_eq!(m.step(TAB, true, &on), Verdict::default());
                    assert_eq!(m.step(TAB, false, &on), Verdict::default());
                    let v = run(&mut m, &on, &[(win, true), (win, false)]);
                    assert_eq!((v[0].swallow, v[1].swallow, v[1].key, v[1].mask), (on.win, on.win, on.win.then_some(Key::Win), on.win));
                }
            }
        }
    }
    #[test]
    fn win_tab_leaves_task_view_and_desktop_shortcuts_to_windows() {
        // Ctrl went down before we started listening.
        let mut m = Machine::default();
        m.step(LWIN, true, &ALL);
        m.agree(TAB, Held { win: false, alt: false, shift: false, ctrl: true });
        assert!(m.step(TAB, true, &ALL).replay);
        for on in [ALL, On { win: false, ..ALL }] {
            let off = On { win_tab: false, ..on };
            let v = run(&mut Machine::default(), &off, &[(LWIN, true), (TAB, true), (TAB, false), (LWIN, false)]);
            assert_eq!(v[1].replay, off.win);
            assert!(v.iter().all(|v| v.key.is_none() && !v.mask));
            assert!(!v[2].swallow && !v[3].swallow);
            for ctrl in [VK_LCONTROL.0, VK_RCONTROL.0] {
                for k in [TAB, VK_LEFT.0, VK_RIGHT.0, VK_D.0] {
                    for (a, b) in [(ctrl, LWIN), (LWIN, ctrl)] {
                        let v = run(&mut Machine::default(), &on, &[(a, true), (b, true), (k, true), (k, false), (b, false), (a, false)]);
                        assert_eq!(v[2].replay, on.win);
                        assert!(v.iter().all(|v| v.key.is_none() && !v.mask));
                        assert!(v[3..].iter().all(|v| !v.swallow));
                    }
                }
            }
        }
    }
    #[test]
    fn win_tab_then_more_shortcuts() {
        let mut m = Machine::default();
        let win = VK_RWIN.0;
        let shift = VK_LSHIFT.0;
        let v = run(&mut m, &ALL, &[(win, true), (shift, true), (TAB, true), (TAB, false), (shift, false), (TAB, true), (TAB, false)]);
        assert_eq!(v.iter().filter_map(|v| v.key).collect::<Vec<_>>(), [Key::WinTab, Key::WinTab]);
        let v = run(&mut m, &ALL, &[(VK_A.0, true), (VK_A.0, false), (VK_E.0, true), (win, false), (VK_E.0, false)]);
        assert_eq!(v[0].key, Some(Key::Quick));
        assert!(v[2].replay && v[2].swallow);
        assert_eq!(&v[3..], &[Verdict::default(), Verdict::default()]);
        let v = run(&mut m, &ALL, &[(LWIN, true), (TAB, true), (LWIN, false), (TAB, false), (ALT, true), (TAB, true)]);
        assert_eq!(v.iter().filter_map(|v| v.key).collect::<Vec<_>>(), [Key::WinTab, Key::Switch(false)]);
        let v = run(&mut m, &On { switching: true, ..ALL }, &[(TAB, false), (ALT, false)]);
        assert!(v[0].swallow && v[1].mask && !v[1].swallow);
        assert_eq!(v[1].key, Some(Key::SwitchDone));
    }
    #[test]
    fn alt_tab() {
        let mut m = Machine::default();
        let v = run(&mut m, &ALL, &[(ALT, true), (TAB, true)]);
        assert_eq!(v[1].key, Some(Key::Switch(false)));
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(TAB, false), (0x31, true), (ALT, false)]);
        assert_eq!(v[1], Verdict { swallow: true, mask: false, replay: false, early: false, key: Some(Key::SwitchKey(0x31)) });
        assert_eq!(v[2], Verdict { swallow: false, mask: true, replay: false, early: false, key: Some(Key::SwitchDone) });
    }
    #[test]
    fn releases_follow_their_presses() {
        const CTRL: u16 = VK_LCONTROL.0;
        const W: u16 = 0x57;
        let mut m = Machine::default();
        // AltGr is Ctrl and Alt together; W was held before.
        run(&mut m, &ALL, &[(W, true), (CTRL, true), (VK_RMENU.0, true), (TAB, true)]);
        let on = On { switching: true, ..ALL };
        let v = run(&mut m, &on, &[(W, true), (W, false), (CTRL, false), (TAB, false), (0x31, true), (VK_RMENU.0, false)]);
        assert!(v[0].swallow, "repeats belong to the switcher");
        assert!(!v[1].swallow && !v[2].swallow, "Windows saw these go down");
        assert!(v[3].swallow, "and this one it did not");
        assert!(run(&mut m, &ALL, &[(0x31, false)])[0].swallow, "even when the switcher is gone");
        // Win+3, and Win is let go first: what repeats now is typed.
        let v = run(&mut m, &ALL, &[(LWIN, true), (0x33, true), (LWIN, false), (0x33, true), (0x33, false)]);
        assert!(v[1].swallow && !v[3].swallow && !v[4].swallow);
    }
    #[test]
    fn a_release_that_never_came() {
        let mut m = Machine::default();
        // Win+L; Win is let go on the lock screen.
        run(&mut m, &ALL, &[(LWIN, true), (0x4C, true)]);
        m.agree(0x41, Held { win: false, alt: false, shift: false, ctrl: false });
        assert_eq!(m.step(0x41, true, &ALL), Verdict::default(), "just the letter a");
    }
    #[test]
    fn alt_that_went_down_elsewhere_still_counts() {
        // Alt was pressed in front of an administrator's program; Tab comes to us.
        let mut m = Machine::default();
        m.agree(TAB, Held { win: false, alt: true, shift: true, ctrl: false });
        assert_eq!(m.step(TAB, true, &ALL).key, Some(Key::Switch(true)));
        // Ours stands in for the one of Windows, so not even Tab was seen. Alt alone must not open a menu.
        let v = Machine::default().step(ALT, false, &On { switching: true, ..ALL });
        assert_eq!((v.key, v.mask, v.swallow), (Some(Key::SwitchDone), true, false));
    }
    #[test]
    fn win_let_go_elsewhere_does_not_block_alt_tab() {
        // Win+3 brings Task Manager to the front, which gets the release of Win.
        let mut m = Machine::default();
        run(&mut m, &ALL, &[(LWIN, true), (0x33, true)]);
        let none = || Held { win: false, alt: true, shift: false, ctrl: false };
        m.agree(TAB, none());
        assert!(m.win, "nothing tells us that it is up");
        // That is what `lost` is for.
        m = Machine::default();
        m.agree(TAB, none());
        assert_eq!(m.step(TAB, true, &ALL).key, Some(Key::Switch(false)));
        // Should Win have been held all the same, its release opens nothing.
        assert_eq!(Machine::default().step(LWIN, false, &ALL).key, None);
    }
    #[test]
    fn the_switcher_of_windows_gives_way() {
        use Front::*;
        // Mem Reduct is in front: theirs opens, leaves, we get the keyboard and show ours.
        let seen = [Board, Board, Other, Other, Ours];
        let did: Vec<_> = seen.iter().enumerate().map(|(i, f)| super::Board::next(*f, true, i as u8)).collect();
        use super::Board as B;
        assert_eq!(did, [B::Dismiss, B::Wait, B::Take, B::Take, B::Show]);
        // Alt was only tapped.
        assert_eq!((B::next(Board, false, 0), B::next(Board, false, 3)), (B::Leave, B::Leave));
        assert_eq!(B::next(Ours, false, 4), B::Choose);
        // A window coming to the front means nothing by itself.
        assert_eq!((B::next(Other, true, 0), B::next(Ours, true, 0)), (B::Leave, B::Leave));
        // It ends, whatever Windows does.
        for f in [Board, Other] {
            assert_eq!(B::next(f, true, B::LOOKS), B::GiveUp);
        }
        assert_eq!((0..B::LOOKS).filter(|n| B::next(Board, true, *n) == B::Dismiss).count(), 4);
    }
    #[test]
    fn everything_off_changes_nothing() {
        let off = On { win: false, win_tab: false, alt_tab: false, volume: false, clips: false, clean: false, switching: false, opening: false };
        let v = run(&mut Machine::default(), &off, &[(LWIN, true), (0x31, true), (0x56, true), (LWIN, false), (ALT, true), (TAB, true), (ALT, false), (VK_VOLUME_UP.0, true)]);
        assert!(v.iter().all(|v| *v == Verdict::default()));
    }
}
