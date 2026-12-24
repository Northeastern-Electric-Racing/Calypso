use crate::validate::int_point_range;
use definition_rs::Type;
use definition_rs::{CANMsg, CANPoint};
use proc_macro2::Literal;
use proc_macro2::TokenStream as ProcMacro2TokenStream;
use quote::{format_ident, quote};

/**
 *  Function to generate encoder function for `CANMsg`
 *  Generates nothing if the `CANMsg` is not Encodable (i.e. no key)
 */
pub fn gen_encoder_fn(msg: &mut CANMsg) -> ProcMacro2TokenStream {
    match &msg.key {
        Some(_key) => {
            let first_pt = msg.points.first().unwrap();

            let ts = gen_encoder_point(first_pt);
            let fn_name = format_ident!(
                "encode_{}",
                msg.desc.clone().to_lowercase().replace(' ', "_")
            );
            let id_int = u32::from_str_radix(msg.id.clone().trim_start_matches("0x"), 16).unwrap();
            let ext_ident = msg.is_ext.unwrap_or(false);
            quote! {
                pub fn #fn_name(data: Option<ValueType>) -> Option<EncodeData> {
                    let mut writer = BitWriter::endian(Vec::new(), BigEndian);
                    #ts
                    Some(EncodeData {
                        value: writer.into_writer(),
                        id: #id_int,
                        is_ext: #ext_ident,
                    })
                }
            }
        }
        None => {
            quote! {}
        }
    }
}

/**
 *  Function to generate encoder line for `CANPoint`
 */
fn gen_encoder_point(point: &CANPoint) -> ProcMacro2TokenStream {
    let size_literal = Literal::usize_unsuffixed(point.size);
    let write_type = match point.signed {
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
    };
    let default_value: f64 = point.default.unwrap_or(0f64);

    // Extract the command value, rejecting (returning None) a value of the wrong type
    let float_final = match point.r#type.unwrap_or_default() {
        Type::Float => {
            let def_value_f32 = default_value as f32;
            let extract = quote! {
                let value: f32 = match data {
                    None => #def_value_f32,
                    Some(ValueType::Float(f)) => f,
                    Some(ValueType::Int(_)) => return None,
                };
            };
            if let Some(formatter) = &point.formatter {
                let id = format_ident!("{}_e", formatter.key);
                let arg = formatter.arg;
                quote! {{ #extract FormatData::#id(value, #arg) }}
            } else {
                quote! {{ #extract value }}
            }
        }
        Type::Int => {
            let (min, max) = int_point_range(point);
            let def_value_i32 = default_value as i32;
            let min_i32 = min as i32;
            let max_i32 = max as i32;
            quote! {{
                let value: i32 = match data {
                    None => #def_value_i32,
                    // Reject values the point cannot hold rather than wrapping/truncating
                    Some(ValueType::Int(i)) if (#min_i32..=#max_i32).contains(&i) => i,
                    Some(_) => return None,
                };
                value
            }}
        }
    };

    let write_line = match point.endianness {
        // Little endian
        Some(ref s) if s == "little" => {
            quote! {
                writer.write_as_from::<LittleEndian, #write_type>(#float_final as #write_type).unwrap();
            }
        }
        // Big endian (default)
        _ => {
            match point.signed {
                // Signed
                Some(true) => {
                    quote! {
                        writer.write_signed::<#size_literal, #write_type>(#float_final as #write_type).unwrap();
                    }
                }
                // Unsigned (default)
                _ => {
                    quote! {
                        writer.write_unsigned::<#size_literal, #write_type>(#float_final as #write_type).unwrap();
                    }
                }
            }
        }
    };
    quote! {
        #write_line
    }
}
