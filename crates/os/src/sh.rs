// SPDX-FileCopyrightText: 2026 Kurniawan Adi Prasetyo (dypras666)
// SPDX-License-Identifier: MIT

//! A small interactive shell: pipes, redirection, && || ; &, quotes, variables, globs, history.
use crate::{glob, tools};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};

#[derive(Debug, Clone, PartialEq)]
enum Tok { Word(Vec<Piece>), Op(&'static str) }
/// Part of a word. Quoted parts are not split or globbed.
#[derive(Debug, Clone, PartialEq)]
struct Piece { text: String, quoted: bool, var: bool }

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = s.chars().collect();
    let (mut i, mut out, mut word) = (0, vec![], Vec::<Piece>::new());
    let mut open = false; // an empty "" still makes a word
    fn add(w: &mut Vec<Piece>, ch: char, quoted: bool) {
        match w.last_mut() { Some(p) if p.quoted == quoted && !p.var => p.text.push(ch), _ => w.push(Piece { text: ch.into(), quoted, var: false }) }
    }
    let var = |i: &mut usize, quoted: bool| -> Result<Option<Piece>, String> {
        let brace = c.get(*i + 1) == Some(&'{');
        let mut j = *i + 1 + brace as usize;
        let s = j;
        if matches!(c.get(j), Some('?' | '$')) { j += 1 } else { while c.get(j).is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_') { j += 1 } }
        let text: String = c[s..j].iter().collect();
        if brace { if c.get(j) != Some(&'}') { return Err("bad ${...}".into()) } j += 1 }
        if text.is_empty() { return Ok(None) }
        *i = j;
        Ok(Some(Piece { text, quoted, var: true }))
    };
    while i < c.len() {
        match c[i] {
            '\'' => { open = true; i += 1; let s = i; while i < c.len() && c[i] != '\'' { i += 1 } if i == c.len() { return Err("unclosed '".into()) } word.push(Piece { text: c[s..i].iter().collect(), quoted: true, var: false }); i += 1 }
            '"' => {
                open = true; i += 1;
                loop {
                    match c.get(i) {
                        None => return Err("unclosed \"".into()),
                        Some('"') => { i += 1; break }
                        Some('\\') if matches!(c.get(i + 1), Some('"' | '\\' | '$')) => { add(&mut word, c[i + 1], true); i += 2 }
                        Some('$') => match var(&mut i, true)? { Some(p) => word.push(p), None => { add(&mut word, '$', true); i += 1 } },
                        Some(ch) => { add(&mut word, *ch, true); i += 1 }
                    }
                }
            }
            '\\' => { if let Some(n) = c.get(i + 1) { add(&mut word, *n, true) } i += 2 }
            '$' => match var(&mut i, false)? { Some(p) => word.push(p), None => { add(&mut word, '$', false); i += 1 } },
            '#' if word.is_empty() && !open => break,
            ch => {
                let two: String = c[i..(i + 2).min(c.len())].iter().collect();
                // "2>" only counts at the start of a word: "file2>x" is a file called file2.
                let err = if !open && word.is_empty() { if c[i..].starts_with(&['2', '>', '&', '1']) { Some("2>&1") } else if c[i..].starts_with(&['2', '>', '>']) { Some("2>>") } else if two == "2>" { Some("2>") } else { None } } else { None };
                let op = err.or_else(|| ["&&", "||", ">>"].into_iter().find(|o| *o == two)).or_else(|| ["|", "&", ";", "<", ">"].into_iter().find(|o| o.starts_with(ch)));
                if op.is_some() || ch.is_whitespace() { if !word.is_empty() || open { out.push(Tok::Word(std::mem::take(&mut word))); open = false } }
                if let Some(o) = op { out.push(Tok::Op(o)); i += o.len() } else { if !ch.is_whitespace() { add(&mut word, ch, false) } i += 1 }
            }
        }
    }
    if !word.is_empty() || open { out.push(Tok::Word(word)) }
    Ok(out)
}

pub struct Shell { status: i32, history: Vec<String> }

impl Shell {
    pub fn new() -> Self { Shell { status: 0, history: vec![] } }

    fn expand(&self, w: &[Piece]) -> Vec<String> {
        // Build the text next to a pattern in which quoted characters are escaped by class.
        let (mut words, mut any) = (vec![(String::new(), String::new(), false)], false);
        for (n, p) in w.iter().enumerate() {
            let mut v = if !p.var { p.text.clone() } else { match p.text.as_str() { "?" => self.status.to_string(), "$" => std::process::id().to_string(), n => std::env::var(n).unwrap_or_default() } };
            if n == 0 && !p.quoted && !p.var && (v == "~" || v.starts_with("~/")) { v.replace_range(..1, &std::env::var("HOME").unwrap_or_default()) }
            any |= p.quoted || !p.var;
            for (k, part) in (if p.var && !p.quoted { v.split_whitespace().collect::<Vec<_>>() } else { vec![v.as_str()] }).into_iter().enumerate() {
                if k > 0 { words.push(Default::default()) }
                let Some(last) = words.last_mut() else { continue };
                last.0.push_str(part);
                for ch in part.chars() {
                    if "*?[".contains(ch) { if p.quoted { last.1.push_str(&format!("[{ch}]")) } else { last.2 = true; last.1.push(ch) } } else { last.1.push(ch) }
                }
            }
        }
        if !any && words.iter().all(|w| w.0.is_empty()) { return vec![] }
        words.into_iter().flat_map(|(text, pat, is_glob)| { let g = if is_glob { paths(&pat) } else { vec![] }; if g.is_empty() { vec![text] } else { g } }).collect()
    }

    pub fn run(&mut self, line: &str) -> i32 {
        let toks = match lex(line) { Ok(t) => t, Err(e) => { eprintln!("sh: {e}"); self.status = 2; return 2 } };
        let mut go = true;
        let mut cur = vec![];
        for t in toks.into_iter().chain([Tok::Op(";")]) {
            match t {
                Tok::Op(o @ ("&&" | "||" | ";" | "&")) => {
                    if !cur.is_empty() { if go { self.status = self.pipeline(&cur, o == "&") } }
                    else if o != ";" { eprintln!("sh: unexpected {o}"); self.status = 2; return 2 }
                    cur.clear();
                    go = match o { "&&" => self.status == 0, "||" => self.status != 0, _ => true };
                }
                t => cur.push(t),
            }
        }
        self.status
    }

    fn pipeline(&mut self, toks: &[Tok], background: bool) -> i32 {
        let stages: Vec<&[Tok]> = toks.split(|t| *t == Tok::Op("|")).collect();
        let n = stages.len();
        let mut kids: Vec<Child> = vec![];
        let mut prev: Option<Stdio> = None;
        let mut code = 0;
        for (k, st) in stages.into_iter().enumerate() {
            let (mut args, mut input, mut output, mut err, mut merge) = (vec![], prev.take(), None::<File>, None::<File>, false);
            let mut it = st.iter();
            while let Some(t) = it.next() {
                match t {
                    Tok::Word(w) => args.extend(self.expand(w)),
                    Tok::Op("2>&1") => merge = true,
                    Tok::Op(o) => {
                        let Some(name) = it.next().and_then(|t| if let Tok::Word(w) = t { self.expand(w).into_iter().next() } else { None }) else { eprintln!("sh: file name missing after {o}"); return 2 };
                        let f = if *o == "<" { File::open(&name) } else { OpenOptions::new().create(true).write(true).append(o.ends_with(">>")).truncate(!o.ends_with(">>")).open(&name) };
                        match (f, *o) { (Err(e), _) => { eprintln!("sh: {name}: {e}"); return 1 } (Ok(f), "<") => input = Some(f.into()), (Ok(f), "2>" | "2>>") => err = Some(f), (Ok(f), _) => output = Some(f) }
                    }
                }
            }
            let Some(name) = args.first().cloned() else { if n > 1 { eprintln!("sh: empty command in pipe"); return 2 } return 0 };
            if n == 1 { if let Some(r) = self.builtin(&args) { return r } }
            let mut c = Command::new(&name);
            c.args(&args[1..]);
            if let Some(i) = input { c.stdin(i); } else if background { c.stdin(Stdio::null()); }
            let mut next = None;
            if output.is_none() && k + 1 < n {
                match pipe() { Ok((r, w)) => { next = Some(r.into()); output = Some(w) } Err(e) => { eprintln!("sh: {e}"); return 1 } }
            }
            if merge { err = match &output { Some(o) => o.try_clone().ok(), None => dup(1).ok() } }
            if let Some(o) = output { c.stdout(o); }
            if let Some(e) = err { c.stderr(e); }
            prev = next;
            // A stage that produced a file instead of feeding the pipe gives its reader an empty input.
            if prev.is_none() && k + 1 < n { prev = Some(Stdio::null()) }
            match c.spawn() {
                Ok(p) => { code = 0; kids.push(p) }
                Err(e) => { code = if e.kind() == io::ErrorKind::NotFound { eprintln!("sh: {name}: command not found"); 127 } else { eprintln!("sh: {name}: {e}"); 126 } }
            }
        }
        if background { if let Some(p) = kids.last() { eprintln!("[{}]", p.id()) } return 0 }
        for mut p in kids { if let Ok(s) = p.wait() { let c = exit_code(s); if code < 126 { code = c } } }
        code
    }

    fn builtin(&mut self, a: &[String]) -> Option<i32> {
        if a.len() == 1 { if let Some((k, v)) = a[0].split_once('=') { if !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') { std::env::set_var(k, v); return Some(0) } } }
        Some(match a[0].as_str() {
            "cd" => {
                let d = a.get(1).cloned().or_else(|| std::env::var("HOME").ok()).unwrap_or_else(|| "/".into());
                match std::env::set_current_dir(&d) { Ok(()) => 0, Err(e) => { eprintln!("cd: {d}: {e}"); 1 } }
            }
            "exit" => std::process::exit(a.get(1).and_then(|n| n.parse().ok()).unwrap_or(self.status)),
            "export" => { for v in &a[1..] { if let Some((k, v)) = v.split_once('=') { if !k.is_empty() { std::env::set_var(k, v) } } } 0 }
            "unset" => { for v in &a[1..] { if !v.is_empty() && !v.contains('=') { std::env::remove_var(v) } } 0 }
            "history" => { for (i, h) in self.history.iter().enumerate() { println!("{:5}  {h}", i + 1) } 0 }
            _ => return None,
        })
    }

    pub fn interactive(&mut self) -> i32 {
        extern "C" fn nothing(_: libc::c_int) {}
        // A handler, not SIG_IGN: ignored signals would stay ignored in the programs we start.
        unsafe { libc::signal(libc::SIGINT, nothing as extern "C" fn(libc::c_int) as usize); }
        loop {
            unsafe { while libc::waitpid(-1, std::ptr::null_mut(), libc::WNOHANG) > 0 {} }
            let dir = std::env::current_dir().map(|d| d.to_string_lossy().into_owned()).unwrap_or_else(|_| "?".into());
            let home = std::env::var("HOME").unwrap_or_default();
            let dir = match dir.strip_prefix(&home) { Some(r) if !home.is_empty() && (r.is_empty() || r.starts_with('/')) => format!("~{r}"), _ => dir };
            let Some(line) = self.read_line(&dir) else { println!(); return self.status };
            if line.trim().is_empty() { continue }
            if self.history.last() != Some(&line) { self.history.push(line.clone()); if self.history.len() > 500 { self.history.remove(0); } }
            self.run(&line);
        }
    }

    fn read_line(&self, dir: &str) -> Option<String> {
        let raw = Raw::enter();
        let mark = if self.status == 0 { "32" } else { "31" };
        let sign = if unsafe { libc::geteuid() } == 0 { '#' } else { '$' };
        let (mut l, mut at): (Vec<char>, usize) = (vec![], 0);
        let mut h = self.history.len();
        let mut draft = vec![];
        let mut input = Keys { buf: vec![] };
        loop {
            let text: String = l.iter().collect();
            print!("\r\x1b[1;34m{dir}\x1b[0m \x1b[{mark}m{sign}\x1b[0m {text}\x1b[K");
            if at < l.len() { print!("\x1b[{}D", l.len() - at) }
            let _ = io::stdout().flush();
            match input.next(raw.is_some())? {
                K::Enter => { print!("\r\n"); return Some(l.into_iter().collect()) }
                K::Ctrl('c') => { print!("^C\r\n"); return Some(String::new()) }
                K::Ctrl('d') => if l.is_empty() { return None },
                K::Ctrl('u') => { l.drain(..at); at = 0 }
                K::Ctrl('k') => l.truncate(at),
                K::Ctrl('w') => { let mut s = at; while s > 0 && l[s - 1] == ' ' { s -= 1 } while s > 0 && l[s - 1] != ' ' { s -= 1 } l.drain(s..at); at = s }
                K::Ctrl('l') => print!("\x1b[H\x1b[2J"),
                K::Ctrl('a') | K::Home => at = 0, K::Ctrl('e') | K::End => at = l.len(),
                K::Left => at = at.saturating_sub(1), K::Right => at = (at + 1).min(l.len()),
                K::Back => if at > 0 { at -= 1; l.remove(at); },
                K::Del => if at < l.len() { l.remove(at); },
                k @ (K::Up | K::Down) => {
                    let to = if k == K::Up { h.saturating_sub(1) } else { (h + 1).min(self.history.len()) };
                    if to != h { if h == self.history.len() { draft = l.clone() } h = to; l = self.history.get(h).map_or_else(|| draft.clone(), |s| s.chars().collect()); at = l.len() }
                }
                K::Tab => {
                    let s = l[..at].iter().rposition(|c| *c == ' ').map_or(0, |i| i + 1);
                    let word: String = l[s..at].iter().collect();
                    let hits = complete(&word, s == 0);
                    let common = hits.iter().skip(1).fold(hits.first().cloned().unwrap_or_default(), |a, b| a.chars().zip(b.chars()).take_while(|(x, y)| x == y).map(|p| p.0).collect());
                    if common.len() > word.len() { let new: Vec<char> = common.chars().collect(); let n = new.len(); l.splice(s..at, new); at = s + n }
                    else if hits.len() > 1 { print!("\r\n{}\r\n", hits.iter().map(|h| h.trim_end_matches('/').rsplit('/').next().unwrap_or(h).trim().to_string()).collect::<Vec<_>>().join("  ")) }
                }
                K::Char(c) => { l.insert(at, c); at += 1 }
                _ => {}
            }
        }
    }
}

fn complete(word: &str, command: bool) -> Vec<String> {
    let mut v: Vec<String> = if command && !word.contains('/') {
        tools::NAMES.iter().copied().chain(["cd", "exit", "export", "history"]).filter(|n| n.starts_with(word)).map(|n| format!("{n} ")).collect()
    } else {
        let (dir, base) = word.rsplit_once('/').map_or(("", word), |(d, b)| (&word[..d.len() + 1], b));
        let real = if dir.is_empty() { ".".into() } else if let Some(r) = dir.strip_prefix("~/") { format!("{}/{r}", std::env::var("HOME").unwrap_or_default()) } else { dir.to_string() };
        std::fs::read_dir(real).into_iter().flatten().flatten().filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            (n.starts_with(base) && (base.starts_with('.') || !n.starts_with('.'))).then(|| format!("{dir}{n}{}", if e.path().is_dir() { "/" } else { " " }))
        }).collect()
    };
    v.sort();
    v
}

/// Existing paths matching a pattern, one component at a time.
fn paths(pat: &str) -> Vec<String> {
    let abs = pat.starts_with('/');
    let mut have = vec![if abs { "/".to_string() } else { String::new() }];
    for part in pat.split('/').filter(|p| !p.is_empty()) {
        have = have.iter().flat_map(|base| {
            let mut v: Vec<String> = std::fs::read_dir(if base.is_empty() { "." } else { base }).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned())
                .chain(if part == "." || part == ".." { Some(part.to_string()) } else { None })
                .filter(|n| (!n.starts_with('.') || part.starts_with('.')) && glob::matches(part.as_bytes(), n.as_bytes())).collect();
            v.sort();
            v.into_iter().map(move |n| if base.is_empty() || base.ends_with('/') { format!("{base}{n}") } else { format!("{base}/{n}") }).collect::<Vec<_>>()
        }).collect();
    }
    have
}

fn exit_code(s: std::process::ExitStatus) -> i32 { use std::os::unix::process::ExitStatusExt; s.code().unwrap_or_else(|| 128 + s.signal().unwrap_or(0)) }
fn dup(fd: i32) -> io::Result<File> { use std::os::fd::FromRawFd; let n = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 3) }; if n < 0 { Err(io::Error::last_os_error()) } else { Ok(unsafe { File::from_raw_fd(n) }) } }
fn pipe() -> io::Result<(File, File)> {
    use std::os::fd::FromRawFd;
    let mut p = [0; 2];
    unsafe {
        if libc::pipe(p.as_mut_ptr()) != 0 { return Err(io::Error::last_os_error()) }
        for f in p { libc::fcntl(f, libc::F_SETFD, libc::FD_CLOEXEC); }
        Ok((File::from_raw_fd(p[0]), File::from_raw_fd(p[1])))
    }
}

/// Raw terminal input for as long as it lives.
struct Raw(libc::termios);
impl Raw {
    fn enter() -> Option<Raw> {
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut t) != 0 { return None }
            let old = t;
            t.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ISIG | libc::IEXTEN);
            t.c_iflag &= !(libc::IXON | libc::ICRNL);
            libc::tcsetattr(0, libc::TCSADRAIN, &t);
            Some(Raw(old))
        }
    }
}
impl Drop for Raw { fn drop(&mut self) { unsafe { libc::tcsetattr(0, libc::TCSADRAIN, &self.0); } } }

#[derive(PartialEq, Clone, Copy)]
enum K { Char(char), Ctrl(char), Enter, Tab, Back, Del, Left, Right, Up, Down, Home, End, Other }
struct Keys { buf: Vec<u8> }
impl Keys {
    fn byte(&mut self) -> Option<u8> { let mut b = [0]; loop { match io::stdin().read(&mut b) { Ok(1) => return Some(b[0]), Err(e) if e.kind() == io::ErrorKind::Interrupted => {} _ => return None } } }
    fn next(&mut self, _raw: bool) -> Option<K> {
        self.buf.clear();
        Some(match self.byte()? {
            b'\r' | b'\n' => K::Enter, 9 => K::Tab, 8 | 127 => K::Back,
            27 => {
                if !matches!(self.byte()?, b'[' | b'O') { return Some(K::Other) }
                let mut n = 0;
                loop { match self.byte()? { c @ b'0'..=b'9' => n = (n * 10 + (c - b'0') as u32) % 1000, b';' => n = 0, c => break match (c, n) {
                    (b'A', _) => K::Up, (b'B', _) => K::Down, (b'C', _) => K::Right, (b'D', _) => K::Left, (b'H', _) | (b'~', 1) => K::Home, (b'F', _) | (b'~', 4) => K::End, (b'~', 3) => K::Del, _ => K::Other } } }
            }
            c @ 1..=26 => K::Ctrl((c - 1 + b'a') as char),
            c if c < 32 => K::Other,
            c if c < 128 => K::Char(c as char),
            c => { let n = if c >= 0xf0 { 3 } else if c >= 0xe0 { 2 } else { 1 }; self.buf.push(c); for _ in 0..n { let b = self.byte()?; self.buf.push(b) } std::str::from_utf8(&self.buf).ok().and_then(|s| s.chars().next()).map_or(K::Other, K::Char) }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn out(s: &str) -> (String, i32) {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let f = std::env::temp_dir().join(format!("amr-sh-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let mut sh = Shell::new();
        let r = sh.run(&s.replace("OUT", f.to_str().unwrap()));
        let t = std::fs::read_to_string(&f).unwrap_or_default();
        let _ = std::fs::remove_file(f);
        (t, r)
    }
    #[test] fn runs_things() {
        assert_eq!(out("echo 'a  b' \"c d\" e\\ f > OUT").0, "a  b c d e f\n");
        assert_eq!(out("echo one > OUT; echo two >> OUT").0, "one\ntwo\n");
        assert_eq!(out("printf 'b\\na\\n' | sort | head -n 1 > OUT").0, "a\n");
        assert_eq!(out("false && echo no > OUT || echo yes > OUT").0, "yes\n");
        assert_eq!(out("XV=5; echo \"$XV\" ${XV}6 '$XV' $NOPE_X > OUT").0, "5 56 $XV\n");
        assert_eq!(out("false; echo $? > OUT").0, "1\n");
        assert_eq!(out("ls /nonexistent-x 2> OUT").1 != 0, true);
        assert_eq!(out("sh -c 'echo e >&2; echo o' 2>&1 | sort > OUT").0, "e\no\n");
        assert_eq!(out("no-such-command-x 2> OUT").1, 127);
        assert_eq!(out("echo '*' \"*\" > OUT").0, "* *\n");
        assert_eq!(out("echo a # b > OUT").1, 0);
    }
    #[test] fn bad_input_is_refused() { for s in ["echo 'x", "echo \"x", "echo ${x", "| ls", "ls | | ls", "ls >", "&& ls"] { assert_ne!(Shell::new().run(s), 0, "{s}") } }
    #[test] fn globbing() {
        let d = std::env::temp_dir().join(format!("amr-gl-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        for f in ["a.txt", "b.txt", ".hid", "sub/c.txt"] { std::fs::write(d.join(f), "").unwrap() }
        let p = d.to_str().unwrap();
        assert_eq!(paths(&format!("{p}/*.txt")), [format!("{p}/a.txt"), format!("{p}/b.txt")]);
        assert_eq!(paths(&format!("{p}/*/*.txt")), [format!("{p}/sub/c.txt")]);
        assert_eq!(paths(&format!("{p}/*")).len(), 3);
        std::fs::remove_dir_all(d).unwrap();
    }
}
