//! Call lowering: direct named calls, static method dispatch and calls through
//! first-class function values (ADR-0027).

use navascript_ast::{Expr, ExprKind};
use navascript_symbol::Type;

use super::builder::FunctionBuilder;
use super::ir::{Instruction, IrType, Terminator, Value};
use super::lower::{Lowerer, ir_type_from_symbol};

impl FunctionBuilder {
    /// Emit a call through a function value, passing the closure object as the
    /// hidden environment argument (ADR-0027).
    pub(super) fn emit_indirect_call(
        &mut self,
        callee: Value,
        fn_ty: IrType,
        result_ty: IrType,
        args: Vec<Value>,
        lowerer: &mut Lowerer,
        span: navascript_ast::Span,
    ) -> Value {
        if !matches!(fn_ty, IrType::Function { .. }) {
            lowerer.error(
                format!("cannot call a value of type '{}'", fn_ty.display()),
                span,
            );
            return Value::Null;
        }
        let result = if result_ty == IrType::Void {
            None
        } else {
            Some(self.fresh_value())
        };
        self.emit(Instruction::CallIndirect {
            result,
            result_ty,
            callee,
            args,
            fn_ty,
        });
        result.map_or(Value::Null, Value::Local)
    }

    /// Emit a direct runtime/stdlib call and return its result value.
    fn emit_owned_call(&mut self, callee: &str, result_ty: IrType, args: Vec<Value>) -> Value {
        let result = self.fresh_value();
        self.emit(Instruction::Call {
            result: Some(result),
            result_ty,
            callee: callee.to_owned(),
            args,
        });
        Value::Local(result)
    }

    fn lower_string_method(
        &mut self,
        property: &str,
        object: &Expr,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let obj = self.lower_expr(object, lowerer);
        let mut lowered: Vec<Value> = Vec::new();
        for expr in args {
            lowered.push(self.lower_expr(expr, lowerer));
        }
        let string_result = IrType::String;
        match property {
            "toUpperCase" => self.emit_owned_call("str_to_upper", string_result, vec![obj]),
            "toLowerCase" => self.emit_owned_call("str_to_lower", string_result, vec![obj]),
            "trim" => self.emit_owned_call("str_trim_both", string_result, vec![obj]),
            "trimStart" => self.emit_owned_call("str_trim_start", string_result, vec![obj]),
            "trimEnd" => self.emit_owned_call("str_trim_end", string_result, vec![obj]),
            "includes" | "startsWith" | "endsWith" => {
                let callee = match property {
                    "includes" => "str_includes",
                    "startsWith" => "str_starts_with",
                    _ => "str_ends_with",
                };
                let position = lowered.get(1).cloned().unwrap_or_else(|| {
                    if property == "endsWith" {
                        Value::Number(f64::INFINITY)
                    } else {
                        Value::Number(0.0)
                    }
                });
                self.emit_owned_call(
                    callee,
                    IrType::Boolean,
                    vec![obj, lowered[0].clone(), position],
                )
            }
            "indexOf" => {
                let position = lowered.get(1).cloned().unwrap_or(Value::Number(0.0));
                self.emit_owned_call(
                    "str_index_of_from",
                    IrType::Number,
                    vec![obj, lowered[0].clone(), position],
                )
            }
            "slice" => {
                let begin = lowered.first().cloned().unwrap_or(Value::Number(0.0));
                let end = match lowered.get(1) {
                    Some(value) => value.clone(),
                    None => {
                        // str_slice requires a finite end; default to length.
                        let len_id = self.fresh_value();
                        self.emit(Instruction::StringLength {
                            result: len_id,
                            value: obj.clone(),
                        });
                        Value::Local(len_id)
                    }
                };
                self.emit_owned_call("str_slice", string_result, vec![obj, begin, end])
            }
            "substring" => {
                let begin = lowered.first().cloned().unwrap_or(Value::Number(0.0));
                let end = lowered
                    .get(1)
                    .cloned()
                    .unwrap_or(Value::Number(f64::INFINITY));
                self.emit_owned_call("str_substring", string_result, vec![obj, begin, end])
            }
            "repeat" => {
                self.emit_owned_call("str_repeat", string_result, vec![obj, lowered[0].clone()])
            }
            "padStart" | "padEnd" => {
                let pad = match lowered.get(1) {
                    Some(value) => value.clone(),
                    None => {
                        let global = lowerer.string_global(" ");
                        Value::String(global)
                    }
                };
                let callee = if property == "padStart" {
                    "str_pad_start"
                } else {
                    "str_pad_end"
                };
                self.emit_owned_call(callee, string_result, vec![obj, lowered[0].clone(), pad])
            }
            "split" => self.emit_owned_call(
                "str_split",
                IrType::Array(Box::new(IrType::String)),
                vec![obj, lowered[0].clone()],
            ),
            "replace" => self.emit_owned_call(
                "str_replace",
                string_result,
                vec![obj, lowered[0].clone(), lowered[1].clone()],
            ),
            "replaceAll" => self.emit_owned_call(
                "str_replace_all",
                string_result,
                vec![obj, lowered[0].clone(), lowered[1].clone()],
            ),
            "charAt" => {
                self.emit_owned_call("str_char_at", string_result, vec![obj, lowered[0].clone()])
            }
            "concat" => {
                let mut acc = obj;
                for (expr, value) in args.iter().zip(lowered) {
                    let value = if lowerer.expr_ty(expr) == IrType::String {
                        value
                    } else {
                        self.number_to_string(value)
                    };
                    let result = self.fresh_value();
                    self.emit(Instruction::StringConcat {
                        result,
                        left: acc,
                        right: value,
                    });
                    acc = Value::Local(result);
                }
                acc
            }
            _ => {
                lowerer.error(format!("unsupported string method '{property}'"), span);
                Value::Null
            }
        }
    }

    /// `typeof expr`: static type names fold to string literals; tagged
    /// values dispatch through the runtime tag table; nullable receivers
    /// test null at runtime (JavaScript: `typeof null` is `"object"`).
    pub(super) fn lower_typeof(&mut self, operand: &Expr, lowerer: &mut Lowerer) -> Value {
        let value = self.lower_expr(operand, lowerer);
        let ty = lowerer.expr_ty(operand);
        if ty == IrType::Dynamic {
            let tag = self.emit_owned_call("tag_of", IrType::Number, vec![value]);
            return self.emit_owned_call("typeof_tag", IrType::String, vec![tag]);
        }
        let nullable = match lowerer.typed.types.get(&operand.span) {
            Some(Type::Null) => true,
            Some(Type::Union(members)) => members.iter().any(|member| matches!(member, Type::Null)),
            _ => false,
        };
        let Some(name) = typeof_name(&ty, &value) else {
            lowerer.error(
                format!("typeof requires a concrete type, found '{}'", ty.display()),
                operand.span,
            );
            return Value::Null;
        };
        if !nullable {
            let global = lowerer.string_global(name);
            return Value::String(global);
        }
        let slot = self.alloc(IrType::String);
        let object_global = lowerer.string_global("object");
        let name_global = lowerer.string_global(name);
        let entry = self.current.expect("typeof inside a block");
        let null_block = self.new_block("typeof.null");
        let value_block = self.new_block("typeof.value");
        let exit_block = self.new_block("typeof.end");
        let is_null = self.fresh_value();
        self.emit(Instruction::IsNull {
            result: is_null,
            value,
        });
        self.set_terminator(
            entry,
            Terminator::CondBr {
                cond: Value::Local(is_null),
                then_block: null_block,
                else_block: value_block,
            },
        );
        self.current = Some(null_block);
        self.store(slot, IrType::String, Value::String(object_global));
        self.set_terminator(null_block, Terminator::Br(exit_block));
        self.current = Some(value_block);
        self.store(slot, IrType::String, Value::String(name_global));
        self.set_terminator(value_block, Terminator::Br(exit_block));
        self.current = Some(exit_block);
        self.load(slot, IrType::String)
    }

    /// Box arguments into an overloaded implementation's wider (tagged)
    /// parameters. Non-overloaded callees have concrete parameters matching
    /// their arguments, so this is a no-op for them.
    fn box_overload_args(
        &mut self,
        callee_name: &str,
        args: Vec<Value>,
        arg_tys: &[IrType],
        lowerer: &Lowerer,
    ) -> Vec<Value> {
        let Some(symbol) = lowerer.typed.symbols.lookup(callee_name) else {
            return args;
        };
        let Type::Function { params, .. } = &symbol.ty else {
            return args;
        };
        args.into_iter()
            .enumerate()
            .map(|(index, value)| {
                let Some(param_ty) = params
                    .get(index)
                    .map(|ty| ir_type_from_symbol(ty, &lowerer.current_subst))
                else {
                    return value;
                };
                let arg_ty = &arg_tys[index];
                if param_ty == IrType::Dynamic && *arg_ty != IrType::Dynamic {
                    self.box_to_dynamic(value, arg_ty)
                } else {
                    value
                }
            })
            .collect()
    }

    fn lower_array_method(
        &mut self,
        property: &str,
        object: &Expr,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let inner = match lowerer.expr_ty(object) {
            IrType::Array(inner) => *inner,
            _ => {
                lowerer.error("array method requires an array receiver", span);
                return Value::Null;
            }
        };
        if matches!(
            property,
            "map" | "filter" | "forEach" | "some" | "every" | "find" | "reduce"
        ) {
            return self.lower_array_callback(property, object, &inner, args, span, lowerer);
        }
        let obj = self.lower_expr(object, lowerer);
        let lowered: Vec<Value> = args
            .iter()
            .map(|expr| self.lower_expr(expr, lowerer))
            .collect();
        let array_result = IrType::Array(Box::new(inner.clone()));
        match property {
            "includes" | "indexOf" => {
                let suffix = match &inner {
                    IrType::Number => "f64",
                    IrType::BigInt => "i64",
                    IrType::Boolean => "bool",
                    IrType::String => "str",
                    _ => "ptr",
                };
                let prefix = if property == "includes" {
                    "array_includes"
                } else {
                    "array_index_of"
                };
                let callee = format!("{prefix}_{suffix}");
                let result_ty = if property == "includes" {
                    IrType::Boolean
                } else {
                    IrType::Number
                };
                self.emit_owned_call(&callee, result_ty, vec![obj, lowered[0].clone()])
            }
            "join" => {
                let suffix = match &inner {
                    IrType::Number => "f64",
                    IrType::BigInt => "i64",
                    IrType::Boolean => "bool",
                    _ => "ptr",
                };
                let separator = match lowered.first() {
                    Some(value) => value.clone(),
                    None => {
                        let global = lowerer.string_global(",");
                        Value::String(global)
                    }
                };
                self.emit_owned_call(
                    &format!("array_join_{suffix}"),
                    IrType::String,
                    vec![obj, separator],
                )
            }
            "slice" => {
                let begin = lowered.first().cloned().unwrap_or(Value::Number(0.0));
                let end = lowered
                    .get(1)
                    .cloned()
                    .unwrap_or(Value::Number(f64::INFINITY));
                self.emit_owned_call("array_slice", array_result, vec![obj, begin, end])
            }
            "concat" => {
                let mut acc = obj;
                for value in lowered {
                    let result = self.fresh_value();
                    self.emit(Instruction::Call {
                        result: Some(result),
                        result_ty: array_result.clone(),
                        callee: "array_concat".to_owned(),
                        args: vec![acc, value],
                    });
                    acc = Value::Local(result);
                }
                acc
            }
            "push" => {
                let callee = match &inner {
                    IrType::Number => "array_push_number",
                    IrType::BigInt => "array_push_i64",
                    IrType::Boolean => "array_push_bool",
                    _ => "array_push_string",
                };
                self.emit_owned_call(callee, array_result, vec![obj, lowered[0].clone()])
            }
            "reverse" => self.emit_owned_call("array_reverse", array_result, vec![obj]),
            "at" => self.lower_array_at(obj, &inner, lowered[0].clone(), span, lowerer),
            _ => {
                lowerer.error(format!("unsupported array method '{property}'"), span);
                Value::Null
            }
        }
    }

    /// `arr.at(i)`: checked access yielding tagged `undefined` out of range
    /// (negative indexes count from the end, as in JavaScript).
    fn lower_array_at(
        &mut self,
        array: Value,
        inner: &IrType,
        index: Value,
        _span: navascript_ast::Span,
        _lowerer: &mut Lowerer,
    ) -> Value {
        let slot = self.alloc(IrType::Dynamic);
        let undefined = self.emit_owned_call("to_any_undefined", IrType::Dynamic, Vec::new());
        self.store(slot, IrType::Dynamic, undefined);
        let len_id = self.fresh_value();
        self.emit(Instruction::ArrayLength {
            result: len_id,
            array: array.clone(),
        });
        let index_slot = self.alloc(IrType::Number);
        self.store(index_slot, IrType::Number, index.clone());
        let entry = self.current.expect("at() inside a block");
        let negative_block = self.new_block("at.negative");
        let positive_block = self.new_block("at.positive");
        let check_block = self.new_block("at.check");
        let in_range_block = self.new_block("at.value");
        let exit_block = self.new_block("at.end");
        let is_negative = self.fresh_value();
        self.emit(Instruction::Binary {
            result: is_negative,
            op: super::ir::BinaryOp::Lt,
            lhs: index.clone(),
            rhs: Value::Number(0.0),
        });
        self.set_terminator(
            entry,
            Terminator::CondBr {
                cond: Value::Local(is_negative),
                then_block: negative_block,
                else_block: positive_block,
            },
        );
        self.current = Some(negative_block);
        let adjusted = self.fresh_value();
        let raw_index = self.load(index_slot, IrType::Number);
        self.emit(Instruction::Binary {
            result: adjusted,
            op: super::ir::BinaryOp::Add,
            lhs: raw_index,
            rhs: Value::Local(len_id),
        });
        self.store(index_slot, IrType::Number, Value::Local(adjusted));
        self.set_terminator(negative_block, Terminator::Br(check_block));
        self.current = Some(positive_block);
        self.set_terminator(positive_block, Terminator::Br(check_block));
        self.current = Some(check_block);
        let effective = self.load(index_slot, IrType::Number);
        let out_of_range = self.fresh_value();
        let still_negative = self.fresh_value();
        self.emit(Instruction::Binary {
            result: still_negative,
            op: super::ir::BinaryOp::Lt,
            lhs: effective.clone(),
            rhs: Value::Number(0.0),
        });
        let too_large = self.fresh_value();
        self.emit(Instruction::Binary {
            result: too_large,
            op: super::ir::BinaryOp::Ge,
            lhs: effective,
            rhs: Value::Local(len_id),
        });
        self.emit(Instruction::Binary {
            result: out_of_range,
            op: super::ir::BinaryOp::Or,
            lhs: Value::Local(still_negative),
            rhs: Value::Local(too_large),
        });
        self.set_terminator(
            check_block,
            Terminator::CondBr {
                cond: Value::Local(out_of_range),
                then_block: exit_block,
                else_block: in_range_block,
            },
        );
        self.current = Some(in_range_block);
        let element = self.fresh_value();
        let effective = self.load(index_slot, IrType::Number);
        self.emit(Instruction::ArrayGet {
            result: element,
            array,
            index: effective,
            element_ty: inner.clone(),
        });
        let boxed = self.box_to_dynamic(Value::Local(element), inner);
        self.store(slot, IrType::Dynamic, boxed);
        self.set_terminator(in_range_block, Terminator::Br(exit_block));
        self.current = Some(exit_block);
        self.load(slot, IrType::Dynamic)
    }

    /// `JSON.stringify(v)` / `JSON.parse(s)` and `Object.keys/values/entries`.
    fn lower_json_call(
        &mut self,
        property: &str,
        args: &[Expr],
        _span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let value = match args.first() {
            Some(arg) => self.lower_expr(arg, lowerer),
            None => Value::Null,
        };
        if property == "parse" {
            return self.emit_owned_call("json_parse", IrType::Dynamic, vec![value]);
        }
        let result = self.fresh_value();
        self.emit(Instruction::Call {
            result: Some(result),
            result_ty: IrType::String,
            callee: "json_stringify".to_owned(),
            args: vec![value],
        });
        Value::Local(result)
    }

    fn lower_object_util(&mut self, property: &str, object: &Expr, lowerer: &mut Lowerer) -> Value {
        let fields = match lowerer.expr_ty(object) {
            IrType::Object(fields) => fields,
            other => {
                lowerer.error(
                    format!(
                        "Object.{property} requires an object, found '{}'",
                        other.display()
                    ),
                    object.span,
                );
                return Value::Null;
            }
        };
        let obj = self.lower_expr(object, lowerer);
        let count = fields.len();
        match property {
            "keys" => {
                let array = self.fresh_value();
                self.emit(Instruction::ArrayNew {
                    result: array,
                    element_ty: IrType::String,
                    length: count as u32,
                });
                for (index, (name, _)) in fields.iter().enumerate() {
                    let global = lowerer.string_global(name);
                    self.emit(Instruction::ArraySet {
                        array: Value::Local(array),
                        index: Value::Number(index as f64),
                        value: Value::String(global),
                        element_ty: IrType::String,
                    });
                }
                Value::Local(array)
            }
            "values" => {
                let array = self.fresh_value();
                self.emit(Instruction::ArrayNew {
                    result: array,
                    element_ty: IrType::Dynamic,
                    length: count as u32,
                });
                for (index, (_, field_ty)) in fields.iter().enumerate() {
                    let value_id = self.fresh_value();
                    self.emit(Instruction::ObjectGet {
                        result: value_id,
                        object: obj.clone(),
                        field_index: index as u32,
                        field_ty: field_ty.clone(),
                    });
                    let boxed = self.box_to_dynamic(Value::Local(value_id), field_ty);
                    self.emit(Instruction::ArraySet {
                        array: Value::Local(array),
                        index: Value::Number(index as f64),
                        value: boxed,
                        element_ty: IrType::Dynamic,
                    });
                }
                Value::Local(array)
            }
            _ => {
                // entries: outer array of [key, value] inner arrays.
                let outer = self.fresh_value();
                self.emit(Instruction::ArrayNew {
                    result: outer,
                    element_ty: IrType::Array(Box::new(IrType::Dynamic)),
                    length: count as u32,
                });
                for (index, (name, field_ty)) in fields.iter().enumerate() {
                    let inner = self.fresh_value();
                    self.emit(Instruction::ArrayNew {
                        result: inner,
                        element_ty: IrType::Dynamic,
                        length: 2,
                    });
                    let global = lowerer.string_global(name);
                    let key = self.box_to_dynamic(Value::String(global), &IrType::String);
                    self.emit(Instruction::ArraySet {
                        array: Value::Local(inner),
                        index: Value::Number(0.0),
                        value: key,
                        element_ty: IrType::Dynamic,
                    });
                    let value_id = self.fresh_value();
                    self.emit(Instruction::ObjectGet {
                        result: value_id,
                        object: obj.clone(),
                        field_index: index as u32,
                        field_ty: field_ty.clone(),
                    });
                    let boxed = self.box_to_dynamic(Value::Local(value_id), field_ty);
                    self.emit(Instruction::ArraySet {
                        array: Value::Local(inner),
                        index: Value::Number(1.0),
                        value: boxed,
                        element_ty: IrType::Dynamic,
                    });
                    self.emit(Instruction::ArraySet {
                        array: Value::Local(outer),
                        index: Value::Number(index as f64),
                        value: Value::Local(inner),
                        element_ty: IrType::Array(Box::new(IrType::Dynamic)),
                    });
                }
                Value::Local(outer)
            }
        }
    }

    /// Callback array methods lowered as an explicit index loop. Results
    /// accumulate by repeated push (arrays are fixed-length here), so these
    /// are O(n^2) copies — correct, and documented as such.
    fn lower_array_callback(
        &mut self,
        property: &str,
        object: &Expr,
        inner: &IrType,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let array = self.lower_expr(object, lowerer);
        let callback_expr = args[0].clone();
        let callback = self.lower_expr(&callback_expr, lowerer);
        let fn_ty = lowerer.expr_ty(&callback_expr);
        let callback_ret = match &fn_ty {
            IrType::Function { ret, .. } => (**ret).clone(),
            _ => IrType::Opaque,
        };
        let len_id = self.fresh_value();
        self.emit(Instruction::ArrayLength {
            result: len_id,
            array: array.clone(),
        });
        let index_slot = self.alloc(IrType::Number);
        self.store(index_slot, IrType::Number, Value::Number(0.0));

        let empty_array = |this: &mut Self, element_ty: IrType| {
            let result = this.fresh_value();
            this.emit(Instruction::ArrayNew {
                result,
                element_ty,
                length: 0,
            });
            Value::Local(result)
        };
        let push_callee = |ty: &IrType| match ty {
            IrType::Number => "array_push_number",
            IrType::BigInt => "array_push_i64",
            IrType::Boolean => "array_push_bool",
            _ => "array_push_string",
        };

        // Accumulator slot and its result type, per method.
        let (acc_slot, acc_ty, done_slot): (
            Option<super::ir::SlotId>,
            IrType,
            Option<super::ir::SlotId>,
        ) = match property {
            "map" => {
                let slot = self.alloc(IrType::Array(Box::new(callback_ret.clone())));
                let empty = empty_array(self, callback_ret.clone());
                self.store(slot, IrType::Array(Box::new(callback_ret.clone())), empty);
                (
                    Some(slot),
                    IrType::Array(Box::new(callback_ret.clone())),
                    None,
                )
            }
            "filter" => {
                let slot = self.alloc(IrType::Array(Box::new(inner.clone())));
                let empty = empty_array(self, inner.clone());
                self.store(slot, IrType::Array(Box::new(inner.clone())), empty);
                (Some(slot), IrType::Array(Box::new(inner.clone())), None)
            }
            "find" => {
                let slot = self.alloc(IrType::Dynamic);
                let undefined =
                    self.emit_owned_call("to_any_undefined", IrType::Dynamic, Vec::new());
                self.store(slot, IrType::Dynamic, undefined);
                let done = self.alloc(IrType::Boolean);
                self.store(done, IrType::Boolean, Value::Bool(false));
                (Some(slot), IrType::Dynamic, Some(done))
            }
            "some" => {
                let slot = self.alloc(IrType::Boolean);
                self.store(slot, IrType::Boolean, Value::Bool(false));
                let done = self.alloc(IrType::Boolean);
                self.store(done, IrType::Boolean, Value::Bool(false));
                (Some(slot), IrType::Boolean, Some(done))
            }
            "every" => {
                let slot = self.alloc(IrType::Boolean);
                self.store(slot, IrType::Boolean, Value::Bool(true));
                let done = self.alloc(IrType::Boolean);
                self.store(done, IrType::Boolean, Value::Bool(false));
                (Some(slot), IrType::Boolean, Some(done))
            }
            "reduce" => {
                let init_ty = lowerer.expr_ty(&args[1]);
                let slot = self.alloc(init_ty.clone());
                let init = self.lower_expr(&args[1], lowerer);
                self.store(slot, init_ty.clone(), init);
                (Some(slot), init_ty, None)
            }
            _ => (None, IrType::Void, None), // forEach
        };

        let entry = self.current.expect("callback loop inside a block");
        let header = self.new_block("arr.header");
        let body_block = self.new_block("arr.body");
        let exit_block = self.new_block("arr.end");
        self.set_terminator(entry, Terminator::Br(header));

        self.current = Some(header);
        let index_value = self.load(index_slot, IrType::Number);
        let within = self.fresh_value();
        self.emit(Instruction::Binary {
            result: within,
            op: super::ir::BinaryOp::Lt,
            lhs: index_value,
            rhs: Value::Local(len_id),
        });
        let mut cond = Value::Local(within);
        if let Some(done) = done_slot {
            let done_value = self.load(done, IrType::Boolean);
            let not_done = self.fresh_value();
            self.emit(Instruction::Unary {
                result: not_done,
                op: super::ir::UnaryOp::Not,
                operand: done_value,
            });
            let both = self.fresh_value();
            self.emit(Instruction::Binary {
                result: both,
                op: super::ir::BinaryOp::And,
                lhs: cond,
                rhs: Value::Local(not_done),
            });
            cond = Value::Local(both);
        }
        self.set_terminator(
            header,
            Terminator::CondBr {
                cond,
                then_block: body_block,
                else_block: exit_block,
            },
        );

        self.current = Some(body_block);
        let element_id = self.fresh_value();
        let index_now = self.load(index_slot, IrType::Number);
        self.emit(Instruction::ArrayGet {
            result: element_id,
            array: array.clone(),
            index: index_now,
            element_ty: inner.clone(),
        });
        let element = Value::Local(element_id);
        let call_args = if property == "reduce" {
            let acc = self.load(acc_slot.expect("reduce accumulator"), acc_ty.clone());
            vec![acc, element.clone()]
        } else {
            vec![element.clone()]
        };
        let callback_result = self.emit_indirect_call(
            callback,
            fn_ty,
            callback_ret.clone(),
            call_args,
            lowerer,
            span,
        );

        let next_block = self.new_block("arr.next");
        match property {
            "map" => {
                let acc = self.load(acc_slot.expect("map accumulator"), acc_ty.clone());
                let pushed = self.emit_owned_call(
                    push_callee(&callback_ret),
                    acc_ty.clone(),
                    vec![acc, callback_result],
                );
                self.store(acc_slot.expect("map accumulator"), acc_ty.clone(), pushed);
                let here = self.current.expect("map body block");
                self.set_terminator(here, Terminator::Br(next_block));
            }
            "filter" | "some" | "every" | "find" => {
                let truthy_id = self.fresh_value();
                let here = self.current.expect("callback body block");
                self.emit(Instruction::ToBool {
                    result: truthy_id,
                    value: callback_result,
                });
                let act_block = self.new_block("arr.act");
                let (then_block, else_block) = if property == "every" {
                    (next_block, act_block)
                } else {
                    (act_block, next_block)
                };
                self.set_terminator(
                    here,
                    Terminator::CondBr {
                        cond: Value::Local(truthy_id),
                        then_block,
                        else_block,
                    },
                );
                self.current = Some(act_block);
                match property {
                    "filter" => {
                        let acc = self.load(acc_slot.expect("filter accumulator"), acc_ty.clone());
                        let pushed = self.emit_owned_call(
                            push_callee(inner),
                            acc_ty.clone(),
                            vec![acc, element.clone()],
                        );
                        self.store(
                            acc_slot.expect("filter accumulator"),
                            acc_ty.clone(),
                            pushed,
                        );
                    }
                    "some" => {
                        self.store(
                            acc_slot.expect("some accumulator"),
                            IrType::Boolean,
                            Value::Bool(true),
                        );
                        self.store(
                            done_slot.expect("some done"),
                            IrType::Boolean,
                            Value::Bool(true),
                        );
                    }
                    "every" => {
                        self.store(
                            acc_slot.expect("every accumulator"),
                            IrType::Boolean,
                            Value::Bool(false),
                        );
                        self.store(
                            done_slot.expect("every done"),
                            IrType::Boolean,
                            Value::Bool(true),
                        );
                    }
                    _ => {
                        let boxed = self.box_to_dynamic(element.clone(), inner);
                        self.store(acc_slot.expect("find accumulator"), IrType::Dynamic, boxed);
                        self.store(
                            done_slot.expect("find done"),
                            IrType::Boolean,
                            Value::Bool(true),
                        );
                    }
                }
                self.set_terminator(act_block, Terminator::Br(next_block));
            }
            "reduce" => {
                self.store(
                    acc_slot.expect("reduce accumulator"),
                    acc_ty.clone(),
                    callback_result,
                );
                let here = self.current.expect("reduce body block");
                self.set_terminator(here, Terminator::Br(next_block));
            }
            _ => {
                let here = self.current.expect("forEach body block");
                self.set_terminator(here, Terminator::Br(next_block));
            }
        }

        self.current = Some(next_block);
        let current_index = self.load(index_slot, IrType::Number);
        let incremented = self.fresh_value();
        self.emit(Instruction::Binary {
            result: incremented,
            op: super::ir::BinaryOp::Add,
            lhs: current_index,
            rhs: Value::Number(1.0),
        });
        self.store(index_slot, IrType::Number, Value::Local(incremented));
        self.set_terminator(next_block, Terminator::Br(header));

        self.current = Some(exit_block);
        match acc_slot {
            Some(slot) => self.load(slot, acc_ty),
            None => Value::Null,
        }
    }

    /// `Number(x)` / `String(x)` / `Boolean(x)` JavaScript conversions.
    fn lower_conversion(
        &mut self,
        name: &str,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let Some(arg) = args.first() else {
            lowerer.error(format!("{name}() requires one argument"), span);
            return Value::Null;
        };
        let ty = lowerer.expr_ty(arg);
        let value = self.lower_expr(arg, lowerer);
        match name {
            "Boolean" => {
                let result = self.fresh_value();
                self.emit(Instruction::ToBool { result, value });
                Value::Local(result)
            }
            "String" => match (&value, &ty) {
                (Value::Null, _) => {
                    let global = lowerer.string_global("null");
                    Value::String(global)
                }
                (Value::Undefined, _) => {
                    let global = lowerer.string_global("undefined");
                    Value::String(global)
                }
                (_, IrType::String) => value,
                (_, IrType::Number) => self.number_to_string(value),
                (_, IrType::BigInt) => {
                    self.emit_owned_call("bigint_to_string", IrType::String, vec![value])
                }
                (_, IrType::Boolean) => {
                    self.emit_owned_call("bool_to_string", IrType::String, vec![value])
                }
                (_, IrType::Dynamic) => {
                    self.emit_owned_call("dynamic_to_string", IrType::String, vec![value])
                }
                _ => {
                    let boxed = self.box_to_dynamic(value, &ty);
                    self.emit_owned_call("dynamic_to_string", IrType::String, vec![boxed])
                }
            },
            _ => {
                // `Number(x)`
                match (&value, &ty) {
                    (Value::Null, _) => Value::Number(0.0),
                    (Value::Undefined, _) => Value::Number(f64::NAN),
                    (_, IrType::Number) => value,
                    (_, IrType::String) => {
                        self.emit_owned_call("number_from_string", IrType::Number, vec![value])
                    }
                    (_, IrType::BigInt) => {
                        self.emit_owned_call("bigint_to_number", IrType::Number, vec![value])
                    }
                    (_, IrType::Boolean) => {
                        self.emit_owned_call("bool_to_number", IrType::Number, vec![value])
                    }
                    (_, IrType::Dynamic) => {
                        self.emit_owned_call("dynamic_to_number", IrType::Number, vec![value])
                    }
                    _ => {
                        let boxed = self.box_to_dynamic(value, &ty);
                        self.emit_owned_call("dynamic_to_number", IrType::Number, vec![boxed])
                    }
                }
            }
        }
    }

    /// `Object.assign(target, ...sources)`: a new object with the target's
    /// shape, fields overwritten by same-named source fields in order.
    fn lower_object_assign(
        &mut self,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let Some(first) = args.first() else {
            lowerer.error("Object.assign requires at least one argument", span);
            return Value::Null;
        };
        let fields = match lowerer.expr_ty(first) {
            IrType::Object(fields) => fields,
            other => {
                lowerer.error(
                    format!(
                        "Object.assign requires an object, found '{}'",
                        other.display()
                    ),
                    first.span,
                );
                return Value::Null;
            }
        };
        let result = self.fresh_value();
        self.emit(Instruction::ObjectNew {
            result,
            fields: fields.clone(),
        });
        for source in args {
            let source_value = self.lower_expr(source, lowerer);
            let source_ty = lowerer.expr_ty(source);
            let IrType::Object(source_fields) = source_ty else {
                continue;
            };
            for (index, (name, field_ty)) in fields.iter().enumerate() {
                let Some((source_index, (_, source_ty))) = source_fields
                    .iter()
                    .enumerate()
                    .find(|(_, (field_name, _))| field_name == name)
                else {
                    continue;
                };
                let value_id = self.fresh_value();
                self.emit(Instruction::ObjectGet {
                    result: value_id,
                    object: source_value.clone(),
                    field_index: source_index as u32,
                    field_ty: source_ty.clone(),
                });
                self.emit(Instruction::ObjectSet {
                    object: Value::Local(result),
                    field_index: index as u32,
                    value: Value::Local(value_id),
                    field_ty: field_ty.clone(),
                });
            }
        }
        Value::Local(result)
    }

    /// `Math.max/min/abs/floor/ceil/round/sqrt/pow(args)`: arguments evaluate
    /// left-to-right first, then fold (max/min) or call once (the rest).
    fn lower_math_call(
        &mut self,
        property: &str,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let _ = span;
        let values: Vec<Value> = args
            .iter()
            .map(|arg| self.lower_expr(arg, lowerer))
            .collect();
        if property == "random" {
            return self.emit_owned_call("math_random", IrType::Number, Vec::new());
        }
        if matches!(property, "max" | "min") {
            let is_max = property == "max";
            let mut acc = match values.first() {
                Some(first) => first.clone(),
                None => {
                    return Value::Number(if is_max {
                        f64::NEG_INFINITY
                    } else {
                        f64::INFINITY
                    });
                }
            };
            for value in &values[1..] {
                let result = self.fresh_value();
                self.emit(Instruction::Call {
                    result: Some(result),
                    result_ty: IrType::Number,
                    callee: if is_max {
                        "math_max".to_owned()
                    } else {
                        "math_min".to_owned()
                    },
                    args: vec![acc, value.clone()],
                });
                acc = Value::Local(result);
            }
            let _ = span;
            return acc;
        }
        let callee = format!("Math.{property}");
        let result = self.fresh_value();
        self.emit(Instruction::Call {
            result: Some(result),
            result_ty: IrType::Number,
            callee,
            args: values,
        });
        Value::Local(result)
    }

    /// `Promise.resolve(v)`: wrap `v` in a promise object, adopting an
    /// existing promise unchanged (JavaScript flattening).
    fn lower_promise_resolve(&mut self, args: &[Expr], lowerer: &mut Lowerer) -> Value {
        match args.first() {
            None => self.wrap_in_promise(Value::Undefined, IrType::Undefined),
            Some(arg) => {
                let value = self.lower_expr(arg, lowerer);
                if matches!(lowerer.typed.types.get(&arg.span), Some(Type::Promise(_))) {
                    value
                } else {
                    let inner = lowerer.expr_ty(arg);
                    self.wrap_in_promise(value, inner)
                }
            }
        }
    }

    /// `p.then(cb)` calls `cb` with the fulfilled value synchronously and
    /// wraps (or flattens) its result; `p.catch(cb)` evaluates `cb` but
    /// never calls it, since promises here never reject.
    fn lower_promise_method(
        &mut self,
        property: &str,
        object: &Expr,
        args: &[Expr],
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        let promise = self.lower_expr(object, lowerer);
        let Some(arg) = args.first() else {
            lowerer.error(format!("{property}() requires a callback argument"), span);
            return promise;
        };
        if property == "catch" {
            let _ = self.lower_expr(arg, lowerer);
            return promise;
        }
        let inner_ty = lowerer.promise_inner_type(object);
        let value = self.unwrap_promise(promise, inner_ty);
        let callee = self.lower_expr(arg, lowerer);
        let fn_ty = lowerer.expr_ty(arg);
        let ret_ty = match &fn_ty {
            IrType::Function { ret, .. } => (**ret).clone(),
            _ => IrType::Opaque,
        };
        let result =
            self.emit_indirect_call(callee, fn_ty, ret_ty.clone(), vec![value], lowerer, span);
        let callback_returns_promise = matches!(
            lowerer.typed.types.get(&arg.span),
            Some(Type::Function { ret, .. }) if matches!(**ret, Type::Promise(_))
        );
        if callback_returns_promise || ret_ty == IrType::Void {
            result
        } else {
            self.wrap_in_promise(result, ret_ty)
        }
    }

    /// Lower `f(args)`, `f?.(args)` and `(expr)(args)`.
    ///
    /// A named top-level function stays a direct call. A function-typed
    /// binding or an arbitrary callable expression becomes an indirect call
    /// through the closure object (the optional branch is still unobservable
    /// until nullable callables exist).
    pub(super) fn lower_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        _optional: bool,
        span: navascript_ast::Span,
        lowerer: &mut Lowerer,
    ) -> Value {
        // Stdlib member methods and JSON/Object statics (checker-resolved).
        if let ExprKind::Member {
            object, property, ..
        } = &callee.kind
        {
            let object_name = match &object.kind {
                ExprKind::Ident(name) => Some(name.as_str()),
                _ => None,
            };
            if object_name == Some("JSON")
                && self.lookup_binding("JSON").is_none()
                && (property == "stringify" || property == "parse")
            {
                return self.lower_json_call(property, args, span, lowerer);
            }
            if object_name == Some("Object")
                && self.lookup_binding("Object").is_none()
                && matches!(property.as_str(), "keys" | "values" | "entries")
            {
                let target = args.first().unwrap_or(object);
                return self.lower_object_util(property, target, lowerer);
            }
            if object_name == Some("Object")
                && self.lookup_binding("Object").is_none()
                && property == "assign"
            {
                return self.lower_object_assign(args, span, lowerer);
            }
            if object_name == Some("Date")
                && self.lookup_binding("Date").is_none()
                && property == "now"
            {
                return self.emit_owned_call("date_now", IrType::Number, Vec::new());
            }
            if object_name == Some("Array")
                && self.lookup_binding("Array").is_none()
                && property == "isArray"
            {
                let value = match args.first() {
                    Some(arg) => self.lower_expr(arg, lowerer),
                    None => Value::Null,
                };
                return self.emit_owned_call("gc_is_array", IrType::Boolean, vec![value]);
            }
            if object_name == Some("String")
                && self.lookup_binding("String").is_none()
                && matches!(property.as_str(), "fromCharCode" | "fromCodePoint")
            {
                // Codes travel as a number array (Darwin variadic FP passing
                // from textual IR proved unreliable); mode 0 = UTF-16 code
                // units, 1 = code points.
                let codes = self.fresh_value();
                self.emit(Instruction::ArrayNew {
                    result: codes,
                    element_ty: IrType::Number,
                    length: args.len() as u32,
                });
                for (index, arg) in args.iter().enumerate() {
                    let value = self.lower_expr(arg, lowerer);
                    self.emit(Instruction::ArraySet {
                        array: Value::Local(codes),
                        index: Value::Number(index as f64),
                        value,
                        element_ty: IrType::Number,
                    });
                }
                let mode = if property == "fromCharCode" { 0 } else { 1 };
                return self.emit_owned_call(
                    "str_from_codes",
                    IrType::String,
                    vec![Value::Local(codes), Value::BigInt(mode)],
                );
            }
            match lowerer.expr_ty(object) {
                IrType::String => {
                    return self.lower_string_method(property, object, args, span, lowerer);
                }
                IrType::Array(_) => {
                    return self.lower_array_method(property, object, args, span, lowerer);
                }
                _ => {}
            }
        }
        // `Math` object calls: folded in IR (max/min pairwise over the
        // runtime helpers, the rest as single intrinsic/runtime calls).
        if let ExprKind::Member {
            object, property, ..
        } = &callee.kind
        {
            if matches!(&object.kind, ExprKind::Ident(name) if name == "Math")
                && self.lookup_binding("Math").is_none()
                && matches!(
                    property.as_str(),
                    "max" | "min" | "abs" | "floor" | "ceil" | "round" | "sqrt" | "pow" | "random"
                )
            {
                return self.lower_math_call(property, args, span, lowerer);
            }
        }
        // Synchronous promise combinators (ADR-0029 extension): the checker
        // typed these calls precisely; lowering executes them immediately.
        if let ExprKind::Member {
            object, property, ..
        } = &callee.kind
        {
            if property == "resolve"
                && matches!(&object.kind, ExprKind::Ident(name) if name == "Promise")
                && self.lookup_binding("Promise").is_none()
            {
                return self.lower_promise_resolve(args, lowerer);
            }
            if (property == "then" || property == "catch")
                && matches!(
                    lowerer.typed.types.get(&object.span),
                    Some(Type::Promise(_))
                )
            {
                return self.lower_promise_method(property, object, args, span, lowerer);
            }
        }
        if let Some(mangled) = lowerer.typed.method_calls.get(&span).cloned() {
            let object = match &callee.kind {
                ExprKind::Member { object, .. } => self.lower_expr(object, lowerer),
                _ => {
                    lowerer.error("method call requires a receiver", callee.span);
                    Value::Null
                }
            };
            let mut call_args = vec![object];
            for arg in args {
                call_args.push(self.lower_expr(arg, lowerer));
            }
            let result_ty = lowerer.call_result_type(span);
            let result = if result_ty == IrType::Void {
                None
            } else {
                Some(self.fresh_value())
            };
            self.emit(Instruction::Call {
                result,
                result_ty,
                callee: mangled,
                args: call_args,
            });
            return result.map_or(Value::Null, Value::Local);
        }

        // JavaScript conversion globals (`Number(x)` etc.): user bindings win.
        if let ExprKind::Ident(name) = &callee.kind {
            if matches!(name.as_str(), "Number" | "String" | "Boolean")
                && self.lookup_binding(name).is_none()
            {
                return self.lower_conversion(name, args, span, lowerer);
            }
        }

        // A local binding of function type: load the closure value and call it.
        if let ExprKind::Ident(name) = &callee.kind {
            if let Some(binding) = self.lookup_binding(name) {
                let ty = binding.value_type();
                if matches!(ty, IrType::Function { .. }) {
                    let callee_value = self.load_binding(&binding);
                    let call_args = args
                        .iter()
                        .map(|arg| self.lower_expr(arg, lowerer))
                        .collect();
                    return self.emit_indirect_call(
                        callee_value,
                        ty,
                        lowerer.call_result_type(span),
                        call_args,
                        lowerer,
                        span,
                    );
                }
            }
        }

        // Any other callee expression that the checker gave a function type
        // (an arrow literal, a returned closure, a call result, a callable
        // object field, ...) is called through its closure object. A member of
        // a local binding is such a value; `console.log` and module namespace
        // members are named functions and stay on the direct path below.
        let is_named_member = match &callee.kind {
            ExprKind::Member { object, .. } => match &object.kind {
                ExprKind::Ident(name) => self.lookup_binding(name).is_none(),
                _ => false,
            },
            _ => false,
        };
        if !matches!(callee.kind, ExprKind::Ident(_)) && !is_named_member {
            let callee_value = self.lower_expr(callee, lowerer);
            let fn_ty = lowerer.expr_ty(callee);
            let call_args = args
                .iter()
                .map(|arg| self.lower_expr(arg, lowerer))
                .collect();
            return self.emit_indirect_call(
                callee_value,
                fn_ty,
                lowerer.call_result_type(span),
                call_args,
                lowerer,
                span,
            );
        }

        // Ordinary named-call path, including generic specialization.
        let callee_name = match &callee.kind {
            ExprKind::Ident(name) => name.clone(),
            ExprKind::Member {
                object, property, ..
            } => match &object.kind {
                ExprKind::Ident(object) => format!("{object}.{property}"),
                _ => {
                    lowerer.error("unsupported call target in IR", callee.span);
                    "unknown".to_owned()
                }
            },
            _ => {
                lowerer.error("unsupported call target in IR", callee.span);
                "unknown".to_owned()
            }
        };
        let arg_tys: Vec<IrType> = args.iter().map(|arg| lowerer.expr_ty(arg)).collect();
        let args: Vec<Value> = args
            .iter()
            .map(|arg| self.lower_expr(arg, lowerer))
            .collect();
        let args = self.box_overload_args(&callee_name, args, &arg_tys, lowerer);
        if (callee_name.contains('.') || callee_name == "unknown")
            && !Lowerer::is_known_builtin(&callee_name)
        {
            lowerer.error(
                format!("unsupported call target '{callee_name}' in IR"),
                callee.span,
            );
        }

        let (emitted_name, result_ty) = lowerer.specialize_if_generic(&callee_name, span);
        let result = match result_ty {
            IrType::Void => None,
            _ => Some(self.fresh_value()),
        };
        self.emit(Instruction::Call {
            result,
            result_ty,
            callee: emitted_name,
            args,
        });
        result.map_or(Value::Null, Value::Local)
    }
}

/// Static `typeof` name for a concrete IR type/value pair.
fn typeof_name(ty: &IrType, value: &Value) -> Option<&'static str> {
    match value {
        Value::Null => return Some("object"),
        Value::Undefined => return Some("undefined"),
        _ => {}
    }
    match ty {
        IrType::Number => Some("number"),
        IrType::BigInt => Some("bigint"),
        IrType::Boolean => Some("boolean"),
        IrType::String => Some("string"),
        IrType::Array(_) | IrType::Object(_) => Some("object"),
        IrType::Function { .. } => Some("function"),
        IrType::Undefined | IrType::Void => Some("undefined"),
        IrType::Dynamic | IrType::Opaque => None,
    }
}
