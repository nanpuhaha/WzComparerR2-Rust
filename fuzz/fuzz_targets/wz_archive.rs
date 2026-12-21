#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| fuzz_harness::run_archive(data));
