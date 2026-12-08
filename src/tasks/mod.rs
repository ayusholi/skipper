//! Reminders, timers, break nudges and the greeting. Pure logic: time comes in
//! from outside; only the reminder store and the greeting marker touch files.

pub mod breaks;
pub mod command;
pub mod greeting;
pub mod reminders;
