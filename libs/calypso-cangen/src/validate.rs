use crate::CANGEN_SPEC_PATH;
use definition_rs::{BidirMode, CANPoint, OdysseyMsg, Sim, Type};
use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::PathBuf;
use thiserror::Error;

/**
 *  JSON spec error enum
 */
#[derive(Error, Debug)]
pub enum CANSpecError {
    #[error(
        "Message {0} description ({1}) contains illegal characters. Message descriptions may only contain letters and whitespace (_ included)."
    )]
    MessageDescIllegalChars(String, String),

    #[error(
        "Message {0} ({1}) totals to {2} bits. Message totals should be byte-aligned (bit size should be a power of 2)."
    )]
    MessageTotalByteMisalignment(String, String, usize),

    #[error(
        "NetField {0} references a value ({1}) that is out of bounds of the corresponding points list (max: {2})"
    )]
    FieldValueOutOfBounds(String, usize, usize),

    #[error(
        "NetField topic name {0} references a a value ({1}) that is out of bounds of the corresponding points list (max: {2})"
    )]
    FieldInTopicValueOutOfBounds(String, usize, usize),

    #[error(
        "Sim frequencies for Point {0} of Message {1} add to {2}. Sim enum frequencies must add up to 1."
    )]
    PointSimEnumFrequencySum(usize, String, f32),

    #[error("Point {0} of Message {1} is {2} bits. The maximum size for a point is 32 bits.")]
    PointSizeOverMax(usize, String, usize),

    #[error(
        "Signed point {0} of Message {1} is {2} bits. Signed points must be 8, 16, or 32 bits."
    )]
    PointSignedBitCount(usize, String, usize),

    #[error(
        "Little-endian point {0} of Message {1} is {2} bits. Little-endian points must be 8, 16, or 32 bits."
    )]
    PointLittleEndianBitCount(usize, String, usize),

    #[error(
        "Message {0} contains both little endian points and points that are not byte aligned.  This is disallowed."
    )]
    MessageLittleEndianAndMisaligned(String),

    #[error(
        "Point {0} of Message {1} specifies endianness and is {2} bits. Points with <=8 bits should not specify endianness."
    )]
    PointSmallSizeEndianness(usize, String, usize),

    #[error("IEEE754 float point {0} of Message {1} is {2} bits, instead of 32 bits.")]
    PointFloatBitCount(usize, String, usize),

    #[error(
        "IEEE754 float point {0} of Message {1} has type int. IEEE754 points must be type float."
    )]
    PointFloatTypeInt(usize, String),

    #[error(
        "Point {0} of Message {1} has type int and a formatter. Formatters may only be used on float points."
    )]
    PointFormatterTypeInt(usize, String),

    #[error(
        "Int point {0} of Message {1} has default {2}, which is not a whole number."
    )]
    PointIntDefaultNotWhole(usize, String, f64),

    #[error(
        "Int point {0} of Message {1} has default {2}, which does not fit in its range [{3}, {4}]."
    )]
    PointIntDefaultOutOfRange(usize, String, f64, i64, i64),

    #[error(
        "Point {0} of Message {1} specifies a default value, but the message is not a bidirectional broadcast message."
    )]
    BidirDefaultValueButOneshot(usize, String),

    #[error("Duplicate topic names {0}, last seen at message {1}")]
    DuplicateTopicNames(String, String),

    #[error("Invalid topic name {0}")]
    InvalidTopicName(String),

    #[error(
        "Encodable message {0} (key {1}) has topic {2}. Encodable message topics must be of the form `{CMD_STATE_PREFIX}/{1}/<field>`."
    )]
    EncodableTopicConvention(String, String, String),

    #[error(
        "Message {0} has topic {1}, but is not encodable (no key). Only encodable messages may publish under `{CMD_STATE_PREFIX}/`."
    )]
    CmdStateTopicNotEncodable(String, String),

    #[error(
        "Encodable message {0} has key {1}, which contains illegal characters. Keys must be non-empty and may not contain any of `/*$?#`."
    )]
    KeyIllegalChars(String, String),

    #[error(
        "Message {0} CAN ID {1} is too large.  Did you mean to use an extended ID (is_ext=true) ?"
    )]
    CanIdTooLarge(String, String),

    #[error(
        "Encodable message {0} (key {1}) has {2} points. Encodable messages must have exactly 1 point."
    )]
    EncodablePointCount(String, String, usize),

    #[error(transparent)] // Pass-through for IO error
    IOError(#[from] std::io::Error),
}

/// Topic prefix for the state of encodable (command) messages: `CMD_STATE/<key>/<field>`
pub const CMD_STATE_PREFIX: &str = "CMD_STATE";

/// Whether `key` is usable as a single Zenoh key expression chunk (commands arrive on `NER_CMD/<key>/REQ`)
fn is_valid_key(key: &str) -> bool {
    !key.is_empty() && !key.chars().any(|c| "/*$?#".contains(c))
}

/// Inclusive range of values an int point can hold on the wire, capped to what an i32 can represent.
/// Shared with the encoder so its runtime range check matches validation.
pub(crate) fn int_point_range(point: &CANPoint) -> (i64, i64) {
    // Clamp so malformed sizes (reported by other validators) cannot overflow the shifts here
    let size = point.size.clamp(1, 32);
    if let Some(true) = point.signed {
        (-(1i64 << (size - 1)), (1i64 << (size - 1)) - 1)
    } else {
        (0, ((1i64 << size) - 1).min(i64::from(i32::MAX)))
    }
}

/// Whether `topic` is `CMD_STATE/<key>/<field>`, with a single non-empty `<field>` segment
fn follows_cmd_state_convention(key: &str, topic: &str) -> bool {
    topic
        .strip_prefix(CMD_STATE_PREFIX)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.strip_prefix(key))
        .and_then(|rest| rest.strip_prefix('/'))
        .is_some_and(|field| !field.is_empty() && !field.contains('/'))
}

/// Whether `topic` is in the `CMD_STATE/` namespace
fn is_cmd_state_topic(topic: &str) -> bool {
    topic
        .strip_prefix(CMD_STATE_PREFIX)
        .is_some_and(|rest| rest.starts_with('/'))
}

/**
 *  Validate all CAN spec files in `CANGEN_SPEC_PATH`
 */
pub fn validate_all_spec() -> Result<(), Vec<CANSpecError>> {
    let mut __all_errors = Vec::new();

    let mut _topics: HashSet<String> = HashSet::new();

    match fs::read_dir(CANGEN_SPEC_PATH) {
        Ok(__entries) => {
            for __entry in __entries {
                match __entry {
                    Ok(__entry) => {
                        let __path = __entry.path();
                        if __path.is_file() && __path.extension().is_some_and(|ext| ext == "json") {
                            match validate_spec_file(__path.clone(), &mut _topics) {
                                Ok(()) => {}
                                Err(__file_errors) => __all_errors.extend(__file_errors),
                            }
                        }
                    }
                    Err(__err) => __all_errors.push(__err.into()),
                }
            }

            if __all_errors.is_empty() {
                Ok(())
            } else {
                Err(__all_errors)
            }
        }
        Err(__err) => {
            __all_errors.push(__err.into());
            Err(__all_errors)
        }
    }
}

/**
 *  Validate a CAN spec file
 */
#[allow(clippy::expect_fun_call)]
fn validate_spec_file(
    _path: PathBuf,
    mut _topics: &mut HashSet<String>,
) -> Result<(), Vec<CANSpecError>> {
    let mut _errors = Vec::new();
    match fs::File::open(_path.clone()) {
        Ok(mut _file) => {
            let mut _contents = String::new();
            _file
                .read_to_string(&mut _contents)
                .expect(&format!("Could not read file {:?}", _path));

            // since untagged enums give shitty error messages
            let jd = &mut serde_json::Deserializer::from_str(&_contents);

            let result: Result<Vec<OdysseyMsg>, _> = serde_path_to_error::deserialize(jd);
            match result {
                Ok(_msgs) => {
                    for _msg in _msgs {
                        match validate_msg(_msg, _topics) {
                            Ok(()) => {}
                            Err(_msg_errors) => _errors.extend(_msg_errors),
                        }
                    }
                }
                Err(err) => {
                    let _err_path = err.path().to_string();
                    panic!(
                        "Could not deserialize message number {} at {:?}",
                        _err_path, _path
                    )
                }
            }

            if _errors.is_empty() {
                Ok(())
            } else {
                Err(_errors)
            }
        }
        Err(_err) => {
            _errors.push(_err.into());
            Err(_errors)
        }
    }
}

/**
 *  Validate a `CANMsg`
 */
fn validate_msg(
    _msg: OdysseyMsg,
    mut _topics: &mut HashSet<String>,
) -> Result<(), Vec<CANSpecError>> {
    let mut _errors = Vec::new();

    match _msg {
        OdysseyMsg::Can(_msg) => {
            // Sum bit count of points for checks
            let mut _bit_count: usize = 0;

            // Regex pattern for in-topic naming
            let _topic_regex_pattern = Regex::new(r"\{(\d+)\}").unwrap(); // Basically, digits enclosed in braces

            // Check description contains legal chars
            let _desc = _msg.desc.clone();
            if !_desc
                .chars()
                .all(|c| c.is_alphabetic() || c.is_whitespace() || c == '_')
            {
                _errors.push(CANSpecError::MessageDescIllegalChars(
                    _msg.id.clone(),
                    _desc,
                ));
            }

            let _id_int = u32::from_str_radix(_msg.id.clone().trim_start_matches("0x"), 16)
                .unwrap_or_else(|_| panic!("Invalid CAN ID for message {}", _msg.desc));
            if !_msg.is_ext.unwrap_or(false) && _id_int > 0x7FF {
                _errors.push(CANSpecError::CanIdTooLarge(
                    _msg.desc.clone(),
                    _msg.id.clone(),
                ));
            }

            // Check encodable message key is a valid single topic segment
            if let Some(ref _key) = _msg.key
                && !is_valid_key(_key)
            {
                _errors.push(CANSpecError::KeyIllegalChars(
                    _msg.desc.clone(),
                    _key.clone(),
                ));
            }

            // Check encodable message has exactly one point (commands carry a single value)
            if let Some(ref _key) = _msg.key
                && _msg.points.len() != 1
            {
                _errors.push(CANSpecError::EncodablePointCount(
                    _msg.desc.clone(),
                    _key.clone(),
                    _msg.points.len(),
                ));
            }

            let mut _is_byte_aligned = true; // if the whole message has only byte aligned points
            let mut _contains_little_endians = false; // if the message contains any little endian points

            for (_i, _point) in _msg.points.iter().enumerate() {
                _bit_count += _point.size;
                let _parse = !matches!(_point.parse, Some(false));

                // Check Sim enum frequencies add to 1 (roughly, f32s are approximate)
                if let Some(Sim::SimDiscrete { options }) = &_point.sim {
                    let mut _sim_total: f32 = 0.0;
                    options.iter().for_each(|opt| {
                        _sim_total += opt[1];
                    });
                    if (_sim_total - 1.0).abs() > 0.00001 {
                        _errors.push(CANSpecError::PointSimEnumFrequencySum(
                            _i,
                            _msg.id.clone(),
                            _sim_total,
                        ));
                    }
                }
                // if we arent byte aligned
                if _point.size != 8 && _point.size != 16 && _point.size != 32 {
                    _is_byte_aligned = false;
                    if let Some(true) = _point.signed {
                        _errors.push(CANSpecError::PointSignedBitCount(
                            _i,
                            _msg.id.clone(),
                            _point.size,
                        ));
                    }
                }

                // Check that point size is at most 32 bits
                if _point.size > 32 && _parse {
                    _errors.push(CANSpecError::PointSizeOverMax(
                        _i,
                        _msg.id.clone(),
                        _point.size,
                    ));
                    continue;
                }

                if let Some(ref s) = _point.endianness {
                    // Check that small points don't specify endianness
                    if _point.size <= 8 {
                        _errors.push(CANSpecError::PointSmallSizeEndianness(
                            _i,
                            _msg.id.clone(),
                            _point.size,
                        ));
                    }
                    // Check little endian point bit count
                    else if s == "little" {
                        _contains_little_endians = true;
                        if _point.size != 8 && _point.size != 16 && _point.size != 32 {
                            _errors.push(CANSpecError::PointLittleEndianBitCount(
                                _i,
                                _msg.id.clone(),
                                _point.size,
                            ));
                        }
                    }
                }

                // Check IEEE754 f32 point bit count
                if let Some(true) = _point.ieee754_f32
                    && _point.size != 32
                {
                    _errors.push(CANSpecError::PointFloatBitCount(
                        _i,
                        _msg.id.clone(),
                        _point.size,
                    ));
                }

                // Check IEEE754 f32 point is not declared as an int
                if let Some(true) = _point.ieee754_f32
                    && matches!(_point.r#type.unwrap_or_default(), Type::Int)
                {
                    _errors.push(CANSpecError::PointFloatTypeInt(_i, _msg.id.clone()));
                }

                // Check int point does not use a formatter (formatters operate on floats)
                if _point.formatter.is_some()
                    && matches!(_point.r#type.unwrap_or_default(), Type::Int)
                {
                    _errors.push(CANSpecError::PointFormatterTypeInt(_i, _msg.id.clone()));
                }

                // Check int point default is a whole number within the point's range
                if let Some(_default) = _point.default
                    && matches!(_point.r#type.unwrap_or_default(), Type::Int)
                {
                    let (_min, _max) = int_point_range(_point);
                    if _default.fract() != 0.0 {
                        _errors.push(CANSpecError::PointIntDefaultNotWhole(
                            _i,
                            _msg.id.clone(),
                            _default,
                        ));
                    } else if _default < _min as f64 || _default > _max as f64 {
                        _errors.push(CANSpecError::PointIntDefaultOutOfRange(
                            _i,
                            _msg.id.clone(),
                            _default,
                            _min,
                            _max,
                        ));
                    }
                }

                // Check that a user isnt using the default value it is useless
                if _point.default.is_some() {
                    match _msg.bidir_mode {
                        BidirMode::Broadcast => (),
                        BidirMode::Oneshot => _errors.push(
                            CANSpecError::BidirDefaultValueButOneshot(_i, _msg.id.clone()),
                        ),
                    }
                }
            }

            for _field in _msg.fields {
                // Check that field doesn't reference any OoB points

                if _field.value == 0 || _field.value > _msg.points.len() {
                    _errors.push(CANSpecError::FieldValueOutOfBounds(
                        _field.name.clone(),
                        _field.value,
                        _msg.points.len(),
                    ));
                }

                // Check that field name doesn't reference any OoB points
                let _topic_format_value_indexes: Vec<usize> = _topic_regex_pattern
                    .captures_iter(&_field.name.clone())
                    .map(|cap| cap[1].parse::<usize>().unwrap())
                    .collect();
                for _value in _topic_format_value_indexes {
                    if _value == 0 || _value > _msg.points.len() {
                        _errors.push(CANSpecError::FieldInTopicValueOutOfBounds(
                            _field.name.clone(),
                            _value,
                            _msg.points.len(),
                        ));
                    }
                }

                if _topics.contains(&_field.name) {
                    _errors.push(CANSpecError::DuplicateTopicNames(
                        _field.name.clone(),
                        _msg.desc.clone(),
                    ));
                }

                // check topic contains valid chars
                if _field.name.chars().any(|c| "?#*.".contains(c)) {
                    _errors.push(CANSpecError::InvalidTopicName(_field.name.clone()));
                }

                // Check encodable messages follow `CMD_STATE/<key>/<field>`, and only they use `CMD_STATE/`
                match _msg.key {
                    Some(ref _key) if !follows_cmd_state_convention(_key, &_field.name) => {
                        _errors.push(CANSpecError::EncodableTopicConvention(
                            _msg.desc.clone(),
                            _key.clone(),
                            _field.name.clone(),
                        ));
                    }
                    None if is_cmd_state_topic(&_field.name) => {
                        _errors.push(CANSpecError::CmdStateTopicNotEncodable(
                            _msg.desc.clone(),
                            _field.name.clone(),
                        ));
                    }
                    _ => {}
                }

                _topics.insert(_field.name.clone());
            }

            // Check message total alfloatfloatignment
            if !_bit_count.is_multiple_of(8) || _bit_count == 0 {
                _errors.push(CANSpecError::MessageTotalByteMisalignment(
                    _msg.id.clone(),
                    _msg.desc.clone(),
                    _bit_count,
                ));
            }

            // check the little endian cannot be mixed with non-byte-alignment
            if !_is_byte_aligned && _contains_little_endians {
                // _errors.push(CANSpecError::MessageLittleEndianAndMisaligned(
                //     _msg.desc.clone(),
                // ))
                // TODO re-enable this check with the extra condition that this message has C GEN intended for it
            }
        }
        OdysseyMsg::Meta(_msg) => {
            for _field in _msg.fields {
                if _topics.contains(&_field.name) {
                    _errors.push(CANSpecError::DuplicateTopicNames(
                        _field.name.clone(),
                        _msg.desc.clone(),
                    ));
                }
                if is_cmd_state_topic(&_field.name) {
                    _errors.push(CANSpecError::CmdStateTopicNotEncodable(
                        _msg.desc.clone(),
                        _field.name.clone(),
                    ));
                }
                _topics.insert(_field.name.clone());
            }
        }
    }

    // Propagate
    if _errors.is_empty() {
        Ok(())
    } else {
        Err(_errors)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_state_convention() {
        assert!(follows_cmd_state_convention("MC", "CMD_STATE/MC/State"));
        assert!(follows_cmd_state_convention(
            "eFuse_MC",
            "CMD_STATE/eFuse_MC/A"
        ));
        assert!(follows_cmd_state_convention("Fan", "CMD_STATE/Fan/Duty{1}"));

        assert!(!follows_cmd_state_convention(
            "MC",
            "Calypso/Bidir/State/MC/A"
        ));
        assert!(!follows_cmd_state_convention("MC", "CMD_STATE/MC"));
        assert!(!follows_cmd_state_convention("MC", "CMD_STATE/MC/"));
        assert!(!follows_cmd_state_convention("MC", "CMD_STATE/MC/A/B"));
        assert!(!follows_cmd_state_convention("MC", "CMD_STATE/MCX/A"));
        assert!(!follows_cmd_state_convention("MC", "CMD_STATE/Other/A"));
        assert!(!follows_cmd_state_convention("MC", "CMD_STATEX/MC/A"));
        assert!(!follows_cmd_state_convention(
            "MC",
            "NER_DATA/CMD_STATE/MC/A"
        ));
    }

    #[test]
    fn cmd_state_namespace() {
        assert!(is_cmd_state_topic("CMD_STATE/MC/A"));
        assert!(!is_cmd_state_topic("CMD_STATEX/MC/A"));
        assert!(!is_cmd_state_topic("BMS/CMD_STATE/A"));
    }

    #[test]
    fn key_chars() {
        assert!(is_valid_key("eFuse_Dashboard"));
        assert!(!is_valid_key(""));
        assert!(!is_valid_key("eFuses/MC"));
        assert!(!is_valid_key("MC*"));
    }
}
