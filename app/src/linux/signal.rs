//! Graceful `SIGINT`/`SIGTERM` handling on Linux so active recordings receive
//! EOS and finalize their MP4 output before the process exits.

use std::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use std::sync::{Mutex, Once};
use std::time::Duration;

static INSTALLED: Once = Once::new();
static SIGNAL_PIPE_WRITE: AtomicI32 = AtomicI32::new(-1);
static SIGNAL_COUNT: AtomicUsize = AtomicUsize::new(0);
static SHUTDOWN_HOOKS: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(Vec::new());

const UI_SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// Registers a callback to run on `SIGINT`/`SIGTERM` after any active
/// control-server recording has finalized.
pub(crate) fn on_shutdown(hook: impl FnOnce() + Send + 'static) {
    SHUTDOWN_HOOKS
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .push(Box::new(hook));
}

/// Installs async-signal-safe `SIGINT` and `SIGTERM` handlers backed by a
/// self-pipe worker thread.
///
/// The first signal finalizes any active recording and requests clean shutdown.
/// A second signal restores the default disposition and re-raises immediately.
pub(crate) fn install() {
    INSTALLED.call_once(|| {
        let mut fds = [-1 as libc::c_int; 2];
        // SAFETY: `fds` is a valid 2-element array for `pipe2`.
        if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_NONBLOCK | libc::O_CLOEXEC) } != 0 {
            eprintln!(
                "jiffshot: could not create signal pipe: {}",
                std::io::Error::last_os_error()
            );
            return;
        }
        let (read_fd, write_fd) = (fds[0], fds[1]);
        SIGNAL_PIPE_WRITE.store(write_fd, Ordering::Release);

        for signal in [libc::SIGINT, libc::SIGTERM] {
            install_handler(signal);
        }

        if let Err(error) = std::thread::Builder::new()
            .name("jiffshot-signal".to_owned())
            .spawn(move || wait_for_signal(read_fd))
        {
            eprintln!("jiffshot: could not start signal handler thread: {error}");
            SIGNAL_PIPE_WRITE.store(-1, Ordering::Release);
            // SAFETY: closing file descriptors created by `pipe2` above.
            unsafe {
                libc::close(read_fd);
                libc::close(write_fd);
            }
        }
    });
}

fn install_handler(signal: libc::c_int) {
    // SAFETY: `sigaction` with a valid async-signal-safe `extern "C"` handler.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = handle_signal as *const () as usize;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
            eprintln!(
                "jiffshot: could not install handler for signal {signal}: {}",
                std::io::Error::last_os_error()
            );
        }
    }
}

extern "C" fn handle_signal(signal: libc::c_int) {
    if SIGNAL_COUNT.fetch_add(1, Ordering::AcqRel) == 0 {
        let fd = SIGNAL_PIPE_WRITE.load(Ordering::Acquire);
        if fd >= 0 {
            let byte = signal as u8;
            // SAFETY: `libc::write` is async-signal-safe; `byte` is a 1-byte stack buffer.
            let _ = unsafe { libc::write(fd, (&byte as *const u8).cast(), 1) };
            return;
        }
    }
    // Second signal (or unavailable pipe): restore default disposition and re-raise.
    // SAFETY: `signal` and `raise` are async-signal-safe POSIX functions.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

fn wait_for_signal(read_fd: libc::c_int) {
    let mut pollfd = libc::pollfd {
        fd: read_fd,
        events: libc::POLLIN,
        revents: 0,
    };
    loop {
        // SAFETY: `pollfd` points to a single valid `libc::pollfd`.
        let ready = unsafe { libc::poll(&mut pollfd, 1, -1) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        let mut signal_byte = 0u8;
        // SAFETY: reading one byte from the valid `read_fd`.
        let read = unsafe { libc::read(read_fd, (&mut signal_byte as *mut u8).cast(), 1) };
        if read == 1 {
            finalize_and_exit(i32::from(signal_byte));
            return;
        }
        if read == 0 {
            break;
        }
        let error = std::io::Error::last_os_error();
        if matches!(
            error.kind(),
            std::io::ErrorKind::Interrupted | std::io::ErrorKind::WouldBlock
        ) {
            continue;
        }
        break;
    }
    // SAFETY: closing our owned read end when the loop terminates.
    unsafe {
        libc::close(read_fd);
    }
}

fn finalize_and_exit(signal: i32) {
    super::control::stop_recording_for_shutdown();
    let hooks = std::mem::take(
        &mut *SHUTDOWN_HOOKS
            .lock()
            .unwrap_or_else(|poison| poison.into_inner()),
    );
    let had_hooks = !hooks.is_empty();
    for hook in hooks {
        hook();
    }
    if had_hooks {
        std::thread::sleep(UI_SHUTDOWN_GRACE);
    }
    std::process::exit(128 + signal);
}
