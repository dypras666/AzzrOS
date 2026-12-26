// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! For the scenario "memory" of tests/vm.py: a program that takes 16 MB of memory and keeps it.
//! With many of them the desktop, which has a picture of each window, is larger than any one.
fn main() {
    let mut memory = vec![0u8; 16 << 20];
    for page in memory.chunks_mut(4096) { page[0] = 1 }
    loop { std::thread::sleep(std::time::Duration::from_secs(1000)); std::hint::black_box(&memory); }
}
