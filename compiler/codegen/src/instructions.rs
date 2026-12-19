//! Instruction-level backend IR emission.

use std::collections::HashMap;
use std::fmt::Write;

use navascript_ir::{BinaryOp, Instruction, IrType, UnaryOp, Value, ValueId};

use super::CodegenError;
use super::module::{ModuleGlobals, function_symbol};
use super::runtime::{encode_closure_flags, encode_field_names, encode_pointer_flags};
use super::types::{
    backend_type, backend_value, bool_to_i32, closure_fields, index_arg, is_gc_pointer,
    require_type, slot_suffix, type_descriptor, value_type,
};

pub(super) fn emit_instruction(
    instruction: &Instruction,
    types: &HashMap<ValueId, IrType>,
    globals: &ModuleGlobals,
    out: &mut String,
) -> Result<(), CodegenError> {
    match instruction {
        Instruction::Alloc { slot, ty } => {
            let backend = backend_type(ty).map_err(|message| CodegenError { message })?;
            let _ = writeln!(out, "  %s{slot} = alloca {backend}");
        }
        Instruction::Store { slot, ty, value } => {
            let backend = backend_type(ty).map_err(|message| CodegenError { message })?;
            let _ = writeln!(
                out,
                "  store {backend} {}, ptr %s{slot}",
                backend_value(value)
            );
        }
        Instruction::Load { result, slot, ty } => {
            let backend = backend_type(ty).map_err(|message| CodegenError { message })?;
            let _ = writeln!(out, "  %v{result} = load {backend}, ptr %s{slot}");
        }
        Instruction::Binary {
            result,
            op,
            lhs,
            rhs,
        } => {
            let lhs_ty = value_type(lhs, types);
            let rhs_ty = value_type(rhs, types);
            let lhs = backend_value(lhs);
            let rhs = backend_value(rhs);
            let line = match op {
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Mod => {
                    require_type(&lhs_ty, IrType::Number, "arithmetic")?;
                    require_type(&rhs_ty, IrType::Number, "arithmetic")?;
                    let name = match op {
                        BinaryOp::Add => "fadd",
                        BinaryOp::Sub => "fsub",
                        BinaryOp::Mul => "fmul",
                        BinaryOp::Div => "fdiv",
                        _ => "frem",
                    };
                    format!("{name} double {lhs}, {rhs}")
                }
                BinaryOp::Pow => {
                    require_type(&lhs_ty, IrType::Number, "exponentiation")?;
                    require_type(&rhs_ty, IrType::Number, "exponentiation")?;
                    format!("call double @navascript_math_pow(double {lhs}, double {rhs})")
                }
                BinaryOp::Eq | BinaryOp::Ne => {
                    if lhs_ty == IrType::Boolean {
                        require_type(&rhs_ty, IrType::Boolean, "comparison")?;
                        let name = if *op == BinaryOp::Eq { "eq" } else { "ne" };
                        format!("icmp {name} i1 {lhs}, {rhs}")
                    } else if matches!(
                        lhs_ty,
                        IrType::String
                            | IrType::Array(_)
                            | IrType::Object(_)
                            | IrType::Function { .. }
                            | IrType::Undefined
                    ) && matches!(
                        rhs_ty,
                        IrType::String
                            | IrType::Array(_)
                            | IrType::Object(_)
                            | IrType::Function { .. }
                            | IrType::Undefined
                    ) {
                        // Reference identity (`===` on objects/arrays, and
                        // switch tests): pointer comparison.
                        let name = if *op == BinaryOp::Eq { "eq" } else { "ne" };
                        format!("icmp {name} ptr {lhs}, {rhs}")
                    } else {
                        require_type(&lhs_ty, IrType::Number, "comparison")?;
                        require_type(&rhs_ty, IrType::Number, "comparison")?;
                        let name = if *op == BinaryOp::Eq { "oeq" } else { "one" };
                        format!("fcmp {name} double {lhs}, {rhs}")
                    }
                }
                BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                    require_type(&lhs_ty, IrType::Number, "ordering comparison")?;
                    require_type(&rhs_ty, IrType::Number, "ordering comparison")?;
                    let name = match op {
                        BinaryOp::Lt => "olt",
                        BinaryOp::Le => "ole",
                        BinaryOp::Gt => "ogt",
                        _ => "oge",
                    };
                    format!("fcmp {name} double {lhs}, {rhs}")
                }
                BinaryOp::And | BinaryOp::Or => {
                    require_type(&lhs_ty, IrType::Boolean, "logical operator")?;
                    require_type(&rhs_ty, IrType::Boolean, "logical operator")?;
                    let name = if *op == BinaryOp::And { "and" } else { "or" };
                    format!("{name} i1 {lhs}, {rhs}")
                }
            };
            let _ = writeln!(out, "  %v{result} = {line}");
        }
        Instruction::Unary {
            result,
            op,
            operand,
        } => {
            let operand = backend_value(operand);
            let line = match op {
                UnaryOp::Neg => format!("fneg double {operand}"),
                UnaryOp::NegBigInt => format!("sub i64 0, {operand}"),
                UnaryOp::Not => format!("xor i1 {operand}, true"),
            };
            let _ = writeln!(out, "  %v{result} = {line}");
        }
        Instruction::BigIntBinary {
            result,
            op,
            lhs,
            rhs,
        } => {
            let lhs = backend_value(lhs);
            let rhs = backend_value(rhs);
            let line = match op {
                BinaryOp::Add => format!("add i64 {lhs}, {rhs}"),
                BinaryOp::Sub => format!("sub i64 {lhs}, {rhs}"),
                BinaryOp::Mul => format!("mul i64 {lhs}, {rhs}"),
                // Runtime helpers check division by zero and negative exponents.
                BinaryOp::Div => format!("call i64 @navascript_bigint_div(i64 {lhs}, i64 {rhs})"),
                BinaryOp::Mod => format!("call i64 @navascript_bigint_mod(i64 {lhs}, i64 {rhs})"),
                BinaryOp::Pow => format!("call i64 @navascript_bigint_pow(i64 {lhs}, i64 {rhs})"),
                BinaryOp::Eq => format!("icmp eq i64 {lhs}, {rhs}"),
                BinaryOp::Ne => format!("icmp ne i64 {lhs}, {rhs}"),
                BinaryOp::Lt => format!("icmp slt i64 {lhs}, {rhs}"),
                BinaryOp::Le => format!("icmp sle i64 {lhs}, {rhs}"),
                BinaryOp::Gt => format!("icmp sgt i64 {lhs}, {rhs}"),
                BinaryOp::Ge => format!("icmp sge i64 {lhs}, {rhs}"),
                BinaryOp::And | BinaryOp::Or => {
                    return Err(CodegenError {
                        message: "bigint logical operators are not supported".to_owned(),
                    });
                }
            };
            let _ = writeln!(out, "  %v{result} = {line}");
        }
        Instruction::IsNull { result, value } => {
            let _ = writeln!(
                out,
                "  %v{result} = icmp eq ptr {}, null",
                backend_value(value)
            );
        }
        Instruction::ToBool { result, value } => {
            let ty = value_type(value, types);
            if ty == IrType::Dynamic {
                // Tagged values need the runtime to inspect the tag: numbers,
                // strings, bigints and null are falsy by content, references
                // are always truthy.
                let raw = format!("truthy{result}");
                let _ = writeln!(
                    out,
                    "  %{raw} = call i32 @navascript_truthy(ptr {})",
                    backend_value(value)
                );
                let _ = writeln!(out, "  %v{result} = icmp ne i32 %{raw}, 0");
                return Ok(());
            }
            let line = match value {
                Value::Bool(_) => format!("copy i1 {}", backend_value(value)),
                Value::Number(_) => {
                    format!("fcmp one double {}, 0.0", backend_value(value))
                }
                Value::BigInt(_) => format!("icmp ne i64 {}, 0", backend_value(value)),
                _ => match ty {
                    IrType::Boolean => format!("copy i1 {}", backend_value(value)),
                    IrType::Number => {
                        format!("fcmp one double {}, 0.0", backend_value(value))
                    }
                    IrType::BigInt => format!("icmp ne i64 {}, 0", backend_value(value)),
                    IrType::String => {
                        let raw = format!("strtruthy{result}");
                        let _ = writeln!(
                            out,
                            "  %{raw} = call i32 @navascript_string_truthy(ptr {})",
                            backend_value(value)
                        );
                        format!("icmp ne i32 %{raw}, 0")
                    }
                    IrType::Array(_) | IrType::Object(_) | IrType::Function { .. } => {
                        format!("icmp ne ptr {}, null", backend_value(value))
                    }
                    // `undefined` is falsy, like `null`.
                    IrType::Undefined => "copy i1 false".to_owned(),
                    _ => {
                        return Err(CodegenError {
                            message: format!(
                                "cannot convert value to bool in the native backend: {value:?}"
                            ),
                        });
                    }
                },
            };
            if let Some(rest) = line.strip_prefix("copy i1 ") {
                let _ = writeln!(out, "  %v{result} = add i1 {rest}, false");
            } else {
                let _ = writeln!(out, "  %v{result} = {line}");
            }
        }
        Instruction::Call {
            result,
            result_ty,
            callee,
            args,
        } => {
            let arg_tys: Vec<IrType> = args.iter().map(|arg| value_type(arg, types)).collect();
            // JSON.stringify serializes through the same descriptor-driven
            // printer (JSON sink) for every argument type.
            if callee == "json_stringify" {
                if let (Some(arg), Some(ty), Some(result)) = (args.first(), arg_tys.first(), result)
                {
                    let descriptor = type_descriptor(ty).ok_or_else(|| CodegenError {
                        message: format!("cannot describe '{}' for JSON.stringify", ty.display()),
                    })?;
                    let symbol =
                        globals
                            .descriptors
                            .get(&descriptor)
                            .ok_or_else(|| CodegenError {
                                message: "missing JSON.stringify descriptor global".to_owned(),
                            })?;
                    let _ = writeln!(
                        out,
                        "  %v{result} = call ptr @navascript_json_stringify(ptr {}, ptr {symbol})",
                        backend_value(arg)
                    );
                    return Ok(());
                }
            }
            // Aggregates and tagged values print through the descriptor-driven
            // runtime printer; the primitive overloads below stay for scalars.
            if callee == "console.log" || callee == "console.error" {
                if let (Some(arg), Some(ty)) = (args.first(), arg_tys.first()) {
                    if matches!(
                        ty,
                        IrType::Array(_)
                            | IrType::Object(_)
                            | IrType::Function { .. }
                            | IrType::Dynamic
                            | IrType::Undefined
                    ) {
                        let descriptor = type_descriptor(ty).ok_or_else(|| CodegenError {
                            message: format!("cannot describe '{}' for {callee}", ty.display()),
                        })?;
                        let symbol =
                            globals
                                .descriptors
                                .get(&descriptor)
                                .ok_or_else(|| CodegenError {
                                    message: format!("missing {callee} descriptor global"),
                                })?;
                        let value_fn = if callee == "console.error" {
                            "navascript_console_error_value"
                        } else {
                            "navascript_console_log_value"
                        };
                        let _ = writeln!(
                            out,
                            "  call void @{value_fn}(ptr {}, ptr {symbol})",
                            backend_value(arg)
                        );
                        return Ok(());
                    }
                }
            }
            // The C runtime takes `int` for booleans, so widen the i1 argument
            // at the call boundary instead of emitting an ill-typed backend call.
            let widen_bool = matches!(
                callee.as_str(),
                "console.log"
                    | "console.error"
                    | "to_any_bool"
                    | "assert"
                    | "bool_to_string"
                    | "bool_to_number"
                    | "array_includes_bool"
                    | "array_index_of_bool"
                    | "array_push_bool"
            ) && arg_tys.first().is_some_and(|ty| *ty == IrType::Boolean);
            let args = args
                .iter()
                .zip(&arg_tys)
                .map(|(arg, ty)| {
                    if widen_bool && *ty == IrType::Boolean {
                        let temp = format!("boolarg{}", out.len());
                        let _ = writeln!(out, "  %{temp} = zext i1 {} to i32", backend_value(arg));
                        return Ok(format!("i32 %{temp}"));
                    }
                    let backend_ty =
                        backend_type(ty).map_err(|message| CodegenError { message })?;
                    Ok(format!("{backend_ty} {}", backend_value(arg)))
                })
                .collect::<Result<Vec<_>, CodegenError>>()?
                .join(", ");
            let (name, ret) = if callee == "console.log" || callee == "console.error" {
                let prefix = if callee == "console.error" {
                    "navascript_console_error_"
                } else {
                    "navascript_console_log_"
                };
                let arg_ty = arg_tys.first().cloned();
                let suffix = match arg_ty {
                    Some(IrType::Boolean) => "bool",
                    Some(IrType::String) | Some(IrType::Array(_)) | Some(IrType::Object(_)) => {
                        "str"
                    }
                    Some(IrType::Number) => "f64",
                    None => {
                        return Err(CodegenError {
                            message: format!("{callee} requires one argument"),
                        });
                    }
                    Some(IrType::BigInt) => "i64",
                    Some(other) => {
                        return Err(CodegenError {
                            message: format!("{callee} does not support '{}' yet", other.display()),
                        });
                    }
                };
                (format!("{prefix}{suffix}"), "void".to_owned())
            } else {
                let symbol = match callee.as_str() {
                    "range" => "navascript_array_range".to_owned(),
                    "get_env" => "navascript_get_env".to_owned(),
                    "date_now" => "navascript_date_now".to_owned(),
                    "math_random" => "navascript_math_random".to_owned(),
                    "gc_is_array" => "navascript_gc_is_array".to_owned(),
                    "bigint_to_string" => "navascript_bigint_to_string".to_owned(),
                    "bool_to_string" => "navascript_bool_to_string".to_owned(),
                    "bool_to_number" => "navascript_bool_to_number".to_owned(),
                    "bigint_to_number" => "navascript_bigint_to_number".to_owned(),
                    "dynamic_to_string" => "navascript_dynamic_to_string".to_owned(),
                    "dynamic_to_number" => "navascript_dynamic_to_number".to_owned(),
                    "str_from_codes" => "navascript_str_from_codes".to_owned(),
                    "parseInt" => "navascript_parse_int".to_owned(),
                    "parseFloat" => "navascript_parse_float".to_owned(),
                    "isNaN" => "navascript_is_nan".to_owned(),
                    "isFinite" => "navascript_is_finite".to_owned(),
                    "json_parse" => "navascript_json_parse".to_owned(),
                    "Math.abs" => "navascript_math_abs".to_owned(),
                    "Math.floor" => "navascript_math_floor".to_owned(),
                    "Math.ceil" => "navascript_math_ceil".to_owned(),
                    "Math.sqrt" => "navascript_math_sqrt".to_owned(),
                    "Math.pow" => "navascript_math_pow".to_owned(),
                    "Math.round" => "navascript_math_round".to_owned(),
                    "math_max" => "navascript_math_max".to_owned(),
                    "math_min" => "navascript_math_min".to_owned(),
                    "to_any_number" => "navascript_box_number".to_owned(),
                    "to_any_bigint" => "navascript_box_bigint".to_owned(),
                    "to_any_bool" => "navascript_box_bool".to_owned(),
                    "to_any_string" => "navascript_box_string".to_owned(),
                    "to_any_ref" => "navascript_box_ref".to_owned(),
                    "to_any_undefined" => "navascript_box_undefined".to_owned(),
                    "to_any_null" => "navascript_box_null".to_owned(),
                    _ => function_symbol(callee),
                };
                (
                    symbol,
                    backend_type(result_ty).map_err(|message| CodegenError { message })?,
                )
            };
            // `as_bool` and `dynamic_equals` follow the C i32 ABI but the
            // checker expects an i1; truncate the returned word at the boundary.
            let truncates = matches!(
                name.as_str(),
                "navascript_as_bool"
                    | "navascript_dynamic_equals"
                    | "navascript_is_nan"
                    | "navascript_is_finite"
                    | "navascript_str_includes"
                    | "navascript_str_starts_with"
                    | "navascript_str_ends_with"
                    | "navascript_array_includes_f64"
                    | "navascript_array_includes_i64"
                    | "navascript_array_includes_bool"
                    | "navascript_array_includes_ptr"
                    | "navascript_array_includes_str"
                    | "navascript_gc_is_array"
            );
            let call_ret = if truncates { "i32" } else { &ret };
            match result {
                Some(result) => {
                    if truncates {
                        let _ = writeln!(out, "  %raw{result} = call i32 @{name}({args})");
                        let _ = writeln!(out, "  %v{result} = trunc i32 %raw{result} to i1");
                    } else {
                        let _ = writeln!(out, "  %v{result} = call {call_ret} @{name}({args})");
                    }
                }
                None => {
                    let _ = writeln!(out, "  call {call_ret} @{name}({args})");
                }
            }
        }
        Instruction::CallIndirect {
            result,
            callee,
            args,
            fn_ty,
            ..
        } => {
            let (params, ret) = match fn_ty {
                IrType::Function { params, ret } => (params, ret),
                other => {
                    return Err(CodegenError {
                        message: format!(
                            "indirect call needs a function type, found '{}'",
                            other.display()
                        ),
                    });
                }
            };
            let ret_backend = backend_type(ret).map_err(|message| CodegenError { message })?;
            let param_tys = params
                .iter()
                .map(|ty| backend_type(ty).map_err(|message| CodegenError { message }))
                .collect::<Result<Vec<_>, _>>()?;
            let mut signature = vec!["ptr".to_owned()];
            signature.extend(param_tys);
            let fn_ptr_ty = format!("{ret_backend} ({})*", signature.join(", "));
            let code_ptr = format!("code{}", out.len());
            let _ = writeln!(
                out,
                "  %{code_ptr} = call ptr @navascript_object_get_ptr(ptr {}, i64 0)",
                backend_value(callee)
            );
            let fn_ptr = format!("fp{code_ptr}");
            let _ = writeln!(out, "  %{fn_ptr} = bitcast ptr %{code_ptr} to {fn_ptr_ty}");
            let mut backend_args = vec![format!("ptr {}", backend_value(callee))];
            for arg in args {
                let ty = value_type(arg, types);
                let backend = backend_type(&ty).map_err(|message| CodegenError { message })?;
                backend_args.push(format!("{} {}", backend, backend_value(arg)));
            }
            let call_args = backend_args.join(", ");
            match result {
                Some(result) => {
                    let _ = writeln!(
                        out,
                        "  %v{result} = call {ret_backend} %{fn_ptr}({call_args})"
                    );
                }
                None => {
                    let _ = writeln!(out, "  call {ret_backend} %{fn_ptr}({call_args})");
                }
            }
        }
        Instruction::StringConcat {
            result,
            left,
            right,
        } => {
            let _ = writeln!(
                out,
                "  %v{result} = call ptr @navascript_string_concat(ptr {}, ptr {})",
                backend_value(left),
                backend_value(right)
            );
        }
        Instruction::NumberToString { result, value } => {
            let _ = writeln!(
                out,
                "  %v{result} = call ptr @navascript_number_to_string(double {})",
                backend_value(value)
            );
        }
        Instruction::StringEquals {
            result,
            left,
            right,
        } => {
            let _ = writeln!(
                out,
                "  %raw{result} = call i32 @navascript_string_equals(ptr {}, ptr {})",
                backend_value(left),
                backend_value(right)
            );
            let _ = writeln!(out, "  %v{result} = icmp ne i32 %raw{result}, 0");
        }
        Instruction::StringLength { result, value } => {
            let _ = writeln!(
                out,
                "  %len{result} = call i64 @navascript_string_length(ptr {})",
                backend_value(value)
            );
            let _ = writeln!(out, "  %v{result} = sitofp i64 %len{result} to double");
        }
        Instruction::StringCharAt {
            result,
            value,
            index,
        } => {
            let index = index_arg(index, types, out)?;
            let _ = writeln!(
                out,
                "  %v{result} = call ptr @navascript_string_char_at(ptr {}, i64 {index})",
                backend_value(value)
            );
        }
        Instruction::ArrayNew {
            result,
            element_ty,
            length,
        } => {
            let pointer_slots = if is_gc_pointer(element_ty) { 1 } else { 0 };
            let _ = writeln!(
                out,
                "  %v{result} = call ptr @navascript_array_new(i64 {length}, i32 {pointer_slots})"
            );
        }
        Instruction::ArrayGet {
            result,
            array,
            index,
            element_ty,
        } => {
            let suffix = slot_suffix(element_ty);
            let backend_ret = if *element_ty == IrType::Boolean {
                "i32".to_owned()
            } else {
                backend_type(element_ty).map_err(|message| CodegenError { message })?
            };
            let index = index_arg(index, types, out)?;
            let _ = writeln!(
                out,
                "  %{}{} = call {} @navascript_array_get_{}(ptr {}, i64 {index})",
                if *element_ty == IrType::Boolean {
                    "raw"
                } else {
                    "v"
                },
                result,
                backend_ret,
                suffix,
                backend_value(array)
            );
            if *element_ty == IrType::Boolean {
                let _ = writeln!(out, "  %v{result} = trunc i32 %raw{result} to i1");
            }
        }
        Instruction::ArraySet {
            array,
            index,
            value,
            element_ty,
        } => {
            let suffix = slot_suffix(element_ty);
            let (arg_ty, arg) = if *element_ty == IrType::Boolean {
                ("i32".to_owned(), bool_to_i32(&backend_value(value), out))
            } else {
                (
                    backend_type(element_ty).map_err(|message| CodegenError { message })?,
                    backend_value(value),
                )
            };
            let index = index_arg(index, types, out)?;
            let _ = writeln!(
                out,
                "  call void @navascript_array_set_{}(ptr {}, i64 {index}, {} {arg})",
                suffix,
                backend_value(array),
                arg_ty
            );
        }
        Instruction::ArrayLength { result, array } => {
            let _ = writeln!(
                out,
                "  %len{result} = call i64 @navascript_array_length(ptr {})",
                backend_value(array)
            );
            let _ = writeln!(out, "  %v{result} = sitofp i64 %len{result} to double");
        }
        Instruction::ObjectNew { result, fields } => {
            let encoded = encode_field_names(fields);
            let flags_encoded = encode_pointer_flags(fields);
            let layout = globals
                .objects
                .get(&(encoded, flags_encoded))
                .ok_or_else(|| CodegenError {
                    message: "missing object field layout global".to_owned(),
                })?;
            let _ = writeln!(
                out,
                "  %v{result} = call ptr @navascript_object_new(i64 {}, ptr {}, ptr {})",
                fields.len(),
                layout.names,
                layout.flags
            );
        }
        Instruction::ObjectGet {
            result,
            object,
            field_index,
            field_ty,
        } => {
            let suffix = slot_suffix(field_ty);
            let backend_ret = if *field_ty == IrType::Boolean {
                "i32".to_owned()
            } else {
                backend_type(field_ty).map_err(|message| CodegenError { message })?
            };
            let _ = writeln!(
                out,
                "  %{}{} = call {} @navascript_object_get_{}(ptr {}, i64 {})",
                if *field_ty == IrType::Boolean {
                    "raw"
                } else {
                    "v"
                },
                result,
                backend_ret,
                suffix,
                backend_value(object),
                field_index
            );
            if *field_ty == IrType::Boolean {
                let _ = writeln!(out, "  %v{result} = trunc i32 %raw{result} to i1");
            }
        }
        Instruction::ObjectSet {
            object,
            field_index,
            value,
            field_ty,
        } => {
            let suffix = slot_suffix(field_ty);
            let (arg_ty, arg) = if *field_ty == IrType::Boolean {
                ("i32".to_owned(), bool_to_i32(&backend_value(value), out))
            } else {
                (
                    backend_type(field_ty).map_err(|message| CodegenError { message })?,
                    backend_value(value),
                )
            };
            let _ = writeln!(
                out,
                "  call void @navascript_object_set_{}(ptr {}, i64 {}, {} {})",
                suffix,
                backend_value(object),
                field_index,
                arg_ty,
                arg
            );
        }
        Instruction::ClosureNew {
            result,
            code,
            fn_ty,
            captures,
        } => {
            let fields = closure_fields(fn_ty, captures);
            let encoded = encode_field_names(&fields);
            let flags_encoded = encode_closure_flags(captures);
            let layout = globals
                .objects
                .get(&(encoded, flags_encoded))
                .ok_or_else(|| CodegenError {
                    message: "missing closure field layout global".to_owned(),
                })?;
            let _ = writeln!(
                out,
                "  %v{result} = call ptr @navascript_object_new(i64 {}, ptr {}, ptr {})",
                fields.len(),
                layout.names,
                layout.flags
            );
            let _ = writeln!(
                out,
                "  call void @navascript_object_set_ptr(ptr %v{result}, i64 0, ptr {})",
                backend_value(code)
            );
            for (index, (_, field_ty, value)) in captures.iter().enumerate() {
                let suffix = slot_suffix(field_ty);
                let (arg_ty, arg) = if *field_ty == IrType::Boolean {
                    ("i32".to_owned(), bool_to_i32(&backend_value(value), out))
                } else {
                    (
                        backend_type(field_ty).map_err(|message| CodegenError { message })?,
                        backend_value(value),
                    )
                };
                let _ = writeln!(
                    out,
                    "  call void @navascript_object_set_{}(ptr %v{result}, i64 {}, {} {arg})",
                    suffix,
                    index + 1,
                    arg_ty
                );
            }
        }
    }
    Ok(())
}
