//! Module-level emission: globals and function definitions.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use navascript_ir::{Instruction, IrFunction, IrModule, IrType, Terminator, ValueId};

use super::CodegenError;
use super::instructions::emit_instruction;
use super::runtime::{
    RUNTIME_DECLS, backend_string_bytes, encode_closure_flags, encode_field_names,
    encode_pointer_flags, escape_backend_string,
};
use super::types::{
    backend_type, backend_value, closure_fields, is_gc_pointer, type_descriptor, value_type,
    value_types,
};

/// Backend symbol for an IR function. A user-defined `main` gets a distinct
/// symbol from the process-entry shim (`navascript_main`).
pub(super) fn function_symbol(name: &str) -> String {
    if name == "main" {
        "navascript_user_main".to_owned()
    } else {
        format!("navascript_{name}")
    }
}

#[derive(Clone)]
pub(super) struct ObjectLayout {
    pub(super) names: String,
    pub(super) flags: String,
}

/// Static metadata referenced from generated code: object/closure field tables
/// and the type descriptors used by `console.log` for aggregate values.
#[derive(Clone, Default)]
pub(super) struct ModuleGlobals {
    pub(super) objects: BTreeMap<(String, String), ObjectLayout>,
    pub(super) descriptors: BTreeMap<String, String>,
}

pub(super) fn emit_module(module: &IrModule, target_triple: &str) -> Result<String, CodegenError> {
    let mut out = String::new();
    let _ = writeln!(out, "target triple = \"{target_triple}\"\n");
    for declaration in RUNTIME_DECLS {
        let _ = writeln!(out, "{declaration}");
    }
    let _ = writeln!(out);

    for global in &module.globals {
        let text = escape_backend_string(&global.value);
        let length = global.value.len() + 1;
        let _ = writeln!(
            out,
            "@g{} = private unnamed_addr constant [{length} x i8] c\"{text}\\00\"",
            global.id
        );
    }
    if !module.globals.is_empty() {
        let _ = writeln!(out);
    }

    // Object and closure field-name tables, per-field pointer masks and the
    // `console.log` type descriptors are module-level constants; collect every
    // distinct one before emitting function bodies.
    let mut layouts: BTreeSet<(String, String)> = BTreeSet::new();
    let mut descriptors: BTreeSet<String> = BTreeSet::new();
    for function in &module.functions {
        let types = value_types(function);
        for block in &function.blocks {
            for instruction in &block.instructions {
                match instruction {
                    Instruction::ObjectNew { fields, .. } => {
                        layouts.insert((encode_field_names(fields), encode_pointer_flags(fields)));
                    }
                    Instruction::ClosureNew {
                        fn_ty, captures, ..
                    } => {
                        let fields = closure_fields(fn_ty, captures);
                        layouts
                            .insert((encode_field_names(&fields), encode_closure_flags(captures)));
                    }
                    Instruction::Call { callee, args, .. }
                        if callee == "console.log"
                            || callee == "console.error"
                            || callee == "json_stringify" =>
                    {
                        if let Some(arg) = args.first() {
                            if let Some(descriptor) = type_descriptor(&value_type(arg, &types)) {
                                descriptors.insert(descriptor);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // Sorted insertion order makes the emitted IR byte-identical regardless
    // of hash-map iteration order.
    let objects: BTreeMap<(String, String), ObjectLayout> = layouts
        .into_iter()
        .enumerate()
        .map(|(index, (names, flags))| {
            (
                (names.clone(), flags.clone()),
                ObjectLayout {
                    names: format!("@obj_names_{index}"),
                    flags: format!("@obj_flags_{index}"),
                },
            )
        })
        .collect();
    for ((names_key, flags_key), layout) in &objects {
        let names_len = backend_string_bytes(names_key);
        let flags_len = backend_string_bytes(flags_key);
        let _ = writeln!(
            out,
            "{} = private unnamed_addr constant [{names_len} x i8] c\"{names_key}\"",
            layout.names
        );
        let _ = writeln!(
            out,
            "{} = private unnamed_addr constant [{flags_len} x i8] c\"{flags_key}\"",
            layout.flags
        );
    }
    let descriptors: BTreeMap<String, String> = descriptors
        .into_iter()
        .enumerate()
        .map(|(index, descriptor)| (descriptor, format!("@desc_{index}")))
        .collect();
    for (descriptor, symbol) in &descriptors {
        let _ = writeln!(
            out,
            "{symbol} = private unnamed_addr constant [{} x i8] c\"{descriptor}\\00\"",
            descriptor.len() + 1
        );
    }
    if !objects.is_empty() || !descriptors.is_empty() {
        let _ = writeln!(out);
    }
    let globals = ModuleGlobals {
        objects,
        descriptors,
    };

    for function in &module.functions {
        // ValueIds are per-function: each function needs its own type map, or
        // ID collisions would give call arguments the wrong backend type.
        let types = value_types(function);
        emit_function(function, &types, &globals, &mut out)?;
    }
    // The C runtime always calls `navascript_main`; the synthetic entry holds
    // top-level statements and now has a reserved name that user code cannot
    // collide with.
    let body = if module.function(navascript_ir::ENTRY_FUNCTION).is_some() {
        format!(
            "  call void @{}()\n",
            function_symbol(navascript_ir::ENTRY_FUNCTION)
        )
    } else {
        String::new()
    };
    out.push_str(&format!(
        "define void @navascript_main() {{\n{body}  ret void\n}}\n\n"
    ));
    Ok(out)
}

pub(super) fn emit_function(
    function: &IrFunction,
    types: &HashMap<ValueId, IrType>,
    globals: &ModuleGlobals,
    out: &mut String,
) -> Result<(), CodegenError> {
    let ret_ty = backend_type(&function.return_ty).map_err(|message| CodegenError { message })?;
    let params = function
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            backend_type(&param.ty)
                .map(|ty| format!("{ty} %p{index}"))
                .map_err(|message| CodegenError { message })
        })
        .collect::<Result<Vec<_>, _>>()?
        .join(", ");
    let _ = writeln!(
        out,
        "define {ret_ty} @{}({params}) {{",
        function_symbol(&function.name)
    );

    // Stack slots are all hoisted to the entry block so the GC root frame can
    // be registered before the first instruction runs.
    let mut allocs: Vec<(u32, IrType)> = Vec::new();
    for block in &function.blocks {
        for instruction in &block.instructions {
            if let Instruction::Alloc { slot, ty } = instruction {
                allocs.push((*slot, ty.clone()));
            }
        }
    }

    let mut root_cells: Vec<String> = Vec::new();
    for (slot, ty) in &allocs {
        if is_gc_pointer(ty) {
            root_cells.push(format!("%s{slot}"));
        }
    }
    for (index, param) in function.params.iter().enumerate() {
        if is_gc_pointer(&param.ty) {
            root_cells.push(format!("%gcp{index}"));
        }
    }
    for block in &function.blocks {
        for instruction in &block.instructions {
            if let Some(result) = instruction.result() {
                if is_gc_pointer(&instruction.result_type()) {
                    root_cells.push(format!("%gcr{result}"));
                }
            }
        }
    }

    for block in &function.blocks {
        let _ = writeln!(out, "bb{}:", block.id);
        if block.id == function.entry {
            // Stack-exhaustion guard: diagnose deep recursion against the
            // runtime floor instead of overflowing the host stack. The
            // check runs before any alloca so a rejected call allocates
            // nothing. A floor of 0 (uninitialised runtime) always passes.
            let entry = block.id;
            let _ = writeln!(out, "  %sp{entry} = call i64 @navascript_current_sp()");
            let _ = writeln!(out, "  %spend{entry} = call i64 @navascript_stack_floor()");
            let _ = writeln!(
                out,
                "  %spok{entry} = icmp uge i64 %sp{entry}, %spend{entry}"
            );
            let _ = writeln!(
                out,
                "  br i1 %spok{entry}, label %bb{entry}.cont, label %bb{entry}.overflow"
            );
            let _ = writeln!(out, "bb{entry}.overflow:");
            let _ = writeln!(out, "  call void @navascript_stack_overflow()");
            let _ = writeln!(out, "  unreachable");
            let _ = writeln!(out, "bb{entry}.cont:");
            for (slot, ty) in &allocs {
                let backend = backend_type(ty).map_err(|message| CodegenError { message })?;
                let _ = writeln!(out, "  %s{slot} = alloca {backend}");
            }
            for (slot, ty) in &allocs {
                if is_gc_pointer(ty) {
                    let _ = writeln!(out, "  store ptr null, ptr %s{slot}");
                }
            }
            for (index, param) in function.params.iter().enumerate() {
                if is_gc_pointer(&param.ty) {
                    let _ = writeln!(out, "  %gcp{index} = alloca ptr");
                    let _ = writeln!(out, "  store ptr null, ptr %gcp{index}");
                    let _ = writeln!(out, "  store ptr %p{index}, ptr %gcp{index}");
                }
            }
            for block in &function.blocks {
                for instruction in &block.instructions {
                    if let Some(result) = instruction.result() {
                        if is_gc_pointer(&instruction.result_type()) {
                            let _ = writeln!(out, "  %gcr{result} = alloca ptr");
                            let _ = writeln!(out, "  store ptr null, ptr %gcr{result}");
                        }
                    }
                }
            }
            if !root_cells.is_empty() {
                let count = root_cells.len();
                let _ = writeln!(out, "  %gc_cells = alloca [{count} x ptr]");
                for (index, cell) in root_cells.iter().enumerate() {
                    let _ = writeln!(
                        out,
                        "  %gc_cell{index} = getelementptr [{count} x ptr], ptr %gc_cells, i64 0, i64 {index}"
                    );
                    let _ = writeln!(out, "  store ptr {cell}, ptr %gc_cell{index}");
                }
                let _ = writeln!(
                    out,
                    "  call void @navascript_gc_push_frame(ptr %gc_cells, i64 {count})"
                );
            }
        }
        for instruction in &block.instructions {
            if matches!(instruction, Instruction::Alloc { .. }) {
                continue;
            }
            emit_instruction(instruction, types, globals, out)?;
            if let Some(result) = instruction.result() {
                if is_gc_pointer(&instruction.result_type()) {
                    let _ = writeln!(out, "  store ptr %v{result}, ptr %gcr{result}");
                }
            }
        }
        match &block.terminator {
            Some(Terminator::Return(None)) => {
                if !root_cells.is_empty() {
                    let _ = writeln!(out, "  call void @navascript_gc_pop_frame()");
                }
                let _ = writeln!(out, "  ret void");
            }
            Some(Terminator::Return(Some(value))) => {
                if !root_cells.is_empty() {
                    let _ = writeln!(out, "  call void @navascript_gc_pop_frame()");
                }
                let _ = writeln!(out, "  ret {} {}", ret_ty, backend_value(value));
            }
            Some(Terminator::Br(target)) => {
                let _ = writeln!(out, "  br label %bb{target}");
            }
            Some(Terminator::CondBr {
                cond,
                then_block,
                else_block,
            }) => {
                let _ = writeln!(
                    out,
                    "  br i1 {}, label %bb{}, label %bb{}",
                    backend_value(cond),
                    then_block,
                    else_block
                );
            }
            None => {
                return Err(CodegenError {
                    message: format!("block bb{} has no terminator", block.id),
                });
            }
        }
    }
    out.push_str("}\n\n");
    Ok(())
}
