// The vendored stack logs nothing, and evaluates no argument of a trace, so that a trace holds no
// panic path.
macro_rules! usb_log {
    ($level:ident, $($arg:expr),*) => {{}};
}

macro_rules! usb_trace {
    ($($arg:expr),*) => (usb_log!(trace, $($arg),*));
}

macro_rules! usb_debug {
    ($($arg:expr),*) => (usb_log!(debug, $($arg),*));
}
