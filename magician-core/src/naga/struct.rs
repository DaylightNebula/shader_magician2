
pub enum TypeCompileError {
    MissingType(String),
    IllegalEmptyType
}

pub fn append_syn_struct_to_naga(
    module: &mut naga::Module,
    item: &syn::ItemStruct
) -> Result<(naga::Type, naga::Span), TypeCompileError> {
    // setup
    let mut members = Vec::new();

    // compile members of struct
    for field in &item.fields {
        let name = field.ident.as_ref()
            .expect("Field in struct does not have an identifier");

        let u32_ty = module.types.insert(
            naga::Type { 
                name: None, 
                inner: naga::TypeInner::Scalar(naga::Scalar::U32) 
            }, 
            naga::Span::UNDEFINED
        );

        members.push(naga::StructMember {
            name: Some(name.to_string()),
            ty: u32_ty,
            binding: None,
            offset: 0
        });

        break;
    }

    // skip empty structs as there are illegal in naga
    if members.is_empty() { return Err(TypeCompileError::IllegalEmptyType) }

    // add module types
    let naga_type = naga::Type {
        name: Some(item.ident.to_string()),
        inner: naga::TypeInner::Struct {
            members,
            span: 4 // 0
        }
    };
    let naga_span = naga::Span::UNDEFINED;

    Ok((naga_type, naga_span))
}
