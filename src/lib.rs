//! atto-source.c: checked typed IR -> portable C11.
//!
//! Scope: closed programs (`int`, `bool`, `double`, `string`, classes, enums,
//! `Option` and `Result`, functions, `if`, `match`, loops, `stdio.print`/`println` of those types and string literals). Every other
//! construct is rejected with `E_C_UNSUPPORTED`; nothing is approximated.
//!
//! Emitted-C contract (see `docs/C_CONTRACT.md`):
//! * strict C11, no GNU extensions, so tcc and CompCert accept it;
//! * every subexpression with an effect gets its own named temporary, so C's
//!   unsequenced evaluation order never matters;
//! * signed arithmetic only through the checked helpers in `atto_rt.h`;
//! * `double` is IEEE binary64: one C operation per temporary, never fused;
//! * output is a pure function of the source (no hash maps, clocks, randomness).

use atto_compiler::ast::{BinOp, Type};
use atto_compiler::check::{Import, PrintPiece, StrOp, TExpr, TFunc, TProgram, TStmt, TE};
use atto_compiler::lexer::Tok;
use atto_compiler::{lexer, module_lower, Diagnostic, Pos};

/// Parse and check one `.atto` source: the program the guest Wasm is made from.
pub use atto_compiler::check_source;
use std::fmt::Write;

type R<T> = Result<T, Diagnostic>;

/// How `module_lower` starts the name of a flattened module member.
const MODULE_MEMBER: &str = "__atto_internal_module_";

/// Version of the shared frontend this emitter was built against.
pub const FRONTEND_VERSION: &str = atto_compiler::COMPILER_VERSION;
pub const EMITTER_VERSION: &str = env!("CARGO_PKG_VERSION");

fn unsupported(what: impl std::fmt::Display) -> Diagnostic {
    Diagnostic::new(
        // The typed IR carries no source spans yet.
        Pos { line: 1, col: 1 },
        "E_C_UNSUPPORTED",
        format!("atto-source.c does not lower {what}"),
    )
}

/// Compile one `.atto` source to a C11 translation unit.
pub fn compile_to_c(source: &str) -> R<String> {
    emit(&check_source(source)?)
}

/// The exports of a library unit and the generated header that declares them.
struct Library<'a> {
    unit: &'a str,
    header: &'a str,
    exports: Vec<String>,
}

/// Names of the unit's `pub fnc` declarations. The checked program does not
/// keep visibility, so it is read from the tokens. Other public declarations
/// are refused instead of being left out. A plain module is local to its file,
/// so its members are not exports.
fn public_functions(source: &str) -> R<Vec<String>> {
    let lowered = module_lower::lower_with_manifest(lexer::lex(source)?)?;
    if lowered.modules.iter().any(|m| m.inline_public) {
        return Err(unsupported("a public module in a library unit"));
    }
    let toks = lowered.tokens;
    let mut depth = 0usize;
    let mut names: Vec<String> = Vec::new();
    for (i, t) in toks.iter().enumerate() {
        match &t.tok {
            Tok::LBrace => depth += 1,
            Tok::RBrace => depth = depth.saturating_sub(1),
            Tok::Ident(w) if depth == 0 && matches!(w.as_str(), "pub" | "export") => {
                let next = |n: usize| toks.get(i + n).map(|t| &t.tok);
                match (w.as_str(), next(1), next(2)) {
                    ("pub", Some(Tok::Ident(f)), Some(Tok::Ident(name))) if f == "fnc" => {
                        if name.starts_with(MODULE_MEMBER) {
                            continue;
                        }
                        if names.contains(name) {
                            return Err(unsupported(format!("overloads of the library export {name}")));
                        }
                        names.push(name.clone());
                    }
                    _ => return Err(unsupported("a library export other than 'pub fnc'")),
                }
            }
            _ => {}
        }
    }
    if names.is_empty() {
        return Err(unsupported("a library unit without public functions"));
    }
    Ok(names)
}

/// Compile one unit without `main` to a C11 library. Every public function gets
/// the external symbol `atto_<unit>_<name>`, with `/` in the unit written as `_`.
///
/// `header` is the `.atto.h` that `attoc --emit-header=c` wrote for the same
/// unit. The output includes it, so a C compiler rejects any signature on which
/// the two compilers disagree.
pub fn compile_library(source: &str, unit: &str, header: &str) -> R<String> {
    let segment = |s: &str| {
        s.starts_with(|c: char| c.is_ascii_lowercase())
            && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    };
    if !unit.split('/').all(segment) {
        return Err(unsupported("a unit name that is not like core/cmp"));
    }
    if !header.ends_with(".atto.h") || !header.chars().all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c)) {
        return Err(unsupported("a library header name that is not a plain .atto.h path"));
    }
    let exports = public_functions(source)?;
    if exports.iter().any(|n| n == "main") {
        return Err(unsupported("main in a library unit"));
    }
    // The shared checker wants an entry point. This one is never emitted.
    let entry = check_source(&format!("{source}\npub fnc main(): int {{ return 0; }}\n"))?;
    emit_unit(&entry, Some(&Library { unit, header, exports }))
}

/// Reference guest Wasm from the same frontend, used by the parity harness.
pub fn compile_reference_wasm(source: &str) -> R<Vec<u8>> {
    atto_compiler::compile(source)
}

fn cty(t: Type) -> R<&'static str> {
    match t {
        Type::Int => Ok("int64_t"),
        // An enum value is the position of its variant.
        Type::Bool | Type::Enum(_) => Ok("int32_t"),
        Type::Float => Ok("double"),
        Type::Str => Ok("atto_str"),
        Type::Class(_) => Ok("atto_slot *"),
        t if tagged(t) => Ok("atto_slot *"),
        Type::Void => Ok("void"),
        other => Err(unsupported(format!("values of type {other:?}"))),
    }
}

/// `Option` and `Result` values: an object with the variant's tag in its first
/// slot and the payload, if any, in its second. They never change once built.
fn tagged(t: Type) -> bool {
    matches!(t, Type::OptionInt | Type::ResultIntStr | Type::OptionResultIntStr)
}
const TAG: u32 = 0;
const PAYLOAD: u32 = FIELD_BYTES;

/// Initializer for a local or temporary; `atto_str` is a struct.
fn zero(c: &str) -> &'static str {
    if c == "atto_str" { "{NULL, 0}" } else { "0" }
}

/// Exact C11 hexadecimal constant, so no C compiler's decimal rounding matters.
fn c_double(v: f64) -> R<String> {
    if !v.is_finite() {
        return Err(unsupported("a double literal that is not finite"));
    }
    let bits = v.to_bits();
    let sign = if bits >> 63 == 1 { "-" } else { "" };
    let fraction = bits & ((1 << 52) - 1);
    let hex = match (bits >> 52) & 0x7ff {
        0 if fraction == 0 => "0.0".to_string(),
        0 => format!("0x0.{fraction:013x}p-1022"),
        exponent => format!("0x1.{fraction:013x}p{}", exponent as i64 - 1023),
    };
    Ok(if sign.is_empty() { hex } else { format!("({sign}{hex})") })
}

/// Size of a field in the typed IR, whose field offsets are in bytes.
const FIELD_BYTES: u32 = 8;

/// The C lvalue for the field at `offset`, as a member of the slot union.
fn field(obj: &str, offset: u32, t: Type) -> R<String> {
    let member = match t {
        Type::Int => "i",
        Type::Bool | Type::Enum(_) => "b",
        Type::Float => "d",
        Type::Str => "s",
        Type::Class(_) => "o",
        t if tagged(t) => "o",
        other => return Err(unsupported(format!("a field of type {other:?}"))),
    };
    if offset % FIELD_BYTES != 0 {
        return Err(unsupported(format!("a field at byte {offset}")));
    }
    Ok(format!("{obj}[{}].{member}", offset / FIELD_BYTES))
}

fn print_function(t: Type) -> R<&'static str> {
    match t {
        Type::Int => Ok("atto_print_i64"),
        Type::Bool => Ok("atto_print_bool"),
        Type::Float => Ok("atto_print_f64"),
        other => Err(unsupported(format!("printing {other:?}"))),
    }
}

fn variant_name<T: std::fmt::Debug>(v: &T) -> String {
    let s = format!("{v:?}");
    let end = s.find(|c: char| c == '(' || c == '{' || c == ' ').unwrap_or(s.len());
    s[..end].to_string()
}

fn c_ident(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
        .collect();
    if s.is_empty() { "anon".into() } else { s }
}

fn fn_name(p: &TProgram, i: u32) -> R<String> {
    let f = p.funcs.get(i as usize).ok_or_else(|| unsupported("a call to an unknown function"))?;
    Ok(format!("atto_fn{i}_{}", c_ident(&f.name)))
}

struct FnCx<'p> {
    p: &'p TProgram,
    body: String,
    temps: Vec<&'static str>,
    labels: usize,
    /// Open loops: (label id, whether a `continue` targets it).
    loops: Vec<(usize, bool)>,
    depth: usize,
    uses: Uses,
    /// Functions this one calls.
    calls: Vec<u32>,
}

/// Value types that need their own runtime header.
#[derive(Clone, Copy, Default)]
struct Uses {
    doubles: bool,
    strings: bool,
    objects: bool,
}

impl Uses {
    fn note(&mut self, t: Type) {
        self.doubles |= t == Type::Float;
        self.strings |= t == Type::Str;
        self.objects |= matches!(t, Type::Class(_)) || tagged(t);
    }
}

impl<'p> FnCx<'p> {
    fn line(&mut self, s: &str) {
        for _ in 0..self.depth {
            self.body.push_str("    ");
        }
        self.body.push_str(s);
        self.body.push('\n');
    }

    fn temp(&mut self, t: Type) -> R<String> {
        let c = cty(t)?;
        if c == "void" {
            return Err(unsupported("a void value used as an operand"));
        }
        self.temps.push(c);
        Ok(format!("t{}", self.temps.len() - 1))
    }

    fn open(&mut self, head: &str) {
        self.line(&if head.is_empty() { "{".to_string() } else { format!("{head} {{") });
        self.depth += 1;
    }

    fn close(&mut self, tail: &str) {
        self.depth -= 1;
        self.line(&format!("}}{tail}"));
    }

    fn in_data(&self, offset: u32, len: u32) -> R<()> {
        match offset.checked_add(len) {
            Some(end) if end as usize <= self.p.data.len() => Ok(()),
            _ => Err(unsupported("a string literal outside the module data")),
        }
    }

    /// Lower `e` and return a side-effect-free C operand (literal, local or
    /// temporary). Effects are emitted as statements, left to right.
    /// Void expressions return an empty string.
    fn atom(&mut self, e: &TE) -> R<String> {
        self.uses.note(e.ty);
        Ok(match &e.e {
            TExpr::I64(n) if *n == i64::MIN => "INT64_MIN".into(),
            TExpr::I64(n) => format!("INT64_C({n})"),
            TExpr::F64(v) => c_double(*v)?,
            TExpr::Bool(b) => (if *b { "1" } else { "0" }).into(),
            TExpr::StrConst(offset, len) => {
                self.in_data(*offset, *len)?;
                format!("((atto_str){{atto_data + {offset}, {len}}})")
            }
            TExpr::Local(i) => format!("v{i}"),
            TExpr::Str(op, a, b) => {
                let f = match op {
                    StrOp::Eq => "atto_str_eq",
                    StrOp::StartsWith => "atto_str_starts_with",
                    StrOp::EndsWith => "atto_str_ends_with",
                    StrOp::Contains => "atto_str_contains",
                    StrOp::Trim => "atto_str_trim",
                    StrOp::Concat => "atto_str_concat",
                    StrOp::Cmp => "atto_str_cmp",
                };
                let mut args = self.atom(a)?;
                if let Some(b) = b {
                    args = format!("{args}, {}", self.atom(b)?);
                }
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = {f}({args});"));
                t
            }
            TExpr::Neg(a) => {
                let x = self.atom(a)?;
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = atto_neg64({x});"));
                t
            }
            TExpr::FNeg(a) => {
                let x = self.atom(a)?;
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = -{x};"));
                t
            }
            // Rounds to nearest, like every double operation.
            TExpr::IntToFloat(a) => {
                let x = self.atom(a)?;
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = (double){x};"));
                t
            }
            TExpr::Not(a) => {
                let x = self.atom(a)?;
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = ({x} == 0);"));
                t
            }
            TExpr::Bin(op, a, b) => {
                let operand = a.ty;
                let l = self.atom(a)?;
                let r = self.atom(b)?;
                let rhs = match op {
                    // IEEE arithmetic never panics: 1 / 0 is infinity.
                    BinOp::Add if operand == Type::Float => format!("({l} + {r})"),
                    BinOp::Sub if operand == Type::Float => format!("({l} - {r})"),
                    BinOp::Mul if operand == Type::Float => format!("({l} * {r})"),
                    BinOp::Div if operand == Type::Float => format!("({l} / {r})"),
                    BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::DivTrunc if operand != Type::Int => {
                        return Err(unsupported(format!("'{}' on {operand:?}", op.symbol())))
                    }
                    BinOp::Div => return Err(unsupported("'/' on anything but doubles")),
                    BinOp::Add => format!("atto_add64({l}, {r})"),
                    BinOp::Sub => format!("atto_sub64({l}, {r})"),
                    BinOp::Mul => format!("atto_mul64({l}, {r})"),
                    BinOp::DivTrunc => format!("atto_div64({l}, {r})"),
                    BinOp::Eq => format!("({l} == {r})"),
                    BinOp::Ne => format!("({l} != {r})"),
                    BinOp::Lt => format!("({l} < {r})"),
                    BinOp::Le => format!("({l} <= {r})"),
                    BinOp::Gt => format!("({l} > {r})"),
                    BinOp::Ge => format!("({l} >= {r})"),
                    // Eager, left-to-right condition combinators on 0/1 bools.
                    BinOp::And => format!("({l} & {r})"),
                    BinOp::Or => format!("({l} | {r})"),
                };
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = {rhs};"));
                t
            }
            TExpr::Xor(a, b) => {
                let l = self.atom(a)?;
                let r = self.atom(b)?;
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = ({l} ^ {r});"));
                t
            }
            TExpr::Ternary(c, a, b) => {
                let cv = self.atom(c)?;
                let t = self.temp(e.ty)?;
                self.open(&format!("if ({cv})"));
                let av = self.atom(a)?;
                self.line(&format!("{t} = {av};"));
                self.close("");
                self.open("else");
                let bv = self.atom(b)?;
                self.line(&format!("{t} = {bv};"));
                self.close("");
                t
            }
            TExpr::Call(i, args) => {
                let mut vals = Vec::with_capacity(args.len());
                for a in args {
                    vals.push(self.atom(a)?);
                }
                self.calls.push(*i);
                let call = format!("{}({})", fn_name(self.p, *i)?, vals.join(", "));
                if e.ty == Type::Void {
                    self.line(&format!("{call};"));
                    String::new()
                } else {
                    let t = self.temp(e.ty)?;
                    self.line(&format!("{t} = {call};"));
                    t
                }
            }
            TExpr::Print { value, newline } => {
                let f = print_function(value.ty)?;
                let v = self.atom(value)?;
                self.line(&format!("{f}({v});"));
                if *newline {
                    self.line("atto_print_newline();");
                }
                String::new()
            }
            TExpr::PrintStr { offset, len, newline } => {
                self.in_data(*offset, *len)?;
                self.line(&format!("atto_print_str(atto_data + {offset}, {len});"));
                if *newline {
                    self.line("atto_print_newline();");
                }
                String::new()
            }
            // `tmp` is a scratch local for the Wasm emitter only.
            TExpr::PrintStrVal { value, newline, .. } => {
                let v = self.atom(value)?;
                // Name the operand: it is used twice.
                let t = self.temp(Type::Str)?;
                self.line(&format!("{t} = {v};"));
                self.line(&format!("atto_print_str({t}.ptr, {t}.len);"));
                if *newline {
                    self.line("atto_print_newline();");
                }
                String::new()
            }
            TExpr::Alloc(bytes) if matches!(e.ty, Type::Class(_)) && bytes % FIELD_BYTES == 0 => {
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = atto_object({});", bytes / FIELD_BYTES));
                t
            }
            // Read now: a later operand may assign the field.
            TExpr::FieldGet { obj, offset } => {
                let o = self.atom(obj)?;
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = {};", field(&o, *offset, e.ty)?));
                t
            }
            TExpr::EnumVal(ordinal) => format!("{ordinal}"),
            // `tmp` is a scratch local for the Wasm emitter only. Like the
            // guest Wasm, take the memory before evaluating the payload.
            TExpr::AdtNew { tag, payload, .. } if tagged(e.ty) => {
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = atto_object(2);"));
                self.line(&format!("{} = {tag};", field(&t, TAG, Type::Bool)?));
                if let Some(payload) = payload {
                    let x = self.atom(payload)?;
                    self.line(&format!("{} = {x};", field(&t, PAYLOAD, payload.ty)?));
                }
                t
            }
            TExpr::AdtIs { obj, tag } => {
                let o = self.atom(obj)?;
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = ({} == {tag});", field(&o, TAG, Type::Bool)?));
                t
            }
            TExpr::AdtPayload(obj) => {
                let o = self.atom(obj)?;
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = {};", field(&o, PAYLOAD, e.ty)?));
                t
            }
            // `value?`: on None or Err, return it from this function as it is.
            TExpr::AdtPropagate { source, success_tag, .. } => {
                self.uses.note(source.ty);
                let o = self.atom(source)?;
                self.line(&format!("if ({} != {success_tag}) return {o};", field(&o, TAG, Type::Bool)?));
                let t = self.temp(e.ty)?;
                self.line(&format!("{t} = {};", field(&o, PAYLOAD, e.ty)?));
                t
            }
            // `tmp` is a scratch local for the Wasm emitter only.
            TExpr::PrintObj { obj, pieces, newline, .. } => {
                let o = self.atom(obj)?;
                for piece in pieces {
                    match piece {
                        PrintPiece::Str(offset, len) => {
                            self.in_data(*offset, *len)?;
                            self.line(&format!("atto_print_str(atto_data + {offset}, {len});"));
                        }
                        PrintPiece::Field(offset, t) => {
                            self.uses.note(*t);
                            let f = field(&o, *offset, *t)?;
                            self.line(&match t {
                                Type::Str => format!("atto_print_str({f}.ptr, {f}.len);"),
                                _ => format!("{}({f});", print_function(*t)?),
                            });
                        }
                    }
                }
                if *newline {
                    self.line("atto_print_newline();");
                }
                String::new()
            }
            other => return Err(unsupported(format!("expression {}", variant_name(other)))),
        })
    }

    fn stmts(&mut self, body: &[TStmt]) -> R<()> {
        for s in body {
            self.stmt(s)?;
        }
        Ok(())
    }

    fn stmt(&mut self, s: &TStmt) -> R<()> {
        match s {
            TStmt::Set(i, v) | TStmt::InitializeField(i, v, _) => {
                let x = self.atom(v)?;
                self.line(&format!("v{i} = {x};"));
            }
            TStmt::FieldSet { obj, offset, ty, value } => {
                self.uses.note(*ty);
                let o = self.atom(obj)?;
                let x = self.atom(value)?;
                self.line(&format!("{} = {x};", field(&o, *offset, *ty)?));
            }
            TStmt::Expr(e) => {
                // Operands are side-effect free; effects were emitted already.
                self.atom(e)?;
            }
            TStmt::Return(Some(e)) => {
                let x = self.atom(e)?;
                self.line(&format!("return {x};"));
            }
            TStmt::Return(None) => self.line("return;"),
            TStmt::If(arms, other) => {
                // Conditions may need statements, so `else if` becomes a
                // nested `else { ... if }`; this keeps evaluation lazy per arm.
                let mut opened = 0;
                for (k, (c, b)) in arms.iter().enumerate() {
                    if k > 0 {
                        self.open("else");
                        opened += 1;
                    }
                    let cv = self.atom(c)?;
                    self.open(&format!("if ({cv})"));
                    self.stmts(b)?;
                    self.close("");
                }
                if let Some(b) = other {
                    self.open("else");
                    self.stmts(b)?;
                    self.close("");
                }
                for _ in 0..opened {
                    self.close("");
                }
            }
            TStmt::Loop { cond, body, update } => {
                let id = self.labels;
                self.labels += 1;
                self.loops.push((id, false));
                self.open("for (;;)");
                if let Some(c) = cond {
                    let cv = self.atom(c)?;
                    self.line(&format!("if (!{cv}) break;"));
                }
                self.stmts(body)?;
                // Emit the label only when used, so -Werror=unused-label holds.
                if self.loops.last().is_some_and(|l| l.1) {
                    self.line(&format!("atto_continue_{id}: ;"));
                }
                self.stmts(update)?;
                self.close("");
                self.loops.pop();
            }
            TStmt::Break => {
                if self.loops.is_empty() {
                    return Err(unsupported("break outside a loop"));
                }
                self.line("break;");
            }
            TStmt::Continue => {
                let top = self.loops.last_mut().ok_or_else(|| unsupported("continue outside a loop"))?;
                top.1 = true;
                let id = top.0;
                self.line(&format!("goto atto_continue_{id};"));
            }
            TStmt::Block(b) => {
                self.open("");
                self.stmts(b)?;
                self.close("");
            }
            TStmt::Unreachable => self.line("atto_unreachable();"),
            other => return Err(unsupported(format!("statement {}", variant_name(other)))),
        }
        Ok(())
    }
}

fn signature(p: &TProgram, i: usize) -> R<String> {
    let f = &p.funcs[i];
    let params = f
        .params
        .iter()
        .enumerate()
        .map(|(j, t)| Ok(format!("{} v{j}", cty(*t)?)))
        .collect::<R<Vec<_>>>()?;
    Ok(format!(
        "static {} {}({})",
        cty(f.ret)?,
        fn_name(p, i as u32)?,
        if params.is_empty() { "void".into() } else { params.join(", ") }
    ))
}

fn function(p: &TProgram, i: usize, f: &TFunc, out: &mut String) -> R<(Uses, Vec<u32>)> {
    let mut cx = FnCx { p, body: String::new(), temps: Vec::new(), labels: 0, loops: Vec::new(), depth: 1, uses: Uses::default(), calls: Vec::new() };
    cx.stmts(&f.body)?;
    if f.ret == Type::Void {
        cx.line("return;");
    } else {
        // The checker proves every path returns; reaching here is a bug.
        cx.line("atto_unreachable();");
    }
    writeln!(out, "{} {{", signature(p, i)?).unwrap();
    for (j, t) in f.locals.iter().enumerate() {
        let c = cty(*t)?;
        writeln!(out, "    {c} v{} = {};", j + f.params.len(), zero(c)).unwrap();
    }
    for (j, c) in cx.temps.iter().enumerate() {
        writeln!(out, "    {c} t{j} = {};", zero(c)).unwrap();
    }
    out.push_str(&cx.body);
    out.push_str("}\n\n");
    for t in f.params.iter().chain(&f.locals).chain([&f.ret]) {
        cx.uses.note(*t);
    }
    Ok((cx.uses, cx.calls))
}

fn emit_library(p: &TProgram, library: &Library, mut out: String) -> R<String> {
    out.truncate(out.len() - 1);
    writeln!(out, "#include <stdbool.h>\n#include \"{}\"\n", library.header).unwrap();
    let bodies = || p.funcs.iter().enumerate().filter(|(i, _)| *i != p.main as usize);
    for (i, _) in bodies() {
        writeln!(out, "{};", signature(p, i)?).unwrap();
    }
    out.push('\n');
    for (i, f) in bodies() {
        function(p, i, f, &mut out)?;
    }
    for name in &library.exports {
        let (i, f) = bodies()
            .find(|(_, f)| f.name == *name)
            .ok_or_else(|| unsupported(format!("the library export {name}")))?;
        // Inside the unit a bool is an int32_t holding 0 or 1. C `bool` makes
        // every caller's value 0 or 1 before it gets here.
        let external = |t: Type| match t {
            Type::Int => Ok("int64_t"),
            Type::Bool => Ok("bool"),
            other => Err(unsupported(format!("{other:?} in the signature of the library export {name}"))),
        };
        let params = f.params.iter().enumerate()
            .map(|(j, t)| Ok(format!("{} v{j}", external(*t)?)))
            .collect::<R<Vec<_>>>()?;
        let args: Vec<String> = (0..params.len()).map(|j| format!("v{j}")).collect();
        writeln!(
            out,
            "{} atto_{}_{}({}) {{\n    return {}({}){};\n}}\n",
            external(f.ret)?,
            library.unit.replace('/', "_"),
            c_ident(name),
            if params.is_empty() { "void".into() } else { params.join(", ") },
            fn_name(p, i as u32)?,
            args.join(", "),
            if f.ret == Type::Bool { " != 0" } else { "" }
        )
        .unwrap();
    }
    Ok(out)
}

/// Emit one C11 translation unit for a checked program.
pub fn emit(p: &TProgram) -> R<String> {
    emit_unit(p, None)
}

fn emit_unit(p: &TProgram, library: Option<&Library>) -> R<String> {
    if !p.actors.is_empty() || !p.globals.is_empty() {
        return Err(unsupported("actors"));
    }
    if !p.generators.is_empty() {
        return Err(unsupported("generators"));
    }
    if p.guest_eh {
        return Err(unsupported("throw or trap expressions"));
    }
    if let Some(bad) = p.imports.iter().find(|i| {
        !matches!(i, Import::PrintI64 | Import::PrintF64 | Import::PrintBool | Import::PrintStr | Import::PrintNewline)
    }) {
        return Err(unsupported(format!("the host import {}", bad.name())));
    }
    if library.is_some() && !p.imports.is_empty() {
        return Err(unsupported("output from a library unit"));
    }
    let main = p.funcs.get(p.main as usize).ok_or_else(|| unsupported("a program without main"))?;
    if !main.params.is_empty() || !matches!(main.ret, Type::Int | Type::Void) {
        return Err(unsupported("a main with parameters or a non-int result"));
    }

    let mut functions = Vec::new();
    for (i, f) in p.funcs.iter().enumerate() {
        let mut body = String::new();
        let (uses, calls) = function(p, i, f, &mut body)?;
        functions.push((body, uses, calls));
    }
    // Every function is checked above, but a program contains only those it can
    // reach: the frontend adds copy functions that are often unused, and C
    // compilers warn about unused static functions.
    let mut reached = vec![library.is_some(); functions.len()];
    let mut pending = vec![p.main];
    while let Some(i) = pending.pop() {
        if !std::mem::replace(&mut reached[i as usize], true) {
            pending.extend(&functions[i as usize].2);
        }
    }
    let mut uses = Uses::default();
    for (_, (_, u, _)) in functions.iter().enumerate().filter(|(i, _)| reached[*i]) {
        uses.doubles |= u.doubles;
        uses.strings |= u.strings;
        uses.objects |= u.objects;
    }

    let mut out = String::new();
    writeln!(
        out,
        "/* Generated by attoc-c {EMITTER_VERSION} (frontend atto-compiler-browser {FRONTEND_VERSION}). Do not edit. */"
    )
    .unwrap();
    out.push_str("#include \"atto_rt.h\"\n");
    if uses.doubles {
        out.push_str("#include \"atto_rt_f64.h\"\n");
    }
    if uses.strings {
        out.push_str("#include \"atto_rt_str.h\"\n");
    }
    if uses.objects {
        out.push_str("#include \"atto_rt_obj.h\"\n");
    }
    out.push('\n');
    if let Some(l) = library {
        // Joined strings and objects are never freed, so repeated calls would
        // fill the area.
        if uses.strings || uses.objects {
            return Err(unsupported("string or class values in a library unit"));
        }
        return emit_library(p, l, out);
    }
    // At least one byte so the array is valid C even without literals.
    let data: Vec<String> = if p.data.is_empty() {
        vec!["0".into()]
    } else {
        p.data.iter().map(|b| b.to_string()).collect()
    };
    writeln!(out, "static const unsigned char atto_data[{}] = {{", data.len()).unwrap();
    for chunk in data.chunks(16) {
        writeln!(out, "    {},", chunk.join(", ")).unwrap();
    }
    out.push_str("};\n\n");

    for i in (0..p.funcs.len()).filter(|i| reached[*i]) {
        writeln!(out, "{};", signature(p, i)?).unwrap();
    }
    out.push('\n');
    for (_, (body, ..)) in functions.iter().enumerate().filter(|(i, _)| reached[*i]) {
        out.push_str(body);
    }
    let entry = fn_name(p, p.main)?;
    out.push_str("int64_t atto_guest_main(void) {\n");
    if uses.strings || uses.objects {
        writeln!(out, "    atto_heap_init({});", p.data.len()).unwrap();
    }
    if main.ret == Type::Void {
        writeln!(out, "    {entry}();\n    return 0;\n}}").unwrap();
    } else {
        writeln!(out, "    return {entry}();\n}}").unwrap();
    }
    Ok(out)
}
