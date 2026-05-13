use naga::{
    Block, Expression, Function, Handle, LocalVariable, Module,
    Span, Statement, Type, TypeInner, ScalarKind, VectorSize,
};
use syn::{
    BinOp, Expr, Local, Pat, Stmt, UnOp
};

/// Carries all mutable state needed while lowering one function body.
pub struct LowerCtx<'m> {
    /// The naga module being built (owns types, constants, globals).
    pub module: &'m mut Module,
    /// The naga function being built (owns locals, expressions, body).
    pub function: &'m mut Function,
    /// Maps Rust local variable names → naga LocalVariable handles.
    /// Extend this to a Vec<HashMap<…>> for scope-stack if you add blocks-in-blocks.
    pub locals: std::collections::HashMap<String, Handle<LocalVariable>>,
}

impl<'m> LowerCtx<'m> {
    // ── Type resolution ───────────────────────────────────────────────────────
    //
    // TRANSLATION POINT A: Rust type names → naga scalar/vector types.
    // When you add samplers, add arms here for "texture_2d<f32>", etc.
    // Naga represents samplers as TypeInner::Image / TypeInner::Sampler.
    fn resolve_type(&mut self, ty: &syn::Type) -> Handle<Type> {
        let path = match ty {
            syn::Type::Path(p) => p.path.segments.last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default(),
            _ => panic!("unsupported type form: {ty:?}"),
        };

        let inner = match path.as_str() {
            // ── scalars ──────────────────────────────────────────────────────
            "f32" => TypeInner::Scalar(naga::Scalar {
                kind: ScalarKind::Float, width: 4,
            }),
            "f64" => TypeInner::Scalar(naga::Scalar {
                kind: ScalarKind::Float, width: 8,
            }),
            "i32" => TypeInner::Scalar(naga::Scalar {
                kind: ScalarKind::Sint, width: 4,
            }),
            "u32" => TypeInner::Scalar(naga::Scalar {
                kind: ScalarKind::Uint, width: 4,
            }),
            "bool" => TypeInner::Scalar(naga::Scalar {
                kind: ScalarKind::Bool, width: 1,
            }),

            // ── vec types from your library ───────────────────────────────────
            // TRANSLATION POINT B: your newtype wrappers → naga vectors.
            // Vec2/Vec3/Vec4 map to glam's f32 vectors → naga Float vectors.
            "Vec2"  => vec_type(ScalarKind::Float, 4, VectorSize::Bi),
            "Vec3"  => vec_type(ScalarKind::Float, 4, VectorSize::Tri),
            "Vec4"  => vec_type(ScalarKind::Float, 4, VectorSize::Quad),
            "DVec2" => vec_type(ScalarKind::Float, 8, VectorSize::Bi),
            "DVec3" => vec_type(ScalarKind::Float, 8, VectorSize::Tri),
            "DVec4" => vec_type(ScalarKind::Float, 8, VectorSize::Quad),
            "IVec2" => vec_type(ScalarKind::Sint,  4, VectorSize::Bi),
            "IVec3" => vec_type(ScalarKind::Sint,  4, VectorSize::Tri),
            "IVec4" => vec_type(ScalarKind::Sint,  4, VectorSize::Quad),
            "UVec2" => vec_type(ScalarKind::Uint,  4, VectorSize::Bi),
            "UVec3" => vec_type(ScalarKind::Uint,  4, VectorSize::Tri),
            "UVec4" => vec_type(ScalarKind::Uint,  4, VectorSize::Quad),

            // ── matrix types ─────────────────────────────────────────────────
            // TRANSLATION POINT C: Mat2/3/4 → naga Matrix.
            // Naga matrices are column-major, matching your glam wrappers.
            "Mat2" => TypeInner::Matrix {
                columns: VectorSize::Bi,
                rows: VectorSize::Bi,
                scalar: naga::Scalar { kind: ScalarKind::Float, width: 4 },
            },
            "Mat3" => TypeInner::Matrix {
                columns: VectorSize::Tri,
                rows: VectorSize::Tri,
                scalar: naga::Scalar { kind: ScalarKind::Float, width: 4 },
            },
            "Mat4" => TypeInner::Matrix {
                columns: VectorSize::Quad,
                rows: VectorSize::Quad,
                scalar: naga::Scalar { kind: ScalarKind::Float, width: 4 },
            },

            // ── FUTURE: samplers / textures ───────────────────────────────────
            // Add arms like:
            //   "Texture2d" => TypeInner::Image {
            //       dim: naga::ImageDimension::D2,
            //       arrayed: false,
            //       class: naga::ImageClass::Sampled {
            //           kind: ScalarKind::Float, multi: false
            //       },
            //   },
            //   "Sampler" => TypeInner::Sampler { comparison: false },
            other => panic!("unknown type: {other}"),
        };

        self.module.types.insert(
            Type { name: Some(path), inner },
            Span::UNDEFINED,
        )
    }

    // ── Expression lowering ───────────────────────────────────────────────────

    fn lower_expr(&mut self, expr: &Expr) -> Handle<Expression> {
        match expr {
            // ── literals ──────────────────────────────────────────────────────
            // TRANSLATION POINT D: Rust literal → naga Literal expression.
            Expr::Lit(lit) => {
                let naga_lit = match &lit.lit {
                    syn::Lit::Float(f) => {
                        let v: f64 = f.base10_parse().unwrap();
                        naga::Literal::F32(v as f32)
                    }
                    syn::Lit::Int(i) => {
                        // Rust unsuffixed ints are i32 in WGSL context.
                        // Extend here for u32 suffix ("1u") if you need it.
                        naga::Literal::I32(i.base10_parse().unwrap())
                    }
                    syn::Lit::Bool(b) => naga::Literal::Bool(b.value),
                    other => panic!("unsupported literal: {other:?}"),
                };
                self.function.expressions.append(
                    Expression::Literal(naga_lit),
                    Span::UNDEFINED,
                )
            }

            // ── identifiers / variable loads ──────────────────────────────────
            // TRANSLATION POINT E: name lookup → Load(LocalVariable pointer).
            // When you add globals (uniforms, textures), also search
            // module.global_variables here.
            Expr::Path(p) => {
                let name = p.path.segments.last().unwrap().ident.to_string();
                let lv = *self.locals.get(&name)
                    .unwrap_or_else(|| panic!("unknown variable: {name}"));
                let ptr = self.function.expressions.append(
                    Expression::LocalVariable(lv),
                    Span::UNDEFINED,
                );
                self.function.expressions.append(
                    Expression::Load { pointer: ptr },
                    Span::UNDEFINED,
                )
            }

            // ── binary ops ────────────────────────────────────────────────────
            // TRANSLATION POINT F: syn::BinOp → naga::BinaryOperator.
            // Naga has the same set of operators; the mapping is 1-to-1 for
            // arithmetic. For bitwise ops you'll also use BinaryOperator::And
            // etc. which already exist in naga.
            Expr::Binary(bin) => {
                let left  = self.lower_expr(&bin.left);
                let right = self.lower_expr(&bin.right);
                let op = match bin.op {
                    BinOp::Add(_)  => naga::BinaryOperator::Add,
                    BinOp::Sub(_)  => naga::BinaryOperator::Subtract,
                    BinOp::Mul(_)  => naga::BinaryOperator::Multiply,
                    BinOp::Div(_)  => naga::BinaryOperator::Divide,
                    BinOp::Rem(_)  => naga::BinaryOperator::Modulo,
                    BinOp::And(_)  => naga::BinaryOperator::And,
                    BinOp::Or(_)   => naga::BinaryOperator::InclusiveOr,
                    BinOp::BitXor(_) => naga::BinaryOperator::ExclusiveOr,
                    BinOp::Shl(_)  => naga::BinaryOperator::ShiftLeft,
                    BinOp::Shr(_)  => naga::BinaryOperator::ShiftRight,
                    BinOp::Eq(_)   => naga::BinaryOperator::Equal,
                    BinOp::Ne(_)   => naga::BinaryOperator::NotEqual,
                    BinOp::Lt(_)   => naga::BinaryOperator::Less,
                    BinOp::Le(_)   => naga::BinaryOperator::LessEqual,
                    BinOp::Gt(_)   => naga::BinaryOperator::Greater,
                    BinOp::Ge(_)   => naga::BinaryOperator::GreaterEqual,
                    BinOp::BitAnd(_) => naga::BinaryOperator::LogicalAnd,
                    BinOp::BitOr(_)  => naga::BinaryOperator::LogicalOr,
                    other => panic!("unsupported binary op: {other:?}"),
                };
                self.function.expressions.append(
                    Expression::Binary { op, left, right },
                    Span::UNDEFINED,
                )
            }

            // ── unary ops ─────────────────────────────────────────────────────
            Expr::Unary(un) => {
                let expr_h = self.lower_expr(&un.expr);
                let op = match un.op {
                    UnOp::Neg(_) => naga::UnaryOperator::Negate,
                    UnOp::Not(_) => naga::UnaryOperator::LogicalNot,
                    // UnOp::BitNot maps to BitwiseNot in newer naga
                    other => panic!("unsupported unary op: {other:?}"),
                };
                self.function.expressions.append(
                    Expression::Unary { op, expr: expr_h },
                    Span::UNDEFINED,
                )
            }

            // ── function calls ────────────────────────────────────────────────
            // TRANSLATION POINT G: free function calls → naga Math or custom.
            //
            // Your lib's free functions (dot_vec3, cross, normalize_vec3…) map
            // to naga::MathFunction variants. When you add texture sampling,
            // Expr::MethodCall on a Texture2d handle maps to
            // Expression::ImageSample instead.
            Expr::Call(call) => self.lower_call(call),

            other => panic!("unsupported expr: {other:?}"),
        }
    }

    fn lower_call(&mut self, call: &syn::ExprCall) -> Handle<Expression> {
        // Resolve the callee name.
        let name = match call.func.as_ref() {
            Expr::Path(p) => p.path.segments.last().unwrap().ident.to_string(),
            other => panic!("non-path callee: {other:?}"),
        };

        let args: Vec<_> = call.args.iter()
            .map(|a| self.lower_expr(a))
            .collect();

        // TRANSLATION POINT H: function name → naga::MathFunction.
        // This table mirrors exactly the free functions you defined in lib.rs.
        // Add sampler calls here as Expression::ImageSample { … } when ready.
        let math_fn = match name.as_str() {
            // trig
            "sin"  | "sin_vec2"  | "sin_vec3"  | "sin_vec4"  => naga::MathFunction::Sin,
            "cos"  | "cos_vec2"  | "cos_vec3"  | "cos_vec4"  => naga::MathFunction::Cos,
            "tan"  | "tan_vec2"  | "tan_vec3"  | "tan_vec4"  => naga::MathFunction::Tan,
            "asin" | "asin_vec2" | "asin_vec3" | "asin_vec4" => naga::MathFunction::Asin,
            "acos" | "acos_vec2" | "acos_vec3" | "acos_vec4" => naga::MathFunction::Acos,
            "atan" | "atan_vec2" | "atan_vec3" | "atan_vec4" => naga::MathFunction::Atan,
            "atan2" | "atan2_vec2" | "atan2_vec3" | "atan2_vec4" => naga::MathFunction::Atan2,
            "sinh" | "sinh_vec2" | "sinh_vec3" | "sinh_vec4" => naga::MathFunction::Sinh,
            "cosh" | "cosh_vec2" | "cosh_vec3" | "cosh_vec4" => naga::MathFunction::Cosh,
            "tanh" | "tanh_vec2" | "tanh_vec3" | "tanh_vec4" => naga::MathFunction::Tanh,

            // exponential / power
            "pow" | "pow_vec2_cw" | "pow_vec3_cw" | "pow_vec4_cw" => naga::MathFunction::Pow,
            "exp" | "exp_vec2" | "exp_vec3" | "exp_vec4" => naga::MathFunction::Exp,
            "exp2" | "exp2_vec2" | "exp2_vec3" | "exp2_vec4" => naga::MathFunction::Exp2,
            "log"  | "log_vec2"  | "log_vec3"  | "log_vec4"  => naga::MathFunction::Log,
            "log2" | "log2_vec2" | "log2_vec3" | "log2_vec4" => naga::MathFunction::Log2,
            "sqrt" | "sqrt_vec2" | "sqrt_vec3" | "sqrt_vec4" => naga::MathFunction::Sqrt,
            "inverse_sqrt" | "inverse_sqrt_vec2" | "inverse_sqrt_vec3" | "inverse_sqrt_vec4"
                => naga::MathFunction::InverseSqrt,

            // rounding
            "abs_f32" | "abs_vec2" | "abs_vec3" | "abs_vec4"
            | "abs_i32" | "abs_ivec2" | "abs_ivec3" | "abs_ivec4"
                => naga::MathFunction::Abs,
            "ceil"  | "ceil_vec2"  | "ceil_vec3"  | "ceil_vec4"  => naga::MathFunction::Ceil,
            "floor" | "floor_vec2" | "floor_vec3" | "floor_vec4" => naga::MathFunction::Floor,
            "round_wgsl" | "round_vec2" | "round_vec3" | "round_vec4" => naga::MathFunction::Round,
            "trunc" | "trunc_vec2" | "trunc_vec3" | "trunc_vec4" => naga::MathFunction::Trunc,
            "fract" | "fract_vec2" | "fract_vec3" | "fract_vec4" => naga::MathFunction::Fract,
            "sign_f32" | "sign_i32" | "sign_vec2" | "sign_vec3" | "sign_vec4"
                => naga::MathFunction::Sign,

            // clamp / min / max
            "min_f32" | "min_i32" | "min_u32"
            | "min_vec2" | "min_vec3" | "min_vec4"
            | "min_ivec2" | "min_ivec3" | "min_ivec4"
            | "min_uvec2" | "min_uvec3" | "min_uvec4"
                => naga::MathFunction::Min,
            "max_f32" | "max_i32" | "max_u32"
            | "max_vec2" | "max_vec3" | "max_vec4"
            | "max_ivec2" | "max_ivec3" | "max_ivec4"
            | "max_uvec2" | "max_uvec3" | "max_uvec4"
                => naga::MathFunction::Max,
            "clamp_f32" | "clamp_i32" | "clamp_u32"
            | "clamp_vec2" | "clamp_vec3" | "clamp_vec4"
            | "clamp_ivec2" | "clamp_ivec3" | "clamp_ivec4"
            | "clamp_uvec2" | "clamp_uvec3" | "clamp_uvec4"
                => naga::MathFunction::Clamp,
            "saturate" | "saturate_vec2" | "saturate_vec3" | "saturate_vec4"
                => naga::MathFunction::Saturate,

            // geometry
            "dot_vec2" | "dot_vec3" | "dot_vec4"
            | "dot_ivec2" | "dot_ivec3" | "dot_ivec4"
            | "dot_uvec2" | "dot_uvec3" | "dot_uvec4"
                => naga::MathFunction::Dot,
            "cross" | "cross_dvec3" => naga::MathFunction::Cross,
            "normalize_vec2" | "normalize_vec3" | "normalize_vec4"
                => naga::MathFunction::Normalize,
            "length_f32" | "length_vec2" | "length_vec3" | "length_vec4"
                => naga::MathFunction::Length,
            "distance_f32" | "distance_vec2" | "distance_vec3" | "distance_vec4"
                => naga::MathFunction::Distance,
            "reflect_vec2" | "reflect_vec3" | "reflect_vec4" => naga::MathFunction::Reflect,
            "refract_vec2" | "refract_vec3" | "refract_vec4" => naga::MathFunction::Refract,
            "face_forward_vec2" | "face_forward_vec3" | "face_forward_vec4"
                => naga::MathFunction::FaceForward,

            // interpolation
            "mix" | "mix_vec2" | "mix_vec3" | "mix_vec4"
            | "mix_vec2_t" | "mix_vec3_t" | "mix_vec4_t"
                => naga::MathFunction::Mix,
            "smoothstep" | "smoothstep_vec2" | "smoothstep_vec3" | "smoothstep_vec4"
                => naga::MathFunction::SmoothStep,
            "step" | "step_vec2" | "step_vec3" | "step_vec4" => naga::MathFunction::Step,

            // fused multiply-add
            "fma" | "fma_vec2" | "fma_vec3" | "fma_vec4" => naga::MathFunction::Fma,

            // matrix
            "determinant_mat2" | "determinant_mat3" | "determinant_mat4"
            | "determinant_dmat2" | "determinant_dmat3" | "determinant_dmat4"
                => naga::MathFunction::Determinant,
            "transpose_mat2" | "transpose_mat3" | "transpose_mat4"
            | "transpose_dmat2" | "transpose_dmat3" | "transpose_dmat4"
                => naga::MathFunction::Transpose,

            // bit ops
            "count_leading_zeros_u32" | "count_leading_zeros_i32"
                => naga::MathFunction::CountLeadingZeros,
            "count_trailing_zeros_u32" | "count_trailing_zeros_i32"
                => naga::MathFunction::CountTrailingZeros,
            "count_one_bits_u32" | "count_one_bits_i32"
                => naga::MathFunction::CountOneBits,
            "reverse_bits_u32" | "reverse_bits_i32"
                => naga::MathFunction::ReverseBits,
            "extract_bits_u32" | "extract_bits_i32"
                => naga::MathFunction::ExtractBits,
            "insert_bits_u32" => naga::MathFunction::InsertBits,
            "first_leading_bit_u32" | "first_leading_bit_i32"
                => naga::MathFunction::FirstLeadingBit,
            "first_trailing_bit_u32" | "first_trailing_bit_i32"
                => naga::MathFunction::FirstTrailingBit,

            // float classification
            "ldexp" => naga::MathFunction::Ldexp,
            "quantize_to_f16" => naga::MathFunction::QuantizeToF16,

            // pack / unpack — naga also has these as MathFunction variants
            "pack4x8snorm"   => naga::MathFunction::Pack4x8snorm,
            "pack4x8unorm"   => naga::MathFunction::Pack4x8unorm,
            "pack2x16snorm"  => naga::MathFunction::Pack2x16snorm,
            "pack2x16unorm"  => naga::MathFunction::Pack2x16unorm,
            "pack2x16float"  => naga::MathFunction::Pack2x16float,
            "unpack4x8snorm"  => naga::MathFunction::Unpack4x8snorm,
            "unpack4x8unorm"  => naga::MathFunction::Unpack4x8unorm,
            "unpack2x16snorm" => naga::MathFunction::Unpack2x16snorm,
            "unpack2x16unorm" => naga::MathFunction::Unpack2x16unorm,
            "unpack2x16float" => naga::MathFunction::Unpack2x16float,

            // FUTURE — texture sampling goes here:
            // "sample_texture" => return Expression::ImageSample { … }
            other => panic!("unknown function: {other}"),
        };

        self.function.expressions.append(
            Expression::Math {
                fun: math_fn,
                arg:  args[0],
                arg1: args.get(1).copied(),
                arg2: args.get(2).copied(),
                arg3: args.get(3).copied(),
            },
            Span::UNDEFINED,
        )
    }

    // ── Statement lowering ────────────────────────────────────────────────────

    pub fn lower_block(&mut self, block: &syn::Block) -> Block {
        let mut naga_block = Block::new();
        for stmt in &block.stmts {
            self.lower_stmt(stmt, &mut naga_block);
        }
        naga_block
    }

    fn lower_stmt(&mut self, stmt: &Stmt, out: &mut Block) {
        match stmt {
            // ── let bindings ──────────────────────────────────────────────────
            // TRANSLATION POINT I: `let x: T = expr` → LocalVariable + Store.
            // Naga has no concept of shadowing; each binding becomes a fresh
            // LocalVariable in the function's local_variables arena.
            Stmt::Local(local) => self.lower_local(local, out),

            // ── expression statements ─────────────────────────────────────────
            Stmt::Expr(expr, _semi) => {
                match expr {
                    // if/else → naga If statement
                    Expr::If(expr_if) => self.lower_if(expr_if, out),

                    // loops → naga Loop statement
                    Expr::ForLoop(for_loop) => self.lower_for(for_loop, out),
                    Expr::While(w) => self.lower_while(w, out),
                    Expr::Loop(l) => self.lower_loop(l, out),

                    // return
                    Expr::Return(ret) => {
                        // TRANSLATION POINT J: `return expr` → Statement::Return.
                        // naga functions with void result use Return { value: None }.
                        let value = ret.expr.as_ref().map(|e| self.lower_expr(e));
                        out.push(Statement::Return { value }, Span::UNDEFINED);
                    }

                    // break / continue — only valid inside a loop
                    Expr::Break(_) => out.push(Statement::Break, Span::UNDEFINED),
                    Expr::Continue(_) => out.push(Statement::Continue, Span::UNDEFINED),

                    // assignments: `x = expr`  or  `x += expr`
                    Expr::Assign(assign) => self.lower_assign(assign, out),

                    // bare expression (side-effecting call, etc.) — emit and discard
                    other => { self.lower_expr(other); }
                }
            }

            other => panic!("unsupported statement: {other:?}"),
        }
    }

    fn lower_local(&mut self, local: &Local, out: &mut Block) {
        // Extract `let <name>: <type> = <init>` — all three are required here.
        // WGSL always requires an initializer on locals; enforce the same.
        let Pat::Type(pat_ty) = &local.pat else {
            panic!("let binding must have an explicit type: let x: T = …");
        };
        let Pat::Ident(ident) = pat_ty.pat.as_ref() else {
            panic!("only simple `let x` patterns are supported");
        };
        let name = ident.ident.to_string();
        let ty = self.resolve_type(&pat_ty.ty);

        let lv = self.function.local_variables.append(
            LocalVariable { name: Some(name.clone()), ty, init: None },
            Span::UNDEFINED,
        );
        self.locals.insert(name, lv);

        // Emit the initializer as a Store if present.
        if let Some(init) = &local.init {
            let value = self.lower_expr(&init.expr);
            let ptr = self.function.expressions.append(
                Expression::LocalVariable(lv),
                Span::UNDEFINED,
            );
            out.push(Statement::Store { pointer: ptr, value }, Span::UNDEFINED);
        }
    }

    fn lower_assign(&mut self, assign: &syn::ExprAssign, out: &mut Block) {
        // TRANSLATION POINT K: assignment operators (+=, -=, …) don't exist in
        // naga IR; they must be expanded to Load → BinaryOp → Store.
        // Plain `=` becomes a direct Store.
        let ptr = self.lower_expr_as_ptr(&assign.left);
        let value = self.lower_expr(&assign.right);
        out.push(Statement::Store { pointer: ptr, value }, Span::UNDEFINED);
    }

    /// Lower an lvalue expression to a *pointer* expression (no Load).
    fn lower_expr_as_ptr(&mut self, expr: &Expr) -> Handle<Expression> {
        match expr {
            Expr::Path(p) => {
                let name = p.path.segments.last().unwrap().ident.to_string();
                let lv = *self.locals.get(&name)
                    .unwrap_or_else(|| panic!("unknown lvalue: {name}"));
                self.function.expressions.append(
                    Expression::LocalVariable(lv),
                    Span::UNDEFINED,
                )
            }
            // FUTURE: field access → Expression::AccessIndex { … }
            // FUTURE: index access → Expression::Access { … }
            other => panic!("unsupported lvalue: {other:?}"),
        }
    }

    fn lower_if(&mut self, expr_if: &syn::ExprIf, out: &mut Block) {
        // TRANSLATION POINT L: Rust if/else if/else chains →
        // naga Statement::If { condition, accept, reject }.
        // Naga's reject block holds the else branch; nested else-if
        // becomes a nested If inside reject.
        let condition = self.lower_expr(&expr_if.cond);
        let accept = self.lower_block(&expr_if.then_branch);
        let reject = match &expr_if.else_branch {
            Some((_, else_expr)) => match else_expr.as_ref() {
                Expr::Block(b) => self.lower_block(&b.block),
                Expr::If(inner_if) => {
                    let mut reject_block = Block::new();
                    self.lower_if(inner_if, &mut reject_block);
                    reject_block
                }
                other => panic!("unexpected else branch: {other:?}"),
            },
            None => Block::new(),
        };
        out.push(Statement::If { condition, accept, reject }, Span::UNDEFINED);
    }

    fn lower_for(&mut self, for_loop: &syn::ExprForLoop, out: &mut Block) {
        // TRANSLATION POINT M: Rust `for i in 0..n` → naga Loop { body, continuing }.
        // Naga has no for-loop; we emit:
        //   let i = 0;
        //   loop { if i >= n { break; } … body …; continuing { i = i + 1; } }
        //
        // Only range literals (0..n) are supported for now.
        // Iterator-based for loops over vectors have no direct WGSL equivalent.
        let Pat::Ident(loop_var) = for_loop.pat.as_ref() else {
            panic!("for loop variable must be a simple ident");
        };
        let var_name = loop_var.ident.to_string();

        let (start_expr, end_expr) = match for_loop.expr.as_ref() {
            Expr::Range(r) => (
                r.start.as_ref().map(|e| e.as_ref()).expect("range must have start"),
                r.end.as_ref().map(|e| e.as_ref()).expect("range must have end"),
            ),
            other => panic!("only range for-loops are supported: {other:?}"),
        };

        // Emit `let i: i32 = start`
        let i32_ty = self.module.types.insert(
            Type { name: None, inner: TypeInner::Scalar(naga::Scalar { kind: ScalarKind::Sint, width: 4 }) },
            Span::UNDEFINED,
        );
        let lv = self.function.local_variables.append(
            LocalVariable { name: Some(var_name.clone()), ty: i32_ty, init: None },
            Span::UNDEFINED,
        );
        self.locals.insert(var_name.clone(), lv);
        let start_val = self.lower_expr(start_expr);
        let ptr = self.function.expressions.append(Expression::LocalVariable(lv), Span::UNDEFINED);
        out.push(Statement::Store { pointer: ptr, value: start_val }, Span::UNDEFINED);

        // Build loop body: `if i >= end { break; }` + user body
        let mut body = Block::new();
        let i_val = {
            let p = self.function.expressions.append(Expression::LocalVariable(lv), Span::UNDEFINED);
            self.function.expressions.append(Expression::Load { pointer: p }, Span::UNDEFINED)
        };
        let end_val = self.lower_expr(end_expr);
        let cond = self.function.expressions.append(
            Expression::Binary { op: naga::BinaryOperator::GreaterEqual, left: i_val, right: end_val },
            Span::UNDEFINED,
        );
        let mut break_block = Block::new();
        break_block.push(Statement::Break, Span::UNDEFINED);
        body.push(Statement::If { condition: cond, accept: break_block, reject: Block::new() }, Span::UNDEFINED);
        for stmt in &for_loop.body.stmts {
            self.lower_stmt(stmt, &mut body);
        }

        // continuing block: i = i + 1
        let mut continuing = Block::new();
        let i_val2 = {
            let p = self.function.expressions.append(Expression::LocalVariable(lv), Span::UNDEFINED);
            self.function.expressions.append(Expression::Load { pointer: p }, Span::UNDEFINED)
        };
        let one = self.function.expressions.append(
            Expression::Literal(naga::Literal::I32(1)),
            Span::UNDEFINED,
        );
        let incremented = self.function.expressions.append(
            Expression::Binary { op: naga::BinaryOperator::Add, left: i_val2, right: one },
            Span::UNDEFINED,
        );
        let ptr2 = self.function.expressions.append(Expression::LocalVariable(lv), Span::UNDEFINED);
        continuing.push(Statement::Store { pointer: ptr2, value: incremented }, Span::UNDEFINED);

        out.push(Statement::Loop {
            body,
            continuing,
            break_if: None,
        }, Span::UNDEFINED);
    }

    fn lower_while(&mut self, w: &syn::ExprWhile, out: &mut Block) {
        // `while cond { body }` → Loop { body: if !cond { break } + body, continuing: {} }
        let mut body = Block::new();
        let cond = self.lower_expr(&w.cond);
        let not_cond = self.function.expressions.append(
            Expression::Unary { op: naga::UnaryOperator::LogicalNot, expr: cond },
            Span::UNDEFINED,
        );
        let mut break_block = Block::new();
        break_block.push(Statement::Break, Span::UNDEFINED);
        body.push(Statement::If { condition: not_cond, accept: break_block, reject: Block::new() }, Span::UNDEFINED);
        for stmt in &w.body.stmts {
            self.lower_stmt(stmt, &mut body);
        }
        out.push(Statement::Loop { body, continuing: Block::new(), break_if: None }, Span::UNDEFINED);
    }

    fn lower_loop(&mut self, l: &syn::ExprLoop, out: &mut Block) {
        let mut body = Block::new();
        for stmt in &l.body.stmts {
            self.lower_stmt(stmt, &mut body);
        }
        out.push(Statement::Loop { body, continuing: Block::new(), break_if: None }, Span::UNDEFINED);
    }
}

// ─── helper ──────────────────────────────────────────────────────────────────

fn vec_type(kind: ScalarKind, width: u8, size: VectorSize) -> TypeInner {
    TypeInner::Vector {
        size,
        scalar: naga::Scalar { kind, width },
    }
}