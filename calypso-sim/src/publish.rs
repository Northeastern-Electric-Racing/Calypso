use std::time::UNIX_EPOCH;

use crate::proto::serverdata::{self, server_data::Data};
pub use definition_rs::Type;
use protobuf::Message;
use zenoh::{Session, bytes::Encoding};

/// Encode a `ServerData` payload and put it on `session` under `NER_DATA/{topic}`. Returns
/// the timestamp (microseconds since UNIX epoch) embedded in the payload.
pub async fn publish_data(
    session: &Session,
    topic: &str,
    unit: &str,
    data: Data,
) -> Result<u64, String> {
    let timestamp = UNIX_EPOCH.elapsed().map_or(0, |d| d.as_micros() as u64);

    let mut payload = serverdata::ServerData::new();
    payload.unit = unit.to_string();
    payload.data = Some(data);
    payload.time_us = timestamp;

    let bytes = payload
        .write_to_bytes()
        .map_err(|e| format!("serialize: {e}"))?;

    session
        .put(format!("NER_DATA/{topic}"), bytes)
        .encoding(Encoding::APPLICATION_PROTOBUF)
        .await
        .map_err(|e| format!("publish: {e}"))?;

    Ok(timestamp)
}

/// Resolve a publish request's `value` and `type` into the typed value to send.
///
/// One rule for every input path (scenario load, replay, and the stream RPC):
/// `value` must be set and finite, and when `type` is `int` it must be a whole
/// number that fits in an i32. On violation returns a bare reason; callers add
/// context.
pub fn resolve_value(value: Option<f64>, ty: Type) -> Result<Data, String> {
    let Some(v) = value else {
        return Err("set `value` (the `values` array is no longer supported)".into());
    };
    if !v.is_finite() {
        return Err(format!("`value` must be finite, got {v}"));
    }
    match ty {
        Type::Float => Ok(Data::ValF(v as f32)),
        Type::Int if v.fract() != 0.0 => Err(format!(
            "`value` {v} is not a whole number, but `type` is int"
        )),
        Type::Int if v < f64::from(i32::MIN) || v > f64::from(i32::MAX) => {
            Err(format!("`value` {v} does not fit in an int (i32)"))
        }
        Type::Int => Ok(Data::ValI(v as i32)),
    }
}

/// Human-readable form of a published value, for log lines.
#[must_use]
pub fn describe_data(data: &Data) -> String {
    match data {
        Data::ValF(f) => format!("{f:.2}"),
        Data::ValI(i) => format!("{i} (int)"),
    }
}
