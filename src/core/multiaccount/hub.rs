//! The transport half of the multi-account display: find the other VellumFE
//! instances on this machine and keep a status-only websocket open to each.
//!
//! Every running instance already registers itself in the machine-local
//! Vellum runtime registry and serves the same websocket the
//! phone uses, so nothing new is published here -- the hub is purely a
//! consumer. It connects with `subscribe {mode:"watch"}` so each peer sends
//! status and nothing else; without that a six-character setup would pull six
//! full text feeds (300 scrollback lines per stream, per peer) to render some
//! health bars.
//!
//! Our OWN instance is deliberately not dialed. It is in the registry like
//! any other, but its state is already in hand locally, and looping back
//! through a socket to read it would be silly.

#[cfg(test)]
mod tests {}
