// Exercise the same codec and client that the bar uses, without starting the bar.
include!("../src/helper.rs");
#[path = "../src/icons.rs"]
pub mod icons;

const EXE: &str = env!("CARGO_BIN_EXE_smooth");
const ICON: &str = r"C:\Windows\System32\Taskmgr.exe";

fn bytes(v: &impl Wire) -> Vec<u8> {
    let mut b = vec![];
    v.put(&mut b).unwrap();
    b
}

fn round_trip<T: Wire + PartialEq + std::fmt::Debug>(value: T, read: fn(&mut dyn Read) -> io::Result<T>) {
    let b = bytes(&value);
    let mut all = b.as_slice();
    assert_eq!(value, read(&mut all).unwrap());
    assert!(all.is_empty());
    for n in 0..b.len() {
        assert!(read(&mut &b[..n]).is_err(), "accepted {n} bytes of {value:?}");
    }
}

#[test]
fn every_request_and_answer_needs_all_its_bytes() {
    round_trip((0u64, Answer::Idle), answer);
    let file = Picture::File("łąka.png".into());
    let colour = Picture::Colour(2, 3, 5);
    for job in [
        Job::Icon("preview:app:🌏".into(), 96),
        Job::Pins,
        Job::Apps,
        Job::Recent,
        Job::Wallpapers,
        Job::Files("tìm".into()),
        Job::Elsewhere("tìm".into(), 3),
        Job::Wallpaper((-80, 100), vec![(-1, -1920, 0, 1920, 1080)]),
        Job::Current(-1, 2),
        Job::Desktop(file.clone(), u64::MAX),
        Job::Desktop(colour.clone(), 0),
        Job::Notes(Cmd::Look, false),
        Job::Notes(Cmd::Remove(7), true),
        Job::Notes(Cmd::Clear, false),
    ] {
        round_trip((42u64, true, job), request);
    }
    let e = Entry { key: "k".into(), name: "n".into(), place: "p".into(), icon: "i".into(), command: "c".into() };
    let apps = [Remove::No, Remove::List, Remove::Steam("3".into()), Remove::Package("pkg".into()), Remove::Entry(e)]
        .into_iter()
        .map(|remove| App { id: "i".into(), name: "a".into(), target: "t".into(), place: "p".into(), remove })
        .collect();
    let p = |n| Pixels { w: 2, h: 1, bgra: vec![n; 8] };
    let note = |face, link| Note { id: 7, app: "Zalo".into(), aumid: "z".into(), title: "chào".into(), body: "a\nb".into(), at: -1, face, link };
    let notes = vec![note(Some(Face { path: "ł.png".into(), round: true }), None), note(None, Some("https://a".into()))];
    for a in [
        Answer::Icon(Some(p(1))),
        Answer::Icon(None),
        Answer::Pins(vec![Shortcut { id: "app".into(), program: "abc".into(), file: "abc.lnk".into() }]),
        Answer::Apps(apps),
        Answer::Recent(vec![("a".into(), "b".into())]),
        Answer::Wallpapers(vec!["buf".into()]),
        Answer::Files(vec![Hit { name: "dir".into(), path: "folder".into(), folder: true }]),
        Answer::Wallpaper(p(2), Some(Color { r: 0.3, g: 0.5, b: 1., a: 0.2 }), vec![(9, p(8))]),
        Answer::Wallpaper(p(2), None, vec![]),
        Answer::Current(file),
        Answer::Current(colour),
        Answer::Desktop(true),
        Answer::Notes(None),
        Answer::Notes(Some(Listed { allowed: false, ids: vec![], notes: None, until: 0 })),
        Answer::Notes(Some(Listed { allowed: true, ids: vec![7, 9], notes: Some(notes), until: i64::MAX })),
    ] {
        round_trip((u64::MAX, a), answer);
    }
}

#[test]
fn odd_messages_are_refused() {
    assert!(request(&mut bytes(&(0u64, false, Job::Apps)).as_slice()).is_err());
    assert!(answer(&mut bytes(&(1u64, Answer::Idle)).as_slice()).is_err());
    for job in [
        Job::Icon("a".into(), i32::MAX),
        Job::Icon("a".into(), 0),
        Job::Elsewhere("a".into(), 9),
        Job::Wallpaper((0, 0), vec![(1, i32::MAX, 0, 2000, 800)]),
        Job::Wallpaper((0, 0), vec![(1, 0, 0, -1, 10)]),
    ] {
        assert!(request(&mut bytes(&(1u64, false, job)).as_slice()).is_err());
    }
    for b in [vec![8, 0], vec![0, 255], vec![0, 0, 255, 255, 255, 255], vec![0, 5, 1, 0, 0, 0, 0xff]] {
        assert!(request(&mut [1u64.to_le_bytes().as_slice(), &b].concat().as_slice()).is_err());
    }
    for b in [vec![255], vec![0, 2], vec![1, 255, 255, 255, 255], vec![0, 1, 0, 0, 0, 0, 1, 0, 0, 0], vec![0, 1, 255, 255, 255, 255, 255, 255, 255, 255]] {
        assert!(answer(&mut [1u64.to_le_bytes().as_slice(), &b].concat().as_slice()).is_err());
    }
}

#[test]
fn desktop_pictures_must_be_whole() {
    let p = |w: u32, h: u32, n| Pixels { w, h, bgra: vec![n; (w * h * 4) as usize] };
    let b = pack(&(p(3, 2, 1), p(2, 2, 2), p(1, 1, 3)));
    let art = Art::new(Box::new(b.clone())).unwrap();
    assert_eq!(art.size(Look::Sharp), (3, 2));
    assert_eq!(art.crop(Look::Sharp, [0, 0, 3, 2]).unwrap().1.as_ref(), &[1; 24]);
    assert_eq!(art.size(Look::Clear), (2, 2));
    assert_eq!(art.crop(Look::Clear, [0, 0, 2, 2]).unwrap().1.as_ref(), &[2; 16]);
    assert_eq!(art.size(Look::Soft), (1, 1));
    assert_eq!(art.crop(Look::Soft, [0, 0, 1, 1]).unwrap().1.as_ref(), &[3; 4]);
    for n in 0..b.len() {
        assert!(Art::new(Box::new(b[..n].to_vec())).is_none(), "accepted {n} bytes");
    }
    assert!(Art::new(Box::new([&b[..], &[0]].concat())).is_none());
    assert!([0, 255].iter().all(|n| Art::new(Box::new(vec![*n; b.len()])).is_none()));
}

fn wait_for_exit(child: &mut Child, within: Duration) {
    let start = Instant::now();
    loop {
        if let Some(code) = child.try_wait().unwrap() {
            assert!(code.success(), "{code}");
            return;
        }
        if start.elapsed() >= within {
            let _ = child.kill();
            let _ = child.wait();
            panic!("helper still alive after {within:?}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn first_icon_matches_and_closing_input_interrupts_work() {
    let start = Instant::now();
    let mut child = launch(EXE.as_ref()).unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let packet = bytes(&(1u64, false, Job::Icon(ICON.into(), 64)));
    input.write_all(&packet).unwrap();
    let (1, Answer::Icon(Some(p))) = answer(&mut output).unwrap() else { panic!() };
    let first = start.elapsed();
    let start = Instant::now();
    let (tx, rx) = channel();
    util::thread("local icon", move || tx.send(icons::load(ICON)).unwrap());
    let here = rx.recv_timeout(LIMIT).unwrap().unwrap();
    eprintln!("First Taskmgr icon from launch {first:?}, local worker {:?}", start.elapsed());
    assert_eq!(p, here);

    // Stop reading while there is more than a pipeful to write.
    for _ in 0..64 {
        input.write_all(&packet).unwrap();
    }
    output.read_exact(&mut [0]).unwrap();
    drop(input);
    wait_for_exit(&mut child, Duration::from_secs(1));
}

#[test]
fn exits_after_ten_idle_seconds() {
    let mut child = launch(EXE.as_ref()).unwrap();
    (1u64, false, Job::Icon(String::new(), 64)).put(child.stdin.as_mut().unwrap()).unwrap();
    assert_eq!(answer(child.stdout.as_mut().unwrap()).unwrap(), (1, Answer::Icon(None)));
    let start = Instant::now();
    wait_for_exit(&mut child, IDLE + Duration::from_secs(2));
    assert!(start.elapsed() >= IDLE - Duration::from_millis(200));
    assert_eq!(answer(child.stdout.as_mut().unwrap()).unwrap(), (0, Answer::Idle));
}

#[test]
fn a_request_crossing_idle_exit_is_still_open() {
    let (tx, rx) = channel();
    let mut open = Pending::new();
    tx.send(Event::Ask(Work { job: Job::Icon(ICON.into(), 96), done: Box::new(|_| panic!()) })).unwrap();
    tx.send(Event::Got(0, Answer::Idle)).unwrap();
    let end = exchange(&rx, channel().0, &mut open);
    assert!(matches!(end, Some(Event::Got(0, Answer::Idle))));
    assert_eq!(open[&1].1.job, Job::Icon(ICON.into(), 96));
}

#[test]
fn a_failed_launch_still_loads_the_picture() {
    let (tx, rx) = channel();
    let (done, result) = channel();
    let work = Work { job: Job::Icon(ICON.into(), 96), done: Box::new(move |a| done.send(a).unwrap()) };
    tx.send(Event::Ask(work)).unwrap();
    tx.send(Event::Stop(channel().0)).unwrap();
    client(None, tx, rx);
    assert!(matches!(result.recv_timeout(LIMIT).unwrap(), Answer::Icon(Some(_))));
}

#[test]
fn killing_a_busy_helper_answers_each_request_once() {
    let child = launch(EXE.as_ref()).unwrap();
    let pid = child.id();
    let (tx, rx) = channel();
    let (done, results) = channel();
    let killed = Arc::new(AtomicBool::new(false));
    // Queue them before reading replies. Only the first answer can trigger the kill.
    const N: usize = 128;
    for i in 0..N {
        let done = done.clone();
        let killed = killed.clone();
        let work = Work {
            job: Job::Icon(ICON.into(), 64),
            done: Box::new(move |a| {
                if !killed.swap(true, Relaxed) {
                    assert!(smooth_platform::wins::end(pid));
                }
                done.send((i, a)).unwrap();
            }),
        };
        tx.send(Event::Ask(work)).unwrap();
    }
    drop(done);
    let send = tx.clone();
    let worker = std::thread::spawn(move || client(Some(child), send, rx));
    let mut seen = [false; N];
    for _ in 0..N {
        let (i, a) = results.recv_timeout(LIMIT).unwrap();
        assert!(matches!(a, Answer::Icon(Some(_))));
        assert!(!std::mem::replace(&mut seen[i], true));
    }
    assert!(results.recv_timeout(Duration::from_secs(1)).is_err());
    tx.send(Event::Stop(channel().0)).unwrap();
    worker.join().unwrap();
    assert!(LOCAL.load(Relaxed));
}

#[test]
fn desktop_bands_keep_every_pixel_and_crop_across_seams() {
    let mut seed = 1u32;
    let make = |w: u32, h: u32| Pixels { w, h, bgra: vec![99; (w * h * 4) as usize] };
    let mut sharp = make(217, 91);
    for row in sharp.bgra.chunks_exact_mut(sharp.w as usize * 4) {
        for byte in &mut row[96 * 4..] {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            *byte = (seed >> 24) as u8;
        }
    }
    let images = (sharp, make(101, 64), make(50, 32));
    let data = pack(&images);
    assert!(data.len() < images.0.bgra.len());
    assert!(Art::new(Box::new(data[..data.len() - 1].to_vec())).is_none());
    let art = Art::new(Box::new(data)).unwrap();
    for [x, y, r, b] in [[0, 0, 217, 91], [3, 20, 68, 82], [92, 0, 150, 91], [97, 1, 159, 75], [192, 90, 217, 91], [95, 20, 193, 91]] {
        let (pitch, crop) = art.crop(Look::Sharp, [x, y, r, b]).unwrap();
        for j in 0..b - y {
            let start = (((j + y) * 217 + x) * 4) as usize;
            let row = (j * pitch * 4) as usize;
            let bytes = ((r - x) * 4) as usize;
            assert_eq!(&crop[row..row + bytes], &images.0.bgra[start..start + bytes]);
        }
    }
    assert!(art.crop(Look::Sharp, [0, 0, 218, 91]).is_none());
    assert_eq!(art.crop(Look::Clear, [0, 0, 101, 64]).unwrap().1.as_ref(), &images.1.bgra);
    assert_eq!(art.crop(Look::Soft, [0, 0, 50, 32]).unwrap().1.as_ref(), &images.2.bgra);
}
