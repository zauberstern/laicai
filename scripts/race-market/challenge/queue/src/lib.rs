//! A queue for the answers of the public matching benchmark, in place of the
//! one its program brings. `run.py --queue` puts it under any engine, so that
//! engines can be raced over the same one.
//!
//! One thread puts answers in and one takes them out. Each answer fills a cache
//! line, whose last word says when it is there: it holds the answer's own
//! number, counted from one. So the two threads share no counter that both look
//! at for every answer, which is what costs in most queues. Every answer can be
//! read as soon as it is put in; nothing is held back.

use std::cell::{Cell, UnsafeCell};
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, Ordering};

/// An answer as the program has it, whose last word is unused there.
#[repr(C, align(64))]
struct Line {
    answer: UnsafeCell<[u64; 7]>,
    number: AtomicU64,
}

#[repr(align(128))]
struct Apart<T>(T);

struct Queue {
    lines: Box<[Line]>,
    /// The putter's: how many it has put in, and how many it knows were taken.
    put: Apart<(Cell<u64>, Cell<u64>)>,
    /// The taker's: how many it has taken.
    took: Apart<Cell<u64>>,
    /// The same for the putter to read, which it does only when the queue
    /// looks full.
    taken: Apart<AtomicU64>,
}

/// How often the taker looks at an empty queue before it says so. Looking
/// takes the line from the putter.
const PATIENCE: u32 = 16;

extern "C" fn create(room: u32) -> *mut c_void {
    let room = (room as usize).next_power_of_two();
    let line = |_| Line {
        answer: UnsafeCell::new([0; 7]),
        number: AtomicU64::new(0),
    };
    let queue = Queue {
        lines: (0..room).map(line).collect(),
        put: Apart((Cell::new(0), Cell::new(0))),
        took: Apart(Cell::new(0)),
        taken: Apart(AtomicU64::new(0)),
    };
    Box::into_raw(Box::new(queue)).cast()
}

unsafe extern "C" fn push(queue: *mut c_void, answer: *const [u64; 8]) -> i32 {
    // SAFETY: the program gives back what `create` made, from one thread.
    let queue = unsafe { &*queue.cast::<Queue>() };
    let (put, known) = (&queue.put.0.0, &queue.put.0.1);
    let (at, room) = (put.get(), queue.lines.len() as u64);
    if at - known.get() == room {
        known.set(queue.taken.0.load(Ordering::Acquire));
        if at - known.get() == room {
            return 0;
        }
    }
    let line = &queue.lines[(at & (room - 1)) as usize];
    // SAFETY: whoever takes has finished with this line, or never saw it, and
    // comes to it only after its number says so.
    unsafe { *line.answer.get() = *answer.cast::<[u64; 7]>() };
    line.number.store(at + 1, Ordering::Release);
    put.set(at + 1);
    1
}

unsafe extern "C" fn drain(queue: *mut c_void, out: *mut [u64; 8], most: u32) -> u32 {
    // SAFETY: as for `push`, from one other thread.
    let queue = unsafe { &*queue.cast::<Queue>() };
    let (first, room) = (queue.took.0.get(), queue.lines.len() as u64);
    let mut n = 0;
    while n < u64::from(most) {
        let line = &queue.lines[((first + n) & (room - 1)) as usize];
        if line.number.load(Ordering::Acquire) != first + n + 1 {
            break;
        }
        // SAFETY: its number says it is written, and `out` has room for `most`.
        unsafe {
            let [a, b, c, d, e, f, g] = *line.answer.get();
            out.add(n as usize).write([a, b, c, d, e, f, g, 0]);
        }
        n += 1;
    }
    if n == 0 {
        (0..PATIENCE).for_each(|_| std::hint::spin_loop());
    } else {
        queue.took.0.set(first + n);
        queue.taken.0.store(first + n, Ordering::Release);
    }
    n as u32
}

extern "C" fn flush(_queue: *mut c_void) {}

unsafe extern "C" fn destroy(queue: *mut c_void) {
    if queue != null_mut() {
        // SAFETY: it came from `create`, and nobody uses it any more.
        drop(unsafe { Box::from_raw(queue.cast::<Queue>()) });
    }
}

#[repr(C)]
pub struct Transport {
    create: extern "C" fn(u32) -> *mut c_void,
    push: unsafe extern "C" fn(*mut c_void, *const [u64; 8]) -> i32,
    drain: unsafe extern "C" fn(*mut c_void, *mut [u64; 8], u32) -> u32,
    flush: extern "C" fn(*mut c_void),
    destroy: unsafe extern "C" fn(*mut c_void),
}

static TRANSPORT: Transport = Transport {
    create,
    push,
    drain,
    flush,
    destroy,
};

#[unsafe(no_mangle)]
pub extern "C" fn engine_get_transport() -> &'static Transport {
    &TRANSPORT
}
