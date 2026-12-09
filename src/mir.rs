//! Typed lower-level IR with explicit basic blocks, places and terminators.
use crate::{
    ast::{BinaryOp, UnaryOp},
    hir::{self, ExprKind, FunctionKind, Stmt},
    types::{Primitive, TypeId, TypeKind, Types},
};
use std::collections::{HashSet, VecDeque};

pub type BlockId = usize;
pub type LocalId = usize;
#[derive(Debug, Clone)]
pub struct Program {
    pub types: Types,
    pub functions: Vec<Function>,
}
#[derive(Debug, Clone)]
pub struct Function {
    pub name: String,
    pub params: Vec<LocalId>,
    pub locals: Vec<TypeId>,
    pub result: TypeId,
    pub blocks: Vec<BasicBlock>,
    pub kind: FunctionKind,
    pub c_variadic: bool,
    pub native_error: Option<TypeId>,
    pub is_comptime: bool,
}
#[derive(Debug, Clone, Default)]
pub struct BasicBlock {
    pub instructions: Vec<Instruction>,
    pub terminator: Option<Terminator>,
}
#[derive(Debug, Clone)]
pub enum Instruction {
    Assign {
        dst: LocalId,
        value: Rvalue,
    },
    StoreField {
        root: LocalId,
        pointer: bool,
        index: usize,
        value: Operand,
    },
    StoreDeref {
        pointer: LocalId,
        value: Operand,
    },
    Eval(Rvalue),
}
#[derive(Debug, Clone)]
pub struct Place {
    pub root: LocalId,
    pub projections: Vec<PlaceProjection>,
}
#[derive(Debug, Clone)]
pub enum PlaceProjection {
    Deref,
    Field(usize),
    Index(Operand),
}
#[derive(Debug, Clone)]
pub enum Rvalue {
    Use(Operand),
    Unary(UnaryOp, Operand),
    Binary(BinaryOp, Operand, Operand),
    Call(usize, Vec<Operand>),
    FnRef(usize, TypeId),
    CallIndirect(Operand, Vec<Operand>),
    StructInit(usize, Vec<Operand>),
    Field(Operand, usize),
    Array(Vec<Operand>),
    Index(Operand, Operand),
    Slice(Operand, Operand, Operand),
    AddressOf(Place),
    Deref(Operand),
    Cast(Operand, TypeId),
    DynObjectRef(Operand, String),
    /// Native exception ABI operations. `ExceptionEnter` performs the
    /// setjmp and links the current frame; `ExceptionTake` reads the payload
    /// selected by the non-zero setjmp return.
    ExceptionEnter,
    ExceptionLeave,
    ExceptionTake(TypeId),
    /// Test the concrete exception tag against a class hierarchy target.
    ExceptionMatches(TypeId),
    /// Snapshot the raw exception payload before the current frame is
    /// unwound. The pointer remains owned by the eventual matching handler.
    ExceptionCapture(TypeId),
    ExceptionThrow(Operand),
    /// Forward a previously captured payload after cleanup without changing
    /// its concrete exception type or freeing it.
    ExceptionRethrow(Operand),
}
#[derive(Debug, Clone)]
pub enum Operand {
    Local(LocalId),
    Int(i128, TypeId),
    Float(f64, TypeId),
    Bool(bool),
    Str(String, TypeId),
    Unit,
    Zero(TypeId),
}
#[derive(Debug, Clone)]
pub enum Terminator {
    Goto(BlockId),
    Branch {
        condition: Operand,
        then_bb: BlockId,
        else_bb: BlockId,
    },
    Return(Option<Operand>),
    Unreachable,
}
#[derive(Clone)]
struct Cleanup {
    expr: hir::Expr,
    owner: Option<LocalId>,
}
struct Builder {
    function: Function,
    current: BlockId,
    types: Types,
    loops: Vec<(BlockId, BlockId, usize)>,
    // One cleanup frame per active lexical scope. Entries are installed when
    // their `defer` declaration is reached, and executed in LIFO order.
    cleanups: Vec<Vec<Cleanup>>,
    /// Owner local -> bool local holding its initialized/not-moved state.
    drop_flags: std::collections::HashMap<LocalId, LocalId>,
    /// Fixed-array owner slots get independent flags. A moved slot is skipped
    /// while sibling elements still receive their destructor calls.
    slot_drop_flags: std::collections::HashMap<(LocalId, usize), LocalId>,
    /// Owning struct fields have independent initialization flags.
    field_drop_flags: std::collections::HashMap<(LocalId, usize), LocalId>,
}
impl Builder {
    fn new(f: &hir::Function, types: &Types) -> Self {
        Self {
            function: Function {
                name: f.name.clone(),
                params: f.params.clone(),
                locals: f.locals.iter().map(|l| l.ty).collect(),
                result: f.result,
                blocks: vec![BasicBlock::default()],
                kind: f.kind,
                c_variadic: f.c_variadic,
                native_error: f.native_error,
                is_comptime: f.is_comptime,
            },
            current: 0,
            types: types.clone(),
            loops: Vec::new(),
            cleanups: Vec::new(),
            drop_flags: std::collections::HashMap::new(),
            slot_drop_flags: std::collections::HashMap::new(),
            field_drop_flags: std::collections::HashMap::new(),
        }
    }
    fn new_block(&mut self) -> BlockId {
        let id = self.function.blocks.len();
        self.function.blocks.push(BasicBlock::default());
        id
    }
    fn temp(&mut self, ty: TypeId) -> LocalId {
        let id = self.function.locals.len();
        self.function.locals.push(ty);
        id
    }
    fn exception_payload_type(&mut self) -> TypeId {
        let byte = self.types.primitive(Primitive::Unsigned(8));
        self.types.intern(TypeKind::Pointer {
            element: byte,
            mutable: true,
        })
    }
    fn assign(&mut self, dst: LocalId, value: Rvalue) {
        self.function.blocks[self.current]
            .instructions
            .push(Instruction::Assign { dst, value });
    }
    fn end(&mut self, term: Terminator) {
        debug_assert!(self.function.blocks[self.current].terminator.is_none());
        self.function.blocks[self.current].terminator = Some(term);
    }
    fn is_terminated(&self) -> bool {
        self.function.blocks[self.current].terminator.is_some()
    }
    fn expression(&mut self, e: &hir::Expr) -> Operand {
        match &e.kind {
            ExprKind::Cast(inner) => {
                let val = self.expression(inner);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Cast(val, e.ty));
                Operand::Local(dst)
            }
            ExprKind::DynObjectRef { value, trait_key } => {
                let value = self.expression(value);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::DynObjectRef(value, trait_key.clone()));
                Operand::Local(dst)
            }
            ExprKind::ExceptionTake => {
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::ExceptionTake(e.ty));
                Operand::Local(dst)
            }
            ExprKind::ExceptionThrow(value) => {
                let value = self.expression(value);
                self.function.blocks[self.current]
                    .instructions
                    .push(Instruction::Eval(Rvalue::ExceptionThrow(value)));
                Operand::Unit
            }
            ExprKind::ExceptionLeave => {
                self.function.blocks[self.current]
                    .instructions
                    .push(Instruction::Eval(Rvalue::ExceptionLeave));
                Operand::Unit
            }
            ExprKind::Int(n) => Operand::Int(*n, e.ty),
            ExprKind::Float(n) => Operand::Float(*n, e.ty),
            ExprKind::Bool(b) => Operand::Bool(*b),
            ExprKind::Str(s) => Operand::Str(s.clone(), e.ty),
            ExprKind::Unit => Operand::Unit,
            ExprKind::If {
                condition,
                then_body,
                else_body,
                result,
            } => {
                let cond = self.expression(condition);
                let yes = self.new_block();
                let no = self.new_block();
                let join = self.new_block();
                self.end(Terminator::Branch {
                    condition: cond,
                    then_bb: yes,
                    else_bb: no,
                });
                self.current = yes;
                self.statements(then_body);
                if !self.is_terminated() {
                    self.end(Terminator::Goto(join));
                }
                self.current = no;
                self.statements(else_body);
                if !self.is_terminated() {
                    self.end(Terminator::Goto(join));
                }
                self.current = join;
                result.map_or(Operand::Unit, Operand::Local)
            }
            ExprKind::Block { body, result } => {
                self.statements(body);
                result.map_or(Operand::Unit, Operand::Local)
            }
            ExprKind::TryCatch {
                body,
                body_result,
                handlers,
                result,
            } => {
                let entered = self.temp(self.types.i32());
                self.assign(entered, Rvalue::ExceptionEnter);
                let condition = self.temp(self.types.boolean());
                self.assign(
                    condition,
                    Rvalue::Binary(
                        BinaryOp::Eq,
                        Operand::Local(entered),
                        Operand::Int(0, self.types.i32()),
                    ),
                );
                let normal = self.new_block();
                let handler_bb = self.new_block();
                let join = self.new_block();
                self.end(Terminator::Branch {
                    condition: Operand::Local(condition),
                    then_bb: normal,
                    else_bb: handler_bb,
                });

                // The leave operation is part of the active cleanup stack.
                // A return/break/continue from the body therefore restores
                // the previous frame before taking the control-flow exit.
                let exception_depth = self.cleanups.len();
                self.cleanups.push(vec![Cleanup {
                    expr: hir::Expr {
                        ty: self.types.unit(),
                        kind: ExprKind::ExceptionLeave,
                    },
                    owner: None,
                }]);
                self.current = normal;
                // Keep the body cleanup frame alive while the handler CFG is
                // emitted as well. A longjmp can occur before the lexical
                // block reaches its normal end.
                self.statements_preserve_scope(body);
                if !self.is_terminated() {
                    if let (Some(destination), Some(source)) = (result, body_result) {
                        self.assign(*destination, Rvalue::Use(Operand::Local(*source)));
                    }
                    self.unwind(exception_depth, None);
                    self.end(Terminator::Goto(join));
                }

                // Keep the body cleanups available for every possible handler
                // and dispatch by the concrete exception tag before the
                // synthetic `ExceptionTake` frees the payload.
                let exceptional_cleanups = self.cleanups.clone();
                let mut dispatch = handler_bb;
                for (index, handler) in handlers.iter().enumerate() {
                    self.current = dispatch;
                    let handler_entry = self.new_block();
                    let next_dispatch = if index + 1 < handlers.len() {
                        self.new_block()
                    } else {
                        self.new_block()
                    };
                    if let Some(catch_type) = handler.catch_type {
                        let condition = self.temp(self.types.boolean());
                        self.assign(condition, Rvalue::ExceptionMatches(catch_type));
                        self.end(Terminator::Branch {
                            condition: Operand::Local(condition),
                            then_bb: handler_entry,
                            else_bb: next_dispatch,
                        });
                    } else {
                        self.end(Terminator::Goto(handler_entry));
                    }

                    self.current = handler_entry;
                    self.cleanups = exceptional_cleanups.clone();
                    // The surface marker always puts `error = take()` first.
                    // Read the payload while the frame is live, then run the
                    // exact body cleanup stack before user handler code.
                    if let Some((first, rest)) = handler.body.split_first() {
                        self.statements(std::slice::from_ref(first));
                        if !self.is_terminated() {
                            self.unwind(exception_depth, None);
                            self.cleanups.truncate(exception_depth);
                            self.statements(rest);
                        }
                    } else {
                        self.unwind(exception_depth, None);
                        self.cleanups.truncate(exception_depth);
                    }
                    if !self.is_terminated() {
                        if let (Some(destination), Some(source)) = (result, handler.result) {
                            self.assign(*destination, Rvalue::Use(Operand::Local(source)));
                        }
                        self.end(Terminator::Goto(join));
                    }
                    dispatch = next_dispatch;
                }

                // No typed arm matched. Leave this frame and forward the same
                // payload to the caller's frame; the eventual matching catch
                // owns the allocation and performs the only free.
                self.current = dispatch;
                self.cleanups = exceptional_cleanups;
                let payload_type = self.exception_payload_type();
                let payload = self.temp(payload_type);
                self.assign(payload, Rvalue::ExceptionCapture(payload_type));
                self.unwind(exception_depth, None);
                self.cleanups.truncate(exception_depth);
                if !self.is_terminated() {
                    self.function.blocks[self.current]
                        .instructions
                        .push(Instruction::Eval(Rvalue::ExceptionRethrow(
                            Operand::Local(payload),
                        )));
                    self.end(Terminator::Unreachable);
                }
                self.cleanups.truncate(exception_depth);
                self.current = join;
                result.map_or(Operand::Unit, Operand::Local)
            }

            ExprKind::Zero => Operand::Zero(e.ty),
            ExprKind::Local(id) => Operand::Local(*id),
            ExprKind::MoveLocal(owner) => {
                // First snapshot the value, then invalidate its old owner.
                let snapshot = self.temp(e.ty);
                self.assign(snapshot, Rvalue::Use(Operand::Local(*owner)));
                if let Some(flag) = self.drop_flags.get(owner).copied() {
                    self.assign(flag, Rvalue::Use(Operand::Bool(false)));
                }
                Operand::Local(snapshot)
            }
            ExprKind::MoveField { root, index } => {
                // Snapshot the selected field before clearing its field-level
                // flag. The aggregate remains initialized and owns its siblings.
                let snapshot = self.temp(e.ty);
                self.assign(snapshot, Rvalue::Field(Operand::Local(*root), *index));
                if let Some(flag) = self.field_drop_flags.get(&(*root, *index)).copied() {
                    self.assign(flag, Rvalue::Use(Operand::Bool(false)));
                }
                Operand::Local(snapshot)
            }
            ExprKind::Unary(op, e) => {
                let inner = self.expression(e);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Unary(*op, inner));
                Operand::Local(dst)
            }
            ExprKind::Binary(left, op @ (BinaryOp::And | BinaryOp::Or), right) => {
                let lhs = self.expression(left);
                let rhs_bb = self.new_block();
                let skip_bb = self.new_block();
                let join_bb = self.new_block();
                let result = self.temp(self.types.boolean());
                let (yes, no, skip) = if *op == BinaryOp::And {
                    (rhs_bb, skip_bb, false)
                } else {
                    (skip_bb, rhs_bb, true)
                };
                self.end(Terminator::Branch {
                    condition: lhs,
                    then_bb: yes,
                    else_bb: no,
                });
                self.current = skip_bb;
                self.assign(result, Rvalue::Use(Operand::Bool(skip)));
                self.end(Terminator::Goto(join_bb));
                self.current = rhs_bb;
                let rhs = self.expression(right);
                self.assign(result, Rvalue::Use(rhs));
                self.end(Terminator::Goto(join_bb));
                self.current = join_bb;
                Operand::Local(result)
            }
            ExprKind::Binary(left, op, right) => {
                let lhs = self.expression(left);
                let rhs = self.expression(right);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Binary(*op, lhs, rhs));
                Operand::Local(dst)
            }
            ExprKind::FunctionRef(id) => {
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::FnRef(*id, e.ty));
                Operand::Local(dst)
            }
            ExprKind::CallIndirect(callee, args) => {
                let callee = self.expression(callee);
                let args = args.iter().map(|a| self.expression(a)).collect();
                if e.ty == self.types.unit() {
                    self.function.blocks[self.current]
                        .instructions
                        .push(Instruction::Eval(Rvalue::CallIndirect(callee, args)));
                    Operand::Unit
                } else {
                    let dst = self.temp(e.ty);
                    self.assign(dst, Rvalue::CallIndirect(callee, args));
                    Operand::Local(dst)
                }
            }
            ExprKind::Call(id, args) => {
                let args = args.iter().map(|a| self.expression(a)).collect();
                if e.ty == self.types.unit() {
                    self.function.blocks[self.current]
                        .instructions
                        .push(Instruction::Eval(Rvalue::Call(*id, args)));
                    Operand::Unit
                } else {
                    let dst = self.temp(e.ty);
                    self.assign(dst, Rvalue::Call(*id, args));
                    Operand::Local(dst)
                }
            }
            ExprKind::StructInit(id, fields) => {
                let values = fields.iter().map(|a| self.expression(a)).collect();
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::StructInit(*id, values));
                Operand::Local(dst)
            }
            ExprKind::Field(value, index) => {
                let base = self.expression(value);
                // Zero-sized unit fields can be selected for their evaluation
                // effects, but must not allocate an LLVM `void` local.
                if e.ty == self.types.unit() {
                    Operand::Unit
                } else {
                    let dst = self.temp(e.ty);
                    self.assign(dst, Rvalue::Field(base, *index));
                    Operand::Local(dst)
                }
            }
            ExprKind::TakeMatchField(parent, index) => {
                let ExprKind::Local(owner) = &parent.kind else {
                    unreachable!("match payload must reference a named local");
                };
                let base = Operand::Local(*owner);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Field(base, *index));
                // This is a MOVE, not a duplicate. Disable the enum's Drop
                // after snapshotting its sole live owner field.
                if let Some(flag) = self.drop_flags.get(owner).copied() {
                    self.assign(flag, Rvalue::Use(Operand::Bool(false)));
                }
                Operand::Local(dst)
            }
            ExprKind::Array(items) => {
                let values = items.iter().map(|a| self.expression(a)).collect();
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Array(values));
                Operand::Local(dst)
            }
            ExprKind::Index(array, index) => {
                let array = self.expression(array);
                let index = self.expression(index);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Index(array, index));
                Operand::Local(dst)
            }
            ExprKind::Slice { value, start, end } => {
                let value = self.expression(value);
                let start = self.expression(start);
                let end = self.expression(end);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Slice(value, start, end));
                Operand::Local(dst)
            }
            ExprKind::MoveIndex(array, index) => {
                let slot = match (&array.kind, &index.kind) {
                    (ExprKind::Local(root), ExprKind::Int(value)) if *value >= 0 => {
                        usize::try_from(*value).ok().map(|slot| (*root, slot))
                    }
                    _ => None,
                };
                let array = self.expression(array);
                let index = self.expression(index);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Index(array, index));
                if let Some(key) = slot {
                    if let Some(flag) = self.slot_drop_flags.get(&key).copied() {
                        self.assign(flag, Rvalue::Use(Operand::Bool(false)));
                    }
                }
                Operand::Local(dst)
            }
            ExprKind::DropStruct { root, fields } => {
                for (index, drop_fn) in fields {
                    let key = (*root, *index);
                    let field_flag = self.field_drop_flags.get(&key).copied();
                    if let Some(flag) = field_flag {
                        let drop_block = self.new_block();
                        let next_block = self.new_block();
                        self.end(Terminator::Branch {
                            condition: Operand::Local(flag),
                            then_bb: drop_block,
                            else_bb: next_block,
                        });
                        self.current = drop_block;
                        self.assign(flag, Rvalue::Use(Operand::Bool(false)));
                        let field_ty = match self.types.kind(self.function.locals[*root]) {
                            TypeKind::Struct(struct_id) => {
                                self.types.structs[struct_id].fields[*index].ty
                            }
                            _ => unreachable!("DropStruct root must be a struct"),
                        };
                        let field_value = self.temp(field_ty);
                        self.assign(field_value, Rvalue::Field(Operand::Local(*root), *index));
                        self.function.blocks[self.current]
                            .instructions
                            .push(Instruction::Eval(Rvalue::Call(
                                *drop_fn,
                                vec![Operand::Local(field_value)],
                            )));
                        self.end(Terminator::Goto(next_block));
                        self.current = next_block;
                    } else {
                        let field_ty = match self.types.kind(self.function.locals[*root]) {
                            TypeKind::Struct(struct_id) => {
                                self.types.structs[struct_id].fields[*index].ty
                            }
                            _ => unreachable!("DropStruct root must be a struct"),
                        };
                        let field_value = self.temp(field_ty);
                        self.assign(field_value, Rvalue::Field(Operand::Local(*root), *index));
                        self.function.blocks[self.current]
                            .instructions
                            .push(Instruction::Eval(Rvalue::Call(
                                *drop_fn,
                                vec![Operand::Local(field_value)],
                            )));
                    }
                }
                Operand::Unit
            }
            ExprKind::DropArray {
                root,
                element,
                len,
                drop_fn,
            } => {
                for index in (0..*len).rev() {
                    if let Some(flag) = self.slot_drop_flags.get(&(*root, index)).copied() {
                        let drop_block = self.new_block();
                        let next_block = self.new_block();
                        self.end(Terminator::Branch {
                            condition: Operand::Local(flag),
                            then_bb: drop_block,
                            else_bb: next_block,
                        });
                        self.current = drop_block;
                        self.assign(flag, Rvalue::Use(Operand::Bool(false)));
                        // The root remains the sole owner; each live slot is
                        // passed to its destructor without reading moved slots.
                        let element_tmp = self.temp(*element);
                        self.assign(
                            element_tmp,
                            Rvalue::Index(
                                Operand::Local(*root),
                                Operand::Int(index as i128, self.types.i32()),
                            ),
                        );
                        self.function.blocks[self.current]
                            .instructions
                            .push(Instruction::Eval(Rvalue::Call(
                                *drop_fn,
                                vec![Operand::Local(element_tmp)],
                            )));
                        self.end(Terminator::Goto(next_block));
                        self.current = next_block;
                    } else {
                        let element_tmp = self.temp(*element);
                        self.assign(
                            element_tmp,
                            Rvalue::Index(
                                Operand::Local(*root),
                                Operand::Int(index as i128, self.types.i32()),
                            ),
                        );
                        self.function.blocks[self.current]
                            .instructions
                            .push(Instruction::Eval(Rvalue::Call(
                                *drop_fn,
                                vec![Operand::Local(element_tmp)],
                            )));
                    }
                }
                Operand::Unit
            }
            ExprKind::AddressOf { place, .. } => {
                let mut projections = Vec::with_capacity(place.projections.len());
                for projection in &place.projections {
                    match projection {
                        hir::PlaceProjection::Deref => projections.push(PlaceProjection::Deref),
                        hir::PlaceProjection::Field(index) => {
                            projections.push(PlaceProjection::Field(*index))
                        }
                        hir::PlaceProjection::Index(index) => {
                            let operand = self.expression(index);
                            projections.push(PlaceProjection::Index(operand));
                        }
                    }
                }
                let dst = self.temp(e.ty);
                self.assign(
                    dst,
                    Rvalue::AddressOf(Place {
                        root: place.root,
                        projections,
                    }),
                );
                Operand::Local(dst)
            }
            ExprKind::Deref(ptr) => {
                let ptr = self.expression(ptr);
                let dst = self.temp(e.ty);
                self.assign(dst, Rvalue::Deref(ptr));
                Operand::Local(dst)
            }
        }
    }
    fn unwind(&mut self, target_depth: usize, returning: Option<LocalId>) {
        // Do not pop here: other CFG branches reuse the lexical compile-time
        // environment, while each emitted basic block keeps its own cleanup IR.
        let actions: Vec<Cleanup> = self.cleanups[target_depth..]
            .iter()
            .rev()
            .flat_map(|frame| frame.iter().rev().cloned())
            .collect();
        for action in actions {
            if action.owner.is_some() && action.owner == returning {
                continue;
            }
            if let Some(owner) = action.owner {
                if let Some(flag) = self.drop_flags.get(&owner).copied() {
                    // Destroy only live owners on this CFG path. A moved value
                    // keeps its payload bytes but never invokes Drop twice.
                    let drop_block = self.new_block();
                    let next_block = self.new_block();
                    self.end(Terminator::Branch {
                        condition: Operand::Local(flag),
                        then_bb: drop_block,
                        else_bb: next_block,
                    });
                    self.current = drop_block;
                    self.assign(flag, Rvalue::Use(Operand::Bool(false)));
                    self.expression(&action.expr);
                    self.end(Terminator::Goto(next_block));
                    self.current = next_block;
                    continue;
                }
            }
            self.expression(&action.expr);
        }
    }
    fn statements(&mut self, body: &[Stmt]) {
        self.statements_inner(body, false);
    }
    fn statements_preserve_scope(&mut self, body: &[Stmt]) {
        self.statements_inner(body, true);
    }
    fn statements_inner(&mut self, body: &[Stmt], preserve_scope: bool) {
        self.cleanups.push(Vec::new());
        for stmt in body {
            if self.is_terminated() {
                break;
            }
            match stmt {
                Stmt::Let { local, init } | Stmt::Set { local, value: init } => {
                    let value = self.expression(init);
                    self.assign(*local, Rvalue::Use(value));
                    if let Some(flag) = self.drop_flags.get(local).copied() {
                        self.assign(flag, Rvalue::Use(Operand::Bool(true)));
                    }
                    // Reinitializing an owner restores every subobject's
                    // initialized state, not just the aggregate root flag.
                    let field_flags: Vec<LocalId> = self
                        .field_drop_flags
                        .iter()
                        .filter_map(|((root, _), flag)| (*root == *local).then_some(*flag))
                        .collect();
                    for flag in field_flags {
                        self.assign(flag, Rvalue::Use(Operand::Bool(true)));
                    }
                    let slot_flags: Vec<LocalId> = self
                        .slot_drop_flags
                        .iter()
                        .filter_map(|((root, _), flag)| (*root == *local).then_some(*flag))
                        .collect();
                    for flag in slot_flags {
                        self.assign(flag, Rvalue::Use(Operand::Bool(true)));
                    }
                }
                Stmt::FieldSet {
                    root,
                    pointer,
                    index,
                    value,
                } => {
                    let value = self.expression(value);
                    self.function.blocks[self.current]
                        .instructions
                        .push(Instruction::StoreField {
                            root: *root,
                            pointer: *pointer,
                            index: *index,
                            value,
                        });
                    if let Some(flag) = self.field_drop_flags.get(&(*root, *index)).copied() {
                        self.assign(flag, Rvalue::Use(Operand::Bool(true)));
                    }
                }
                Stmt::DerefSet { local, value } => {
                    let value = self.expression(value);
                    self.function.blocks[self.current]
                        .instructions
                        .push(Instruction::StoreDeref {
                            pointer: *local,
                            value,
                        });
                }
                Stmt::Defer { expr, owner } => {
                    if let (Some(owner), ExprKind::DropArray { len, .. }) = (owner, &expr.kind) {
                        for slot in 0..*len {
                            let flag = self.temp(self.types.boolean());
                            self.assign(flag, Rvalue::Use(Operand::Bool(true)));
                            self.slot_drop_flags.insert((*owner, slot), flag);
                        }
                    }
                    if let (Some(owner), ExprKind::DropStruct { fields, .. }) = (owner, &expr.kind)
                    {
                        for (index, _) in fields {
                            let flag = self.temp(self.types.boolean());
                            self.assign(flag, Rvalue::Use(Operand::Bool(true)));
                            self.field_drop_flags.insert((*owner, *index), flag);
                        }
                    }
                    if let Some(owner) = owner {
                        if !self.drop_flags.contains_key(owner) {
                            let flag = self.temp(self.types.boolean());
                            self.assign(flag, Rvalue::Use(Operand::Bool(true)));
                            self.drop_flags.insert(*owner, flag);
                        }
                    }
                    self.cleanups.last_mut().unwrap().push(Cleanup {
                        expr: expr.clone(),
                        owner: *owner,
                    });
                }
                Stmt::Return(value) => {
                    // Evaluate return value before any cleanup. Snapshot it so
                    // deferred mutations cannot change the returned scalar.
                    let returned = value.as_ref().map(|v| self.expression(v));
                    let returned_owner = None;
                    let returned = returned.map(|v| {
                        let ty = operand_ty(&v, &self.function, &self.types)
                            .expect("HIR typechecked return");
                        let snapshot = self.temp(ty);
                        self.assign(snapshot, Rvalue::Use(v));
                        Operand::Local(snapshot)
                    });
                    self.unwind(0, returned_owner);
                    self.end(Terminator::Return(returned));
                }
                Stmt::Expr(e) => {
                    self.expression(e);
                    if matches!(&e.kind, ExprKind::ExceptionThrow(_)) {
                        self.end(Terminator::Unreachable);
                    }
                }
                Stmt::Unsafe(body) => {
                    self.statements(body);
                }
                Stmt::If {
                    condition,
                    then_body,
                    else_body,
                } => {
                    let cond = self.expression(condition);
                    let yes = self.new_block();
                    let no = self.new_block();
                    let join = self.new_block();
                    self.end(Terminator::Branch {
                        condition: cond,
                        then_bb: yes,
                        else_bb: no,
                    });
                    self.current = yes;
                    self.statements(then_body);
                    if !self.is_terminated() {
                        self.end(Terminator::Goto(join));
                    }
                    self.current = no;
                    if let Some(body) = else_body {
                        self.statements(body);
                    }
                    if !self.is_terminated() {
                        self.end(Terminator::Goto(join));
                    }
                    self.current = join;
                }
                Stmt::Break => {
                    let (_, after, depth) = *self.loops.last().expect("HIR validates break");
                    self.unwind(depth, None);
                    self.end(Terminator::Goto(after));
                }
                Stmt::Continue => {
                    let (next, _, depth) = *self.loops.last().expect("HIR validates continue");
                    self.unwind(depth, None);
                    self.end(Terminator::Goto(next));
                }
                Stmt::Loop(body) => {
                    let head = self.new_block();
                    let after = self.new_block();
                    self.end(Terminator::Goto(head));
                    self.current = head;
                    self.loops.push((head, after, self.cleanups.len()));
                    self.statements(body);
                    self.loops.pop();
                    if !self.is_terminated() {
                        self.end(Terminator::Goto(head));
                    }
                    self.current = after;
                }
                Stmt::For {
                    local,
                    start,
                    end,
                    body,
                } => {
                    let start_val = self.expression(start);
                    self.assign(*local, Rvalue::Use(start_val));
                    let end_val = self.expression(end);
                    let bound = self.temp(end.ty);
                    self.assign(bound, Rvalue::Use(end_val));
                    let check = self.new_block();
                    let loop_body = self.new_block();
                    let step = self.new_block();
                    let after = self.new_block();
                    self.end(Terminator::Goto(check));
                    self.current = check;
                    let cmp = self.temp(self.types.boolean());
                    self.assign(
                        cmp,
                        Rvalue::Binary(BinaryOp::Lt, Operand::Local(*local), Operand::Local(bound)),
                    );
                    self.end(Terminator::Branch {
                        condition: Operand::Local(cmp),
                        then_bb: loop_body,
                        else_bb: after,
                    });
                    self.current = loop_body;
                    self.loops.push((step, after, self.cleanups.len()));
                    self.statements(body);
                    self.loops.pop();
                    if !self.is_terminated() {
                        self.end(Terminator::Goto(step));
                    }
                    self.current = step;
                    self.assign(
                        *local,
                        Rvalue::Binary(
                            BinaryOp::Add,
                            Operand::Local(*local),
                            Operand::Int(1, start.ty),
                        ),
                    );
                    self.end(Terminator::Goto(check));
                    self.current = after;
                }
                Stmt::While { condition, body } => {
                    let check = self.new_block();
                    let loop_body = self.new_block();
                    let after = self.new_block();
                    self.end(Terminator::Goto(check));
                    self.current = check;
                    let cond = self.expression(condition);
                    self.end(Terminator::Branch {
                        condition: cond,
                        then_bb: loop_body,
                        else_bb: after,
                    });
                    self.current = loop_body;
                    self.loops.push((check, after, self.cleanups.len()));
                    self.statements(body);
                    self.loops.pop();
                    if !self.is_terminated() {
                        self.end(Terminator::Goto(check));
                    }
                    self.current = after;
                }
            }
        }
        if !preserve_scope && !self.is_terminated() {
            let depth = self.cleanups.len() - 1;
            self.unwind(depth, None);
        }
        if !preserve_scope {
            self.cleanups.pop();
        }
    }
    /// Wrap a `raises E` function in an implicit outer exception frame.
    ///
    /// A `try` expression owns the frame for a local catch. The function
    /// boundary is the complementary piece: if a nested call raises, this
    /// frame receives the longjmp, runs every lexical RAII/defer cleanup that
    /// HIR registered, restores the caller's frame, and rethrows the payload.
    fn native_boundary(&mut self, body: &[Stmt]) {
        let entered = self.temp(self.types.i32());
        self.assign(entered, Rvalue::ExceptionEnter);
        let condition = self.temp(self.types.boolean());
        self.assign(
            condition,
            Rvalue::Binary(
                BinaryOp::Eq,
                Operand::Local(entered),
                Operand::Int(0, self.types.i32()),
            ),
        );
        let normal = self.new_block();
        let handler = self.new_block();
        self.end(Terminator::Branch {
            condition: Operand::Local(condition),
            then_bb: normal,
            else_bb: handler,
        });

        // Keep the frame itself in the same cleanup stack as user defer and
        // Drop actions. Returns, breaks and continues from the body therefore
        // restore the caller frame before leaving this function.
        self.cleanups.push(vec![Cleanup {
            expr: hir::Expr {
                ty: self.types.unit(),
                kind: ExprKind::ExceptionLeave,
            },
            owner: None,
        }]);
        self.current = normal;
        self.statements_preserve_scope(body);
        if !self.is_terminated() {
            self.unwind(0, None);
            self.end(if self.function.result == self.types.unit() {
                Terminator::Return(None)
            } else {
                Terminator::Unreachable
            });
        }

        self.current = handler;
        // Read the payload while this frame is still linked. The cleanup
        // sequence below removes this frame before the rethrow reaches the
        // caller's frame.
        let payload_type = self.exception_payload_type();
        let payload = self.temp(payload_type);
        self.assign(payload, Rvalue::ExceptionCapture(payload_type));
        self.unwind(0, None);
        if !self.is_terminated() {
            self.function.blocks[self.current]
                .instructions
                .push(Instruction::Eval(Rvalue::ExceptionRethrow(
                    Operand::Local(payload),
                )));
            self.end(Terminator::Unreachable);
        }
    }
    /// Drop flags are discovered while walking the body, but an exception can
    /// jump out before the statement that registers a later cleanup executes.
    /// Initialize every flag at the entry block so exceptional cleanup can
    /// safely treat not-yet-constructed owners and fields as dead.
    fn initialize_drop_flags(&mut self) {
        // Native exception handlers are reachable before an arbitrary local
        // declaration in the protected body has executed. Give every
        // non-parameter local a zero placeholder at the entry block so a
        // conditional RAII cleanup can safely inspect its drop flag without
        // turning the exceptional CFG edge into an uninitialized read. The
        // corresponding flag is still false until the real declaration runs,
        // so this never observes or drops the placeholder as user data.
        let mut initializers = self
            .function
            .locals
            .iter()
            .enumerate()
            .filter(|(local, ty)| {
                !self.function.params.contains(local) && **ty != self.types.unit()
            })
            .map(|(local, ty)| Instruction::Assign {
                dst: local,
                value: Rvalue::Use(Operand::Zero(*ty)),
            })
            .collect::<Vec<_>>();
        let mut flags = self
            .drop_flags
            .values()
            .chain(self.slot_drop_flags.values())
            .chain(self.field_drop_flags.values())
            .copied()
            .collect::<Vec<_>>();
        flags.sort_unstable();
        flags.dedup();
        let flags = flags
            .into_iter()
            .map(|flag| Instruction::Assign {
                dst: flag,
                value: Rvalue::Use(Operand::Bool(false)),
            })
            .collect::<Vec<_>>();
        initializers.extend(flags);
        self.function.blocks[0]
            .instructions
            .splice(0..0, initializers);
    }
}
pub fn operand_ty(op: &Operand, f: &Function, types: &Types) -> Result<TypeId, String> {
    match op {
        Operand::Local(id) => f
            .locals
            .get(*id)
            .copied()
            .ok_or_else(|| format!("unknown local {id}")),
        Operand::Int(_, ty) | Operand::Float(_, ty) => Ok(*ty),
        Operand::Bool(_) => Ok(types.boolean()),
        Operand::Str(_, ty) => Ok(*ty),
        Operand::Unit => Ok(types.unit()),
        Operand::Zero(ty) => Ok(*ty),
    }
}
pub fn rvalue_ty(rv: &Rvalue, f: &Function, p: &Program) -> Result<TypeId, String> {
    let types = &p.types;
    match rv {
        Rvalue::Use(v) => operand_ty(v, f, types),
        Rvalue::Cast(_, to) => Ok(*to),
        Rvalue::Unary(_, v) => operand_ty(v, f, types),
        Rvalue::Binary(op, l, _) => {
            if matches!(
                op,
                BinaryOp::Eq
                    | BinaryOp::Ne
                    | BinaryOp::Lt
                    | BinaryOp::Le
                    | BinaryOp::Gt
                    | BinaryOp::Ge
                    | BinaryOp::And
                    | BinaryOp::Or
            ) {
                Ok(types.boolean())
            } else {
                operand_ty(l, f, types)
            }
        }
        Rvalue::Call(id, _) => p
            .functions
            .get(*id)
            .map(|f| f.result)
            .ok_or_else(|| format!("unknown function {id}")),
        Rvalue::FnRef(_, ty) => Ok(*ty),
        Rvalue::CallIndirect(fnptr, _) => match types.kind(operand_ty(fnptr, f, types)?) {
            TypeKind::Function { result, .. } => Ok(result),
            _ => Err("indirect call of nonfunction".into()),
        },
        Rvalue::StructInit(id, _) => types
            .named(&types.structs.get(*id).ok_or("unknown struct")?.name)
            .ok_or("unregistered struct".into()),
        Rvalue::Field(base, index) => {
            let b = operand_ty(base, f, types)?;
            match types.kind(b) {
                TypeKind::Struct(id) => types.structs[id]
                    .fields
                    .get(*index)
                    .map(|f| f.ty)
                    .ok_or("unknown field".into()),
                _ => Err("field base is not struct".into()),
            }
        }
        Rvalue::Array(values) => {
            if values.is_empty() {
                return Err("empty arrays unsupported".into());
            }
            let elem = operand_ty(&values[0], f, types)?;
            // Type is checked using the destination's declared array type below.
            let _ = elem;
            Err("array rvalue requires destination context".into())
        }
        Rvalue::Index(base, _) => match types.kind(operand_ty(base, f, types)?) {
            TypeKind::Array { element, .. }
            | TypeKind::Slice { element }
            | TypeKind::Pointer { element, .. } => Ok(element),
            TypeKind::Reference { element, .. } => match types.kind(element) {
                TypeKind::Array { element, .. }
                | TypeKind::Slice { element }
                | TypeKind::Pointer { element, .. } => Ok(element),
                _ => Err("indexing a non-array or non-pointer".into()),
            },
            _ => Err("indexing a non-array or non-pointer".into()),
        },
        Rvalue::Slice(base, _, _) => match types.kind(operand_ty(base, f, types)?) {
            TypeKind::Array { element, .. } | TypeKind::Slice { element } => types
                .find(&TypeKind::Slice { element })
                .ok_or_else(|| "slice type was not interned".to_string()),
            _ => Err("slicing a non-array or non-slice".into()),
        },
        Rvalue::AddressOf(_) => Err("address-of requires destination pointer context".into()),
        Rvalue::DynObjectRef(_, _) => {
            Err("dyn object construction requires destination context".into())
        }
        Rvalue::Deref(ptr) => match types.kind(operand_ty(ptr, f, types)?) {
            TypeKind::Pointer { element, .. } | TypeKind::Reference { element, .. } => Ok(element),
            _ => Err("dereferencing non-pointer".into()),
        },
        Rvalue::ExceptionEnter => Ok(types.i32()),
        Rvalue::ExceptionLeave | Rvalue::ExceptionThrow(_) | Rvalue::ExceptionRethrow(_) => {
            Ok(types.unit())
        }
        Rvalue::ExceptionTake(ty) => Ok(*ty),
        Rvalue::ExceptionMatches(_) => Ok(types.boolean()),
        Rvalue::ExceptionCapture(ty) => Ok(*ty),
    }
}
fn check_operand(
    op: &Operand,
    f: &Function,
    types: &Types,
    defined: &HashSet<LocalId>,
) -> Result<(), String> {
    if let Operand::Local(id) = op {
        if *id >= f.locals.len() {
            return Err(format!("use of invalid local {id}"));
        }
        if !defined.contains(id) {
            return Err(format!("use of uninitialized local {id} in '{}'", f.name));
        }
    }
    let _ = operand_ty(op, f, types)?;
    Ok(())
}
/// Verify that every address projection traverses a genuine struct/array.
fn place_type(place: &Place, f: &Function, types: &Types) -> Result<TypeId, String> {
    let mut current = *f
        .locals
        .get(place.root)
        .ok_or_else(|| format!("invalid place root {}", place.root))?;
    for projection in &place.projections {
        current = match projection {
            PlaceProjection::Deref => match types.kind(current) {
                TypeKind::Reference { element, .. } | TypeKind::Pointer { element, .. } => element,
                _ => return Err("dereferencing a non-pointer place".into()),
            },
            PlaceProjection::Field(field) => {
                let TypeKind::Struct(id) = types.kind(current) else {
                    return Err("field address on non-struct".into());
                };
                types.structs[id]
                    .fields
                    .get(*field)
                    .ok_or_else(|| "invalid field address projection".to_string())?
                    .ty
            }
            PlaceProjection::Index(index) => {
                if operand_ty(index, f, types)? != types.i32() {
                    return Err("array address index must be i32".into());
                }
                match types.kind(current) {
                    TypeKind::Array { element, .. }
                    | TypeKind::Slice { element }
                    | TypeKind::Pointer { element, .. } => element,
                    TypeKind::Reference { element, .. } => match types.kind(element) {
                        TypeKind::Array { element, .. }
                        | TypeKind::Slice { element }
                        | TypeKind::Pointer { element, .. } => element,
                        _ => return Err("indexed address requires an array or pointer".into()),
                    },
                    _ => return Err("indexed address requires an array or pointer".into()),
                }
            }
        };
    }
    Ok(current)
}
fn read_operands(rv: &Rvalue) -> Vec<&Operand> {
    match rv {
        Rvalue::Use(a)
        | Rvalue::Unary(_, a)
        | Rvalue::Cast(a, _)
        | Rvalue::Field(a, _)
        | Rvalue::Deref(a) => vec![a],
        Rvalue::Index(a, b) => vec![a, b],
        Rvalue::Slice(a, b, c) => vec![a, b, c],
        Rvalue::Binary(_, a, b) => vec![a, b],
        Rvalue::Call(_, values) | Rvalue::StructInit(_, values) | Rvalue::Array(values) => {
            values.iter().collect()
        }
        Rvalue::CallIndirect(ptr, args) => std::iter::once(ptr).chain(args.iter()).collect(),
        Rvalue::AddressOf(place) => place
            .projections
            .iter()
            .filter_map(|projection| match projection {
                PlaceProjection::Index(op) => Some(op),
                _ => None,
            })
            .collect(),
        Rvalue::DynObjectRef(value, _) => vec![value],
        Rvalue::ExceptionThrow(value) => vec![value],
        Rvalue::ExceptionEnter
        | Rvalue::ExceptionLeave
        | Rvalue::ExceptionTake(_)
        | Rvalue::ExceptionMatches(_)
        | Rvalue::ExceptionCapture(_) => vec![],
        Rvalue::ExceptionRethrow(value) => vec![value],
        Rvalue::FnRef(..) => vec![],
    }
}
fn successors(bb: &BasicBlock) -> Vec<BlockId> {
    match bb.terminator.as_ref() {
        Some(Terminator::Goto(id)) => vec![*id],
        Some(Terminator::Branch {
            then_bb, else_bb, ..
        }) => vec![*then_bb, *else_bb],
        _ => vec![],
    }
}
// Verify operand contracts before LLVM emits instructions. Type equality of an
// assignment's destination alone is not enough: LLVM requires both operands
// of arithmetic/comparison instructions to agree, and calls to respect their
// callee ABI. These checks also catch regressions in surface monomorphization.
fn verify_rvalue_contract(rv: &Rvalue, f: &Function, program: &Program) -> Result<(), String> {
    let types = &program.types;
    match rv {
        Rvalue::Binary(op, l, r) => {
            let lt = operand_ty(l, f, types)?;
            let rt = operand_ty(r, f, types)?;
            if lt != rt {
                return Err(format!(
                    "'{}': mismatched binary operands {} and {}",
                    f.name,
                    types.display(lt),
                    types.display(rt)
                ));
            }
            let numeric = types.numeric(lt);
            let character = lt == types.character();
            let integer = types.integer(lt).is_some();
            let boolean = lt == types.boolean();
            let valid = match op {
                BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                    numeric
                }
                BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => numeric || character,
                BinaryOp::BitAnd
                | BinaryOp::BitOr
                | BinaryOp::BitXor
                | BinaryOp::Shl
                | BinaryOp::Shr => integer,
                BinaryOp::And | BinaryOp::Or => boolean,
                BinaryOp::Eq | BinaryOp::Ne => {
                    numeric
                        || boolean
                        || character
                        || matches!(types.kind(lt), TypeKind::Pointer { .. })
                }
            };
            if !valid {
                return Err(format!(
                    "'{}': operator {op:?} is invalid for {}",
                    f.name,
                    types.display(lt)
                ));
            }
        }
        Rvalue::FnRef(id, ty) => {
            let callee = program
                .functions
                .get(*id)
                .ok_or("invalid function reference")?;
            if callee.c_variadic {
                return Err("function reference to variadic callee".into());
            }
            let wanted = TypeKind::Function {
                params: callee.params.iter().map(|i| callee.locals[*i]).collect(),
                result: callee.result,
            };
            if types.kind(*ty) != wanted {
                return Err("function reference ABI signature mismatch".into());
            }
        }
        Rvalue::CallIndirect(ptr, args) => {
            let TypeKind::Function { params, result: _ } = types.kind(operand_ty(ptr, f, types)?)
            else {
                return Err("invalid indirect call callee".into());
            };
            if params.len() != args.len() {
                return Err("indirect call arity mismatch".into());
            }
            for (got, expected) in args.iter().zip(params) {
                if operand_ty(got, f, types)? != expected {
                    return Err("indirect call argument ABI mismatch".into());
                }
            }
        }
        Rvalue::Call(id, args) => {
            let callee = program
                .functions
                .get(*id)
                .ok_or_else(|| format!("'{}': invalid callee {id}", f.name))?;
            let needed = callee.params.len();
            if args.len() < needed || (!callee.c_variadic && args.len() != needed) {
                return Err(format!(
                    "'{}': call to '{}' expects {}{} args, found {}",
                    f.name,
                    callee.name,
                    needed,
                    if callee.c_variadic { "+" } else { "" },
                    args.len()
                ));
            }
            for (pos, (actual, expected)) in args.iter().zip(callee.params.iter()).enumerate() {
                let got = operand_ty(actual, f, types)?;
                let param_ty = callee
                    .locals
                    .get(*expected)
                    .ok_or_else(|| format!("'{}': invalid parameter slot", callee.name))?;
                if got != *param_ty {
                    return Err(format!(
                        "'{}': call to '{}' arg {} expected {}, found {}",
                        f.name,
                        callee.name,
                        pos + 1,
                        types.display(*param_ty),
                        types.display(got)
                    ));
                }
            }
        }
        Rvalue::StructInit(id, values) => {
            let info = types
                .structs
                .get(*id)
                .ok_or_else(|| format!("'{}': invalid struct {id}", f.name))?;
            if info.fields.len() != values.len() {
                return Err(format!(
                    "'{}': struct '{}' initializer has {} fields; expected {}",
                    f.name,
                    info.name,
                    values.len(),
                    info.fields.len()
                ));
            }
            for (field, value) in info.fields.iter().zip(values) {
                let got = operand_ty(value, f, types)?;
                if got != field.ty {
                    return Err(format!(
                        "'{}': field '{}.{}' expected {}, found {}",
                        f.name,
                        info.name,
                        field.name,
                        types.display(field.ty),
                        types.display(got)
                    ));
                }
            }
        }
        Rvalue::Index(_, index) => {
            let ty = operand_ty(index, f, types)?;
            if ty != types.i32() {
                return Err(format!("'{}': array index must be i32", f.name));
            }
        }
        Rvalue::Slice(_, start, end) => {
            if operand_ty(start, f, types)? != types.i32()
                || operand_ty(end, f, types)? != types.i32()
            {
                return Err(format!("'{}': slice bounds must be i32", f.name));
            }
        }
        _ => {}
    }
    Ok(())
}
pub fn verify(program: &Program) -> Result<(), String> {
    for f in &program.functions {
        if !matches!(
            f.kind,
            FunctionKind::Defined | FunctionKind::GlobalGet { .. }
        ) {
            continue;
        }
        if f.blocks.is_empty() {
            return Err(format!("'{}' has no basic blocks", f.name));
        }
        let n = f.blocks.len();
        for (i, bb) in f.blocks.iter().enumerate() {
            if bb.terminator.is_none() {
                return Err(format!("'{}' bb{i} has no terminator", f.name));
            }
            for next in successors(bb) {
                if next >= n {
                    return Err(format!("'{}' bb{i} jumps outside function", f.name));
                }
            }
            for ins in &bb.instructions {
                if let Instruction::StoreField {
                    root,
                    pointer,
                    index,
                    value,
                } = ins
                {
                    let base = *f
                        .locals
                        .get(*root)
                        .ok_or_else(|| format!("'{}': invalid field base", f.name))?;
                    let struct_ty = if *pointer {
                        match program.types.kind(base) {
                            TypeKind::Pointer {
                                element,
                                mutable: true,
                            }
                            | TypeKind::Reference {
                                element,
                                mutable: true,
                            } => element,
                            _ => return Err("field store requires mutable pointer".into()),
                        }
                    } else {
                        base
                    };
                    let sid = match program.types.kind(struct_ty) {
                        TypeKind::Struct(sid) => sid,
                        _ => return Err("field store requires struct".into()),
                    };
                    let field = program.types.structs[sid]
                        .fields
                        .get(*index)
                        .ok_or("field store index out of bounds")?;
                    if operand_ty(value, f, &program.types)? != field.ty {
                        return Err(format!("'{}': field store type mismatch", f.name));
                    }
                }
                if let Instruction::StoreDeref { pointer, value } = ins {
                    let pointer_type = *f.locals.get(*pointer).ok_or("invalid pointer local")?;
                    let pointed_type = match program.types.kind(pointer_type) {
                        TypeKind::Pointer {
                            element,
                            mutable: true,
                        }
                        | TypeKind::Reference {
                            element,
                            mutable: true,
                        } => element,
                        _ => return Err("store through immutable or invalid pointer".into()),
                    };
                    if operand_ty(value, f, &program.types)? != pointed_type {
                        return Err("indirect store type mismatch".into());
                    }
                }
                if let Instruction::Assign { dst, value } = ins {
                    if *dst >= f.locals.len() {
                        return Err(format!("'{}' bb{i} assigns invalid local {dst}", f.name));
                    }
                    match value {
                        Rvalue::Cast(from, to) => {
                            let source = operand_ty(from, f, &program.types)?;
                            if *to != f.locals[*dst] {
                                return Err("cast destination type mismatch".into());
                            }
                            if !program.types.can_numeric_cast(source, *to) {
                                return Err(format!("invalid numeric cast in '{}'", f.name));
                            }
                        }
                        Rvalue::AddressOf(place) => {
                            let element_ty = place_type(place, f, &program.types)?;
                            if !matches!(program.types.kind(f.locals[*dst]),
                                TypeKind::Pointer{element,..}|TypeKind::Reference{element,..}
                                if element == element_ty)
                            {
                                return Err("invalid address-of destination type".into());
                            }
                        }
                        Rvalue::DynObjectRef(value, _) => {
                            let source = operand_ty(value, f, &program.types)?;
                            let valid = matches!(
                                (program.types.kind(source), program.types.kind(f.locals[*dst])),
                                (TypeKind::Reference { .. }, TypeKind::Reference { element, .. })
                                    if matches!(program.types.kind(element), TypeKind::TraitObject { .. })
                            );
                            if !valid {
                                return Err("invalid dyn trait object destination type".into());
                            }
                        }
                        Rvalue::Array(v) => match program.types.kind(f.locals[*dst]) {
                            TypeKind::Array { len, element } if len == v.len() => {
                                for item in v {
                                    if operand_ty(item, f, &program.types)? != element {
                                        return Err("array element type mismatch".into());
                                    }
                                }
                            }
                            _ => return Err("array destination length/type mismatch".into()),
                        },
                        _ => {
                            let ty = rvalue_ty(value, f, program)?;
                            if ty != f.locals[*dst] {
                                return Err(format!(
                                    "'{}' bb{i}: assignment type mismatch",
                                    f.name
                                ));
                            }
                        }
                    }
                }
            }
        }
        let mut reachable = HashSet::new();
        let mut q = VecDeque::from([0]);
        while let Some(b) = q.pop_front() {
            if reachable.insert(b) {
                q.extend(successors(&f.blocks[b]));
            }
        }
        let universe = (0..f.locals.len()).collect::<HashSet<_>>();
        let initial = f.params.iter().copied().collect::<HashSet<_>>();
        let mut out = vec![universe.clone(); n];
        let mut incoming = vec![HashSet::new(); n];
        let mut changed = true;
        while changed {
            changed = false;
            for i in 0..n {
                if !reachable.contains(&i) {
                    continue;
                }
                let ins = if i == 0 {
                    initial.clone()
                } else {
                    let preds = (0..n)
                        .filter(|p| reachable.contains(p) && successors(&f.blocks[*p]).contains(&i))
                        .collect::<Vec<_>>();
                    if let Some((first, rest)) = preds.split_first() {
                        let mut value = out[*first].clone();
                        for p in rest {
                            value.retain(|id| out[*p].contains(id));
                        }
                        value
                    } else {
                        HashSet::new()
                    }
                };
                let mut new_out = ins.clone();
                for instruction in &f.blocks[i].instructions {
                    if let Instruction::Assign { dst, .. } = instruction {
                        new_out.insert(*dst);
                    }
                }
                if incoming[i] != ins || out[i] != new_out {
                    incoming[i] = ins;
                    out[i] = new_out;
                    changed = true;
                }
            }
        }
        for i in 0..n {
            if !reachable.contains(&i) {
                continue;
            }
            let bb = &f.blocks[i];
            let mut initialized = incoming[i].clone();
            for instruction in &bb.instructions {
                match instruction {
                    Instruction::StoreField { root, value, .. } => {
                        if !initialized.contains(root) {
                            return Err(format!("field base local {root} is not initialized"));
                        }
                        check_operand(value, f, &program.types, &initialized)?;
                    }
                    Instruction::StoreDeref { pointer, value } => {
                        if !initialized.contains(pointer) {
                            return Err(format!("pointer local {pointer} is not initialized"));
                        }
                        check_operand(value, f, &program.types, &initialized)?;
                    }
                    Instruction::Assign { dst, value } => {
                        verify_rvalue_contract(value, f, program)?;
                        for op in read_operands(value) {
                            check_operand(op, f, &program.types, &initialized)?;
                        }
                        if let Rvalue::Index(_, idx) = value {
                            check_operand(idx, f, &program.types, &initialized)?;
                        }
                        if let Rvalue::AddressOf(place) = value {
                            if !initialized.contains(&place.root) {
                                return Err("address of uninitialized local".into());
                            }
                        }
                        initialized.insert(*dst);
                    }
                    Instruction::Eval(value) => {
                        verify_rvalue_contract(value, f, program)?;
                        for op in read_operands(value) {
                            check_operand(op, f, &program.types, &initialized)?;
                        }
                    }
                }
            }
            match bb.terminator.as_ref().unwrap() {
                Terminator::Return(value) => {
                    if let Some(v) = value {
                        check_operand(v, f, &program.types, &initialized)?;
                        if operand_ty(v, f, &program.types)? != f.result {
                            return Err("return type mismatch".into());
                        }
                    } else if f.result != program.types.unit() {
                        return Err("non-unit return has no value".into());
                    }
                }
                Terminator::Branch { condition, .. } => {
                    check_operand(condition, f, &program.types, &initialized)?;
                    if operand_ty(condition, f, &program.types)? != program.types.boolean() {
                        return Err("branch condition must be bool".into());
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}
pub fn lower(hir: &hir::Program) -> Result<Program, String> {
    let mut functions = Vec::new();
    for f in &hir.functions {
        let mut b = Builder::new(f, &hir.types);
        if matches!(
            f.kind,
            FunctionKind::Defined | FunctionKind::GlobalGet { .. }
        ) {
            if f.native_error.is_some() {
                b.native_boundary(&f.body);
            } else {
                b.statements(&f.body);
            }
            b.initialize_drop_flags();
            for block in &mut b.function.blocks {
                if block.terminator.is_none() {
                    // A unit function may omit the final `return;`. Treat the
                    // implicit end of its body as a normal void return. For
                    // value-returning functions, reaching the end remains a
                    // verified unreachable path.
                    block.terminator = Some(if f.result == hir.types.unit() {
                        Terminator::Return(None)
                    } else {
                        Terminator::Unreachable
                    });
                }
            }
        } else {
            b.function.blocks.clear();
        }
        functions.push(b.function);
    }
    let program = Program {
        types: hir.types.clone(),
        functions,
    };
    verify(&program)?;
    Ok(program)
}
