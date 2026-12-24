//! The scenario data model — plain deserialized types, no logic. The functions
//! that load, validate, and run these live in the parent `keymap` module.
//!
//! A scenario is a JSON object mapping action names to [`Action`]s. Each action
//! is an ordered list of [`Step`]s, optionally bound to a keyboard `key` and
//! given a `desc`. A step publishes to a topic, sleeps, or invokes another
//! action by name:
//!
//! ```json
//! {
//!   "home":  { "key": "h", "steps": [{"topic": "VCU/CarState/home_mode", "value": 1}] },
//!   "combo": { "steps": ["home", {"sleep_ms": 10}, "home"] }
//! }
//! ```
//!
//! Here `home` is a leaf action bound to a key, and `combo` reuses it via a
//! bare-string invoke step. See `README.md` for the full format.

use std::collections::HashMap;

use definition_rs::Type;
use serde::Deserialize;

/// A scenario file: a set of named [`Action`]s keyed by name.
///
/// A scenario drives the interactive (`--key-map`) and replay (`--play`) modes.
/// A replay program is just an [`Action`] whose steps run in order.
pub type Scenario = HashMap<String, Action>;

/// One named command: an ordered list of [`Step`]s, optionally bound to a
/// single keyboard `key` for interactive mode.
#[derive(Debug, Clone, Deserialize)]
pub struct Action {
    /// Keyboard key that fires this action in interactive mode. Actions with
    /// no `key` are still reachable via `--play` or another action's invoke
    /// step, so pure replay programs need no key.
    pub key: Option<char>,

    /// Human-readable label shown in the interactive listing and in the log
    /// line printed when the action fires.
    pub desc: Option<String>,

    /// The steps run, in order, each time the action fires.
    pub steps: Vec<Step>,
}

/// One step of an [`Action`]. The three forms are disambiguated purely by
/// shape — a bare string, an object with `topic`, or an object with
/// `sleep_ms` — so there is no order-dependent matching to get wrong.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Step {
    /// Run another action by name — the composition/reuse primitive.
    Invoke(String),

    /// Publish `value` to `topic`. `type` (`float` or `int`) defaults to float;
    /// an int must be a whole number. `unit` defaults to empty. `value` is
    /// optional here only so a missing one is reported clearly at load.
    Publish {
        topic: String,
        value: Option<f64>,
        #[serde(default)]
        r#type: Type,
        unit: Option<String>,
    },

    /// Wait `sleep_ms` milliseconds before the next step.
    Sleep { sleep_ms: u64 },
}
