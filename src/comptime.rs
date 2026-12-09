//! Lowered compile-time execution.
//!
//! Scalar `#[comptime]` functions are kept through HIR and MIR. This module
//! executes that MIR in a bounded interpreter and folds calls whose arguments
//! are proven constant by the lowered representation. AST CTFE still owns
//! constants, reflection and procedural metadata; this is the runtime-like
//! path for ordinary scalar comptime functions.

use crate::{
    ast::{BinaryOp, UnaryOp},
    mir,
};
use std::collections::HashMap;

const MAX_STEPS: usize = 100_000;
const MAX_DEPTH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
enum Value {
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
}

fn step(steps: &mut usize) -> Result<(), String> {
    *steps += 1;
    if *steps > MAX_STEPS {
        Err(format!(
            "error[NOVA-CTFE017]: lowered comptime exceeded evaluation budget ({MAX_STEPS} steps)"
        ))
    } else {
        Ok(())
    }
}

fn operand(
    program: &mir::Program,
    _function: &mir::Function,
    locals: &[Option<Value>],
    value: &mir::Operand,
) -> Option<Value> {
    match value {
        mir::Operand::Local(id) => locals.get(*id).and_then(Clone::clone),
        mir::Operand::Int(value, _) => Some(Value::Int(*value)),
        mir::Operand::Float(value, _) => Some(Value::Float(*value)),
        mir::Operand::Bool(value) => Some(Value::Bool(*value)),
        mir::Operand::Str(value, _) => Some(Value::Str(value.clone())),
        mir::Operand::Unit => Some(Value::Unit),
        mir::Operand::Zero(ty) => match program.types.kind(*ty) {
            crate::types::TypeKind::Primitive(crate::types::Primitive::Bool) => {
                Some(Value::Bool(false))
            }
            crate::types::TypeKind::Primitive(crate::types::Primitive::Float(_)) => {
                Some(Value::Float(0.0))
            }
            crate::types::TypeKind::Primitive(crate::types::Primitive::Unit) => Some(Value::Unit),
            _ => Some(Value::Int(0)),
        },
    }
}

fn literal(value: Value, ty: crate::types::TypeId) -> mir::Operand {
    match value {
        Value::Int(value) => mir::Operand::Int(value, ty),
        Value::Float(value) => mir::Operand::Float(value, ty),
        Value::Bool(value) => mir::Operand::Bool(value),
        Value::Str(value) => mir::Operand::Str(value, ty),
        Value::Unit => mir::Operand::Unit,
    }
}

fn unary(op: UnaryOp, value: Value) -> Option<Value> {
    match (op, value) {
        (UnaryOp::Neg, Value::Int(value)) => value.checked_neg().map(Value::Int),
        (UnaryOp::Neg, Value::Float(value)) => Some(Value::Float(-value)),
        (UnaryOp::Not, Value::Bool(value)) => Some(Value::Bool(!value)),
        (UnaryOp::BitNot, Value::Int(value)) => Some(Value::Int(!value)),
        _ => None,
    }
}

fn binary(op: BinaryOp, left: Value, right: Value) -> Option<Value> {
    match (op, left, right) {
        (BinaryOp::Add, Value::Int(a), Value::Int(b)) => a.checked_add(b).map(Value::Int),
        (BinaryOp::Sub, Value::Int(a), Value::Int(b)) => a.checked_sub(b).map(Value::Int),
        (BinaryOp::Mul, Value::Int(a), Value::Int(b)) => a.checked_mul(b).map(Value::Int),
        (BinaryOp::Div, Value::Int(a), Value::Int(b)) => a.checked_div(b).map(Value::Int),
        (BinaryOp::Rem, Value::Int(a), Value::Int(b)) => a.checked_rem(b).map(Value::Int),
        (BinaryOp::Add, Value::Float(a), Value::Float(b)) => Some(Value::Float(a + b)),
        (BinaryOp::Sub, Value::Float(a), Value::Float(b)) => Some(Value::Float(a - b)),
        (BinaryOp::Mul, Value::Float(a), Value::Float(b)) => Some(Value::Float(a * b)),
        (BinaryOp::Div, Value::Float(a), Value::Float(b)) => Some(Value::Float(a / b)),
        (BinaryOp::Eq, a, b) => Some(Value::Bool(a == b)),
        (BinaryOp::Ne, a, b) => Some(Value::Bool(a != b)),
        (BinaryOp::Lt, Value::Int(a), Value::Int(b)) => Some(Value::Bool(a < b)),
        (BinaryOp::Le, Value::Int(a), Value::Int(b)) => Some(Value::Bool(a <= b)),
        (BinaryOp::Gt, Value::Int(a), Value::Int(b)) => Some(Value::Bool(a > b)),
        (BinaryOp::Ge, Value::Int(a), Value::Int(b)) => Some(Value::Bool(a >= b)),
        (BinaryOp::Lt, Value::Float(a), Value::Float(b)) => Some(Value::Bool(a < b)),
        (BinaryOp::Le, Value::Float(a), Value::Float(b)) => Some(Value::Bool(a <= b)),
        (BinaryOp::Gt, Value::Float(a), Value::Float(b)) => Some(Value::Bool(a > b)),
        (BinaryOp::Ge, Value::Float(a), Value::Float(b)) => Some(Value::Bool(a >= b)),
        (BinaryOp::And, Value::Bool(a), Value::Bool(b)) => Some(Value::Bool(a && b)),
        (BinaryOp::Or, Value::Bool(a), Value::Bool(b)) => Some(Value::Bool(a || b)),
        (BinaryOp::BitAnd, Value::Int(a), Value::Int(b)) => Some(Value::Int(a & b)),
        (BinaryOp::BitOr, Value::Int(a), Value::Int(b)) => Some(Value::Int(a | b)),
        (BinaryOp::BitXor, Value::Int(a), Value::Int(b)) => Some(Value::Int(a ^ b)),
        (BinaryOp::Shl, Value::Int(a), Value::Int(b)) => u32::try_from(b)
            .ok()
            .and_then(|shift| a.checked_shl(shift))
            .map(Value::Int),
        (BinaryOp::Shr, Value::Int(a), Value::Int(b)) => u32::try_from(b)
            .ok()
            .and_then(|shift| a.checked_shr(shift))
            .map(Value::Int),
        _ => None,
    }
}

fn eval_rvalue(
    program: &mir::Program,
    function: &mir::Function,
    locals: &[Option<Value>],
    value: &mir::Rvalue,
    depth: usize,
    steps: &mut usize,
) -> Result<Option<Value>, String> {
    step(steps)?;
    let result = match value {
        mir::Rvalue::Use(value) => operand(program, function, locals, value),
        mir::Rvalue::Unary(op, value) => {
            operand(program, function, locals, value).and_then(|value| unary(*op, value))
        }
        mir::Rvalue::Binary(op, left, right) => {
            let left = operand(program, function, locals, left);
            let right = operand(program, function, locals, right);
            left.zip(right)
                .and_then(|(left, right)| binary(*op, left, right))
        }
        mir::Rvalue::Cast(value, _) => operand(program, function, locals, value),
        mir::Rvalue::Call(id, args) if program.functions[*id].is_comptime => {
            let values = args
                .iter()
                .map(|arg| operand(program, function, locals, arg))
                .collect::<Option<Vec<_>>>();
            let Some(values) = values else {
                return Err(format!(
                    "error[NOVA-CTFE016]: comptime function '{}' requires compile-time constant arguments",
                    program.functions[*id].name
                ));
            };
            Some(execute(program, *id, values, depth + 1, steps)?)
        }
        mir::Rvalue::Call(_, _) => None,
        mir::Rvalue::ExceptionEnter
        | mir::Rvalue::ExceptionLeave
        | mir::Rvalue::ExceptionTake(_)
        | mir::Rvalue::ExceptionMatches(_)
        | mir::Rvalue::ExceptionCapture(_)
        | mir::Rvalue::ExceptionRethrow(_)
        | mir::Rvalue::ExceptionThrow(_) => None,
        _ => None,
    };
    Ok(result)
}

fn execute(
    program: &mir::Program,
    id: usize,
    args: Vec<Value>,
    depth: usize,
    steps: &mut usize,
) -> Result<Value, String> {
    if depth > MAX_DEPTH {
        return Err("error[NOVA-CTFE018]: lowered comptime recursion depth exceeds 64".into());
    }
    let function = &program.functions[id];
    if args.len() != function.params.len() {
        return Err(format!(
            "error[NOVA-CTFE015]: comptime function '{}' argument count mismatch",
            function.name
        ));
    }
    let mut locals = vec![None; function.locals.len()];
    for (param, value) in function.params.iter().zip(args) {
        locals[*param] = Some(value);
    }
    let mut block = 0;
    loop {
        step(steps)?;
        let current = function.blocks.get(block).ok_or_else(|| {
            format!(
                "error[NOVA-CTFE015]: invalid MIR block in '{}'",
                function.name
            )
        })?;
        for instruction in &current.instructions {
            match instruction {
                mir::Instruction::Assign { dst, value } => {
                    let result = eval_rvalue(program, function, &locals, value, depth, steps)?
                        .ok_or_else(|| format!("error[NOVA-CTFE015]: lowered comptime function '{}' uses an unsupported non-scalar operation", function.name))?;
                    locals[*dst] = Some(result);
                }
                mir::Instruction::Eval(value) => {
                    let _ = eval_rvalue(program, function, &locals, value, depth, steps)?
                        .ok_or_else(|| format!("error[NOVA-CTFE015]: lowered comptime function '{}' uses an unsupported expression", function.name))?;
                }
                mir::Instruction::StoreField { .. } | mir::Instruction::StoreDeref { .. } => {
                    return Err(format!(
                        "error[NOVA-CTFE015]: lowered comptime function '{}' cannot mutate memory",
                        function.name
                    ));
                }
            }
        }
        match current.terminator.as_ref().ok_or_else(|| {
            format!(
                "error[NOVA-CTFE015]: incomplete MIR for '{}'",
                function.name
            )
        })? {
            mir::Terminator::Goto(next) => block = *next,
            mir::Terminator::Branch {
                condition,
                then_bb,
                else_bb,
            } => {
                let condition = operand(program, function, &locals, condition)
                    .and_then(|value| match value {
                        Value::Bool(value) => Some(value),
                        _ => None,
                    })
                    .ok_or_else(|| {
                        format!(
                            "error[NOVA-CTFE015]: lowered comptime branch in '{}' is not boolean",
                            function.name
                        )
                    })?;
                block = if condition { *then_bb } else { *else_bb };
            }
            mir::Terminator::Return(value) => {
                return Ok(value
                    .as_ref()
                    .and_then(|value| operand(program, function, &locals, value))
                    .unwrap_or(Value::Unit));
            }
            mir::Terminator::Unreachable => {
                return Err(format!(
                    "error[NOVA-CTFE015]: lowered comptime function '{}' reached unreachable",
                    function.name
                ));
            }
        }
    }
}

fn optimize_function(program: &mir::Program, function: &mut mir::Function) -> Result<(), String> {
    let snapshot = function.clone();
    for block in &mut function.blocks {
        let mut constants = HashMap::<mir::LocalId, Value>::new();
        for instruction in &mut block.instructions {
            match instruction {
                mir::Instruction::Assign { dst, value } => {
                    // `Zero` is a typed aggregate/pointer initializer. The
                    // scalar interpreter represents zero as an integer, but
                    // rewriting a pointer/struct zero into `Int(0, ty)` would
                    // emit invalid LLVM such as `store ptr 0`.
                    if matches!(value, mir::Rvalue::Use(mir::Operand::Zero(_))) {
                        continue;
                    }
                    let invalidates_constants = rvalue_invalidates_constants(program, value);
                    let locals = (0..snapshot.locals.len())
                        .map(|id| constants.get(&id).cloned())
                        .collect::<Vec<_>>();
                    let mut steps = 0;
                    if let Some(result) =
                        eval_rvalue(program, &snapshot, &locals, value, 0, &mut steps)?
                    {
                        *value = mir::Rvalue::Use(literal(result.clone(), snapshot.locals[*dst]));
                        if invalidates_constants {
                            constants.clear();
                        }
                        constants.insert(*dst, result);
                    } else {
                        if invalidates_constants {
                            constants.clear();
                        }
                        constants.remove(dst);
                    }
                }
                mir::Instruction::Eval(value) => {
                    if rvalue_invalidates_constants(program, value) {
                        constants.clear();
                    }
                }
                mir::Instruction::StoreField { .. } | mir::Instruction::StoreDeref { .. } => {
                    // A store can change the value observed through any
                    // address passed to a call, including an `out` parameter.
                    constants.clear();
                }
            }
        }
    }
    Ok(())
}

fn rvalue_invalidates_constants(program: &mir::Program, value: &mir::Rvalue) -> bool {
    match value {
        // Only lowered scalar comptime calls are pure enough to preserve the
        // local constant environment. A normal call may write through a
        // pointer/reference argument, which is how `out` parameters work.
        mir::Rvalue::Call(id, _) => program
            .functions
            .get(*id)
            .map_or(true, |function| !function.is_comptime),
        mir::Rvalue::CallIndirect(_, _)
        | mir::Rvalue::ExceptionEnter
        | mir::Rvalue::ExceptionLeave
        | mir::Rvalue::ExceptionTake(_)
        | mir::Rvalue::ExceptionMatches(_)
        | mir::Rvalue::ExceptionCapture(_)
        | mir::Rvalue::ExceptionRethrow(_)
        | mir::Rvalue::ExceptionThrow(_) => true,
        _ => false,
    }
}

/// Execute lowered scalar comptime and fold its calls before code generation.
pub fn lower(mut program: mir::Program) -> Result<mir::Program, String> {
    for id in 0..program.functions.len() {
        if program.functions[id].is_comptime {
            continue;
        }
        let mut function = program.functions[id].clone();
        optimize_function(&program, &mut function)?;
        program.functions[id] = function;
    }
    Ok(program)
}
