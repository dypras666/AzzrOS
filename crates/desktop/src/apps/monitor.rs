// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

use crate::{app::*, gfx::*};
use std::collections::{HashMap, VecDeque};

struct Proc { pid: i32, name: String, cpu: f32, rss: u64 }
pub struct Monitor { procs: Vec<Proc>, last: HashMap<i32, u64>, total: (u64, u64), cpu: VecDeque<f32>, sel: Option<i32>, scroll: i32, by_mem: bool, w: i32, h: i32 }
const TOP: i32 = 142;
const ROW: i32 = 24;

/// (used, total) in KiB
pub fn memory() -> (u64, u64) {
    let t = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let f = |k: &str| t.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0);
    (f("MemTotal:").saturating_sub(f("MemAvailable:")), f("MemTotal:"))
}

/// Name, state-independent CPU ticks and resident pages from /proc/PID/stat.
pub fn parse_stat(s: &str) -> Option<(String, u64, u64)> {
    let (a, b) = (s.find('(')?, s.rfind(')')?);
    let f: Vec<&str> = s.get(b + 2..)?.split(' ').collect();
    Some((s[a + 1..b].to_string(), f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?, f.get(21)?.trim().parse().ok()?))
}

impl Monitor {
    pub fn new() -> Self {
        let mut m = Monitor { procs: vec![], last: HashMap::new(), total: (0, 0), cpu: VecDeque::new(), sel: None, scroll: 0, by_mem: false, w: 640, h: 460 };
        m.sample();
        m
    }
    fn sample(&mut self) {
        let stat = std::fs::read_to_string("/proc/stat").unwrap_or_default();
        let v: Vec<u64> = stat.lines().next().unwrap_or("").split_whitespace().skip(1).filter_map(|x| x.parse().ok()).collect();
        let all: u64 = v.iter().take(8).sum();
        let busy = all - v.get(3).unwrap_or(&0) - v.get(4).unwrap_or(&0);
        let dt = all.saturating_sub(self.total.0).max(1) as f32;
        if self.total.0 > 0 { self.cpu.push_back(busy.saturating_sub(self.total.1) as f32 / dt * 100.0); if self.cpu.len() > 60 { self.cpu.pop_front(); } }
        self.total = (all, busy);
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
        let mut now = HashMap::new();
        self.procs = std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| {
            let pid: i32 = e.file_name().to_str()?.parse().ok()?;
            let (name, ticks, rss) = parse_stat(&std::fs::read_to_string(e.path().join("stat")).ok()?)?;
            now.insert(pid, ticks);
            let cpu = self.last.get(&pid).map_or(0.0, |l| ticks.saturating_sub(*l) as f32 / dt * 100.0);
            // Kernel threads have no memory of their own; leave them out.
            (rss > 0).then(|| Proc { pid, name, cpu, rss: rss * page })
        }).collect();
        self.last = now;
        if self.by_mem { self.procs.sort_by_key(|p| std::cmp::Reverse(p.rss)) } else { self.procs.sort_by(|a, b| b.cpu.total_cmp(&a.cpu).then(b.rss.cmp(&a.rss))) }
    }
    fn clamp(&mut self) { self.scroll = self.scroll.clamp(0, (self.procs.len() as i32 * ROW - (self.h - TOP - 48)).max(0)) }
}

impl App for Monitor {
    fn title(&self) -> String { tr("Monitor Aktivitas").into() }
    fn menus(&self) -> Vec<Menu> { vec![(tr("Proses"), vec![item(tr("Hentikan Proses"), Some('k'), 1), item(tr("Paksa Berhenti"), None, 2)])] }
    fn command(&mut self, cmd: u32, cx: &mut Cx) -> bool {
        match self.sel {
            Some(1) => cx.toast(tr("Proses init tidak bisa dihentikan.")),
            Some(p) => if unsafe { libc::kill(p, if cmd == 1 { libc::SIGTERM } else { libc::SIGKILL }) } != 0 { cx.toast(trf("Gagal menghentikan proses {}.", p)) },
            None => cx.toast(tr("Pilih proses dulu.")),
        }
        true
    }
    fn draw(&mut self, c: &mut Canvas) {
        let t = theme();
        let (used, total) = memory();
        let half = (c.w - 48) / 2;
        for (i, (label, value)) in [("CPU", format!("{:.0}%", self.cpu.back().unwrap_or(&0.0))), (tr("Memori"), format!("{} / {}", human(used * 1024), human(total * 1024)))].iter().enumerate() {
            let r = rect(16 + i as i32 * (half + 16), 14, half, 88);
            c.rrect(r, 10, t.panel);
            c.text(r.x + 14, r.y + 10, Face::Bold, 13.0, t.text, label);
            let w = text_width(Face::Ui, 13.0, value);
            c.text(r.right() - w - 14, r.y + 10, Face::Ui, 13.0, t.dim, value);
            let g = rect(r.x + 14, r.y + 38, r.w - 28, 38);
            if i == 0 {
                let n = self.cpu.len();
                let pt = |k: usize| (g.right() as f32 - (n - 1 - k) as f32 * g.w as f32 / 59.0, g.bottom() as f32 - self.cpu[k].min(100.0) / 100.0 * g.h as f32);
                c.fill(rect(g.x, g.bottom(), g.w, 1), t.line);
                for k in 1..n { let (a, b) = (pt(k - 1), pt(k)); c.line(a.0, a.1, b.0, b.1, 2.0, t.accent) }
            } else {
                let b = rect(g.x, g.y + 14, g.w, 10);
                c.rrect(b, 5, t.line);
                if total > 0 { c.rrect(rect(b.x, b.y, ((b.w as u64 * used / total) as i32).max(10), b.h), 5, t.accent) }
            }
        }
        let cols = [(24, tr("Nama")), (c.w - 280, "PID"), (c.w - 200, "CPU"), (c.w - 110, tr("Memori"))];
        for (i, (x, n)) in cols.iter().enumerate() { let on = (i == 2 && !self.by_mem) || (i == 3 && self.by_mem); c.text(*x, TOP - 26, Face::Bold, 12.0, if on { t.accent } else { t.dim }, n); }
        c.fill(rect(0, TOP - 4, c.w, 1), t.line);
        let list = rect(0, TOP, c.w, c.h - TOP - 48);
        let old = c.push_clip(list);
        for (i, p) in self.procs.iter().enumerate() {
            let y = TOP + i as i32 * ROW - self.scroll;
            if y > list.bottom() || y + ROW < TOP { continue }
            let on = self.sel == Some(p.pid);
            if on { c.rrect(rect(8, y, c.w - 16, ROW), 5, t.accent) }
            let col = if on { 0xffffffff } else { t.text };
            for ((x, _), s) in cols.iter().zip([p.name.clone(), p.pid.to_string(), format!("{:.1}%", p.cpu), human(p.rss)]) { c.text_in(rect(*x, y, 170, ROW), Face::Ui, 13.0, col, &s) }
        }
        c.set_clip(old);
        c.fill(rect(0, c.h - 48, c.w, 1), t.line);
        button(c, rect(c.w - 136, c.h - 39, 120, 30), tr("Hentikan"), false);
        c.text_in(rect(24, c.h - 48, 200, 48), Face::Ui, 12.0, t.dim, &trf("{} proses", self.procs.len()));
    }
    fn event(&mut self, e: Event, cx: &mut Cx) -> bool {
        let w = self.w;
        match e {
            Event::Down { x, y, .. } if y > self.h - 48 => if rect(w - 136, self.h - 39, 120, 30).contains(x, y) { self.command(1, cx); },
            Event::Down { x, y, .. } if y < TOP => if y > TOP - 32 { self.by_mem = x > w - 130; self.sample() },
            Event::Down { y, .. } => self.sel = self.procs.get(((y - TOP + self.scroll) / ROW) as usize).map(|p| p.pid),
            Event::Wheel { dy, .. } => { self.scroll -= dy * 48; self.clamp() }
            _ => return false,
        }
        true
    }
    fn resized(&mut self, w: i32, h: i32) { self.w = w; self.h = h; self.clamp() }
    fn tick(&mut self) -> bool { self.sample(); self.clamp(); true }
}

#[cfg(test)]
mod tests {
    #[test] fn stat_with_brackets_in_the_name() {
        let s = "42 (a) b (x)) S 1 42 42 0 -1 4194560 100 0 0 0 7 5 0 0 20 0 1 0 100 1000000 250 18446744073709551615";
        assert_eq!(super::parse_stat(s), Some(("a) b (x)".into(), 12, 250)));
        assert_eq!(super::parse_stat("garbage"), None);
    }
}
