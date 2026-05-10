pub fn glam_to_naga_ty(
    ty_ident: &str,
    generics: &[&syn::GenericArgument]
) -> Option<naga::Type> {
    if !generics.is_empty() { return None }

    let inner = match ty_ident {
        // Rust scalar primitives
        "f32" => Some(naga::TypeInner::Scalar(naga::Scalar { kind: naga::ScalarKind::Float, width: 4 })),
        "f64" => Some(naga::TypeInner::Scalar(naga::Scalar { kind: naga::ScalarKind::Float, width: 8 })),
        "i32" => Some(naga::TypeInner::Scalar(naga::Scalar { kind: naga::ScalarKind::Sint, width: 4 })),
        "i64" => Some(naga::TypeInner::Scalar(naga::Scalar { kind: naga::ScalarKind::Sint, width: 8 })),
        "u32" => Some(naga::TypeInner::Scalar(naga::Scalar { kind: naga::ScalarKind::Uint, width: 4 })),
        "u64" => Some(naga::TypeInner::Scalar(naga::Scalar { kind: naga::ScalarKind::Uint, width: 8 })),
        "bool" => Some(naga::TypeInner::Scalar(naga::Scalar { kind: naga::ScalarKind::Bool, width: 1 })),

        // glam f32 vectors
        "Vec2" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Bi,   scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 4 } }),
        "Vec3" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Tri,  scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 4 } }),
        "Vec4" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Quad, scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 4 } }),

        // glam f64 vectors
        "DVec2" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Bi,   scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 8 } }),
        "DVec3" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Tri,  scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 8 } }),
        "DVec4" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Quad, scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 8 } }),

        // glam i32 vectors
        "IVec2" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Bi,   scalar: naga::Scalar { kind: naga::ScalarKind::Sint, width: 4 } }),
        "IVec3" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Tri,  scalar: naga::Scalar { kind: naga::ScalarKind::Sint, width: 4 } }),
        "IVec4" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Quad, scalar: naga::Scalar { kind: naga::ScalarKind::Sint, width: 4 } }),

        // glam u32 vectors
        "UVec2" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Bi,   scalar: naga::Scalar { kind: naga::ScalarKind::Uint, width: 4 } }),
        "UVec3" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Tri,  scalar: naga::Scalar { kind: naga::ScalarKind::Uint, width: 4 } }),
        "UVec4" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Quad, scalar: naga::Scalar { kind: naga::ScalarKind::Uint, width: 4 } }),

        // glam bool vectors
        "BVec2" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Bi,   scalar: naga::Scalar { kind: naga::ScalarKind::Bool, width: 1 } }),
        "BVec3" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Tri,  scalar: naga::Scalar { kind: naga::ScalarKind::Bool, width: 1 } }),
        "BVec4" => Some(naga::TypeInner::Vector { size: naga::VectorSize::Quad, scalar: naga::Scalar { kind: naga::ScalarKind::Bool, width: 1 } }),

        // glam f32 matrices (column-major: columns x rows)
        "Mat2" => Some(naga::TypeInner::Matrix { columns: naga::VectorSize::Bi,   rows: naga::VectorSize::Bi,   scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 4 } }),
        "Mat3" => Some(naga::TypeInner::Matrix { columns: naga::VectorSize::Tri,  rows: naga::VectorSize::Tri,  scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 4 } }),
        "Mat4" => Some(naga::TypeInner::Matrix { columns: naga::VectorSize::Quad, rows: naga::VectorSize::Quad, scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 4 } }),

        // glam f64 matrices
        "DMat2" => Some(naga::TypeInner::Matrix { columns: naga::VectorSize::Bi,   rows: naga::VectorSize::Bi,   scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 8 } }),
        "DMat3" => Some(naga::TypeInner::Matrix { columns: naga::VectorSize::Tri,  rows: naga::VectorSize::Tri,  scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 8 } }),
        "DMat4" => Some(naga::TypeInner::Matrix { columns: naga::VectorSize::Quad, rows: naga::VectorSize::Quad, scalar: naga::Scalar { kind: naga::ScalarKind::Float, width: 8 } }),

        _ => None
    };

    return inner.map(|inner| naga::Type { inner, name: None })
}