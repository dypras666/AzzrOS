// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

use crate::{app::*, gfx::*, siger};

pub struct About;

/// Releases are named after the letters of the Lampung script, in order: Ka, Ga, Nga, and so on.
/// Change this together with the version. The letter is in the Azzura Lampung font.
const RELEASE: (&str, char) = ("Ka", '\u{ef80}');

pub fn facts() -> Vec<(&'static str, String)> {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default().trim_matches(['\0', '\n', ' ']).to_string();
    let mem = super::monitor::memory();
    let model = Some(read("/proc/device-tree/model")).filter(|s| !s.is_empty()).or_else(|| Some(read("/sys/class/dmi/id/product_name")).filter(|s| !s.is_empty()));
    vec![
        (tr("Perangkat"), model.unwrap_or_else(|| tr("Tidak dikenal").into())),
        (tr("Prosesor"), format!("{}, {}", trf("{} inti", std::thread::available_parallelism().map_or(1, |n| n.get())), std::env::consts::ARCH)),
        (tr("Memori"), if mem.1 > 0 { human(mem.1 * 1024) } else { tr("Tidak diketahui").into() }),
        (tr("Kernel"), Some(read("/proc/sys/kernel/osrelease")).filter(|s| !s.is_empty()).unwrap_or_else(|| tr("Pratinjau").into())),
    ]
}

impl App for About {
    fn title(&self) -> String { tr("Tentang").into() }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        c.fill(c.bounds(), t.panel);
        siger::gold(c, c.w / 2, 108, 144, siger::STEPS);
        c.text_center(rect(0, 118, c.w, 30), Face::Bold, 21.0, t.text, &format!("SigerOS {}", RELEASE.1));
        c.text_center(rect(0, 147, c.w, 20), Face::Ui, 13.0, t.dim, &trf("Versi {}, kernel dari Armbian", format_args!("{} {}", env!("CARGO_PKG_VERSION"), RELEASE.0)));
        for (i, (k, v)) in facts().iter().enumerate() {
            let y = 186 + i as i32 * 27;
            let w = text_width(Face::Bold, 13.0, k);
            c.text(c.w * 2 / 5 - 12 - w, y, Face::Bold, 13.0, t.text, k);
            c.text_in(rect(c.w * 2 / 5, y - 2, c.w * 3 / 5 - 14, 20), Face::Ui, 13.0, t.dim, v);
        }
    }
    fn event(&mut self, _: Event, _: &mut Cx) -> bool { false }
}
