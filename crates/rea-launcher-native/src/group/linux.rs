//! Linux: a process group, the session's tag, pidfds, and a sentinel for
//! a launcher that is killed.

use std::fs;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};

use rea_launcher::procs;

use super::{Finished, Member, Pipes, Tag};

pub struct Group {
    child: Child,
    tag: Tag,
    /// The leader's status once read (it stays unreaped until `finish`).
    status: Option<ExitStatus>,
    reaped: bool,
    warning: Option<String>,
    /// Dropped last, once the session has ended in the launcher.
    sentinel: Option<Sentinel>,
}

impl Group {
    pub fn spawn(cmd: &mut Command, tag: &Tag) -> io::Result<Group> {
        let sentinel = Sentinel::start(tag);
        let warning = sentinel.as_ref().err().map(|e| {
            format!(
                "no sentinel ({e}): processes that leave the group may outlive a killed launcher"
            )
        });
        cmd.env(tag.var, &tag.value).process_group(0);
        crate::child::tie(cmd);
        Ok(Group {
            child: cmd.spawn()?,
            tag: tag.clone(),
            status: None,
            reaped: false,
            warning,
            sentinel: sentinel.ok(),
        })
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn warning(&self) -> Option<&str> {
        self.warning.as_deref()
    }

    pub fn take_pipes(&mut self) -> Pipes {
        Pipes {
            stdin: self.child.stdin.take(),
            stdout: self.child.stdout.take(),
            stderr: self.child.stderr.take(),
        }
    }

    pub fn exited(&mut self) -> io::Result<Option<ExitStatus>> {
        self.check_sentinel();
        if self.status.is_none() {
            self.status = peek_exit(self.id(), false)?;
        }
        Ok(self.status)
    }

    pub fn wait_exit(&mut self) -> io::Result<ExitStatus> {
        if let Some(st) = self.status {
            return Ok(st);
        }
        let st =
            peek_exit(self.id(), true)?.ok_or_else(|| io::Error::other("waitid: no status"))?;
        self.status = Some(st);
        Ok(st)
    }

    /// A sentinel that has ended (it only does when told to, at the drop)
    /// was killed: the session is no longer ended with a killed launcher.
    fn check_sentinel(&mut self) {
        let ended = self
            .sentinel
            .as_ref()
            .is_some_and(|s| peek_exit(s.child.id(), false).is_ok_and(|st| st.is_some()));
        if ended {
            self.sentinel = None;
            self.warning = Some(
                "the sentinel ended early: processes that leave the group may outlive a killed launcher"
                    .into(),
            );
        }
    }

    /// The group's id is the leader's pid, which can't be reused while the
    /// leader is unreaped: `&self` exists only until `finish` reaps it.
    fn signal_group(&self, sig: i32) {
        // SAFETY: a plain syscall on integers.
        unsafe { libc::kill(-(self.id() as i32), sig) };
    }

    pub fn terminate(&self) {
        self.signal_group(libc::SIGTERM);
    }

    pub fn terminate_one(&self, pid: u32) -> bool {
        self.tagged()
            .into_iter()
            .find(|p| p.pid == pid)
            .is_some_and(|p| p.signal(libc::SIGTERM))
    }

    pub fn kill(&self) {
        self.signal_group(libc::SIGKILL);
        for p in self.tagged() {
            p.signal(libc::SIGKILL);
        }
    }

    pub fn any_left(&self) -> bool {
        !self.tagged().is_empty()
    }

    pub fn members(&self) -> Vec<Member> {
        self.tagged()
            .into_iter()
            .map(|p| Member {
                argv: fs::read(format!("/proc/{}/cmdline", p.pid))
                    .map(|raw| procs::cmdline(&raw))
                    .unwrap_or_default(),
                pid: p.pid,
            })
            .collect()
    }

    /// The X11 `DISPLAY` used by the session's processes, whether it is a
    /// private inner server (such as gamescope's XWayland, distinct from the
    /// launcher's own `DISPLAY`), and the session's running PIDs.
    #[cfg(feature = "feeder")]
    pub(crate) fn x11_session(&self) -> (Option<String>, bool, Vec<u32>) {
        let outer = std::env::var("DISPLAY").ok().filter(|s| !s.is_empty());
        let tagged = self.tagged();
        let mut pids = Vec::with_capacity(tagged.len());
        let mut inner: Option<String> = None;
        let mut any_display: Option<String> = None;
        for p in &tagged {
            pids.push(p.pid);
            let raw = fs::read(format!("/proc/{}/environ", p.pid)).unwrap_or_default();
            if let Some(disp) = environ_var(&raw, "DISPLAY").filter(|s| !s.is_empty()) {
                if outer.as_deref() != Some(disp) {
                    if inner.is_none() {
                        inner = Some(disp.to_owned());
                    }
                } else if any_display.is_none() {
                    any_display = Some(disp.to_owned());
                }
            }
        }
        if let Some(priv_disp) = inner {
            (Some(priv_disp), true, pids)
        } else {
            (any_display.or(outer), false, pids)
        }
    }

    pub fn finish(mut self) -> io::Result<Finished> {
        let status = self.child.wait()?;
        self.reaped = true;
        let left = self.tagged();
        for p in &left {
            p.signal(libc::SIGKILL);
        }
        Ok(Finished {
            status,
            leftovers: left.len(),
        })
    }

    /// The running processes (not zombies) whose environment carries the
    /// session's tag, besides this one, each held by a pidfd opened before
    /// its environment was read.
    fn tagged(&self) -> Vec<Tagged> {
        let Ok(dir) = fs::read_dir("/proc") else {
            return Vec::new();
        };
        let me = std::process::id();
        dir.flatten()
            .filter_map(|e| e.file_name().to_str()?.parse::<u32>().ok())
            .filter(|&pid| pid != me)
            .filter(|&pid| self.is_tagged(pid))
            // held first, then checked again: the pid may have been reused
            .filter_map(|pid| Tagged::open(pid).filter(|_| self.is_tagged(pid)))
            .collect()
    }

    fn is_tagged(&self, pid: u32) -> bool {
        let read = |what| fs::read(format!("/proc/{pid}/{what}")).unwrap_or_default();
        procs::environ_has(&read("environ"), self.tag.var, &self.tag.value)
            && !procs::is_zombie(&String::from_utf8_lossy(&read("stat")))
    }
}

/// A group dropped without `finish` (an error mid-run) takes its session
/// along, as a closed job does on Windows.
impl Drop for Group {
    fn drop(&mut self) {
        if !self.reaped {
            self.kill();
            let _ = self.child.wait();
        }
    }
}

/// What ends the session when the launcher is killed: the leader dies with
/// it (`PR_SET_PDEATHSIG`), but Wine's processes and anything else that
/// left the group would run on. A small shell, in a process group of its
/// own (a terminal's Ctrl+C doesn't reach it) and without the tag, waits
/// on a pipe only the launcher holds (close-on-exec: no game inherits it).
/// The session ending in the launcher (the sentinel dropped) writes `done`
/// and the shell quits;
/// the pipe closing without it means the launcher died, and the shell
/// kills every process carrying the tag until none is left. It finds them
/// by pid and reads each one's tag again right before its kill, so only a
/// pid reused between that read and the kill could be hit: a window of a
/// few milliseconds (a `grep`), after the launcher died. A sentinel that
/// ends while the session runs (killed by someone) becomes a
/// [`Group::warning`].
struct Sentinel {
    child: Child,
    done: ChildStdin,
}

/// `$1` the tag's variable, `$2` its value.
const SENTINEL: &str = r#"read -r _ && exit 0
n=0
while [ "$n" -lt 50 ]; do
  pids=$(grep -lzxF -- "$1=$2" /proc/[0-9]*/environ 2>/dev/null | sed 's|^/proc/||; s|/environ$||')
  [ -n "$pids" ] || exit 0
  for p in $pids; do
    # its tag again right before the kill: the pid may be another's by now
    grep -qzxF -- "$1=$2" "/proc/$p/environ" 2>/dev/null && kill -9 "$p" 2>/dev/null
  done
  n=$((n + 1))
  sleep 0.1
done"#;

impl Sentinel {
    fn start(tag: &Tag) -> io::Result<Sentinel> {
        let mut child = Command::new("/bin/sh")
            .args(["-c", SENTINEL, "rea-session-sentinel", tag.var, &tag.value])
            .env_remove(tag.var)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()?;
        let done = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("no pipe"))?;
        Ok(Sentinel { child, done })
    }
}

impl Drop for Sentinel {
    fn drop(&mut self) {
        let _ = self.done.write_all(b"done\n");
        let _ = self.child.wait();
    }
}

/// A process held by its pidfd: a signal reaches it, or nothing if it has
/// ended, never a process that took its pid since.
struct Tagged {
    pid: u32,
    fd: OwnedFd,
}

impl Tagged {
    fn open(pid: u32) -> Option<Tagged> {
        // SAFETY: a plain syscall; a non-negative result is a new fd we own.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid as libc::pid_t, 0) };
        (fd >= 0).then(|| Tagged {
            pid,
            // SAFETY: just opened above, owned by nothing else.
            fd: unsafe { OwnedFd::from_raw_fd(fd as i32) },
        })
    }

    fn signal(&self, sig: i32) -> bool {
        // SAFETY: a plain syscall on an fd we own; no siginfo.
        let r = unsafe {
            libc::syscall(
                libc::SYS_pidfd_send_signal,
                self.fd.as_raw_fd(),
                sig,
                std::ptr::null::<libc::siginfo_t>(),
                0,
            )
        };
        r == 0
    }
}

/// The exit status of our child `pid` once it has ended, left unreaped
/// (`WNOWAIT`); `block` waits for it.
fn peek_exit(pid: u32, block: bool) -> io::Result<Option<ExitStatus>> {
    let flags = libc::WEXITED | libc::WNOWAIT | if block { 0 } else { libc::WNOHANG };
    loop {
        // SAFETY: zeroed plain data the call fills in.
        let mut info: libc::siginfo_t = unsafe { std::mem::zeroed() };
        // SAFETY: `info` outlives the call.
        let r = unsafe { libc::waitid(libc::P_PID, pid as libc::id_t, &mut info, flags) };
        if r == -1 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(e);
        }
        // SAFETY: waitid filled in a SIGCHLD siginfo (or left it zeroed).
        let (who, status) = unsafe { (info.si_pid(), info.si_status()) };
        if who == 0 {
            return Ok(None);
        }
        return Ok(Some(wait_status(info.si_code, status)));
    }
}

/// Reads one UTF-8 variable from a NUL-separated `/proc/<pid>/environ` blob.
#[cfg(feature = "feeder")]
fn environ_var<'a>(raw: &'a [u8], key: &str) -> Option<&'a str> {
    let prefix = key.as_bytes();
    for entry in raw.split(|&b| b == 0) {
        if entry.len() > prefix.len() && entry.starts_with(prefix) && entry[prefix.len()] == b'=' {
            return std::str::from_utf8(&entry[prefix.len() + 1..]).ok();
        }
    }
    None
}

/// `waitpid`'s status word for what `waitid` reported.
fn wait_status(code: i32, status: i32) -> ExitStatus {
    ExitStatus::from_raw(match code {
        libc::CLD_EXITED => (status & 0xff) << 8,
        libc::CLD_DUMPED => (status & 0x7f) | 0x80,
        _ => status & 0x7f,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    fn wait_for(child: &mut Child, secs: u64) -> Option<ExitStatus> {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(secs) {
            if let Some(st) = child.try_wait().unwrap() {
                return Some(st);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        None
    }

    #[test]
    fn a_sentinel_that_ends_early_becomes_a_warning() {
        let tag = Tag::new("REA_SENTINEL_TEST", format!("early-{}", std::process::id()));
        let mut g = Group::spawn(Command::new("sleep").arg("5"), &tag).unwrap();
        assert!(g.warning().is_none());
        let sentinel = g.sentinel.as_ref().unwrap().child.id();
        // SAFETY: a plain syscall; the pid is our unreaped child.
        unsafe { libc::kill(sentinel as i32, libc::SIGKILL) };
        let started = Instant::now();
        while g.warning().is_none() && started.elapsed() < Duration::from_secs(5) {
            assert!(g.exited().unwrap().is_none());
            std::thread::sleep(Duration::from_millis(10));
        }
        let w = g.warning().unwrap_or_default().to_string();
        assert!(w.contains("sentinel ended"), "{w}");
        g.kill();
        g.finish().unwrap();
    }

    /// A pid the sentinel found tagged that is someone else's by the time
    /// it kills: its environment is read again first. A fake `/proc` whose
    /// one entry, a live process of ours, reads tagged only the first time.
    #[test]
    fn the_sentinel_checks_the_tag_again_right_before_each_kill() {
        let root = std::env::temp_dir().join(format!("rea-sentinel-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mut decoy = Command::new("sleep").arg("30").spawn().unwrap();
        let dir = root.join(decoy.id().to_string());
        fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("environ");
        let c = std::ffi::CString::new(fifo.to_str().unwrap()).unwrap();
        // SAFETY: a plain syscall on a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        let stop = Arc::new(AtomicBool::new(false));
        let writer = {
            let (stop, fifo) = (stop.clone(), fifo.clone());
            std::thread::spawn(move || {
                use std::os::unix::fs::OpenOptionsExt;
                let mut reads = 0;
                while !stop.load(Ordering::SeqCst) {
                    let opened = fs::OpenOptions::new()
                        .write(true)
                        .custom_flags(libc::O_NONBLOCK)
                        .open(&fifo);
                    let Ok(mut f) = opened else {
                        std::thread::sleep(Duration::from_millis(1));
                        continue;
                    };
                    let body: &[u8] = if reads == 0 {
                        b"REA_T=abc\0"
                    } else {
                        b"REA_T=other\0"
                    };
                    let _ = f.write_all(body);
                    reads += 1;
                    drop(f);
                    // let this reader see the end before the next one opens
                    std::thread::sleep(Duration::from_millis(30));
                }
            })
        };
        let script = SENTINEL.replace("/proc", root.to_str().unwrap());
        let mut sentinel = Command::new("/bin/sh")
            .args(["-c", &script, "rea-session-sentinel", "REA_T", "abc"])
            .stdin(Stdio::null())
            .spawn()
            .unwrap();
        let ended = wait_for(&mut sentinel, 10);
        stop.store(true, Ordering::SeqCst);
        writer.join().unwrap();
        let decoy_lives = decoy.try_wait().unwrap().is_none();
        let _ = decoy.kill();
        let _ = decoy.wait();
        fs::remove_dir_all(&root).unwrap();
        assert!(ended.is_some_and(|st| st.success()), "the sentinel quit");
        assert!(decoy_lives, "a process no longer tagged was killed");
    }

    #[test]
    fn waitid_codes_become_exit_statuses() {
        let exited = wait_status(libc::CLD_EXITED, 3);
        assert_eq!(exited.code(), Some(3));
        let killed = wait_status(libc::CLD_KILLED, libc::SIGKILL);
        assert_eq!(
            (killed.code(), killed.signal()),
            (None, Some(libc::SIGKILL))
        );
        let dumped = wait_status(libc::CLD_DUMPED, libc::SIGSEGV);
        assert_eq!(dumped.signal(), Some(libc::SIGSEGV));
        assert!(dumped.core_dumped());
    }
}
