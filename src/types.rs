//! Interned semantic type system. TypeId is stable for the duration of a compilation.
use crate::ast::TypeRef;
use std::collections::HashMap;

pub type TypeId = usize;
pub type StructId = usize;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Primitive {
    Unit,
    Bool,
    Char,
    Signed(u8),
    Unsigned(u8),
    Float(u8),
    /// Legacy borrowed-text ABI type. New C-compatible strings use `*const u8`;
    /// this remains temporarily for existing standard-library APIs.
    Str,
}
// Single source of truth for builtin scalar type names. A module named
// `std::old::char` must never shadow the primitive `char` in type positions.
const PRIMITIVE_TYPE_DEFINITIONS: &[(&str, Primitive)] = &[
    ("()", Primitive::Unit),
    ("bool", Primitive::Bool),
    ("char", Primitive::Char),
    ("i8", Primitive::Signed(8)),
    ("i16", Primitive::Signed(16)),
    ("i32", Primitive::Signed(32)),
    ("i64", Primitive::Signed(64)),
    ("u8", Primitive::Unsigned(8)),
    ("u16", Primitive::Unsigned(16)),
    ("u32", Primitive::Unsigned(32)),
    ("u64", Primitive::Unsigned(64)),
    ("isize", Primitive::Signed(64)),
    ("usize", Primitive::Unsigned(64)),
    ("f32", Primitive::Float(32)),
    ("f64", Primitive::Float(64)),
    ("str", Primitive::Str),
];

pub(crate) fn is_primitive_type_name(name: &str) -> bool {
    PRIMITIVE_TYPE_DEFINITIONS
        .iter()
        .any(|(primitive_name, _)| *primitive_name == name)
}

/// Render flattened monomorphized type identities using Nova source syntax.
/// Internal identities use `namespace__Type__arg1__arg2`; diagnostics should
/// show `namespace::Type<arg1, arg2>` instead of leaking that ABI encoding.
pub(crate) fn display_type_name(name: &str) -> String {
    const SCALARS: &[&str] = &[
        "unit", "bool", "char", "str", "i8", "i16", "i32", "i64", "i128", "u8", "u16", "u32",
        "u64", "u128", "isize", "usize", "f32", "f64",
    ];
    let parts = name.split("__").collect::<Vec<_>>();
    let Some(type_index) = parts.iter().position(|part| {
        part.chars()
            .next()
            .is_some_and(|character| character.is_uppercase())
    }) else {
        return name.replace("__", "::");
    };
    if type_index + 1 >= parts.len() {
        return name.replace("__", "::");
    }

    let base = parts[..=type_index].join("::");
    let mut arguments = Vec::new();
    let mut current = Vec::new();
    for part in &parts[type_index + 1..] {
        if SCALARS.contains(part) {
            if !current.is_empty() {
                arguments.push(current.join("::"));
                current.clear();
            }
            arguments.push(if *part == "unit" {
                "()".into()
            } else {
                (*part).to_owned()
            });
            continue;
        }
        current.push(*part);
        if part
            .chars()
            .next()
            .is_some_and(|character| character.is_uppercase())
        {
            arguments.push(current.join("::"));
            current.clear();
        }
    }
    if !current.is_empty() {
        arguments.push(current.join("::"));
    }
    if arguments.is_empty() {
        name.replace("__", "::")
    } else {
        format!("{base}<{}>", arguments.join(", "))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TypeKind {
    Primitive(Primitive),
    Struct(StructId),
    Array {
        element: TypeId,
        len: usize,
    },
    Slice {
        element: TypeId,
    },
    Pointer {
        element: TypeId,
        mutable: bool,
    },
    Reference {
        element: TypeId,
        mutable: bool,
    },
    Function {
        params: Vec<TypeId>,
        result: TypeId,
    },
    /// A two-word fat pointer: concrete data pointer plus trait vtable pointer.
    TraitObject {
        trait_name: String,
    },
}
#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub ty: TypeId,
}
#[derive(Debug, Clone)]
pub struct StructInfo {
    pub name: String,
    pub fields: Vec<Field>,
    pub serialize: bool,
    pub deserialize: bool,
    pub is_class: bool,
    /// Whether this aggregate has the platform C field layout contract.
    pub repr_c: bool,
    /// Direct class parent. Surface lowering keeps inherited fields flattened
    /// for the existing ABI, while this relation remains available to native
    /// exception matching at runtime.
    pub parent: Option<StructId>,
    /// True only when the source program declared a user-defined destructor.
    /// Compiler-synthesized field destructors leave this false.
    pub has_custom_drop: bool,
}
#[derive(Debug, Clone)]
pub struct Types {
    kinds: Vec<TypeKind>,
    interned: HashMap<TypeKind, TypeId>,
    names: HashMap<String, TypeId>,
    pub structs: Vec<StructInfo>,
}
impl Types {
    pub fn new() -> Self {
        let mut s = Self {
            kinds: Vec::new(),
            interned: HashMap::new(),
            names: HashMap::new(),
            structs: Vec::new(),
        };
        for &(name, prim) in PRIMITIVE_TYPE_DEFINITIONS {
            let id = s.intern(TypeKind::Primitive(prim));
            s.names.insert(name.into(), id);
        }
        s
    }
    pub fn intern(&mut self, kind: TypeKind) -> TypeId {
        if let Some(id) = self.interned.get(&kind) {
            return *id;
        }
        let id = self.kinds.len();
        // TypeKind can own heap-allocated data (e.g. Function params).
        // Keep an owned copy in the vector and move the original into the map.
        self.kinds.push(kind.clone());
        self.interned.insert(kind, id);
        id
    }
    pub fn kind(&self, id: TypeId) -> TypeKind {
        self.kinds[id].clone()
    }
    pub fn find(&self, kind: &TypeKind) -> Option<TypeId> {
        self.interned.get(kind).copied()
    }
    pub fn named(&self, name: &str) -> Option<TypeId> {
        self.names.get(name).copied()
    }
    pub fn primitive(&self, primitive: Primitive) -> TypeId {
        self.interned[&TypeKind::Primitive(primitive)]
    }
    pub fn character(&self) -> TypeId {
        self.primitive(Primitive::Char)
    }
    pub fn boolean(&self) -> TypeId {
        self.primitive(Primitive::Bool)
    }
    pub fn unit(&self) -> TypeId {
        self.primitive(Primitive::Unit)
    }
    pub fn i32(&self) -> TypeId {
        self.primitive(Primitive::Signed(32))
    }
    pub fn i64(&self) -> TypeId {
        self.primitive(Primitive::Signed(64))
    }
    pub fn f64(&self) -> TypeId {
        self.primitive(Primitive::Float(64))
    }
    pub fn string(&self) -> TypeId {
        self.primitive(Primitive::Str)
    }
    pub fn register_struct(
        &mut self,
        name: &str,
        serialize: bool,
        deserialize: bool,
        is_class: bool,
        repr_c: bool,
    ) -> Result<StructId, String> {
        if self.names.contains_key(name) {
            return Err(format!("duplicate type '{name}'"));
        }
        let id = self.structs.len();
        self.structs.push(StructInfo {
            name: name.into(),
            fields: Vec::new(),
            serialize,
            deserialize,
            is_class,
            repr_c,
            parent: None,
            has_custom_drop: false,
        });
        let ty = self.intern(TypeKind::Struct(id));
        self.names.insert(name.into(), ty);
        Ok(id)
    }
    pub fn resolve(&mut self, r: &TypeRef) -> Result<TypeId, String> {
        match r {
            TypeRef::Applied(..) => Err("compiler bug: unspecialized generic reached types".into()),
            TypeRef::Function { params, result } => {
                let params = params
                    .iter()
                    .map(|t| self.resolve(t))
                    .collect::<Result<Vec<_>, _>>()?;
                let result = self.resolve(result)?;
                Ok(self.intern(TypeKind::Function { params, result }))
            }
            TypeRef::Named(n) if n == "auto" => {
                Err("'auto' is only allowed for local declarations with an initializer".into())
            }
            TypeRef::Named(n) if n.strip_prefix("dyn ").is_some() => {
                let trait_name = n.strip_prefix("dyn ").unwrap().to_owned();
                let object = self.intern(TypeKind::TraitObject { trait_name });
                self.names.insert(n.clone(), object);
                Ok(object)
            }
            TypeRef::Named(n) => self.named(n).ok_or_else(|| format!("unknown type '{n}'")),
            TypeRef::Array(inner, len) => {
                if *len > 1_000_000 {
                    return Err("array size must be 0..=1_000_000".into());
                }
                let element = self.resolve(inner)?;
                if element == self.unit() {
                    return Err("unit array elements are unsupported".into());
                }
                Ok(self.intern(TypeKind::Array { element, len: *len }))
            }
            TypeRef::Slice(inner) => {
                let element = self.resolve(inner)?;
                if element == self.unit() {
                    return Err("unit slice elements are unsupported".into());
                }
                Ok(self.intern(TypeKind::Slice { element }))
            }
            TypeRef::Pointer { mutable, inner } => {
                let element = self.resolve(inner)?;
                Ok(self.intern(TypeKind::Pointer {
                    element,
                    mutable: *mutable,
                }))
            }
            TypeRef::Reference { mutable, inner } => {
                let element = self.resolve(inner)?;
                if element == self.unit() {
                    return Err("cannot borrow unit type".into());
                }
                Ok(self.intern(TypeKind::Reference {
                    element,
                    mutable: *mutable,
                }))
            }
        }
    }
    /// Borrowing inside stored aggregates requires lifetime parameters.
    /// Until lifetime-bearing struct definitions are implemented, disallow
    /// references as fields instead of permitting references to dangle.
    pub fn contains_borrow(&self, ty: TypeId) -> bool {
        match self.kind(ty) {
            TypeKind::Reference { .. } => true,
            TypeKind::Array { element, .. } => self.contains_borrow(element),
            TypeKind::Slice { .. } => false,
            TypeKind::TraitObject { .. } => false,
            _ => false,
        }
    }
    pub fn display(&self, id: TypeId) -> String {
        match self.kind(id) {
            TypeKind::Primitive(p) => match p {
                Primitive::Unit => "()".into(),
                Primitive::Bool => "bool".into(),
                Primitive::Char => "char".into(),
                Primitive::Str => "str".into(),
                Primitive::Signed(bits) => format!("i{bits}"),
                Primitive::Unsigned(bits) => format!("u{bits}"),
                Primitive::Float(bits) => format!("f{bits}"),
            },
            TypeKind::Struct(s) => display_type_name(&self.structs[s].name),
            TypeKind::Array { element, len } => format!("[{}; {len}]", self.display(element)),
            TypeKind::Slice { element } => format!("[{}]", self.display(element)),
            TypeKind::TraitObject { trait_name } => format!("dyn {trait_name}"),
            TypeKind::Pointer { element, mutable } => format!(
                "*{} {}",
                if mutable { "mut" } else { "const" },
                self.display(element)
            ),
            TypeKind::Reference { element, mutable } => format!(
                "&{}{}",
                if mutable { "mut " } else { "" },
                self.display(element)
            ),
            TypeKind::Function { params, result } => format!(
                "fn({}) -> {}",
                params
                    .iter()
                    .map(|x| self.display(*x))
                    .collect::<Vec<_>>()
                    .join(", "),
                self.display(result)
            ),
        }
    }

    /// Return every concrete class type that can be caught by `target`,
    /// including the target itself and all of its descendants. Exception
    /// payloads carry the concrete TypeId, so this list is used by the LLVM
    /// backend to implement Java-like catch matching without a vtable.
    pub fn exception_type_ids(&self, target: TypeId) -> Vec<TypeId> {
        let TypeKind::Struct(target_id) = self.kind(target) else {
            return Vec::new();
        };
        if !self.structs[target_id].is_class {
            return Vec::new();
        }
        self.kinds
            .iter()
            .enumerate()
            .filter_map(|(type_id, kind)| {
                let TypeKind::Struct(actual_id) = kind else {
                    return None;
                };
                (self.structs[*actual_id].is_class
                    && self.is_struct_subtype(*actual_id, target_id))
                .then_some(type_id)
            })
            .collect()
    }

    fn is_struct_subtype(&self, actual: StructId, target: StructId) -> bool {
        let mut current = actual;
        let mut visited = std::collections::HashSet::new();
        loop {
            if current == target {
                return true;
            }
            if !visited.insert(current) {
                return false;
            }
            let Some(parent) = self.structs[current].parent else {
                return false;
            };
            current = parent;
        }
    }
    pub fn llvm(&self, id: TypeId) -> String {
        match self.kind(id) {
            TypeKind::Primitive(p) => match p {
                Primitive::Unit => "void".into(),
                Primitive::Bool => "i1".into(),
                Primitive::Char => "i32".into(),
                Primitive::Signed(n) | Primitive::Unsigned(n) => format!("i{n}"),
                Primitive::Float(32) => "float".into(),
                Primitive::Float(_) => "double".into(),
                Primitive::Str => "ptr".into(),
            },
            TypeKind::Struct(s) => format!("%struct.{}", self.structs[s].name),
            TypeKind::Array { element, len } => format!("[{len} x {}]", self.llvm(element)),
            TypeKind::Slice { .. } => "{ ptr, i64 }".into(),
            TypeKind::Pointer { .. } | TypeKind::Reference { .. } | TypeKind::Function { .. } => {
                "ptr".into()
            }
            TypeKind::TraitObject { .. } => "{ ptr, ptr }".into(),
        }
    }
    /// An LLVM `void` can be a function return type, but is not a valid
    /// field of an aggregate. Unit occupies no bytes in a struct/enum.
    /// The empty aggregate is first-class and preserves field indices.
    pub fn llvm_field(&self, id: TypeId) -> String {
        if id == self.unit() {
            "{}".into()
        } else {
            self.llvm(id)
        }
    }
    pub fn integer(&self, ty: TypeId) -> Option<(u8, bool)> {
        match self.kind(ty) {
            TypeKind::Primitive(Primitive::Signed(bits)) => Some((bits, true)),
            TypeKind::Primitive(Primitive::Unsigned(bits)) => Some((bits, false)),
            _ => None,
        }
    }
    pub fn float(&self, ty: TypeId) -> bool {
        matches!(self.kind(ty), TypeKind::Primitive(Primitive::Float(_)))
    }
    pub fn numeric(&self, ty: TypeId) -> bool {
        self.integer(ty).is_some() || self.float(ty)
    }
    pub fn can_numeric_cast(&self, from: TypeId, to: TypeId) -> bool {
        from == to
            || (self.numeric(from) && self.numeric(to))
            // Explicit code-point conversions; char itself never participates
            // in integer arithmetic or implicit numeric promotion.
            || (from == self.character() && self.integer(to).is_some())
            || (to == self.character() && self.integer(from).is_some())
            || (matches!(self.kind(from), TypeKind::Function { .. })
                && self.kind(to) == TypeKind::Primitive(Primitive::Unsigned(64)))
            || (self.kind(from) == TypeKind::Primitive(Primitive::Unsigned(64))
                && matches!(self.kind(to), TypeKind::Function { .. }))
            || (matches!(self.kind(from), TypeKind::Pointer { .. })
                && matches!(self.kind(to), TypeKind::Pointer { .. }))
            || (matches!(self.kind(from), TypeKind::Reference { .. })
                && matches!(self.kind(to), TypeKind::Pointer { .. }))
            // Safe permission downgrade; no data conversion or ownership move.
            || matches!(
                (self.kind(from), self.kind(to)),
                (
                    TypeKind::Reference { element: a, mutable: true },
                    TypeKind::Reference { element: b, mutable: false },
                ) if a == b
            )
            // Explicit 64-bit pointer address conversion for compiler-backed
            // allocators, only after HIR checks the required unsafe context.
            || (matches!(self.kind(from), TypeKind::Pointer { .. })
                && self.kind(to) == TypeKind::Primitive(Primitive::Unsigned(64)))
            || (self.kind(from) == TypeKind::Primitive(Primitive::Unsigned(64))
                && matches!(self.kind(to), TypeKind::Pointer { .. }))
    }
    pub fn scalar(&self, ty: TypeId) -> bool {
        matches!(
            self.kind(ty),
            TypeKind::Primitive(_)
                | TypeKind::Pointer { .. }
                | TypeKind::Reference { .. }
                | TypeKind::Function { .. }
        )
    }
    pub fn llvm_declarations(&self) -> String {
        let mut out = String::new();
        for s in &self.structs {
            let fields = s
                .fields
                .iter()
                .map(|f| self.llvm_field(f.ty))
                .collect::<Vec<_>>()
                .join(", ");
            out.push_str(&format!("%struct.{} = type {{ {fields} }}\n", s.name));
        }
        out
    }
    pub fn check_sized(&self) -> Result<(), String> {
        fn visit(types: &Types, ty: TypeId, stack: &mut Vec<StructId>) -> Result<(), String> {
            match types.kind(ty) {
                TypeKind::Struct(s) => {
                    if stack.contains(&s) {
                        return Err(format!(
                            "recursive by-value structure '{}' requires indirection",
                            types.structs[s].name
                        ));
                    }
                    stack.push(s);
                    for field in &types.structs[s].fields {
                        visit(types, field.ty, stack)?;
                    }
                    stack.pop();
                }
                TypeKind::Array { element, .. } => visit(types, element, stack)?,
                TypeKind::Slice { .. } => {}
                TypeKind::Pointer { .. }
                | TypeKind::Reference { .. }
                | TypeKind::Function { .. }
                | TypeKind::TraitObject { .. }
                | TypeKind::Primitive(_) => {}
            }
            Ok(())
        }
        for s in 0..self.structs.len() {
            let t = self.named(&self.structs[s].name).unwrap();
            visit(self, t, &mut Vec::new())?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod intern_tests {
    use super::{TypeKind, Types};

    #[test]
    fn function_type_interning_is_stable() {
        let mut types = Types::new();
        let params = vec![types.i64(), types.boolean()];
        let result = types.i32();
        let function = TypeKind::Function { params, result };
        let first = types.intern(function.clone());
        let second = types.intern(function.clone());
        assert_eq!(first, second);
        assert_eq!(types.kind(first), function);
    }

    #[test]
    fn str_is_the_legacy_borrowed_text_type() {
        let types = Types::new();
        assert_eq!(types.named("str"), Some(types.string()));
        assert_eq!(types.named("String"), None);
    }

    #[test]
    fn unit_payload_is_zero_sized_in_llvm_aggregate() {
        let mut types = Types::new();
        let sid = types
            .register_struct("UnitEnvelope", false, false, false, false)
            .unwrap();
        let unit = types.unit();
        let number = types.i64();
        types.structs[sid].fields.push(super::Field {
            name: "empty".into(),
            ty: unit,
        });
        types.structs[sid].fields.push(super::Field {
            name: "number".into(),
            ty: number,
        });
        assert_eq!(types.llvm(types.unit()), "void");
        assert_eq!(types.llvm_field(types.unit()), "{}");
        assert!(types
            .llvm_declarations()
            .contains("%struct.UnitEnvelope = type { {}, i64 }"));
    }
}

#[cfg(test)]
mod readable_type_name_tests {
    use super::display_type_name;

    #[test]
    fn renders_monomorphized_result_with_qualified_payload_types() {
        assert_eq!(
            display_type_name(
                "std__error__result__Result__lib__value__JsonValue__lib__parser__JsonParserError"
            ),
            "std::error::result::Result<lib::value::JsonValue, lib::parser::JsonParserError>"
        );
    }

    #[test]
    fn renders_scalar_generic_arguments() {
        assert_eq!(
            display_type_name("std__core__option__Option__i64"),
            "std::core::option::Option<i64>"
        );
        assert_eq!(
            display_type_name("std__core__option__Option__unit"),
            "std::core::option::Option<()>"
        );
    }
}
