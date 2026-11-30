use crate::arch::timer::TIMER_IRQ_NUM;
use crate::drivers::irq::register_handler;
use arm_gic::IntId;
use core::time::Duration;
use rtl::irq::IrqTrigger;

pub use crate::arch::timer::SYSTEM_TIMER;

pub trait SystemTimer {
    /// Turns on the timer
    fn enable(&self);

    /// Reprograms the timer to next event
    fn reprogram(&self, dur: Duration);

    /// Time passed since start
    fn since_start(&self) -> Duration;

    /// Stop the timer
    fn stop(&self);
}

pub fn init() {
    register_handler(TIMER_IRQ_NUM, timer_dispatch, IrqTrigger::Level).unwrap();

    SYSTEM_TIMER.enable();
}

pub fn timer_dispatch(_: IntId) {
    crate::sched::timer::sched_tick();
}
