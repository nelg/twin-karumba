//! Trigonometry that gives the same answer on every system.
//!
//! `f32::sin` and friends come from each system's own maths library, and those differ in
//! the last digit. That's enough for a recorded run (see `replay.rs`) to drift apart when
//! it's played back on another system, so everything that moves things in the game uses
//! these instead. (Plus, minus, times, divide and sqrt are exact everywhere already.)
//!
//! Rust note: a trait can add methods to a type you didn't write, here `f32`. They only
//! show up where the trait is imported: `use crate::det::Det;`.

pub trait Det: Sized {
    fn dsin(self) -> f32;
    fn dcos(self) -> f32;
    fn dsin_cos(self) -> (f32, f32);
    fn datan(self) -> f32;
    fn datan2(self, x: f32) -> f32;
}

impl Det for f32 {
    fn dsin(self) -> f32 {
        libm::sinf(self)
    }
    fn dcos(self) -> f32 {
        libm::cosf(self)
    }
    fn dsin_cos(self) -> (f32, f32) {
        libm::sincosf(self)
    }
    fn datan(self) -> f32 {
        libm::atanf(self)
    }
    fn datan2(self, x: f32) -> f32 {
        libm::atan2f(self, x)
    }
}
