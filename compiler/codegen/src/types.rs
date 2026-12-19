//! Type/value mapping helpers used by instruction emission.

use std::collections::HashMap;
use std::fmt::Write;

use navascript_ir::{Instruction, IrFunction, IrType, Value, ValueId};

use super::CodegenError;

pub(super) fn slot_suffix(ty: &IrType) -> &'static str {
    match ty {
        IrType::Number => "f64",
        IrType::BigInt => "i64",
        IrType::Boolean => "bool",
        _ => "ptr",
    }
}

pub(super) fn index_arg(
    value: &Value,
    types: &HashMap<ValueId, IrType>,
    out: &mut String,
) -> Result<String, CodegenError> {
    match value {
        // `as i64` saturates out-of-range magnitudes; reject them here so a
        // literal like `1e30` is a compile error, not a silent clamp. The
        // bounds mirror `navascript_number_index` in the runtime.
        Value::Number(index)
            if index.is_finite()
                && index.fract() == 0.0
                && *index >= -9223372036854775808.0
                && *index < 9223372036854775808.0 =>
        {
            Ok(format!("{}", *index as i64))
        }
        Value::Number(_) => Err(CodegenError {
            message: "array/string index must be an integer".to_owned(),
        }),
        Value::Local(id) | Value::Param(id) => match types.get(id) {
            Some(IrType::Number) => {
                let temp = format!("idx{}", out.len());
                let _ = writeln!(
                    out,
                    "  %{temp} = call i64 @navascript_number_index(double {})",
                    backend_value(value)
                );
                Ok(format!("%{temp}"))
            }
            Some(IrType::Boolean) => Err(CodegenError {
                message: "array/string index must be an integer".to_owned(),
            }),
            _ => Ok(backend_value(value)),
        },
        _ => Err(CodegenError {
            message: "unsupported array/string index".to_owned(),
        }),
    }
}

/// Field layout of a closure object: code pointer first, then captures.
/// Shared by field-name collection and closure allocation so the two cannot
/// disagree about slot indices.
pub(super) fn closure_fields(
    fn_ty: &IrType,
    captures: &[(String, IrType, Value)],
) -> Vec<(String, IrType)> {
    let mut fields = vec![("__code".to_owned(), fn_ty.clone())];
    fields.extend(
        captures
            .iter()
            .map(|(name, ty, _)| (name.clone(), ty.clone())),
    );
    fields
}

pub(super) fn bool_to_i32(value: &str, out: &mut String) -> String {
    let bool_temp = format!("bool{}", out.len());
    let int_temp = format!("int{}", out.len() + 1);
    let _ = writeln!(out, "  %{bool_temp} = add i1 {value}, false");
    let _ = writeln!(out, "  %{int_temp} = select i1 %{bool_temp}, i32 1, i32 0");
    format!("%{int_temp}")
}

pub(super) fn require_type(
    actual: &IrType,
    expected: IrType,
    context: &str,
) -> Result<(), CodegenError> {
    if *actual != expected {
        return Err(CodegenError {
            message: format!(
                "{context} requires '{}', found '{}'",
                expected.display(),
                actual.display()
            ),
        });
    }
    Ok(())
}

/// Whether values of this type are traced heap or literal references. The
/// primitive scalar types are never recorded in GC root frames.
pub(super) fn is_gc_pointer(ty: &IrType) -> bool {
    matches!(
        ty,
        IrType::String
            | IrType::Array(_)
            | IrType::Object(_)
            | IrType::Function { .. }
            | IrType::Dynamic
            | IrType::Undefined
    )
}

/// Compact static description of a value's runtime layout, read by the
/// `console.log` printer: `n` number, `g` bigint, `b` boolean, `s` string,
/// `f` function, `?` tagged dynamic value, `a<elem>` array and
/// `o<count>:<field>...` object (field names come from the object header).
/// Returns `None` for types the printer cannot describe.
pub(super) fn type_descriptor(ty: &IrType) -> Option<String> {
    match ty {
        IrType::Number => Some("n".to_owned()),
        IrType::BigInt => Some("g".to_owned()),
        IrType::Boolean => Some("b".to_owned()),
        IrType::String => Some("s".to_owned()),
        IrType::Function { .. } => Some("f".to_owned()),
        IrType::Undefined => Some("u".to_owned()),
        IrType::Dynamic => Some("?".to_owned()),
        IrType::Array(element) => Some(format!("a{}", type_descriptor(element)?)),
        IrType::Object(fields) => {
            let mut descriptor = format!("o{}:", fields.len());
            for (_, field_ty) in fields {
                descriptor.push_str(&type_descriptor(field_ty)?);
            }
            Some(descriptor)
        }
        IrType::Void | IrType::Opaque => None,
    }
}

pub(super) fn backend_type(ty: &IrType) -> Result<String, String> {
    match ty {
        IrType::Number => Ok("double".to_owned()),
        IrType::BigInt => Ok("i64".to_owned()),
        IrType::Boolean => Ok("i1".to_owned()),
        IrType::Void => Ok("void".to_owned()),
        IrType::Dynamic | IrType::Undefined => Ok("ptr".to_owned()),
        IrType::String | IrType::Array(_) | IrType::Object(_) | IrType::Function { .. } => {
            Ok("ptr".to_owned())
        }
        IrType::Opaque => Err("cannot lower an opaque type to the backend".to_owned()),
    }
}

/// Backend floating-point literals require a decimal point. The default
/// formatting of a float is exponent-only for small or large magnitudes
/// (`1e-7`), which parses as an integer and is rejected; non-finite values
/// are emitted as their exact floating-point bit patterns.
fn float_literal(value: f64) -> String {
    if value.is_nan() {
        return "0x7FF8000000000000".to_owned();
    }
    if value.is_infinite() {
        return if value.is_sign_negative() {
            "0xFFF0000000000000".to_owned()
        } else {
            "0x7FF0000000000000".to_owned()
        };
    }
    let mut text = format!("{value:?}");
    match text.find(['e', 'E']) {
        Some(position) if !text[..position].contains('.') => {
            text.insert_str(position, ".0");
        }
        None if !text.contains('.') => text.push_str(".0"),
        _ => {}
    }
    text
}

pub(super) fn backend_value(value: &Value) -> String {
    match value {
        Value::Param(index) => format!("%p{index}"),
        Value::Local(index) => format!("%v{index}"),
        Value::Number(value) => float_literal(*value),
        Value::BigInt(value) => format!("{value}"),
        Value::Bool(value) => value.to_string(),
        Value::String(id) => format!("@g{id}"),
        Value::Function { name, .. } => format!("@{}", super::module::function_symbol(name)),
        Value::Null | Value::Undefined => "null".to_owned(),
    }
}

pub(super) fn value_type(value: &Value, types: &HashMap<ValueId, IrType>) -> IrType {
    match value {
        Value::Number(_) => IrType::Number,
        Value::BigInt(_) => IrType::BigInt,
        Value::Bool(_) => IrType::Boolean,
        Value::String(_) | Value::Null => IrType::String,
        Value::Undefined => IrType::Undefined,
        Value::Function { ty, .. } => (**ty).clone(),
        Value::Local(index) | Value::Param(index) => {
            types.get(index).cloned().unwrap_or(IrType::Opaque)
        }
    }
}

pub(super) fn value_types(function: &IrFunction) -> HashMap<ValueId, IrType> {
    let mut types = HashMap::new();
    for (index, param) in function.params.iter().enumerate() {
        types.insert(index as ValueId, param.ty.clone());
    }
    for block in &function.blocks {
        for instruction in &block.instructions {
            let call_result = match instruction {
                Instruction::Call { result, .. } | Instruction::CallIndirect { result, .. } => {
                    *result
                }
                _ => None,
            };
            if let Some(result) = call_result {
                types.insert(result, instruction.result_type());
                continue;
            }
            let result = match instruction {
                Instruction::Load { result, .. }
                | Instruction::Binary { result, .. }
                | Instruction::Unary { result, .. }
                | Instruction::BigIntBinary { result, .. }
                | Instruction::IsNull { result, .. }
                | Instruction::ToBool { result, .. }
                | Instruction::StringConcat { result, .. }
                | Instruction::NumberToString { result, .. }
                | Instruction::StringEquals { result, .. }
                | Instruction::StringLength { result, .. }
                | Instruction::StringCharAt { result, .. }
                | Instruction::ArrayNew { result, .. }
                | Instruction::ArrayGet { result, .. }
                | Instruction::ArrayLength { result, .. }
                | Instruction::ObjectNew { result, .. }
                | Instruction::ClosureNew { result, .. }
                | Instruction::ObjectGet { result, .. } => Some(result),
                _ => None,
            };
            if let Some(result) = result {
                types.insert(*result, instruction.result_type());
            }
        }
    }
    types
}
