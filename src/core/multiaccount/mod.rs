//! Multi-account status: what every character on this machine is doing, in
//! one place.
//!
//! Each running VellumFE already publishes its own state over the web
//! sidecar's websocket and registers itself in the machine-local Vellum
//! runtime registry.
//! So the pieces already exist: this module holds the *model* -- what a peer
//! is, how stale it is, and how peers cluster into groups -- while the
//! transport that fills it lives in `core::multiaccount::hub`.
//!
//! Deliberately pure and synchronous. Clustering from six independently
//! parsed rosters is the part with real logic in it, and it is much easier to
//! trust when it can be tested without sockets.

pub mod hub;

#[cfg(test)]
mod tests {}
