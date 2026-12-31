//! laicai's order book behind the C interface of the public matching
//! benchmark, github.com/flash1-dev/matching-engine-benchmark. Its program
//! loads this library, sends it a day of messages and hashes what it answers.
//!
//! Only the order book is here: [`Orders`], unchanged. No money moves. What
//! this file adds is what a client with its own order numbers always keeps:
//! which of laicai's numbers its order has now. Whether an order still waits
//! is asked of the book.

use std::ffi::c_void;
use std::ptr::{addr_of_mut, null_mut};

use laicai_market::{Kind, Order, Orders, Plan, Side};

#[repr(C)]
pub struct New {
    id: u64,
    sequence: u64,
    price: i64,
    quantity: u32,
    side: u8,
    ioc: u8,
    _pad: [u8; 2],
}

#[repr(C)]
pub struct Cancel {
    id: u64,
    sequence: u64,
}

#[repr(C)]
pub struct Modify {
    id: u64,
    sequence: u64,
    price: i64,
    quantity: u32,
    side: u8,
    _pad: [u8; 3],
}

const ACK: u8 = 0;
const TRADE: u8 = 1;
const CANCELLED: u8 = 2;
const MODIFIED: u8 = 3;
const NOT_CANCELLED: u8 = 4;
const NOT_MODIFIED: u8 = 5;

#[repr(C)]
#[derive(Default)]
pub struct Report {
    kind: u8,
    side: u8,
    _pad: [u8; 6],
    sequence: u64,
    id: u64,
    price: i64,
    quantity: u32,
    _pad2: u32,
    maker: u64,
    taker: u64,
    _pad3: u64,
}

#[repr(C)]
pub struct Transport {
    create: *const c_void,
    push: unsafe extern "C" fn(*mut c_void, *const Report) -> i32,
    drain: *const c_void,
    flush: *const c_void,
    destroy: *const c_void,
}

struct Engine {
    orders: Orders,
    plan: Plan,
    /// The last number given out. A changed order gets a new one, which
    /// puts it at the back of its queue.
    clock: u64,
    /// laicai's number for each of the program's ids, which run from one
    /// without gaps. Nought is none.
    numbers: Vec<u64>,
    push: unsafe extern "C" fn(*mut c_void, *const Report) -> i32,
    sink: *mut c_void,
}

/// The program calls from one thread, and `engine_init` first.
static mut ENGINE: *mut Engine = null_mut();

fn engine() -> &'static mut Engine {
    // SAFETY: see `ENGINE`. No call into this file is made from within
    // another, so there is one reference at a time.
    unsafe { (*addr_of_mut!(ENGINE)).as_mut() }.expect("engine_init comes first")
}

fn side(side: u8) -> Side {
    if side == 0 { Side::Buy } else { Side::Sell }
}

fn code(side: Side) -> u8 {
    u8::from(side == Side::Sell)
}

/// laicai's prices are above nought and the program's are signed. Turning
/// the sign bit keeps their sequence.
const SIGN: u64 = 1 << 63;

fn inward(price: i64) -> u64 {
    price.cast_unsigned() ^ SIGN
}

fn outward(price: u64) -> i64 {
    (price ^ SIGN).cast_signed()
}

impl Engine {
    fn report(&self, report: Report) {
        // SAFETY: both came together in `engine_init`.
        while unsafe { (self.push)(self.sink, &report) } == 0 {
            std::hint::spin_loop();
        }
    }

    /// Trades an order, reports each trade and returns what was dropped.
    fn take(&mut self, sequence: u64, id: u64, kind: Kind, order: Order) -> u64 {
        self.orders
            .take_into(&order, kind, usize::MAX, &mut self.plan)
            .expect("an order of something, at a price, with a new number");
        for fill in &self.plan.fills {
            self.report(Report {
                kind: TRADE,
                sequence,
                price: outward(fill.maker.price),
                quantity: small(fill.quantity),
                maker: fill.maker.party,
                taker: id,
                ..Report::default()
            });
        }
        if self.plan.rests > 0 {
            let at = usize::try_from(id).expect("an id is a place in a list");
            if self.numbers.len() <= at {
                self.numbers.resize(at + 1, 0);
            }
            self.numbers[at] = order.number;
        }
        self.plan.dropped
    }

    /// Takes the order with the program's `id` out, if it waits.
    fn out(&mut self, id: u64) -> Option<Order> {
        let number = *self.numbers.get(usize::try_from(id).ok()?)?;
        self.orders.cancel(number)
    }

    /// Every order is its own party, for nobody here trades with himself.
    fn order(&mut self, id: u64, side: Side, price: i64, quantity: u32) -> Order {
        self.clock += 1;
        Order {
            number: self.clock,
            party: id,
            side,
            price: inward(price),
            quantity: quantity.into(),
        }
    }
}

fn small(quantity: u64) -> u32 {
    u32::try_from(quantity).expect("no more than the order had")
}

/// # Safety
/// `transport` has to be the program's own table, which outlives the run.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn engine_init(_nonce: u64, transport: *const Transport, sink: *mut c_void) {
    // The room is taken, and its pages touched, before the clock starts.
    let engine = Box::new(Engine {
        orders: Orders::new(),
        plan: Plan::default(),
        clock: 0,
        numbers: vec![0; 1 << 21],
        push: unsafe { (*transport).push },
        sink,
    });
    unsafe { ENGINE = Box::into_raw(engine) };
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_shutdown() {
    // SAFETY: `ENGINE` is null or came from a box in `engine_init`.
    unsafe {
        if !ENGINE.is_null() {
            drop(Box::from_raw(ENGINE));
            ENGINE = null_mut();
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_on_new_order(new: &New) {
    let engine = engine();
    let ack = Report {
        kind: ACK,
        side: new.side,
        sequence: new.sequence,
        id: new.id,
        price: new.price,
        quantity: new.quantity,
        ..Report::default()
    };
    engine.report(ack);
    let order = engine.order(new.id, side(new.side), new.price, new.quantity);
    let kind = if new.ioc == 0 {
        Kind::Limit
    } else {
        Kind::ImmediateOrCancel
    };
    let dropped = engine.take(new.sequence, new.id, kind, order);
    if dropped > 0 {
        engine.report(Report {
            kind: CANCELLED,
            side: new.side,
            sequence: new.sequence,
            id: new.id,
            price: new.price,
            quantity: small(dropped),
            ..Report::default()
        });
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_on_cancel(cancel: &Cancel) {
    let engine = engine();
    let mut report = Report {
        kind: NOT_CANCELLED,
        sequence: cancel.sequence,
        id: cancel.id,
        ..Report::default()
    };
    if let Some(order) = engine.out(cancel.id) {
        report.kind = CANCELLED;
        report.side = code(order.side);
        report.price = outward(order.price);
    }
    engine.report(report);
}

/// The benchmark's change is a cancel and a new order under the old id.
#[unsafe(no_mangle)]
pub extern "C" fn engine_on_modify(modify: &Modify) {
    let engine = engine();
    let mut report = Report {
        kind: NOT_MODIFIED,
        sequence: modify.sequence,
        id: modify.id,
        ..Report::default()
    };
    if engine.out(modify.id).is_some() {
        let order = engine.order(modify.id, side(modify.side), modify.price, modify.quantity);
        engine.take(modify.sequence, modify.id, Kind::Limit, order);
        report.kind = MODIFIED;
        report.side = modify.side;
        report.price = modify.price;
        report.quantity = modify.quantity;
    }
    engine.report(report);
}

/// Every answer is given before the call that asked for it returns.
#[unsafe(no_mangle)]
pub extern "C" fn engine_flush() {}

#[unsafe(no_mangle)]
pub extern "C" fn engine_query_best_bid() -> i64 {
    let best = engine().orders.best(Side::Buy);
    best.map_or(i64::MIN, |order| outward(order.price))
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_query_best_ask() -> i64 {
    let best = engine().orders.best(Side::Sell);
    best.map_or(i64::MAX, |order| outward(order.price))
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_query_depth_at(price: i64, of: u8) -> u64 {
    let waiting = engine().orders.waiting(side(of));
    let there = waiting.filter(|order| order.price == inward(price));
    there.map(|order| order.quantity).sum()
}
