//! Launcher policy for reusing and reserving session runtimes.
//!
//! The live registry is authoritative.  Saved profiles describe only the
//! requested launch; they are never joined back onto a live entry because a
//! profile can be edited or renamed while its child keeps running.

use sha1::{Digest, Sha1};

use crate::core::session_registry::SessionLaunchIdentity;

pub fn launch_identity_fingerprint(target: &SessionLaunchIdentity) -> String {
    let encoded = serde_json::to_vec(target)
        .expect("SessionLaunchIdentity contains only infallibly serializable fields");
    format!("{:x}", Sha1::digest(encoded))
}
