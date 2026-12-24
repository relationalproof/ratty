
// This test is appended to lib.rs for the standalone target runtimes.
// The C tests exercise the loader and the external call boundary separately.
fn check_bytes(out: MaybeUninit<Bytes>, expected: &[u8]) {
    // Every call site checks the result and consumes the borrow before the
    // next operation on the same handle.
    let b = unsafe { out.assume_init() };
    assert_eq!(unsafe { input(b.data, b.len) }.unwrap(), expected);
}

fn main() {
    assert_eq!(ratty_abi_version(), 1);
    assert_eq!(ratty_v1_reader_version(), 5);
    assert_eq!(std::mem::size_of::<State>(), 64);
    assert_eq!(std::mem::size_of::<Cell>(), 40);
    assert_eq!(std::mem::size_of::<Frame>(), 40);
    let mut out = MaybeUninit::uninit();
    assert_eq!(ratty_v1_new(0, 1, 0, Some(&mut out)), INVALID);
    assert_eq!(ratty_v1_new(8, 2, 2, Some(&mut out)), 0);
    // Constructors initialize one owning pointer on success. The two
    // handles below own disjoint storage and are freed after their last use.
    let raw = unsafe { out.assume_init() };
    let t = unsafe { &mut *raw };
    let mut bytes = MaybeUninit::uninit();
    let mut n = MaybeUninit::uninit();
    let mut state = MaybeUninit::uninit();
    let mut cell = MaybeUninit::uninit();
    let mut flag = MaybeUninit::uninit();
    assert_eq!(ratty_v1_dirty_rows(Some(t), Some(&mut bytes)), 0);
    check_bytes(bytes, b"\0\0\x01\0");
    let data = "A\r\n\x1b[1;31m界\r\nB".as_bytes();
    assert_eq!(unsafe { ratty_v1_feed(Some(t), data.as_ptr(), data.len(), Some(&mut n)) }, 0);
    assert_eq!(unsafe { n.assume_init() }, data.len());
    assert_eq!(ratty_v1_state(Some(t), Some(&mut state)), 0);
    let s = unsafe { state.assume_init() };
    assert_eq!((s.cols, s.rows, s.history), (8, 2, 1));
    assert_eq!(ratty_v1_cell(Some(t), 0, -1, Some(&mut cell)), 0);
    check_bytes(MaybeUninit::new(unsafe { cell.assume_init() }.text), b"A");
    let mut cell = MaybeUninit::uninit();
    assert_eq!(ratty_v1_cell(Some(t), 0, 0, Some(&mut cell)), 0);
    let c = unsafe { cell.assume_init() };
    assert_eq!((c.fg, c.kind, c.flags), (1, 2, 1));
    check_bytes(MaybeUninit::new(c.text), "界".as_bytes());
    let mut bytes = MaybeUninit::uninit();
    assert_eq!(ratty_v1_snapshot(Some(t), 3, 65536, Some(&mut bytes)), 0);
    let snap = unsafe { bytes.assume_init() };
    assert_eq!(unsafe { ratty_v1_restore(snap.data, snap.len, Some(&mut out)) }, 0);
    let restored = unsafe { out.assume_init() };
    let mut bytes = MaybeUninit::uninit();
    assert_eq!(ratty_v1_text(unsafe { restored.as_mut() }, Some(&mut bytes)), 0);
    check_bytes(bytes, "界\nB".as_bytes());
    unsafe { ratty_v1_free(restored) };
    assert_eq!(ratty_v1_resize(Some(t), 10, 4, 8, 16), 0);
    let data = b"\x1b[?1;1004;1000;1006;2004h";
    assert_eq!(unsafe { ratty_v1_feed(Some(t), data.as_ptr(), data.len(), Some(&mut n)) }, 0);
    let mut bytes = MaybeUninit::uninit();
    assert_eq!(ratty_v1_events(Some(t), Some(&mut bytes)), 0);
    assert_eq!(ratty_v1_focus(Some(t), 1, Some(&mut bytes)), 0);
    check_bytes(bytes, b"\x1b[I");
    let data = b"\x1b[201~";
    assert_eq!(unsafe { ratty_v1_paste_check(Some(t), data.as_ptr(), data.len(), Some(&mut flag)) }, 0);
    assert_eq!(unsafe { flag.assume_init() }, 1);
    let mut bytes = MaybeUninit::uninit();
    let data = b"a\nb";
    assert_eq!(unsafe { ratty_v1_paste(Some(t), data.as_ptr(), 3, Some(&mut bytes)) }, 0);
    check_bytes(bytes, b"\x1b[200~a\nb\x1b[201~");
    let mut bytes = MaybeUninit::uninit();
    assert_eq!(unsafe { ratty_v1_key(Some(t), 78, 1, 0, 0, 0, 0, std::ptr::null(), 0, Some(&mut bytes)) }, 0);
    check_bytes(bytes, b"\x1bOA");
    let mut bytes = MaybeUninit::uninit();
    assert_eq!(ratty_v1_mouse(Some(t), 0, 1, 0, 1, 8, 16, Some(&mut bytes)), 0);
    check_bytes(bytes, b"\x1b[<0;2;2M");
    assert_eq!(ratty_v1_image_limit(Some(t), 4096), 0);
    let data = b"\x1b[H\x1b_Ga=T,i=7,f=24,s=1,v=1,c=1,r=1,C=1;/wAA\x1b\\";
    assert_eq!(unsafe { ratty_v1_feed(Some(t), data.as_ptr(), data.len(), Some(&mut n)) }, 0);
    assert_eq!(ratty_v1_tick(Some(t), 100, Some(&mut flag)), 0);
    assert_eq!(unsafe { flag.assume_init() }, 0);
    let mut bytes = MaybeUninit::uninit();
    assert_eq!(ratty_v1_paint(Some(t), 1, 1, Some(&mut bytes)), 0);
    check_bytes(bytes, b"\xff\0\0\xff");
    let mut frame = MaybeUninit::uninit();
    assert_eq!(ratty_v1_repaint(Some(t), 1, 1, -2, 2, Some(&mut frame)), 0);
    let f = unsafe { frame.assume_init() };
    assert_eq!((f.count, f.stride), (1, 4));
    check_bytes(MaybeUninit::new(f.pixels), b"\xff\0\0\xff");
    assert_eq!(ratty_v1_drop_surface(Some(t)), 0);
    unsafe { ratty_v1_free(raw) };
    println!("All 23 ABI 1 implementations passed");
}
