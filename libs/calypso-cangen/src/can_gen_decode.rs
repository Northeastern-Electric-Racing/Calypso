use definition_rs::Type;
use definition_rs::{CANMsg, CANPoint, NetField};
use proc_macro2::Literal;
use proc_macro2::TokenStream as ProcMacro2TokenStream;
use quote::{format_ident, quote};
use regex::Regex;

/**
 *  Function to generate decoder function for a `CANMsg`
 */
pub fn gen_decoder_fn(msg: &mut CANMsg) -> ProcMacro2TokenStream {
    let fn_name = format_ident!(
        "decode_{}",
        msg.desc.clone().to_lowercase().replace(' ', "_")
    );
    let min_size: usize = msg.points.iter().map(|point| point.size).sum::<usize>() / 8;
    let result_len: usize = msg
        .fields
        .iter()
        .filter(|field| msg.points[field.value - 1].parse.unwrap_or(true))
        .count();
    // Generate local variables for each CANPoint in the Message
    let point_decoders = msg
        .points
        .iter_mut()
        .enumerate()
        .map(|(i, point)| gen_decoder_point(i, point))
        .collect::<Vec<ProcMacro2TokenStream>>()
        .into_iter()
        .fold(ProcMacro2TokenStream::new(), |mut acc, ts| {
            acc.extend(ts);
            acc
        });
    // Push DecodeData structs to result for each NetField in the message
    let field_decoders = msg
        .fields
        .iter_mut()
        .map(|field| gen_decoder_field(field, &mut msg.points))
        .collect::<Vec<ProcMacro2TokenStream>>()
        .into_iter()
        .fold(ProcMacro2TokenStream::new(), |mut acc, ts| {
            acc.extend(ts);
            acc
        });

    quote! {
        pub fn #fn_name(data: &[u8]) -> Vec<DecodeData> {
            if data.len() < #min_size { return vec![]; }
            let mut reader = BitReader::endian(Cursor::new(&data), BigEndian);
            let mut result: Vec<DecodeData> = Vec::with_capacity(#result_len);
            #point_decoders
            #field_decoders
            result
        }
    }
}

/**
 *  Function to generate `DecodeData` struct for decoding a `NetField`
 */
fn gen_decoder_field(field: &mut NetField, points: &mut [CANPoint]) -> ProcMacro2TokenStream {
    // Skip fields whose point is not parsed
    if !points[field.value - 1].parse.unwrap_or(true) {
        return quote! {};
    }

    let unit = field.unit.clone();

    // The point carrying this field's value
    let value = format_ident!("point_{}", field.value);

    // In-topic name handling
    // Use regex to parse point indices from field name
    let topic_regex_pattern = Regex::new(r"\{(\d+)\}").unwrap(); // Basically, digits enclosed in braces
    let topic_format_value_indexes: Vec<usize> = topic_regex_pattern
        .captures_iter(&field.name.clone())
        .map(|cap| cap[1].parse::<usize>().unwrap())
        .collect();
    // Generate comma-separated list of points for runtime format!() call
    let topic_format_values = topic_format_value_indexes
        .iter()
        .map(|value| {
            if points[value - 1].parse.unwrap_or(true) {
                let val_point = format_ident!("point_{}", value);
                quote! { #val_point, }
            } else {
                quote! {}
            }
        })
        .collect::<Vec<ProcMacro2TokenStream>>()
        .into_iter()
        .fold(ProcMacro2TokenStream::new(), |mut acc, ts| {
            acc.extend(ts);
            acc
        });
    // This converts the topic name from JSON spec into a suitable input for format!()
    // i.e. "Hello/{8}/World/{9}/" -> "Hello/{0}/World{1}/"
    let mut topic_format_string = field.name.clone();
    for (i, val) in topic_format_value_indexes.iter().enumerate() {
        let pattern = format!("{{{val}}}");
        let replacement = format!("{{{i}}}");
        topic_format_string = topic_format_string.replace(&pattern, &replacement);
    }
    let topic = quote! {
        &format!(#topic_format_string, #topic_format_values)
    };

    quote! {
        result.push(
            DecodeData::new(#value,
                #topic,
                #unit)
        );
    }
}

/**
 *  Function to generate formatted reader line for decoding a `CANPoint`
 *  i.e. `let point_X = ...;`, where X is index
 */
fn gen_decoder_point(index: usize, point: &mut CANPoint) -> ProcMacro2TokenStream {
    let size_literal = Literal::usize_unsuffixed(point.size);

    // If parse exists and is false, then skip this point
    if let Some(false) = point.parse {
        return quote! {
            reader.skip(#size_literal).unwrap();
        };
    }
    // Otherwise, parse this point as normal (default behavior)
    let point_name = format_ident!("point_{}", index + 1);

    // If this point is an IEEE754 f32, always read it as a u32, and transmute to f32 later
    let read_type = match point.ieee754_f32 {
        Some(true) => quote! { u32 },
        _ => match point.signed {
            Some(true) => match point.size {
                0..=8 => quote! { i8 },
                9..=16 => quote! { i16 },
                _ => quote! { i32 },
            },
            _ => match point.size {
                0..=8 => quote! { u8 },
                9..=16 => quote! { u16 },
                _ => quote! { u32 },
            },
        },
    };

    // Endianness and signedness affect which read to use
    let read_func = match point.endianness {
        Some(ref s) if s == "little" => {
            quote! {
                reader.read_as_to::<LittleEndian, #read_type>().unwrap()
            }
        }
        _ => match point.signed {
            Some(true) if point.ieee754_f32.is_none() => {
                quote! { reader.read_signed::<#size_literal, i32>().unwrap() }
            }
            _ => quote! { reader.read_unsigned::<#size_literal, u32>().unwrap() },
        },
    };

    // Transmute if point is IEEE754 f32, else convert
    if let Some(true) = point.ieee754_f32 {
        if let Some(formatter) = &point.formatter {
            let format_prefix = format_ident!("{}_d", formatter.key);
            let arg = formatter.arg;
            quote! { let #point_name = ValueType::Float( FormatData::#format_prefix (f32::from_bits(#read_func), #arg)); }
        } else {
            quote! { let #point_name = ValueType::Float( f32::from_bits(#read_func)); }
        }
    } else if let Some(format) = &point.formatter {
        let format_prefix = format_ident!("{}_d", format.key);
        let arg = format.arg;
        quote! { let #point_name = ValueType::Float( FormatData::#format_prefix (#read_func as f32, #arg)); }
    } else {
        match point.r#type.unwrap_or_default() {
            Type::Float => quote! { let #point_name = ValueType::Float(#read_func as f32); },
            Type::Int => {
                // Only an unsigned 32 bit point can exceed i32, so saturate it to i32::MAX
                if point.signed != Some(true) && point.size == 32 {
                    let point_label = point
                        .name
                        .clone()
                        .unwrap_or_else(|| format!("#{}", index + 1));
                    quote! {
                        let #point_name = ValueType::Int({
                            let raw = #read_func;
                            i32::try_from(raw).unwrap_or_else(|_| {
                                ::tracing::warn!(
                                    "Saturating unsigned 32 bit point {} value {} to i32::MAX",
                                    #point_label,
                                    raw
                                );
                                i32::MAX
                            })
                        });
                    }
                } else {
                    quote! { let #point_name = ValueType::Int(#read_func as i32); }
                }
            }
        }
    }
}
