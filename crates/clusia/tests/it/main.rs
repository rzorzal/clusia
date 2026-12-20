//! The CLI's integration tests, in one binary. Each module was a file of its own under
//! `tests/`; `cargo test -p clusia --test it <module>::` runs one.

mod cli;
mod formula;
mod harness_test;
mod install_sh;
mod m6_check;
mod sp2_check;
mod sp2_m2_check;
mod sp2_m3_check;
mod sp2_m4_check;
mod sp2_m5_check;
mod sp2_m6_check;
mod sp3_m1_check;
mod sp3_m2_check;
mod sp3_m3_check;
mod sp4_m1a_check;
mod sp4_m1b_check;
mod sp4_m3a_check;
mod sp4_m3c_check;
