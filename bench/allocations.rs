//! Count allocations during height changes in the portable shared sources.
use ratty_vt::Terminal;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

struct Counter;

#[global_allocator]
static ALLOCATOR: Counter = Counter;
static CALLS: AtomicUsize = AtomicUsize::new(0);

// This standalone probe runs on one thread. Forward the original layout and
// pointer unchanged. The default zeroed and resize paths also use alloc.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        CALLS.fetch_add(1, Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

fn cycle(t: &mut Terminal) {
    for rows in [16, 40, 26] {
        assert!(t.resize(96, rows));
    }
}

fn main() {
    let report_only = std::env::args().nth(1).as_deref() == Some("--report-only");
    for (name, history, alternate) in [
        ("primary", 0, false),
        ("alternate", 0, true),
        ("scrollback", 1000, false),
        ("hidden-primary", 1000, true),
    ] {
        let mut t = Terminal::with_ghostty_history(96, 26, history).unwrap();
        for _ in 0..600 {
            t.feed(b"example\r\n");
        }
        if alternate {
            t.feed(b"\x1b[?1049h\x1b[Hheader");
        }
        // Let the viewport and both screen pools reach their steady sizes.
        for _ in 0..3 {
            cycle(&mut t);
        }
        let before = t.snapshot().unwrap();
        CALLS.store(0, Relaxed);
        for _ in 0..100 {
            cycle(&mut t);
        }
        let count = CALLS.load(Relaxed);
        assert_eq!(before, t.snapshot().unwrap());
        println!("{name} {count} allocation calls in 300 height changes");
        if !report_only {
            assert_eq!(count, 0, "{name} allocated after warm-up");
        }
    }
}
