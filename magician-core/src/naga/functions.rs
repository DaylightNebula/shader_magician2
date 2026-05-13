use ahash::AHashMap;

use crate::ModuleBuilder;

#[derive(Default)]
pub struct FunctionBuilder {
    pub block: naga::Block,
    pub local_vars: naga::Arena<naga::LocalVariable>,
    pub local_vars_map: AHashMap<String, naga::Handle<naga::LocalVariable>>,
    pub expressions: naga::Arena<naga::Expression>
}

impl FunctionBuilder {
    pub(crate) fn append_stmt<'a>(&mut self, builder: &mut ModuleBuilder<'a>, stmt: &syn::Stmt) {
        match &stmt {
            syn::Stmt::Local(local) => self.append_local(builder, local),
            syn::Stmt::Expr(expr, _) => match expr {
                syn::Expr::If(expr_if) => {},
                syn::Expr::ForLoop(for_loop) => {},
                syn::Expr::While(w) => {},
                syn::Expr::Loop(l) => {},
                syn::Expr::Return(ret) => {
                    let value = ret.expr.as_ref()
                        .map(|e| self.build_expr(builder, e))
                        .flatten();
                    self.block.push(
                        naga::Statement::Return { value }, 
                        naga::Span::UNDEFINED
                    );
                },
                syn::Expr::Break(_) => self.block.push(naga::Statement::Break, naga::Span::UNDEFINED),
                syn::Expr::Continue(_) => self.block.push(naga::Statement::Continue, naga::Span::UNDEFINED),
                syn::Expr::Assign(_) => {},
                other => { let _ = self.build_expr(builder, other); }
            },
            other => println!("Unsupported Statement: {other:?}")
        }
    }

    pub(crate) fn append_local<'a>(
        &mut self,
        builder: &mut ModuleBuilder<'a>,
        local: &syn::Local
    ) {
        // extract name and type
        let syn::Pat::Type(pat_ty) = &local.pat 
            else { panic!("let binding must have explicit type") };
        let syn::Pat::Ident(ident) = pat_ty.pat.as_ref() 
            else { panic!("Only simple let patterns supported") };
        let name = ident.ident.to_string();
        let Ok((ty, _)) = builder.get_type(*pat_ty.ty.clone())
            else { panic!("Failed to generate type for let binding") };
        let Some(ty) = ty
            else { panic!("Failed to generate type for let binding") };

        // create local var
        let local_var = naga::LocalVariable { 
            name: Some(name.clone()), 
            ty, init: None 
        };
        let local_var = self.local_vars.append(
            local_var, 
            naga::Span::UNDEFINED
        );
        self.local_vars_map.insert(name, local_var);

        // emit initializer if store is present
        if let Some(init) = &local.init {
            let Some(value) = self.build_expr(builder, &init.expr)
                else { return };
            let pointer = self.expressions.append(
                naga::Expression::LocalVariable(local_var), 
                naga::Span::UNDEFINED
            );
            self.block.push(
                naga::Statement::Store { pointer, value }, 
                naga::Span::UNDEFINED
            );
        }
    }

    pub(crate) fn build_expr<'a>(
        &mut self,
        builder: &mut ModuleBuilder<'a>,
        expr: &syn::Expr
    ) -> Option<naga::Handle<naga::Expression>> {
        match expr {
            syn::Expr::Lit(lit) => {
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
                Some(self.expressions.append(
                    naga::Expression::Literal(naga_lit),
                    naga::Span::UNDEFINED,
                ))
            }

            syn::Expr::Path(p) => {
                let name = p.path.segments.last().unwrap().ident.to_string();
                let local_var = *self.local_vars_map.get(&name)
                    .unwrap_or_else(|| panic!("unknown variable: {name}"));
                let ptr = self.expressions.append(
                    naga::Expression::LocalVariable(local_var),
                    naga::Span::UNDEFINED,
                );
                Some(self.expressions.append(
                    naga::Expression::Load { pointer: ptr },
                    naga::Span::UNDEFINED,
                ))
            }

            syn::Expr::Binary(bin) => {
                let Some(left)  = self.build_expr(builder, &bin.left)
                    else { return None };
                let Some(right) = self.build_expr(builder, &bin.right)
                    else { return None };
                let op = match bin.op {
                    syn::BinOp::Add(_)  => naga::BinaryOperator::Add,
                    syn::BinOp::Sub(_)  => naga::BinaryOperator::Subtract,
                    syn::BinOp::Mul(_)  => naga::BinaryOperator::Multiply,
                    syn::BinOp::Div(_)  => naga::BinaryOperator::Divide,
                    syn::BinOp::Rem(_)  => naga::BinaryOperator::Modulo,
                    syn::BinOp::And(_)  => naga::BinaryOperator::And,
                    syn::BinOp::Or(_)   => naga::BinaryOperator::InclusiveOr,
                    syn::BinOp::BitXor(_) => naga::BinaryOperator::ExclusiveOr,
                    syn::BinOp::Shl(_)  => naga::BinaryOperator::ShiftLeft,
                    syn::BinOp::Shr(_)  => naga::BinaryOperator::ShiftRight,
                    syn::BinOp::Eq(_)   => naga::BinaryOperator::Equal,
                    syn::BinOp::Ne(_)   => naga::BinaryOperator::NotEqual,
                    syn::BinOp::Lt(_)   => naga::BinaryOperator::Less,
                    syn::BinOp::Le(_)   => naga::BinaryOperator::LessEqual,
                    syn::BinOp::Gt(_)   => naga::BinaryOperator::Greater,
                    syn::BinOp::Ge(_)   => naga::BinaryOperator::GreaterEqual,
                    syn::BinOp::BitAnd(_) => naga::BinaryOperator::LogicalAnd,
                    syn::BinOp::BitOr(_)  => naga::BinaryOperator::LogicalOr,
                    other => panic!("unsupported binary op: {other:?}"),
                };
                Some(self.expressions.append(
                    naga::Expression::Binary { op, left, right },
                    naga::Span::UNDEFINED,
                ))
            }

            syn::Expr::Unary(un) => {
                let Some(expr_h) = self.build_expr(builder, &un.expr)
                    else { return None };
                let op = match un.op {
                    syn::UnOp::Neg(_) => naga::UnaryOperator::Negate,
                    syn::UnOp::Not(_) => naga::UnaryOperator::LogicalNot,
                    // UnOp::BitNot maps to BitwiseNot in newer naga
                    other => panic!("unsupported unary op: {other:?}"),
                };
                Some(self.expressions.append(
                    naga::Expression::Unary { op, expr: expr_h },
                    naga::Span::UNDEFINED,
                ))
            }

            syn::Expr::Field(field) => None,

            syn::Expr::Call(call) => self.build_call_expr(builder, call),

            // _ => panic!("Unsupported fn expr: {expr:?}")
            _ => { println!("Unsupported fn expr: {expr:?}"); None }
        }
    }

    fn build_call_expr<'a>(
        &mut self, 
        builder: &mut ModuleBuilder<'a>,
        call: &syn::ExprCall
    ) -> Option<naga::Handle<naga::Expression>> {
        println!("Call: {call:?}");

        let name = match call.func.as_ref() {
            syn::Expr::Path(p) => p.path.segments.last().unwrap().ident.to_string(),
            other => panic!("non-path callee: {other:?}"),
        };

        let args: Vec<_> = call.args.iter()
            .filter_map(|a| self.build_expr(builder, a))
            .collect();

        return self.build_math_expr(&name, &args)
            .or_else(|| self.build_constructor_expr(&name, &args))
    }

    fn build_constructor_expr(
        &mut self,
        name: &String,
        args: &[naga::Handle<naga::Expression>]
    ) -> Option<naga::Handle<naga::Expression>> {
        
        // Some(self.expressions.append(
        //     // naga constructor expression
        // ))

        None
    }

    fn build_math_expr(
        &mut self,
        name: &String,
        args: &[naga::Handle<naga::Expression>]
    ) -> Option<naga::Handle<naga::Expression>> {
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

            other => {
                println!("unknown function: {other}");
                return None
            }
        };

        if args.len() < 1 { return None }

        Some(self.expressions.append(
            naga::Expression::Math {
                fun: math_fn,
                arg:  args[0],
                arg1: args.get(1).copied(),
                arg2: args.get(2).copied(),
                arg3: args.get(3).copied(),
            },
            naga::Span::UNDEFINED,
        ))
    }
}
