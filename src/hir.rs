//! Typed high-level IR: resolved function/local/field IDs and well-typed expressions.
use crate::{
    ast::{self, BinaryOp, UnaryOp},
    types::{Primitive, StructId, TypeId, TypeKind, Types},
};
use std::collections::{HashMap, HashSet};

pub type FunctionId = usize;
pub type LocalId = usize;

fn dyn_method_metadata(name: &str) -> Option<(String, String, usize)> {
    let rest = name.split_once("__nova_dyn__")?.1;
    let parts = rest.rsplitn(3, "__").collect::<Vec<_>>();
    let method = parts.first()?.to_string();
    let slot = parts.get(1)?.parse().ok()?;
    let trait_key = parts.get(2)?.to_string();
    Some((trait_key, method, slot))
}
#[derive(Debug, Clone)]
pub struct Program {
    pub types: Types,
    pub functions: Vec<Function>,
}
#[derive(Debug, Clone, Copy)]
pub enum FunctionKind {
    Defined,
    /// Compiler-generated lazy accessor for module-level runtime storage.
    GlobalGet {
        mutable: bool,
    },
    /// Compiler-generated synchronized whole-value assignment.
    GlobalSet,
    External,
    CompilerIntrinsic(crate::intrinsics::Intrinsic),
    LlvmIntrinsic(crate::llvm_intrinsics::Intrinsic),
    JsonWriter(StructId),
    JsonReader(StructId),
    JsonToString(StructId),
    DynMethod {
        slot: usize,
    },
}
#[derive(Debug, Clone)]
pub struct Function {
    pub name: String,
    pub params: Vec<LocalId>,
    pub locals: Vec<Local>,
    pub result: TypeId,
    pub body: Vec<Stmt>,
    pub kind: FunctionKind,
    pub c_variadic: bool,
    /// Payload type of a native `raises E` function. Native exceptions are
    /// represented as an outer MIR frame that cleans locals and rethrows to
    /// the caller when the function has no local catch boundary.
    pub native_error: Option<TypeId>,
    /// Scalar compile-time function. Kept in HIR so the lowered evaluator,
    /// rather than the AST walker, owns constant propagation and execution.
    pub is_comptime: bool,
}
#[derive(Debug, Clone)]
pub struct Local {
    pub name: String,
    pub ty: TypeId,
    pub mutable: bool,
}
#[derive(Debug, Clone)]
pub enum Stmt {
    Let {
        local: LocalId,
        init: Expr,
    },
    Defer {
        expr: Expr,
        owner: Option<LocalId>,
    },
    Set {
        local: LocalId,
        value: Expr,
    },
    DerefSet {
        local: LocalId,
        value: Expr,
    },
    FieldSet {
        root: LocalId,
        pointer: bool,
        index: usize,
        value: Expr,
    },
    Return(Option<Expr>),
    If {
        condition: Expr,
        then_body: Vec<Stmt>,
        else_body: Option<Vec<Stmt>>,
    },
    While {
        condition: Expr,
        body: Vec<Stmt>,
    },
    Loop(Vec<Stmt>),
    For {
        local: LocalId,
        start: Expr,
        end: Expr,
        body: Vec<Stmt>,
    },
    Break,
    Continue,
    Unsafe(Vec<Stmt>),
    Expr(Expr),
}
#[derive(Debug, Clone)]
pub struct Expr {
    pub ty: TypeId,
    pub kind: ExprKind,
}
/// An addressable location, not a value: projections never move the owner.
/// An index is evaluated once when the borrow is established.
#[derive(Debug, Clone)]
pub struct Place {
    pub root: LocalId,
    pub projections: Vec<PlaceProjection>,
}
#[derive(Debug, Clone)]
pub enum PlaceProjection {
    /// Follow a borrowed reference (or an explicitly unsafe raw pointer).
    Deref,
    Field(usize),
    Index(Expr),
}
#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
    Zero,
    /// Branches assign the same synthetic local without ever moving fields.
    If {
        condition: Box<Expr>,
        then_body: Vec<Stmt>,
        else_body: Vec<Stmt>,
        result: Option<LocalId>,
    },
    /// A scoped expression; its final value is moved to an outer result local.
    Block {
        body: Vec<Stmt>,
        result: Option<LocalId>,
    },
    /// Native exception boundary. The body runs with an exception frame; a
    /// longjmp selects the handler and the handler receives its payload via
    /// the first synthetic local in each handler.
    TryCatch {
        body: Vec<Stmt>,
        body_result: Option<LocalId>,
        handlers: Vec<ExceptionHandler>,
        result: Option<LocalId>,
    },
    Local(LocalId),
    Unary(UnaryOp, Box<Expr>),
    Binary(Box<Expr>, BinaryOp, Box<Expr>),
    Call(FunctionId, Vec<Expr>),
    FunctionRef(FunctionId),
    CallIndirect(Box<Expr>, Vec<Expr>),
    StructInit(StructId, Vec<Expr>),
    Field(Box<Expr>, usize),
    /// Compiler-generated enum match: consume its sole live owning payload.
    /// Unlike ordinary field projections, this transfers the whole owner and
    /// invalidates the enum temporary's Drop flag.
    TakeMatchField(Box<Expr>, usize),
    Array(Vec<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Slice {
        value: Box<Expr>,
        start: Box<Expr>,
        end: Box<Expr>,
    },
    /// Consumes one element of a fixed array. The ownership pass only creates
    /// this form for a direct array local; MIR clears that slot's drop flag.
    MoveIndex(Box<Expr>, Box<Expr>),
    /// Compiler-generated cleanup for a fixed array of owned structs.
    /// Consumes each element exactly once when its root is still live.
    DropArray {
        root: LocalId,
        element: TypeId,
        len: usize,
        drop_fn: FunctionId,
    },
    /// Drops direct owning struct fields independently, honoring field move flags.
    /// `fields` is stored in reverse declaration order.
    DropStruct {
        root: LocalId,
        fields: Vec<(usize, FunctionId)>,
    },
    AddressOf {
        place: Place,
        mutable: bool,
    },
    Deref(Box<Expr>),
    /// Consumes one owning field while preserving the rest of its aggregate.
    MoveField {
        root: LocalId,
        index: usize,
    },
    /// Consumes an owned local. MIR clears its drop flag after producing the value.
    MoveLocal(LocalId),
    Cast(Box<Expr>),
    DynObjectRef {
        value: Box<Expr>,
        trait_key: String,
    },
    ExceptionThrow(Box<Expr>),
    ExceptionLeave,
    ExceptionTake,
}
#[derive(Debug, Clone)]
pub struct ExceptionHandler {
    /// `None` is a catch-all arm. Typed arms are matched against the concrete
    /// exception type tag at runtime, including all class descendants.
    pub catch_type: Option<TypeId>,
    pub body: Vec<Stmt>,
    pub result: Option<LocalId>,
}
#[derive(Clone)]
struct Signature {
    id: FunctionId,
    params: Vec<TypeId>,
    result: TypeId,
    c_variadic: bool,
    is_unsafe: bool,
}
struct Resolver<'a> {
    signatures: &'a HashMap<String, Signature>,
    types: &'a mut Types,
    scopes: Vec<HashMap<String, LocalId>>,
    locals: Vec<Local>,
    result: TypeId,
    unsafe_depth: usize,
    loop_depth: usize,
}
impl<'a> Resolver<'a> {
    fn new(
        signatures: &'a HashMap<String, Signature>,
        types: &'a mut Types,
        result: TypeId,
    ) -> Self {
        Self {
            signatures,
            types,
            scopes: vec![HashMap::new()],
            locals: Vec::new(),
            result,
            unsafe_depth: 0,
            loop_depth: 0,
        }
    }
    fn find_local(&self, name: &str) -> Option<LocalId> {
        self.scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
    }
    fn declare(&mut self, name: &str, ty: TypeId, mutable: bool) -> Result<LocalId, String> {
        if self.scopes.last().unwrap().contains_key(name) {
            return Err(format!("duplicate local '{name}' in the same scope"));
        }
        if ty == self.types.unit() {
            return Err(format!("local '{name}' cannot have unit type"));
        }
        let id = self.locals.len();
        self.locals.push(Local {
            name: name.into(),
            ty,
            mutable,
        });
        self.scopes.last_mut().unwrap().insert(name.into(), id);
        Ok(id)
    }
    fn scoped(&mut self, body: &[ast::Stmt], unsafe_scope: bool) -> Result<Vec<Stmt>, String> {
        self.scopes.push(HashMap::new());
        if unsafe_scope {
            self.unsafe_depth += 1;
        }
        let resolved = self.block(body);
        if unsafe_scope {
            self.unsafe_depth -= 1;
        }
        self.scopes.pop();
        resolved
    }
    fn loop_scoped(&mut self, body: &[ast::Stmt]) -> Result<Vec<Stmt>, String> {
        self.loop_depth += 1;
        let result = self.scoped(body, false);
        self.loop_depth -= 1;
        result
    }
    /// Resolve an addressable place without moving its owning aggregate.
    /// A borrow may project through a reference or, within `unsafe`, a raw
    /// pointer. Keep the mutability of the *referent* separate from the
    /// mutability of the local binding (an immutable `&mut T` is writable).
    fn place(&mut self, value: &ast::Expr) -> Result<(Place, TypeId, bool), String> {
        use ast::Expr as A;
        match value {
            A::Var(name) => {
                let root = self
                    .find_local(name)
                    .ok_or_else(|| format!("unknown local '{name}'"))?;
                Ok((
                    Place {
                        root,
                        projections: Vec::new(),
                    },
                    self.locals[root].ty,
                    self.locals[root].mutable,
                ))
            }
            A::Deref(parent) => {
                let (mut place, parent_ty, _) = self.place(parent)?;
                let (element, mutable) = match self.types.kind(parent_ty) {
                    TypeKind::Reference { element, mutable } => (element, mutable),
                    TypeKind::Pointer { element, mutable } => {
                        if self.unsafe_depth == 0 {
                            return Err("raw pointer dereference requires unsafe".into());
                        }
                        (element, mutable)
                    }
                    _ => return Err("cannot borrow through a non-pointer value".into()),
                };
                place.projections.push(PlaceProjection::Deref);
                Ok((place, element, mutable))
            }
            A::Field(parent, name) => {
                let (mut place, parent_ty, binding_mutable) = self.place(parent)?;
                let (sid, mutable) = match self.types.kind(parent_ty) {
                    TypeKind::Struct(sid) => (sid, binding_mutable),
                    TypeKind::Reference { element, mutable } => {
                        let TypeKind::Struct(sid) = self.types.kind(element) else {
                            return Err(format!(
                                "cannot borrow field '{name}' of non-struct reference"
                            ));
                        };
                        place.projections.push(PlaceProjection::Deref);
                        (sid, mutable)
                    }
                    _ => return Err(format!("cannot borrow field '{name}' of non-struct")),
                };
                let (index, field) = self.types.structs[sid]
                    .fields
                    .iter()
                    .enumerate()
                    .find(|(_, field)| field.name == *name)
                    .ok_or_else(|| format!("unknown field '{name}'"))?;
                let ty = field.ty;
                place.projections.push(PlaceProjection::Field(index));
                Ok((place, ty, mutable))
            }
            A::Index(parent, index) => {
                let (mut place, parent_ty, mutable) = self.place(parent)?;
                let (element, len, pointer_mutability) = match self.types.kind(parent_ty) {
                    TypeKind::Array { element, len } => (element, Some(len), None),
                    TypeKind::Slice { element } => (element, None, None),
                    TypeKind::Pointer { element, mutable } => (element, None, Some(mutable)),
                    TypeKind::Reference { element, .. } => match self.types.kind(element) {
                        TypeKind::Array { element, len } => (element, Some(len), None),
                        TypeKind::Slice { element } => (element, None, None),
                        TypeKind::Pointer { element, mutable } => (element, None, Some(mutable)),
                        _ => return Err("indexing requires an array or pointer".into()),
                    },
                    _ => return Err("indexing requires an array or pointer".into()),
                };
                let i32_ty = self.types.i32();
                let index = self.expect(index, i32_ty)?;
                if let (Some(len), ExprKind::Int(n)) = (len, &index.kind) {
                    if *n < 0 || *n >= len as i128 {
                        return Err(format!(
                            "array borrow index {n} out of bounds (length {len})"
                        ));
                    }
                }
                place.projections.push(PlaceProjection::Index(index));
                Ok((place, element, pointer_mutability.unwrap_or(mutable)))
            }
            _ => Err("borrow requires an addressable local, field or indexed array element".into()),
        }
    }
    /// Lower a value block in a fresh lexical scope. The last expression is
    /// deliberately lowered *after* preceding lets so it sees their bindings.
    fn value_branch(
        &mut self,
        body: &[ast::Stmt],
        expected: Option<TypeId>,
        required: bool,
    ) -> Result<(Vec<Stmt>, Expr), String> {
        self.scopes.push(HashMap::new());
        let output = (|| {
            let (prefix, last) = match body.split_last() {
                Some((ast::Stmt::Tail(value), prefix)) => (prefix, Some(value)),
                _ => (body, None),
            };
            let statements = self.block(prefix)?;
            let tail = match last {
                Some(expr) => self.expr(expr, expected)?,
                None if !required => Expr {
                    ty: self.types.unit(),
                    kind: ExprKind::Unit,
                },
                None => return Err("if expression branch must yield a value".into()),
            };
            Ok((statements, tail))
        })();
        self.scopes.pop();
        output
    }
    fn fresh_expression_result(&mut self, ty: TypeId) -> Result<LocalId, String> {
        if matches!(self.types.kind(ty), TypeKind::Reference { .. }) {
            return Err("returning a borrow from a value block requires lifetime analysis".into());
        }
        let name = format!("__nova_expression_result_{}", self.locals.len());
        self.declare(&name, ty, true)
    }
    fn expect(&mut self, e: &ast::Expr, expected: TypeId) -> Result<Expr, String> {
        self.expr(e, Some(expected))
    }
    fn expr(&mut self, e: &ast::Expr, expected: Option<TypeId>) -> Result<Expr, String> {
        use ast::Expr as A;
        let (ty, kind) = match e {
            A::Yield(..) | A::Await(..) | A::Spread(..) => {
                return Err("compiler bug: suspension syntax reached typed HIR".into())
            }
            A::Lambda { .. } => return Err("compiler bug: lambda was not lifted".into()),
            A::MethodCall(..) | A::GenericCall(..) | A::GenericStructInit(..) => {
                return Err("compiler bug: surface expression reached typed HIR".into())
            }
            A::If {
                condition,
                then_body,
                else_body,
            } => {
                let bool_ty = self.types.boolean();
                let condition = self.expect(condition, bool_ty)?;
                let (mut then_stmts, then_value) = self.value_branch(then_body, expected, true)?;
                let (mut else_stmts, else_value) =
                    self.value_branch(else_body, Some(then_value.ty), true)?;
                if then_value.ty != else_value.ty {
                    return Err(format!(
                        "if branches disagree: expected {}, got {}",
                        self.types.display(then_value.ty),
                        self.types.display(else_value.ty)
                    ));
                }
                let ty = then_value.ty;
                let result = if ty == self.types.unit() {
                    None
                } else {
                    let local = self.fresh_expression_result(ty)?;
                    then_stmts.push(Stmt::Set {
                        local,
                        value: then_value,
                    });
                    else_stmts.push(Stmt::Set {
                        local,
                        value: else_value,
                    });
                    Some(local)
                };
                (
                    ty,
                    ExprKind::If {
                        condition: Box::new(condition),
                        then_body: then_stmts,
                        else_body: else_stmts,
                        result,
                    },
                )
            }
            A::Block(body) => {
                let (mut statements, tail) = self.value_branch(body, expected, false)?;
                let ty = tail.ty;
                let result = if ty == self.types.unit() {
                    None
                } else {
                    let local = self.fresh_expression_result(ty)?;
                    statements.push(Stmt::Set { local, value: tail });
                    Some(local)
                };
                (
                    ty,
                    ExprKind::Block {
                        body: statements,
                        result,
                    },
                )
            }
            A::MacroCall(..) => return Err("compiler bug: macro call reached typed HIR".into()),
            A::Cast(inner, target) => {
                let target = self.types.resolve(target)?;
                let inner = self.expr(inner, None)?;
                if matches!(self.types.kind(target), TypeKind::Function { .. })
                    && self.types.kind(inner.ty) == TypeKind::Primitive(Primitive::Unsigned(64))
                    && self.unsafe_depth == 0
                {
                    return Err(
                        "converting an integer into a function pointer requires unsafe".into(),
                    );
                }
                if matches!(self.types.kind(inner.ty), TypeKind::Pointer { .. })
                    && matches!(self.types.kind(target), TypeKind::Pointer { .. })
                    && self.unsafe_depth == 0
                {
                    return Err("casting between distinct pointer types requires unsafe".into());
                }
                // Raw addresses cross the 64-bit ABI only inside unsafe.
                // Safe Nova never exposes a pointer as an unchecked integer.
                if let (
                    TypeKind::Reference {
                        element: borrowed,
                        mutable: borrowed_mut,
                    },
                    TypeKind::Pointer {
                        element: pointed,
                        mutable: pointer_mut,
                    },
                ) = (self.types.kind(inner.ty), self.types.kind(target))
                {
                    if borrowed != pointed {
                        return Err(
                            "raw pointer from borrow must preserve the referenced element type"
                                .into(),
                        );
                    }
                    if pointer_mut && !borrowed_mut {
                        return Err(
                            "cannot create a mutable raw pointer from a shared borrow".into()
                        );
                    }
                    if self.unsafe_depth == 0 {
                        return Err("converting a borrow to a raw pointer requires unsafe".into());
                    }
                }
                let pointer_to_word = matches!(self.types.kind(inner.ty), TypeKind::Pointer { .. })
                    && self.types.kind(target) == TypeKind::Primitive(Primitive::Unsigned(64));
                let word_to_pointer = self.types.kind(inner.ty)
                    == TypeKind::Primitive(Primitive::Unsigned(64))
                    && matches!(self.types.kind(target), TypeKind::Pointer { .. });
                if (pointer_to_word || word_to_pointer) && self.unsafe_depth == 0 {
                    return Err("pointer-to-address casts require unsafe".into());
                }
                if !self.types.can_numeric_cast(inner.ty, target) {
                    return Err(format!(
                        "cannot cast {} to {}",
                        self.types.display(inner.ty),
                        self.types.display(target)
                    ));
                }
                (target, ExprKind::Cast(Box::new(inner)))
            }
            A::FunctionRef(name) => {
                let sig = self
                    .signatures
                    .get(name)
                    .ok_or_else(|| format!("unknown function reference '{name}'"))?;
                if sig.c_variadic {
                    return Err("variadic functions cannot be referenced as values".into());
                }
                if sig.is_unsafe {
                    return Err(format!("unsafe function '{name}' cannot be stored in a safe function pointer; effect-qualified function pointers are not supported yet"));
                }
                (
                    self.types.intern(TypeKind::Function {
                        params: sig.params.clone(),
                        result: sig.result,
                    }),
                    ExprKind::FunctionRef(sig.id),
                )
            }
            A::CallIndirect(callee, values) => {
                let callee = self.expr(callee, None)?;
                let TypeKind::Function { params, result } = self.types.kind(callee.ty) else {
                    return Err("attempt to call a non-function value".into());
                };
                if params.len() != values.len() {
                    return Err(format!(
                        "indirect call expects {} args, got {}",
                        params.len(),
                        values.len()
                    ));
                }
                let args = values
                    .iter()
                    .zip(params)
                    .map(|(e, ty)| self.expect(e, ty))
                    .collect::<Result<Vec<_>, _>>()?;
                (result, ExprKind::CallIndirect(Box::new(callee), args))
            }
            A::Zero(ty) => {
                let ty = self.types.resolve(ty)?;
                (ty, ExprKind::Zero)
            }
            A::Int(raw) => {
                let value: i128 = raw
                    .parse()
                    .map_err(|_| format!("integer literal '{raw}' is too large"))?;
                let ty = if let Some(hint) = expected.filter(|t| self.types.integer(*t).is_some()) {
                    hint
                } else if value <= i32::MAX as i128 {
                    self.types.i32()
                } else if value <= i64::MAX as i128 {
                    self.types.i64()
                } else {
                    return Err(format!(
                        "integer literal {value} exceeds supported default signed range"
                    ));
                };
                let (bits, signed) = self.types.integer(ty).unwrap();
                let max = if signed {
                    (1_i128 << (bits - 1)) - 1
                } else {
                    (1_i128 << bits) - 1
                };
                if value > max {
                    return Err(format!(
                        "integer literal {value} does not fit in {}",
                        self.types.display(ty)
                    ));
                }
                (ty, ExprKind::Int(value))
            }
            A::Float(raw) => {
                let ty = if let Some(hint) = expected.filter(|t| self.types.float(*t)) {
                    hint
                } else {
                    self.types.f64()
                };
                let value: f64 = raw
                    .parse()
                    .map_err(|_| format!("invalid floating point literal '{raw}'"))?;
                if !value.is_finite()
                    || matches!(
                        self.types.kind(ty),
                        TypeKind::Primitive(Primitive::Float(32))
                    ) && !(value as f32).is_finite()
                {
                    return Err(format!("floating literal '{raw}' is not representable"));
                }
                (ty, ExprKind::Float(value))
            }
            A::Bool(b) => (self.types.boolean(), ExprKind::Bool(*b)),
            A::Unit => (self.types.unit(), ExprKind::Unit),
            A::Str(raw) => {
                let value = unescape_string(raw)?;
                // A string literal is a NUL-terminated byte sequence. In a C
                // pointer context expose it directly as `*const u8`; otherwise
                // retain the managed text view used by the standard library.
                let literal_ty = expected
                    .filter(|expected| {
                        matches!(
                            self.types.kind(*expected),
                            TypeKind::Pointer { element, mutable: false }
                                if element == self.types.primitive(Primitive::Unsigned(8))
                        )
                    })
                    .unwrap_or_else(|| self.types.string());
                (literal_ty, ExprKind::Str(value))
            }
            A::Var(name) => {
                let id = self
                    .find_local(name)
                    .ok_or_else(|| format!("unknown local '{name}'"))?;
                (self.locals[id].ty, ExprKind::Local(id))
            }
            A::Unary(op, inner) => {
                let hint = if *op == UnaryOp::Not {
                    Some(self.types.boolean())
                } else {
                    expected
                };
                let inner = self.expr(inner, hint)?;
                match op {
                    UnaryOp::Neg if !self.types.numeric(inner.ty) => {
                        return Err("unary '-' requires numeric type".into())
                    }
                    UnaryOp::Not if inner.ty != self.types.boolean() => {
                        return Err("unary '!' requires bool".into())
                    }
                    UnaryOp::BitNot if self.types.integer(inner.ty).is_none() => {
                        return Err("unary '~' requires integer".into())
                    }
                    _ => {}
                }
                (inner.ty, ExprKind::Unary(*op, Box::new(inner)))
            }
            A::Binary(lhs, op, rhs) => {
                let arith = matches!(
                    op,
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem
                );
                let logical = matches!(op, BinaryOp::And | BinaryOp::Or);
                let bitwise = matches!(
                    op,
                    BinaryOp::BitAnd
                        | BinaryOp::BitOr
                        | BinaryOp::BitXor
                        | BinaryOp::Shl
                        | BinaryOp::Shr
                );
                let ordering = matches!(
                    op,
                    BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
                );
                let hint = if logical {
                    Some(self.types.boolean())
                } else if arith || bitwise {
                    expected.filter(|t| self.types.numeric(*t))
                } else {
                    None
                };
                let left = self.expr(lhs, hint)?;
                let right = self.expr(rhs, Some(left.ty))?;
                if left.ty != right.ty {
                    return Err(format!("operator '{op:?}' requires equal types"));
                }
                if arith && !self.types.numeric(left.ty) {
                    return Err(format!("operator '{op:?}' requires numeric operands"));
                }
                if bitwise && self.types.integer(left.ty).is_none() {
                    return Err(format!("operator '{op:?}' requires integer operands"));
                }
                if ordering && !self.types.numeric(left.ty) && left.ty != self.types.character() {
                    return Err("comparison requires numeric operands".into());
                }
                if logical && left.ty != self.types.boolean() {
                    return Err("logical operators require bool".into());
                }
                if !arith
                    && !bitwise
                    && !logical
                    && !ordering
                    && matches!(
                        self.types.kind(left.ty),
                        TypeKind::Struct(_)
                            | TypeKind::Array { .. }
                            | TypeKind::Primitive(Primitive::Str)
                    )
                {
                    // Lowering must not silently compare aggregates (or str
                    // pointers) by their storage representation. Report the
                    // *source expression* so an unsupported comparison can be
                    // distinguished from an incorrect type inferred upstream.
                    return Err(format!(
                        "operator '{op:?}' on '{}' requires an explicit equality implementation; left={lhs:?}, right={rhs:?}",
                        self.types.display(left.ty)
                    ));
                }
                let ty = if arith || bitwise {
                    left.ty
                } else {
                    self.types.boolean()
                };
                (ty, ExprKind::Binary(Box::new(left), *op, Box::new(right)))
            }
            A::Call(name, args) => {
                if name == "__nova_internal_try_catch" {
                    let Some(A::Block(body)) = args.first() else {
                        return Err("malformed native exception catch marker".into());
                    };
                    let catch_args = &args[1..];
                    if catch_args.is_empty() || catch_args.len() % 2 != 0 {
                        return Err("malformed native exception catch marker".into());
                    }
                    let body_expr = self.expr(&A::Block(body.clone()), expected)?;
                    let body_ty = body_expr.ty;
                    let ExprKind::Block {
                        body,
                        result: body_result,
                    } = body_expr.kind
                    else {
                        return Err("native exception body did not lower to a block".into());
                    };
                    let mut handlers = Vec::new();
                    for pair in catch_args.chunks_exact(2) {
                        let catch_type = match &pair[0] {
                            A::Str(_) => None,
                            A::Cast(inner, ty) => {
                                if !matches!(inner.as_ref(), A::Str(_)) {
                                    return Err("malformed typed native catch marker".into());
                                }
                                Some(self.types.resolve(ty)?)
                            }
                            _ => return Err("malformed native catch marker".into()),
                        };
                        let A::Block(handler) = &pair[1] else {
                            return Err("native exception handler did not lower to a block".into());
                        };
                        let handler_expr = self.expr(&A::Block(handler.clone()), Some(body_ty))?;
                        if handler_expr.ty != body_ty {
                            return Err("native exception handler has a different result type".into());
                        }
                        let ExprKind::Block {
                            body: handler,
                            result: handler_result,
                        } = handler_expr.kind
                        else {
                            return Err("native exception handler did not lower to a block".into());
                        };
                        handlers.push(ExceptionHandler {
                            catch_type,
                            body: handler,
                            result: handler_result,
                        });
                    }
                    let result = if body_ty == self.types.unit() {
                        None
                    } else {
                        Some(self.fresh_expression_result(body_ty)?)
                    };
                    return Ok(Expr {
                        ty: body_ty,
                        kind: ExprKind::TryCatch {
                            body,
                            body_result,
                            handlers,
                            result,
                        },
                    });
                }
                if name == "__nova_internal_exception_take" {
                    if !args.is_empty() {
                        return Err("exception payload access takes no arguments".into());
                    }
                    let ty = expected.ok_or_else(|| {
                        "exception payload type cannot be inferred in this catch block".to_string()
                    })?;
                    return Ok(Expr {
                        ty,
                        kind: ExprKind::ExceptionTake,
                    });
                }
                if name == "__nova_internal_throw" {
                    if args.len() != 1 {
                        return Err("throw expects exactly one exception value".into());
                    }
                    let value = self.expr(&args[0], None)?;
                    return Ok(Expr {
                        ty: self.types.unit(),
                        kind: ExprKind::ExceptionThrow(Box::new(value)),
                    });
                }
                if name == "__nova_internal_unsafe_expr" {
                    if args.len() != 1 {
                        return Err("unsafe expression requires one block".into());
                    }
                    self.unsafe_depth += 1;
                    let result = self.expr(&args[0], expected);
                    self.unsafe_depth -= 1;
                    return result;
                }
                let sig = self
                    .signatures
                    .get(name)
                    .ok_or_else(|| format!("unknown function '{name}'"))?
                    .clone();
                if sig.is_unsafe && self.unsafe_depth == 0 {
                    return Err(format!(
                        "call to unsafe function '{name}' requires an unsafe block"
                    ));
                }
                if (sig.c_variadic && args.len() < sig.params.len())
                    || (!sig.c_variadic && args.len() != sig.params.len())
                {
                    return Err(format!(
                        "function '{name}' expects {}{} arguments, got {}",
                        sig.params.len(),
                        if sig.c_variadic { " or more" } else { "" },
                        args.len()
                    ));
                }
                let mut resolved = Vec::with_capacity(args.len());
                for (arg, param) in args.iter().zip(&sig.params) {
                    resolved.push(self.expect(arg, *param)?);
                }
                for arg in args.iter().skip(sig.params.len()) {
                    let v = self.expr(arg, None)?;
                    if !matches!(
                        self.types.kind(v.ty),
                        TypeKind::Primitive(Primitive::Signed(_)|Primitive::Unsigned(_)|Primitive::Float(_)|Primitive::Bool|Primitive::Str)
                        // A temporary &T / &mut T passed inside `unsafe` is a
                        // native C pointer at the LLVM ABI boundary. Its
                        // borrow remains checked by the ownership pass.
                        | TypeKind::Pointer{..} | TypeKind::Reference{..}
                    ) {
                        return Err(format!(
                            "C vararg for '{name}' must be an ABI scalar or pointer; got {}",
                            self.types.display(v.ty)
                        ));
                    }
                    resolved.push(v);
                }
                (sig.result, ExprKind::Call(sig.id, resolved))
            }
            A::StructInit(name, values) => {
                let id = self
                    .types
                    .named(name)
                    .ok_or_else(|| format!("unknown struct '{name}'"))?;
                let struct_id = match self.types.kind(id) {
                    TypeKind::Struct(s) => s,
                    _ => return Err(format!("'{name}' is not a struct")),
                };
                let fields = self.types.structs[struct_id].fields.clone();
                if values.len() != fields.len() {
                    return Err(format!(
                        "struct '{name}' requires {} fields, got {}",
                        fields.len(),
                        values.len()
                    ));
                }
                let mut seen = HashMap::<&str, &ast::Expr>::new();
                for (name, value) in values {
                    if seen.insert(name, value).is_some() {
                        return Err(format!("duplicate field '{name}' in struct initializer"));
                    }
                }
                let mut resolved = Vec::new();
                for field in fields {
                    let value = seen
                        .get(field.name.as_str())
                        .ok_or_else(|| format!("missing field '{}' in '{name}'", field.name))?;
                    let member = self.expect(value, field.ty)?;
                    resolved.push(member);
                }
                for (key, _) in values {
                    if !self.types.structs[struct_id]
                        .fields
                        .iter()
                        .any(|f| &f.name == key)
                    {
                        return Err(format!("unknown field '{key}' in '{name}'"));
                    }
                }
                (id, ExprKind::StructInit(struct_id, resolved))
            }
            A::Field(value, name) => {
                // Surface's match desugaring creates a private named enum
                // temporary. Only owning matches may transfer a payload owner.
                let match_payload = matches!(value.as_ref(), A::Var(local)
                    if local.starts_with("__nova_match_") && name != "__nova_tag");
                let value = self.expr(value, None)?;
                let borrowed_match =
                    matches!(self.types.kind(value.ty), TypeKind::Reference { .. });
                // Field projections on references are implicitly dereferenced,
                // matching the surface semantics used by borrowed enum matches.
                let value = match self.types.kind(value.ty) {
                    TypeKind::Reference { element, .. } => Expr {
                        ty: element,
                        kind: ExprKind::Deref(Box::new(value)),
                    },
                    _ => value,
                };
                let sid = match self.types.kind(value.ty) {
                    TypeKind::Struct(s) => s,
                    _ => return Err(format!("cannot access field '{name}' on non-struct")),
                };
                let index = self.types.structs[sid]
                    .fields
                    .iter()
                    .position(|f| f.name == *name)
                    .ok_or_else(|| {
                        format!(
                            "unknown field '{name}' on '{}'",
                            self.types.structs[sid].name
                        )
                    })?;
                let payload_ty = self.types.structs[sid].fields[index].ty;
                if match_payload
                    && !borrowed_match
                    && field_has_drop(self.types, payload_ty, self.signatures)
                {
                    // The enum layout stores inactive variants as zeroed
                    // fields. This move is safe only if the active variant
                    // contains ONE owning payload; other fields must be Copy.
                    let variant_tag = name
                        .strip_prefix("__nova_variant_")
                        .and_then(|rest| rest.split_once('_'))
                        .and_then(|(tag, _)| tag.parse::<usize>().ok())
                        .ok_or("invalid compiler-generated enum payload name")?;
                    let owning_in_variant = self.types.structs[sid]
                        .fields
                        .iter()
                        .filter(|f| {
                            f.name
                                .strip_prefix("__nova_variant_")
                                .and_then(|rest| rest.split_once('_'))
                                .and_then(|(tag, _)| tag.parse::<usize>().ok())
                                == Some(variant_tag)
                        })
                        .filter(|f| field_has_drop(self.types, f.ty, self.signatures))
                        .count();
                    if owning_in_variant != 1 {
                        return Err(format!("matching variant tag {variant_tag} with multiple owning fields is not yet supported"));
                    }
                    (payload_ty, ExprKind::TakeMatchField(Box::new(value), index))
                } else {
                    (payload_ty, ExprKind::Field(Box::new(value), index))
                }
            }
            A::Array(items) => {
                if items.is_empty() {
                    return Err(
                        "empty array needs an explicit element type (not yet supported)".into(),
                    );
                }
                let (element, len) = if let Some(hint) = expected {
                    match self.types.kind(hint) {
                        TypeKind::Array { element, len } => (element, len),
                        _ => return Err("array literal requires array type".into()),
                    }
                } else {
                    let first = self.expr(&items[0], None)?;
                    (first.ty, items.len())
                };
                if len != items.len() {
                    return Err(format!(
                        "array requires {len} elements, got {}",
                        items.len()
                    ));
                }
                let elems = items
                    .iter()
                    .map(|i| self.expect(i, element))
                    .collect::<Result<Vec<_>, _>>()?;
                let ty = self.types.intern(TypeKind::Array { element, len });
                (ty, ExprKind::Array(elems))
            }
            A::Index(value, index) => {
                let value = self.expr(value, None)?;
                let element = match self.types.kind(value.ty) {
                    TypeKind::Array { element, .. }
                    | TypeKind::Slice { element }
                    | TypeKind::Pointer { element, .. } => element,
                    TypeKind::Reference { element, .. } => match self.types.kind(element) {
                        TypeKind::Array { element, .. }
                        | TypeKind::Slice { element }
                        | TypeKind::Pointer { element, .. } => element,
                        _ => return Err("indexing requires an array or pointer".into()),
                    },
                    _ => return Err("indexing requires an array or pointer".into()),
                };
                let i32ty = self.types.i32();
                let index = self.expect(index, i32ty)?;
                (element, ExprKind::Index(Box::new(value), Box::new(index)))
            }
            A::Slice { value, start, end } => {
                let value = self.expr(value, None)?;
                let element = match self.types.kind(value.ty) {
                    TypeKind::Array { element, .. } | TypeKind::Slice { element } => element,
                    _ => return Err("slicing requires an array or slice".into()),
                };
                let i32ty = self.types.i32();
                let start = self.expect(start, i32ty)?;
                let end = self.expect(end, i32ty)?;
                let ty = self.types.intern(TypeKind::Slice { element });
                (
                    ty,
                    ExprKind::Slice {
                        value: Box::new(value),
                        start: Box::new(start),
                        end: Box::new(end),
                    },
                )
            }
            A::AddressOf { mutable, value } => {
                let (place, element_ty, place_mutable) = self.place(value)?;
                if *mutable && !place_mutable {
                    return Err(format!(
                        "mutable borrow requires 'let mut {}'",
                        self.locals[place.root].name
                    ));
                }
                let ty = if let Some(expected) = expected {
                    match self.types.kind(expected) {
                        TypeKind::Reference {
                            element: _,
                            mutable: want,
                        } if !want && *mutable => {
                            return Err(
                                "mutable borrow cannot be coerced to shared dyn trait reference"
                                    .into(),
                            )
                        }
                        TypeKind::Reference {
                            element: object,
                            mutable: want,
                        } if want == *mutable
                            && matches!(self.types.kind(object), TypeKind::TraitObject { .. })
                            && element_ty != object =>
                        {
                            let trait_key = match self.types.kind(object) {
                                TypeKind::TraitObject { trait_name } => trait_name,
                                _ => unreachable!(),
                            };
                            let concrete = Expr {
                                ty: self.types.intern(TypeKind::Reference {
                                    element: element_ty,
                                    mutable: *mutable,
                                }),
                                kind: ExprKind::AddressOf {
                                    place,
                                    mutable: *mutable,
                                },
                            };
                            return Ok(Expr {
                                ty: expected,
                                kind: ExprKind::DynObjectRef {
                                    value: Box::new(concrete),
                                    trait_key,
                                },
                            });
                        }
                        TypeKind::Pointer {
                            element,
                            mutable: want,
                        } if element == element_ty && want == *mutable => {
                            if self.unsafe_depth == 0 {
                                return Err(
                                    "raw address-of requires unsafe; use a typed borrow &T instead"
                                        .into(),
                                );
                            }
                            expected
                        }
                        _ => self.types.intern(TypeKind::Reference {
                            element: element_ty,
                            mutable: *mutable,
                        }),
                    }
                } else {
                    self.types.intern(TypeKind::Reference {
                        element: element_ty,
                        mutable: *mutable,
                    })
                };
                (
                    ty,
                    ExprKind::AddressOf {
                        place,
                        mutable: *mutable,
                    },
                )
            }
            A::Deref(inner) => {
                let inner = self.expr(inner, None)?;
                let ty = match self.types.kind(inner.ty) {
                    TypeKind::Pointer { element, .. } => {
                        if self.unsafe_depth == 0 {
                            return Err("raw pointer dereference requires unsafe".into());
                        }
                        element
                    }
                    TypeKind::Reference { element, .. } => element,
                    _ => return Err("cannot dereference non-pointer".into()),
                };
                (ty, ExprKind::Deref(Box::new(inner)))
            }
        };
        if let Some(want) = expected {
            if ty != want {
                return Err(format!(
                    "expected {}, found {}",
                    self.types.display(want),
                    self.types.display(ty)
                ));
            }
        }
        Ok(Expr { ty, kind })
    }
    fn automatic_cleanup(&self, local: LocalId) -> Result<Option<Stmt>, String> {
        let owner_ty = self.locals[local].ty;
        // A fixed array owns every element. Emit one root-guarded cleanup,
        // otherwise marking the root as moved could skip some elements.
        if let TypeKind::Array { element, len } = self.types.kind(owner_ty) {
            if let TypeKind::Struct(sid) = self.types.kind(element) {
                let info = &self.types.structs[sid];
                let method = format!("{}__drop", info.name);
                if let Some(sig) = self.signatures.get(&method) {
                    if sig.params != vec![element] || sig.result != self.types.unit() {
                        return Err(format!(
                            "'{}::drop' must consume {} and return ()",
                            info.name, info.name
                        ));
                    }
                    return Ok(Some(Stmt::Defer {
                        expr: Expr {
                            ty: self.types.unit(),
                            kind: ExprKind::DropArray {
                                root: local,
                                element,
                                len,
                                drop_fn: sig.id,
                            },
                        },
                        owner: Some(local),
                    }));
                }
            }
            return Ok(None);
        }
        let TypeKind::Struct(struct_id) = self.types.kind(owner_ty) else {
            return Ok(None);
        };
        let info = &self.types.structs[struct_id];
        let symbol = format!("{}__drop", info.name);
        let Some(signature) = self.signatures.get(&symbol) else {
            return Ok(None);
        };
        if signature.params != vec![self.locals[local].ty] || signature.result != self.types.unit()
        {
            return Err(format!(
                "'{}::drop' must have signature fn drop(self: {}) -> ()",
                info.name, info.name
            ));
        }

        // For compiler-generated destructors whose owning members are direct
        // structs, emit field-wise cleanup. This is what makes partial moves
        // safe: MIR can skip exactly the fields transferred elsewhere.
        // Custom destructors and arrays keep the established whole-value path.
        let tagged_enum = info
            .fields
            .first()
            .is_some_and(|field| field.name == "__nova_tag");
        if !info.has_custom_drop && !tagged_enum {
            let mut fields = Vec::new();
            let mut supported = true;
            for (index, field) in info.fields.iter().enumerate().rev() {
                match self.types.kind(field.ty) {
                    TypeKind::Struct(field_struct) => {
                        let field_info = &self.types.structs[field_struct];
                        let field_symbol = format!("{}__drop", field_info.name);
                        if let Some(field_signature) = self.signatures.get(&field_symbol) {
                            fields.push((index, field_signature.id));
                        }
                    }
                    TypeKind::Array { element, .. }
                        if field_has_drop(self.types, element, self.signatures) =>
                    {
                        supported = false;
                    }
                    _ => {}
                }
            }
            if supported && !fields.is_empty() {
                return Ok(Some(Stmt::Defer {
                    expr: Expr {
                        ty: self.types.unit(),
                        kind: ExprKind::DropStruct {
                            root: local,
                            fields,
                        },
                    },
                    owner: Some(local),
                }));
            }
        }
        Ok(Some(Stmt::Defer {
            expr: Expr {
                ty: self.types.unit(),
                kind: ExprKind::Call(
                    signature.id,
                    vec![Expr {
                        ty: self.locals[local].ty,
                        kind: ExprKind::Local(local),
                    }],
                ),
            },
            owner: Some(local),
        }))
    }
    fn block(&mut self, body: &[ast::Stmt]) -> Result<Vec<Stmt>, String> {
        let mut out = Vec::new();
        for s in body {
            if stops_block(&out) {
                return Err("unreachable statement after unconditional transfer".into());
            }
            let stmt = match s {
                ast::Stmt::Match { .. } => return Err("compiler bug: match was not lowered".into()),
                ast::Stmt::ForEach { .. } => {
                    return Err(
                        "compiler bug: for-in iterator was not desugared before typed HIR".into(),
                    )
                }
                ast::Stmt::Let {
                    name,
                    mutable,
                    ty,
                    init,
                    defer,
                } => {
                    let ty = ty.as_ref().map(|t| self.types.resolve(t)).transpose()?;
                    let init = self.expr(init, ty)?;
                    let local_name = if name == "_" {
                        format!("__nova_discard_{}", self.locals.len())
                    } else {
                        name.clone()
                    };
                    let local = self.declare(&local_name, init.ty, *mutable)?;
                    out.push(Stmt::Let { local, init });
                    // A declaration-level explicit defer replaces the
                    // automatic destructor.
                    if let Some(deferred) = defer {
                        let cleanup = self.expr(deferred, None)?;
                        if cleanup.ty != self.types.unit() {
                            return Err("defer must call a function returning ()".into());
                        }
                        out.push(Stmt::Defer {
                            expr: cleanup,
                            owner: None,
                        });
                    } else if let Some(cleanup) = self.automatic_cleanup(local)? {
                        out.push(cleanup);
                    }
                    continue;
                }
                ast::Stmt::Defer(e) => {
                    let cleanup = self.expr(e, None)?;
                    if cleanup.ty != self.types.unit() {
                        return Err("defer must call a function returning ()".into());
                    }
                    Stmt::Defer {
                        expr: cleanup,
                        owner: None,
                    }
                }
                ast::Stmt::DerefSet { name, value } => {
                    let local = self
                        .find_local(name)
                        .ok_or_else(|| format!("unknown pointer or borrow '{name}'"))?;
                    let (target, raw_pointer) = match self.types.kind(self.locals[local].ty) {
                        TypeKind::Pointer {
                            element,
                            mutable: true,
                        } => {
                            if self.unsafe_depth == 0 {
                                return Err("writing through a raw pointer requires unsafe".into());
                            }
                            (element, true)
                        }
                        TypeKind::Reference {
                            element,
                            mutable: true,
                        } => (element, false),
                        _ => {
                            return Err(
                                "dereference assignment needs a mutable pointer or &mut borrow"
                                    .into(),
                            )
                        }
                    };
                    // Safe &mut references must not silently overwrite an
                    // owned object without invoking Drop. For *mut T inside
                    // unsafe, the caller explicitly owns initialization and
                    // destruction (e.g. Vec's initialized-length invariant).
                    if !raw_pointer {
                        if let TypeKind::Struct(struct_id) = self.types.kind(target) {
                            let name = &self.types.structs[struct_id].name;
                            if self.signatures.contains_key(&format!("{name}__drop")) {
                                return Err("overwriting an owned object through a borrow requires explicit replacement semantics".into());
                            }
                        }
                    }
                    Stmt::DerefSet {
                        local,
                        value: self.expect(value, target)?,
                    }
                }
                ast::Stmt::Set { name, value } => {
                    let replacement = name.strip_prefix(ast::REPLACE_PREFIX);
                    let actual_name = replacement.unwrap_or(name);
                    let local = self
                        .find_local(actual_name)
                        .ok_or_else(|| format!("unknown local '{actual_name}'"))?;
                    if replacement.is_some() {
                        let cleanup = self.automatic_cleanup(local)?.ok_or_else(|| {
                            format!(
                                "replace requires a droppable owner; '{actual_name}' has no Drop"
                            )
                        })?;
                        let Stmt::Defer { expr, .. } = cleanup else {
                            return Err(
                                "compiler bug: automatic owner cleanup is not a defer".into()
                            );
                        };
                        // The consuming cleanup moves the old owner. The Set
                        // below then reinitializes the same local.
                        out.push(Stmt::Expr(expr));
                    }
                    if !self.locals[local].mutable {
                        return Err(format!(
                            "cannot assign to immutable local '{actual_name}'; use 'let mut'"
                        ));
                    }
                    let ty = self.locals[local].ty;
                    // Ownership pass checks whether the former value was moved;
                    // only then is reinitialization of an owned local legal.
                    Stmt::Set {
                        local,
                        value: self.expect(value, ty)?,
                    }
                }
                ast::Stmt::FieldSet { index: Some(_), .. } => {
                    return Err("indexed assignment is only available to AST processors".into())
                }
                ast::Stmt::FieldSet {
                    root,
                    field,
                    index: None,
                    op,
                    value,
                } => {
                    let local = self
                        .find_local(root)
                        .ok_or_else(|| format!("unknown local '{root}'"))?;
                    let root_ty = self.locals[local].ty;
                    let (struct_ty, pointer) = match self.types.kind(root_ty) {
                        TypeKind::Struct(_) => {
                            if !self.locals[local].mutable {
                                return Err(format!("cannot assign to field of immutable local '{root}'; declare it with 'let mut'"));
                            }
                            (root_ty, false)
                        }
                        TypeKind::Pointer {
                            element,
                            mutable: true,
                        } => {
                            if self.unsafe_depth == 0 {
                                return Err(format!(
                                    "writing through '*mut' '{root}' requires an unsafe block"
                                ));
                            }
                            (element, true)
                        }
                        TypeKind::Reference {
                            element,
                            mutable: true,
                        } => (element, true),
                        TypeKind::Reference { mutable: false, .. } => {
                            return Err(format!("cannot assign through immutable borrow '{root}'"))
                        }
                        TypeKind::Pointer { mutable: false, .. } => {
                            return Err(format!("cannot write through '*const' '{root}'"))
                        }
                        _ => {
                            return Err(format!(
                                "'{root}' is not a struct or mutable pointer to struct"
                            ))
                        }
                    };
                    let sid = match self.types.kind(struct_ty) {
                        TypeKind::Struct(sid) => sid,
                        _ => return Err(format!("'{root}' does not refer to a struct")),
                    };
                    let info = &self.types.structs[sid];
                    let index = info
                        .fields
                        .iter()
                        .position(|f| f.name == *field)
                        .ok_or_else(|| format!("unknown field '{field}' on '{}'", info.name))?;
                    let field_ty = info.fields[index].ty;
                    // Direct local fields are checked by ownership.rs: an
                    // owning field may be assigned only after it was moved.
                    // Through pointers/references we cannot prove the previous
                    // initialization state, so keep rejecting owning writes.
                    if pointer {
                        if let TypeKind::Struct(own) = self.types.kind(field_ty) {
                            let inner = &self.types.structs[own];
                            if inner.is_class
                                || self
                                    .signatures
                                    .contains_key(&format!("{}__drop", inner.name))
                            {
                                return Err(format!("overwriting owning field '{field}' through a pointer requires explicit move/destruction semantics"));
                            }
                        }
                    }
                    if op.is_some() {
                        return Err(
                            "compiler bug: compound field assignment was not lowered".into()
                        );
                    }
                    Stmt::FieldSet {
                        root: local,
                        pointer,
                        index,
                        value: self.expect(value, field_ty)?,
                    }
                }
                ast::Stmt::CompoundSet { name, op, value } => {
                    let local = self
                        .find_local(name)
                        .ok_or_else(|| format!("unknown local '{name}'"))?;
                    if !self.locals[local].mutable {
                        return Err(format!(
                            "cannot modify immutable local '{name}'; use 'let mut'"
                        ));
                    }
                    let lhs = ast::Expr::Var(name.clone());
                    let combined = ast::Expr::Binary(Box::new(lhs), *op, Box::new(value.clone()));
                    let ty = self.locals[local].ty;
                    Stmt::Set {
                        local,
                        value: self.expect(&combined, ty)?,
                    }
                }
                ast::Stmt::Return(v) => {
                    let v = match v {
                        Some(v) if self.result != self.types.unit() => {
                            Some(self.expect(v, self.result)?)
                        }
                        Some(_) => {
                            return Err("unit function uses 'return;' without a value".into())
                        }
                        None if self.result == self.types.unit() => None,
                        None => return Err("non-unit function must return a value".into()),
                    };
                    Stmt::Return(v)
                }
                ast::Stmt::If {
                    condition,
                    then_body,
                    else_body,
                } => {
                    let condition = self.expect(condition, self.types.boolean())?;
                    let then_body = self.scoped(then_body, false)?;
                    let else_body = else_body
                        .as_ref()
                        .map(|b| self.scoped(b, false))
                        .transpose()?;
                    Stmt::If {
                        condition,
                        then_body,
                        else_body,
                    }
                }
                ast::Stmt::While { condition, body } => {
                    let condition = self.expect(condition, self.types.boolean())?;
                    let body = self.loop_scoped(body)?;
                    Stmt::While { condition, body }
                }
                ast::Stmt::Loop(body) => Stmt::Loop(self.loop_scoped(body)?),
                ast::Stmt::For {
                    name,
                    start,
                    end,
                    body,
                } => {
                    let start = self.expr(start, None)?;
                    if self.types.integer(start.ty).is_none() {
                        return Err("for range requires an integer start".into());
                    }
                    let end = self.expect(end, start.ty)?;
                    self.scopes.push(HashMap::new());
                    let loop_result: Result<Stmt, String> = (|| -> Result<Stmt, String> {
                        let local = self.declare(name, start.ty, false)?;
                        let body = self.loop_scoped(body)?;
                        Ok(Stmt::For {
                            local,
                            start,
                            end,
                            body,
                        })
                    })();
                    self.scopes.pop();
                    loop_result?
                }
                ast::Stmt::Break => {
                    if self.loop_depth == 0 {
                        return Err("break is only allowed inside a loop".into());
                    }
                    Stmt::Break
                }
                ast::Stmt::Continue => {
                    if self.loop_depth == 0 {
                        return Err("continue is only allowed inside a loop".into());
                    }
                    Stmt::Continue
                }
                ast::Stmt::Unsafe(body) => Stmt::Unsafe(self.scoped(body, true)?),
                // Only a function's root tail becomes Return (in surface).
                // In an ordinary statement block, the value is discarded.
                ast::Stmt::Tail(e) => Stmt::Expr(self.expr(e, None)?),
                ast::Stmt::Expr(e) => {
                    let value = self.expr(e, None)?;
                    let own_type = value.ty;
                    if let TypeKind::Struct(struct_id) = self.types.kind(own_type) {
                        let symbol = format!("{}__drop", self.types.structs[struct_id].name);
                        if self.signatures.contains_key(&symbol) {
                            let temp_name = format!("__nova_owned_temporary_{}", self.locals.len());
                            let temporary = self.declare(&temp_name, own_type, false)?;
                            out.push(Stmt::Let {
                                local: temporary,
                                init: value,
                            });
                            if let Some(cleanup) = self.automatic_cleanup(temporary)? {
                                out.push(cleanup);
                            }
                            continue;
                        }
                    }
                    Stmt::Expr(value)
                }
            };
            out.push(stmt);
        }
        Ok(out)
    }
}
fn stops_block(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt::Break | Stmt::Continue | Stmt::Return(_)) => true,
        Some(Stmt::Expr(Expr {
            kind: ExprKind::ExceptionThrow(_),
            ..
        })) => true,
        Some(Stmt::If {
            then_body,
            else_body: Some(other),
            ..
        }) => stops_block(then_body) && stops_block(other),
        Some(Stmt::Unsafe(body)) => stops_block(body),
        _ => false,
    }
}
fn terminates(stmts: &[Stmt]) -> bool {
    match stmts.last() {
        Some(Stmt::Return(_))
        | Some(Stmt::Expr(Expr {
            kind: ExprKind::ExceptionThrow(_),
            ..
        })) => true,
        Some(Stmt::If {
            then_body,
            else_body: Some(else_body),
            ..
        }) => terminates(then_body) && terminates(else_body),
        Some(Stmt::Unsafe(body)) => terminates(body),
        _ => false,
    }
}
fn unescape_string(raw: &str) -> Result<String, String> {
    let inner = raw
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .ok_or("malformed string literal")?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let e = chars.next().ok_or("unfinished escape sequence")?;
        out.push(match e {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            '0' => '\0',
            '\\' => '\\',
            '"' => '"',
            _ => return Err(format!("unknown string escape \\{e}")),
        });
    }
    if out.contains('\0') {
        return Err("embedded NUL bytes are not supported in str literals".into());
    }
    Ok(out)
}
fn field_has_drop(types: &Types, ty: TypeId, signatures: &HashMap<String, Signature>) -> bool {
    fn visit(
        types: &Types,
        ty: TypeId,
        signatures: &HashMap<String, Signature>,
        seen: &mut std::collections::HashSet<StructId>,
    ) -> bool {
        match types.kind(ty) {
            TypeKind::Struct(id) => {
                // Keep match-payload ownership aligned with ownership.rs:
                // classes are move-only even when they have no destructor.
                if types.structs[id].is_class
                    || signatures.contains_key(&format!("{}__drop", types.structs[id].name))
                {
                    return true;
                }
                if !seen.insert(id) {
                    return false;
                }
                let owns_field = types.structs[id]
                    .fields
                    .iter()
                    .any(|field| visit(types, field.ty, signatures, seen));
                seen.remove(&id);
                owns_field
            }
            TypeKind::Array { element, .. } => visit(types, element, signatures, seen),
            TypeKind::Slice { .. } => false,
            _ => false,
        }
    }

    let mut seen = std::collections::HashSet::new();
    visit(types, ty, signatures, &mut seen)
}
/// Build calls that dispose owned fields from last to first. The destructor's
/// `self` is already consumed, so moving its fields is safe here.
fn drop_field_actions(
    types: &Types,
    ty: TypeId,
    root: Expr,
    signatures: &HashMap<String, Signature>,
) -> Vec<Stmt> {
    match types.kind(ty) {
        TypeKind::Struct(id) => {
            let symbol = format!("{}__drop", types.structs[id].name);
            let Some(signature) = signatures.get(&symbol) else {
                return Vec::new();
            };
            vec![Stmt::Expr(Expr {
                ty: types.unit(),
                kind: ExprKind::Call(signature.id, vec![root]),
            })]
        }
        TypeKind::Array { element, len } => {
            let mut actions = Vec::new();
            for index in (0..len).rev() {
                let indexed = Expr {
                    ty: element,
                    kind: ExprKind::Index(
                        Box::new(root.clone()),
                        Box::new(Expr {
                            ty: types.i32(),
                            kind: ExprKind::Int(index as i128),
                        }),
                    ),
                };
                actions.extend(drop_field_actions(types, element, indexed, signatures));
            }
            actions
        }
        _ => Vec::new(),
    }
}
pub fn lower(program: &ast::Program) -> Result<Program, String> {
    lower_impl(program, None)
}
/// Accumulate independent function-body type errors (after valid type/signature setup).
/// This intentionally does not attempt MIR generation with invalid HIR.
pub fn lower_all_errors(program: &ast::Program) -> Result<Program, Vec<String>> {
    let mut errors = Vec::new();
    lower_impl(program, Some(&mut errors)).map_err(|error| {
        if errors.is_empty() {
            vec![error]
        } else {
            errors
        }
    })
}
fn lower_impl(
    program: &ast::Program,
    mut collected: Option<&mut Vec<String>>,
) -> Result<Program, String> {
    let mut types = Types::new();
    let mut struct_ids = HashMap::new();
    for item in &program.items {
        if let ast::Item::Struct(s) = item {
            let mut derives = HashSet::new();
            for attr in &s.attributes {
                if attr.name == "builtin"
                    && s.is_class
                    && attr.args.len() == 1
                    && attr.args[0] == s.name
                {
                    continue;
                }
                if attr.args.is_empty() {
                    return Err(format!(
                        "attribute '{}' needs at least one argument",
                        attr.name
                    ));
                }
                if attr.name == "repr" {
                    if attr.args.len() != 1 || attr.args[0] != "C" {
                        return Err("only #[repr(C)] is supported on structs".into());
                    }
                    continue;
                }
                if attr.name != "derive" {
                    return Err(format!("unsupported attribute '#[{}(...)]'", attr.name));
                }
                for name in &attr.args {
                    if !derives.insert(name.clone()) {
                        return Err(format!("duplicate derive '{name}'"));
                    }
                    if name != "Serialize" && name != "Deserialize" {
                        return Err(format!(
                            "unknown derive '{name}'; currently supported: Serialize, Deserialize"
                        ));
                    }
                }
            }
            let id = types.register_struct(
                &s.name,
                derives.contains("Serialize"),
                derives.contains("Deserialize"),
                s.is_class,
                s.attributes
                    .iter()
                    .any(|attr| attr.name == "repr" && attr.args.len() == 1 && attr.args[0] == "C"),
            )?;
            struct_ids.insert(s.name.clone(), id);
        }
    }
    for item in &program.items {
        if let ast::Item::Struct(s) = item {
            let id = struct_ids[&s.name];
            let mut fields = Vec::new();
            let mut seen = HashSet::new();
            for field in &s.fields {
                if !seen.insert(field.name.clone()) {
                    return Err(format!("duplicate field '{}' on '{}'", field.name, s.name));
                }
                fields.push(crate::types::Field {
                    name: field.name.clone(),
                    ty: types.resolve(&field.ty)?,
                });
            }
            types.structs[id].fields = fields;
        }
    }
    // Surface lowering flattens inherited fields into each concrete class so
    // the existing ABI stays stable, but it preserves the parent declaration
    // for runtime exception matching. Resolve that relation after every
    // struct name has been interned.
    for item in &program.items {
        let ast::Item::Struct(s) = item else {
            continue;
        };
        let Some(parent) = &s.parent else {
            continue;
        };
        if !s.is_class {
            return Err(format!("only classes may extend '{}'", s.name));
        }
        let parent_ty = types.resolve(parent)?;
        let TypeKind::Struct(parent_id) = types.kind(parent_ty) else {
            return Err(format!("class '{}' must extend another class", s.name));
        };
        if !types.structs[parent_id].is_class {
            return Err(format!("class '{}' must extend another class", s.name));
        }
        types.structs[struct_ids[&s.name]].parent = Some(parent_id);
    }
    // `#[repr(C)]` is a real layout promise, not a decorative attribute.
    // Reject fields whose representation cannot be described by the C ABI.
    fn c_field_safe(types: &Types, ty: TypeId, seen: &mut HashSet<StructId>) -> bool {
        match types.kind(ty) {
            TypeKind::Primitive(
                Primitive::Signed(_) | Primitive::Unsigned(_) | Primitive::Float(_),
            ) => true,
            TypeKind::Pointer { .. } => true,
            TypeKind::Array { element, .. } => c_field_safe(types, element, seen),
            TypeKind::Slice { .. } => true,
            TypeKind::Struct(id) => {
                if !types.structs[id].repr_c {
                    return false;
                }
                if !seen.insert(id) {
                    return true;
                }
                let safe = types.structs[id]
                    .fields
                    .iter()
                    .all(|field| c_field_safe(types, field.ty, seen));
                seen.remove(&id);
                safe
            }
            _ => false,
        }
    }
    for info in &types.structs {
        if info.repr_c {
            for field in &info.fields {
                if !c_field_safe(&types, field.ty, &mut HashSet::new()) {
                    return Err(format!("#[repr(C)] struct '{}' has field '{}' with non-C-compatible type {}; use C-compatible scalars, pointers, arrays, or nested #[repr(C)] structs", info.name, field.name, types.display(field.ty)));
                }
            }
        }
    }
    types.check_sized()?;
    for info in &types.structs {
        for field in &info.fields {
            if types.contains_borrow(field.ty) {
                return Err(format!("borrowed field '{}.{}' requires explicit lifetime parameters; cannot store &T in an unbounded struct",info.name,field.name));
            }
        }
    }
    for s in &types.structs {
        if s.serialize {
            for field in &s.fields {
                let supported = match types.kind(field.ty) {
                    TypeKind::Primitive(
                        Primitive::Signed(_)
                        | Primitive::Unsigned(_)
                        | Primitive::Bool
                        | Primitive::Str,
                    ) => true,
                    TypeKind::Struct(nested) => types.structs[nested].serialize,
                    _ => false,
                };
                if !supported {
                    return Err(format!(
                        "#[derive(Serialize)] on '{}': unsupported field '{}' of type {}",
                        s.name,
                        field.name,
                        types.display(field.ty)
                    ));
                }
            }
        }
    }
    // Deserialization is opt-in, independently of stdout serialization.
    // No pointer, float, array or unmanaged resource fields in the first version.
    for s in &types.structs {
        if !s.deserialize {
            continue;
        }
        for field in &s.fields {
            let supported = match types.kind(field.ty) {
                TypeKind::Primitive(
                    Primitive::Signed(_)
                    | Primitive::Unsigned(_)
                    | Primitive::Bool
                    | Primitive::Str,
                ) => true,
                TypeKind::Struct(nested) => types.structs[nested].deserialize,
                _ => false,
            };
            if !supported {
                return Err(format!("#[derive(Deserialize)] on '{}': field '{}' of type {} cannot be deserialized; nested structs also need #[derive(Deserialize)]",s.name,field.name,types.display(field.ty)));
            }
        }
    }
    let mut signatures = HashMap::<String, Signature>::new();
    for item in &program.items {
        let (name, params, result) = match item {
            ast::Item::Function(f) => match &f.result {
                ast::TypeRef::Applied(name, args)
                    if name == "__nova_native_raises" && args.len() == 2 =>
                {
                    (&f.name, &f.params, &args[0])
                }
                _ => (&f.name, &f.params, &f.result),
            },
            ast::Item::Extern(f) => (&f.name, &f.params, &f.result),
            _ => continue,
        };
        let p = params
            .iter()
            .map(|param| types.resolve(&param.ty))
            .collect::<Result<Vec<_>, _>>()?;
        let r = types.resolve(result)?;
        if matches!(item, ast::Item::Extern(_)) {
            // Function values lower to LLVM `ptr`, like C function pointers.
            // Only their signature needs additional ABI validation: Nova
            // aggregate parameters/results cannot cross this C boundary.
            fn ffi_safe(types: &Types, ty: TypeId, parameter: bool) -> bool {
                match types.kind(ty) {
                    TypeKind::Primitive(Primitive::Unit) => !parameter,
                    TypeKind::Primitive(_) => true,
                    TypeKind::Pointer { element, .. } => match types.kind(element) {
                        TypeKind::Struct(id) => types.structs[id].repr_c,
                        TypeKind::Array { .. } => false,
                        _ => true,
                    },
                    TypeKind::Function { params, result } => {
                        params.iter().all(|arg| ffi_safe(types, *arg, true))
                            && ffi_safe(types, result, false)
                    }
                    TypeKind::Reference { .. }
                    | TypeKind::Struct(_)
                    | TypeKind::Array { .. }
                    | TypeKind::Slice { .. }
                    | TypeKind::TraitObject { .. } => false,
                }
            }
            if p.iter().any(|ty| !ffi_safe(&types, *ty, true)) || !ffi_safe(&types, r, false) {
                return Err(format!("extern function '{name}' uses an unsupported value across C ABI; use scalars, pointers, or an ABI-safe function pointer (no aggregate parameters or return values)"));
            }
        }
        let c_variadic = match item {
            ast::Item::Extern(f) => f.c_variadic,
            _ => false,
        };
        if let ast::Item::Extern(f) = item {
            if f.attributes
                .iter()
                .any(|attr| attr.name == "llvm_intrinsic")
            {
                return Err(format!("error[NOVA-LLVM006]: extern '{name}' cannot be a compiler intrinsic; use a std::abi::llvm function"));
            }
        }
        if let ast::Item::Function(f) = item {
            if let Some(marker) = f
                .attributes
                .iter()
                .find(|attr| attr.name == "llvm_intrinsic")
            {
                let is_std_llvm_name =
                    name.starts_with("std__abi__llvm__") || name.contains("__std__abi__llvm__");
                if !is_std_llvm_name {
                    return Err(format!(
                        "error[NOVA-LLVM007]: '{name}' cannot declare a compiler LLVM intrinsic; only std::abi::llvm owns #[llvm_intrinsic(...)]"
                    ));
                }
                let intrinsic = crate::llvm_intrinsics::Intrinsic::from_name(name)
                    .ok_or_else(|| format!("error[NOVA-LLVM001]: compiler intrinsic '{name}' is not a builtin of std::abi::llvm"))?;
                if marker.args.len() != 1 || marker.args[0] != intrinsic.label() {
                    return Err(format!(
                        "error[NOVA-LLVM002]: '{name}' needs #[llvm_intrinsic({})]",
                        intrinsic.label()
                    ));
                }
                let (want_result, want_params) = intrinsic.signature();
                let actual_params = p.iter().map(|id| types.llvm(*id)).collect::<Vec<_>>();
                if types.llvm(r) != want_result
                    || actual_params.len() != want_params.len()
                    || actual_params
                        .iter()
                        .zip(want_params.iter())
                        .any(|(got, expected)| got.as_str() != *expected)
                {
                    return Err(format!("error[NOVA-LLVM003]: invalid compiler intrinsic signature for '{name}'; expected {want_result}({})",want_params.join(", ")));
                }
                let declaration_only = if want_result == "void" {
                    matches!(f.body.as_slice(), [ast::Stmt::Return(None)])
                } else {
                    matches!(f.body.as_slice(), [ast::Stmt::Return(Some(ast::Expr::Int(value)))] if value == "0")
                        || matches!(f.body.as_slice(), [ast::Stmt::Return(Some(ast::Expr::Float(value)))] if value == "0.0")
                };
                if !declaration_only {
                    return Err(format!("error[NOVA-LLVM004]: '{name}' must have only a declaration marker ('return;' or 'return 0;'); LLVM supplies the implementation"));
                }
                if intrinsic.is_unsafe() && !ast::function_is_unsafe(&f.attributes, name)? {
                    return Err(format!(
                        "error[NOVA-LLVM005]: '{name}' must be declared [[unsafe]]"
                    ));
                }
            }
        }
        let is_unsafe = match item {
            ast::Item::Function(f) => {
                ast::function_is_unsafe(&f.attributes, &format!("function '{name}'"))?
            }
            ast::Item::Extern(f) => {
                ast::function_is_unsafe(&f.attributes, &format!("extern '{name}'"))?
            }
            _ => false,
        };
        if c_variadic && p.is_empty() {
            return Err(format!(
                "extern C variadic '{name}' requires a fixed parameter"
            ));
        }
        let id = signatures.len();
        if signatures
            .insert(
                name.clone(),
                Signature {
                    id,
                    params: p,
                    result: r,
                    c_variadic,
                    is_unsafe,
                },
            )
            .is_some()
        {
            return Err(format!("duplicate function '{name}'"));
        }
    }
    // Preserve whether a destructor came from source. Partial moves are legal
    // only for compiler-synthesized field-wise destructors, never user Drop.
    for info in &mut types.structs {
        info.has_custom_drop = signatures.contains_key(&format!("{}__drop", info.name));
    }
    // Synthesize destructors for aggregates containing owned fields when the
    // user has not supplied `drop(self)`. Explicit destructors receive deferred
    // field cleanup below, after their own body and in reverse field order.
    let mut generated_drops: Vec<(usize, String)> = Vec::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (struct_id, info) in types.structs.iter().enumerate() {
            let symbol = format!("{}__drop", info.name);
            if signatures.contains_key(&symbol) {
                continue;
            }
            let has_owned_member = info
                .fields
                .iter()
                .any(|field| field_has_drop(&types, field.ty, &signatures));
            if !has_owned_member {
                continue;
            }
            let id = signatures.len();
            let ty = types
                .named(&info.name)
                .expect("registered struct must be named");
            signatures.insert(
                symbol.clone(),
                Signature {
                    id,
                    params: vec![ty],
                    result: types.unit(),
                    c_variadic: false,
                    is_unsafe: false,
                },
            );
            generated_drops.push((struct_id, symbol));
            changed = true;
        }
    }
    for (sid, s) in types.structs.iter().enumerate() {
        if s.serialize {
            let generated = format!("{}_write_json", s.name);
            if signatures.contains_key(&generated) {
                return Err(format!(
                    "generated serializer function '{generated}' conflicts with user declaration"
                ));
            }
            let id = signatures.len();
            let struct_ty = types.named(&s.name).unwrap();
            signatures.insert(
                generated,
                Signature {
                    id,
                    params: vec![struct_ty],
                    result: types.i32(),
                    c_variadic: false,
                    is_unsafe: false,
                },
            );
            let _ = sid;
            let to_json = format!("{}_to_json", s.name);
            if signatures.contains_key(&to_json) {
                return Err(format!(
                    "generated serializer function '{to_json}' conflicts with user declaration"
                ));
            }
            let id = signatures.len();
            signatures.insert(
                to_json,
                Signature {
                    id,
                    params: vec![struct_ty],
                    result: types.string(),
                    c_variadic: false,
                    is_unsafe: false,
                },
            );
        }
    }
    for s in &types.structs {
        if !s.deserialize {
            continue;
        }
        let generated = format!("{}_from_json", s.name);
        let private_decoder = format!("__nova_json_decode_{}", s.name);
        if signatures.contains_key(&private_decoder) {
            return Err(format!(
                "reserved JSON decoder symbol '{private_decoder}' conflicts with user declaration"
            ));
        }
        if signatures.contains_key(&generated) {
            return Err(format!(
                "generated deserializer function '{generated}' conflicts with user declaration"
            ));
        }
        let id = signatures.len();
        let struct_ty = types.named(&s.name).unwrap();
        signatures.insert(
            generated,
            Signature {
                id,
                params: vec![types.string()],
                result: struct_ty,
                c_variadic: false,
                is_unsafe: false,
            },
        );
    }
    if types.structs.iter().any(|s| s.serialize)
        && ["printf", "putchar"]
            .iter()
            .any(|n| signatures.contains_key(*n))
    {
        return Err("derived JSON writers reserve C ABI symbols 'printf' and 'putchar'; declare neither explicitly".into());
    }
    let mut functions = vec![None; signatures.len()];
    for item in &program.items {
        let (name, params, body, kind, is_comptime, native_error_ref) = match item {
            ast::Item::Function(f) => (
                &f.name,
                &f.params,
                if f.attributes
                    .iter()
                    .any(|attr| attr.name == "llvm_intrinsic")
                {
                    None
                } else {
                    Some(f.body.as_slice())
                },
                if f.attributes
                    .iter()
                    .any(|attr| attr.name == "__nova_global_set")
                {
                    FunctionKind::GlobalSet
                } else if let Some(mutable) =
                    f.attributes
                        .iter()
                        .find_map(|attr| match attr.name.as_str() {
                            "__nova_global" => Some(false),
                            "__nova_global_mut" => Some(true),
                            _ => None,
                        })
                {
                    FunctionKind::GlobalGet { mutable }
                } else if let Some((_trait_key, _method, slot)) = dyn_method_metadata(&f.name) {
                    FunctionKind::DynMethod { slot }
                } else if f
                    .attributes
                    .iter()
                    .any(|attr| attr.name == "llvm_intrinsic")
                {
                    FunctionKind::LlvmIntrinsic(
                        crate::llvm_intrinsics::Intrinsic::from_name(&f.name)
                            .expect("validated LLVM builtin"),
                    )
                } else {
                    FunctionKind::Defined
                },
                f.attributes.iter().any(|attr| attr.name == "comptime"),
                match &f.result {
                    ast::TypeRef::Applied(name, args)
                        if name == "__nova_native_raises" && args.len() == 2 => Some(&args[1]),
                    _ => None,
                },
            ),
            ast::Item::Extern(f) => (
                &f.name,
                &f.params,
                None,
                crate::intrinsics::Intrinsic::from_name(&f.name)
                    .map(FunctionKind::CompilerIntrinsic)
                    .unwrap_or(FunctionKind::External),
                false,
                None,
            ),
            _ => continue,
        };
        let signature = &signatures[name];
        let native_error = native_error_ref
            .map(|error| types.resolve(error))
            .transpose()?;
        let lowered = (|| -> Result<Function, String> {
            let unit_type = types.unit();
            let mut resolver = Resolver::new(&signatures, &mut types, signature.result);
            // An unsafe function grants unsafe operations within its own body,
            // while callers still need an explicit unsafe context.
            resolver.unsafe_depth = usize::from(signature.is_unsafe);
            let mut params_ids = Vec::new();
            for (p, ty) in params.iter().zip(&signature.params) {
                params_ids.push(resolver.declare(&p.name, *ty, false)?);
            }
            let mut body = match body {
                Some(body) => resolver
                    .block(body)
                    .map_err(|error| format!("{error}\n  = typed HIR: in function '{name}'"))?,
                None => vec![],
            };
            if matches!(kind, FunctionKind::Defined | FunctionKind::GlobalGet { .. })
                && !name.ends_with("__drop")
            {
                let mut parameter_cleanups = Vec::new();
                for parameter in &params_ids {
                    if let Some(cleanup) = resolver.automatic_cleanup(*parameter)? {
                        parameter_cleanups.push(cleanup);
                    }
                }
                parameter_cleanups.append(&mut body);
                body = parameter_cleanups;
            }
            // Unit-returning functions may fall off the end, just like an
            // explicit `return;`. Non-unit functions still need to return on
            // every reachable path.
            if matches!(kind, FunctionKind::Defined | FunctionKind::GlobalGet { .. })
                && signature.result != unit_type
                && !terminates(&body)
            {
                println!("WARN: function '{name}' does not return on every path");
            }
            Ok(Function {
                name: name.clone(),
                params: params_ids,
                locals: resolver.locals,
                result: signature.result,
                body,
                kind,
                c_variadic: signature.c_variadic,
                native_error,
                is_comptime,
            })
        })();
        match lowered {
            Ok(mut function) => {
                // A user-defined `drop(self)` does not replace member
                // destruction. Like Rust, Nova runs the custom body first,
                // then drops owned fields in reverse declaration order.
                if let Some(owner_name) = name.strip_suffix("__drop") {
                    if let Some(struct_id) = types
                        .structs
                        .iter()
                        .position(|info| info.name == owner_name)
                    {
                        if let Some(&self_local) = function.params.first() {
                            let owner_ty = function.locals[self_local].ty;
                            let info = &types.structs[struct_id];
                            let mut cleanup = Vec::new();
                            for (field_index, field) in info.fields.iter().enumerate().rev() {
                                let member = Expr {
                                    ty: field.ty,
                                    kind: ExprKind::Field(
                                        Box::new(Expr {
                                            ty: owner_ty,
                                            kind: ExprKind::Local(self_local),
                                        }),
                                        field_index,
                                    ),
                                };
                                cleanup.extend(drop_field_actions(
                                    &types,
                                    field.ty,
                                    member,
                                    &signatures,
                                ));
                            }
                            if !cleanup.is_empty() {
                                // Register field cleanup before entering the
                                // user body. LIFO unwinding then destroys body
                                // locals first and fields second, preserving
                                // Rust's destructor ordering on every exit.
                                let mut registrations = cleanup
                                    .into_iter()
                                    .rev()
                                    .map(|action| {
                                        let Stmt::Expr(expr) = action else {
                                            unreachable!("drop field action must be an expression")
                                        };
                                        Stmt::Defer { expr, owner: None }
                                    })
                                    .collect::<Vec<_>>();
                                registrations.append(&mut function.body);
                                function.body = registrations;
                            }
                        }
                    }
                }
                functions[signature.id] = Some(function);
            }
            Err(error) => {
                if let Some(errors) = collected.as_deref_mut() {
                    if errors.len() < 64 {
                        errors.push(error);
                    }
                } else {
                    return Err(error);
                }
            }
        }
    }
    if let Some(errors) = collected.as_ref() {
        if !errors.is_empty() {
            return Err(format!("{} independent HIR error(s)", errors.len()));
        }
    }
    for (struct_id, symbol) in generated_drops {
        let signature = &signatures[&symbol];
        let info = &types.structs[struct_id];
        let owner_ty = signature.params[0];
        let mut body = Vec::new();
        let tagged_enum = info
            .fields
            .first()
            .map(|field| field.name == "__nova_tag")
            .unwrap_or(false);
        if tagged_enum {
            // Generic enums are represented by a tag plus flattened variant
            // fields. Inactive variants are zero-initialized and MUST NOT be
            // destroyed. Build one guarded cleanup per discriminant.
            let mut variant_tags: Vec<usize> = Vec::new();
            for field in info.fields.iter().skip(1) {
                if let Some(tag) = field
                    .name
                    .strip_prefix("__nova_variant_")
                    .and_then(|rest| rest.split_once('_'))
                    .and_then(|(tag, _)| tag.parse::<usize>().ok())
                {
                    if !variant_tags.contains(&tag) {
                        variant_tags.push(tag);
                    }
                }
            }
            // Empty variants produce no payload fields and need no cleanup.
            for tag in variant_tags {
                let mut actions = Vec::new();
                for (index, field) in info.fields.iter().enumerate().rev() {
                    let belongs = field
                        .name
                        .strip_prefix("__nova_variant_")
                        .and_then(|rest| rest.split_once('_'))
                        .and_then(|(field_tag, _)| field_tag.parse::<usize>().ok())
                        == Some(tag);
                    if !belongs {
                        continue;
                    }
                    let member = Expr {
                        ty: field.ty,
                        kind: ExprKind::Field(
                            Box::new(Expr {
                                ty: owner_ty,
                                kind: ExprKind::Local(0),
                            }),
                            index,
                        ),
                    };
                    actions.extend(drop_field_actions(&types, field.ty, member, &signatures));
                }
                if !actions.is_empty() {
                    let condition = Expr {
                        ty: types.boolean(),
                        kind: ExprKind::Binary(
                            Box::new(Expr {
                                ty: types.i32(),
                                kind: ExprKind::Field(
                                    Box::new(Expr {
                                        ty: owner_ty,
                                        kind: ExprKind::Local(0),
                                    }),
                                    0,
                                ),
                            }),
                            ast::BinaryOp::Eq,
                            Box::new(Expr {
                                ty: types.i32(),
                                kind: ExprKind::Int(tag as i128),
                            }),
                        ),
                    };
                    body.push(Stmt::If {
                        condition,
                        then_body: actions,
                        else_body: None,
                    });
                }
            }
        } else {
            for (field_index, field) in info.fields.iter().enumerate().rev() {
                let receiver = Expr {
                    ty: owner_ty,
                    kind: ExprKind::Local(0),
                };
                let member = Expr {
                    ty: field.ty,
                    kind: ExprKind::Field(Box::new(receiver), field_index),
                };
                body.extend(drop_field_actions(&types, field.ty, member, &signatures));
            }
        }
        body.push(Stmt::Return(None));
        functions[signature.id] = Some(Function {
            name: symbol,
            params: vec![0],
            locals: vec![Local {
                name: "self".into(),
                ty: owner_ty,
                mutable: false,
            }],
            result: types.unit(),
            body,
            kind: FunctionKind::Defined,
            c_variadic: false,
            native_error: None,
            is_comptime: false,
        });
    }
    for (sid, s) in types.structs.iter().enumerate() {
        if !s.serialize {
            continue;
        }
        let name = format!("{}_write_json", s.name);
        let sig = &signatures[&name];
        functions[sig.id] = Some(Function {
            name,
            params: vec![0],
            locals: vec![Local {
                name: "value".into(),
                ty: sig.params[0],
                mutable: false,
            }],
            result: sig.result,
            body: vec![],
            kind: FunctionKind::JsonWriter(sid),
            c_variadic: false,
            native_error: None,
            is_comptime: false,
        });
    }
    for (sid, s) in types.structs.iter().enumerate() {
        if !s.serialize {
            continue;
        }
        let name = format!("{}_to_json", s.name);
        let sig = &signatures[&name];
        functions[sig.id] = Some(Function {
            name,
            params: vec![0],
            locals: vec![Local {
                name: "value".into(),
                ty: sig.params[0],
                mutable: false,
            }],
            result: sig.result,
            body: vec![],
            kind: FunctionKind::JsonToString(sid),
            c_variadic: false,
            native_error: None,
            is_comptime: false,
        });
    }
    for (sid, s) in types.structs.iter().enumerate() {
        if !s.deserialize {
            continue;
        }
        let name = format!("{}_from_json", s.name);
        let sig = &signatures[&name];
        functions[sig.id] = Some(Function {
            name,
            params: vec![0],
            locals: vec![Local {
                name: "text".into(),
                ty: types.string(),
                mutable: false,
            }],
            result: sig.result,
            body: vec![],
            kind: FunctionKind::JsonReader(sid),
            c_variadic: false,
            native_error: None,
            is_comptime: false,
        });
    }
    let functions = functions
        .into_iter()
        .map(|f| f.expect("signature must produce function"))
        .collect();
    let mut result = Program { types, functions };
    if let Some(errors) = collected {
        if let Err(ownership_errors) = crate::ownership::check_all_errors(&mut result) {
            errors.extend(ownership_errors);
            return Err(format!("{} ownership error(s)", errors.len()));
        }
    } else {
        crate::ownership::check(&mut result)?;
    }
    Ok(result)
}
