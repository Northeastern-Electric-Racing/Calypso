use crate::proto::{command_data, serverdata};

#[derive(Debug, Copy, Clone)]
pub enum ValueType {
    Int(i32),
    Float(f32),
}

impl std::fmt::Display for ValueType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValueType::Int(i) => write!(f, "{i}"),
            ValueType::Float(v) => write!(f, "{v}"),
        }
    }
}

impl From<ValueType> for serverdata::server_data::Data {
    fn from(value: ValueType) -> Self {
        match value {
            ValueType::Int(i) => serverdata::server_data::Data::ValI(i),
            ValueType::Float(f) => serverdata::server_data::Data::ValF(f),
        }
    }
}

impl From<command_data::command_data::Cmd> for ValueType {
    fn from(value: command_data::command_data::Cmd) -> Self {
        match value {
            command_data::command_data::Cmd::ValF(f) => ValueType::Float(f),
            command_data::command_data::Cmd::ValI(i) => ValueType::Int(i),
        }
    }
}

/**
 * Wrapper Class for Data coming off the car
 */
#[derive(Debug)]
pub struct DecodeData {
    pub value: ValueType,
    pub topic: String,
    pub unit: String,
}

/**
 * Implementation fo the `DecodeData` methods
 */
impl DecodeData {
    /**
     * Constructor
     * @param id: the id of the data
     * @param value: the value of the data
     * @param topic: the topic of the data
     */
    #[must_use]
    pub fn new(value: ValueType, topic: &str, unit: &str) -> Self {
        Self {
            value,
            topic: topic.to_string(),
            unit: unit.to_string(),
        }
    }
}

/**
 * Wrapper Class for data going into the car
 */
#[derive(Debug)]
pub struct EncodeData {
    pub value: Vec<u8>,
    pub id: u32,
    pub is_ext: bool,
}

/**
 * Implementation fo the `DecodeData` methods
 */
impl EncodeData {
    /**
     * Constructor
     * @param id: the id of the can message
     * @param value: the can message payload
     * @param `is_ext`: whether the can message is extended format ID
     */
    #[must_use]
    pub fn new(id: u32, value: Vec<u8>, is_ext: bool) -> Self {
        Self { value, id, is_ext }
    }
}

/**
 * Class to contain the data formatting functions
 * _d = a func to decode a value
 * _e = its counterpart to encode a value for sending on CAN line
 */
pub struct FormatData {}

impl FormatData {
    /* General divide function */
    #[must_use]
    pub fn divide_d(value: f32, divisor: f32) -> f32 {
        value / divisor
    }
    #[must_use]
    pub fn divide_e(value: f32, multiplicand: f32) -> f32 {
        value * multiplicand
    }

    /* Energy meter temperature is (degC = raw * 0.5) according to datasheet */
    #[must_use]
    pub fn temperature_d(value: f32, _divisor: f32) -> f32 {
        value * 0.5
    }
    #[must_use]
    pub fn temperature_e(value: f32, _multiplicand: f32) -> f32 {
        value * 2.0
    }

    /* Energy meter temperature indices are determined by multiplexor signal */
    #[must_use]
    pub fn multiply_d(value: f32, multiplicand: f32) -> f32 {
        value * multiplicand
    }
    #[must_use]
    pub fn multiply_e(value: f32, divisor: f32) -> f32 {
        value / divisor
    }
}
