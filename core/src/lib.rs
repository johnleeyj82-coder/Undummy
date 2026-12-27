//! 읽기 전용 디스크 스캔.
//!
//! 이 크레이트에는 파일을 지우거나, 옮기거나, 바꾸는 코드가 없다.
//! `tests/read_only.rs`가 그런 호출이 들어오지 않았는지 확인한다.

pub mod env;
pub mod fsx;
pub mod model;
pub mod specs;
mod dups;
mod rules;
mod scan;

pub use scan::Scanner;
