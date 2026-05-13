use std::{num::NonZero, sync::atomic::{AtomicU32, Ordering}};

use ahash::AHashMap;

pub mod builtin_types;
pub mod functions;

pub use builtin_types::*;
pub use functions::*;

pub struct ModuleBuilder<'a> {
    pub naga_module: naga::Module,
    pub types: AHashMap<String, naga::Handle<naga::Type>>,
    pub functions: AHashMap<String, naga::Handle<naga::Function>>,
    pub pre_build_types: AHashMap<String, &'a syn::ItemStruct>,
    pub pre_build_functions: AHashMap<String, &'a syn::ItemFn>,
    pub groups: AHashMap<u32, Vec<String>>
}

#[derive(Debug, Clone)]
pub enum CompileError {
    MissingType(String),
    IllegalEmptyType,
    MissingFunction(String),
    PostInsertGetFail,
    GenericsNotAllowedHere,
    ParamTypedOnly,
    ParamIdentPatternOnly,
    IllegalRustType(String),
    MissingGroupStruct
}

impl <'a> ModuleBuilder<'a> {
    /// Create a new `ModuleBuilder`.
    pub fn new(
        pre_build_types: AHashMap<String, &'a syn::ItemStruct>,
        pre_build_functions: AHashMap<String, &'a syn::ItemFn>
    ) -> Self {
        Self {
            naga_module: naga::Module::default(),
            types: AHashMap::default(),
            functions: AHashMap::default(),
            pre_build_functions,
            pre_build_types,
            groups: AHashMap::default()
        }
    }

    /// Get or compute a function of the given name.
    pub(crate) fn get_function(&mut self, name: String) -> Result<&naga::Handle<naga::Function>, CompileError> {
        if self.functions.contains_key(&name) {
            return self.functions.get(&name).ok_or(CompileError::PostInsertGetFail)
        } else {
            // get syn function
            let Some(syn_function) = self.pre_build_functions.get(&name).cloned()
                else { return Err(CompileError::MissingFunction(name)) };

            // validate no generics
            if !syn_function.sig.generics.params.is_empty() { return Err(CompileError::GenericsNotAllowedHere) }

            // build arguments list
            let mut arguments = Vec::with_capacity(syn_function.sig.inputs.len());
            for input in &syn_function.sig.inputs {
                let syn::FnArg::Typed(input) = input else { return Err(CompileError::ParamTypedOnly) };
                let syn::Pat::Ident(input_ident) = input.pat.as_ref() else { return Err(CompileError::ParamIdentPatternOnly); };

                let (ty, binding) = self.get_type(*input.ty.clone())?;
                let Some(ty) = ty else { continue };

                let argument = naga::FunctionArgument {
                    name: Some(input_ident.ident.to_string()), 
                    ty, binding
                };

                arguments.push(argument);
            }

            // build result
            let result = match &syn_function.sig.output {
                syn::ReturnType::Default => None,
                syn::ReturnType::Type(_, ty) => Some(*ty.clone()),
            };
            let result = 
                if let Some(result) = result { self.get_type(result).ok() }
                else { None };
            let result = 
                if let Some((result, binding)) = result {
                    if let Some(result) = result {
                        Some(naga::FunctionResult {
                            ty: result,
                            binding
                        })
                    } else { None }
                }
                else { None };
            
            // build block
            let mut builder = FunctionBuilder::default();
            let block = &*syn_function.block;
            for stmt in &block.stmts {
                builder.append_stmt(self, stmt);
            }

            // create final function descriptor
            let function = naga::Function {
                name: Some(name.clone()), 
                arguments, 
                result, 
                local_variables: builder.local_vars, 
                expressions: naga::Arena::new(), 
                named_expressions: naga::FastIndexMap::default(), 
                body: builder.block, 
                diagnostic_filter_leaf: None 
            };
            let span = naga::Span::UNDEFINED;
            let function = self.naga_module.functions.append(function, span);
            self.functions.insert(name.clone(), function);
            return self.functions.get(&name).ok_or(CompileError::PostInsertGetFail);
        }
    }

    /// Get a naga handle to a naga type for the given type.
    pub(crate) fn get_type(&mut self, ty: syn::Type) -> Result<(Option<naga::Handle<naga::Type>>, Option<naga::Binding>), CompileError> {
        match &ty {
            syn::Type::Path(ty_path) => {
                if ty_path.qself.is_some() { return Err(CompileError::IllegalRustType("QSelf not allowed in types".to_string())) }

                // get last segment
                let Some(segment) = ty_path
                    .path.segments
                    .iter().last()
                    else { return Err(CompileError::IllegalRustType(format!("{:?}", ty))) };

                // unpack segment
                let ident = segment.ident.to_string();
                let generics = match &segment.arguments {
                    syn::PathArguments::None => Vec::new(),
                    syn::PathArguments::AngleBracketed(args) => 
                        args.args.iter().collect::<Vec<_>>(),
                    syn::PathArguments::Parenthesized(_) => 
                        return Err(CompileError::IllegalRustType("Parenthesized generics not allowed here".to_string()))
                };

                // decode type using an option cascade
                let handle = builtin_types::glam_to_naga_ty(&ident, &generics)
                    .map(|ty| (Some(self.naga_module.types.insert(ty, naga::Span::UNDEFINED)), None))
                    .or_else(|| self.decode_binding(&ident, &generics))
                    .or_else(|| self.decode_struct(&ident, &generics));

                // return decoded type handle or an error
                if let Some(handle) = handle { return Ok(handle) }
                else { return Err(CompileError::IllegalRustType(format!("{:?}", ty))) }
            },
            syn::Type::Array(syn_array) => {
                // decode sub type
                let sub_type = *syn_array.elem.clone();
                let (sub_type, _) = self.get_type(sub_type)?;
                let Some(sub_type) = sub_type 
                    else { return Err(CompileError::IllegalRustType(format!("{:?}", ty))) };

                // decode size
                let syn::Expr::Lit(size) = &syn_array.len 
                    else { return Err(CompileError::IllegalRustType(format!("{:?}", ty))) };
                let syn::Lit::Int(size) = &size.lit
                    else { return Err(CompileError::IllegalRustType(format!("{:?}", ty))) };
                let Ok(size) = size.base10_parse::<u32>()
                    else { return Err(CompileError::IllegalRustType(format!("{:?}", ty))) };
                let Some(size_non_zero) = NonZero::new(size)
                    else { return Err(CompileError::IllegalRustType(format!("{:?}", ty))) };

                // get type size
                let sub_type_resolved = &self.naga_module.types[sub_type];
                let sub_type_size = sub_type_resolved.inner.size(self.naga_module.to_ctx());

                let array = naga::Type { name: None, inner: naga::TypeInner::Array { 
                    base: sub_type, 
                    size: naga::ArraySize::Constant(size_non_zero), 
                    stride: sub_type_size * size
                }};
                let handle = self.naga_module.types.insert(array, naga::Span::UNDEFINED);

                Ok((Some(handle), None))
            },
            _ => return Err(CompileError::IllegalRustType(format!("{:?}", ty)))
        }
    }

    pub(crate) fn decode_binding(
        &mut self,
        ident: &str,
        generics: &[&syn::GenericArgument]
    ) -> Option<(Option<naga::Handle<naga::Type>>, Option<naga::Binding>)> {
        if generics.is_empty() { return None }

        match ident {
            "Location" => {
                if generics.len() != 2 { return None }

                // load arguments
                let syn::GenericArgument::Const(syn::Expr::Lit(loc)) = 
                    generics[0] else { return None };
                let syn::Lit::Int(loc) = 
                    &loc.lit else { return None };
                let syn::GenericArgument::Type(ty) =
                    generics[1] else { return None };

                // compile result
                let Ok(location) = loc.base10_parse() else { return None };
                let Ok((ty, _)) = self.get_type(ty.clone()) else { return None };
                let binding = naga::Binding::Location { 
                    location, 
                    interpolation: None, 
                    sampling: None, 
                    blend_src: None, 
                    per_primitive: false
                };
                Some((ty, Some(binding)))
            },
            "BuiltIn" => {
                if generics.len() != 2 { return None }

                // load arguments
                let syn::GenericArgument::Const(syn::Expr::Block(loc)) = 
                    generics[0] else { return None };
                if loc.block.stmts.len() != 1 { return None }
                let syn::Stmt::Expr(syn::Expr::Cast(loc), _) = 
                    &loc.block.stmts[0] else { return None };
                let syn::Expr::Path(loc) = 
                    &*loc.expr else { return None };
                let Some(builtin_ty) = 
                    loc.path.segments.last().map(|a| a.ident.to_string()) 
                    else { return None };
                let syn::GenericArgument::Type(ty) =
                    generics[1] else { return None };

                // find built in
                let builtin = match builtin_ty.as_str() {
                    "VertexIndex" => naga::BuiltIn::VertexIndex,
                    "InstanceIndex" => naga::BuiltIn::InstanceIndex,
                    "Position" => naga::BuiltIn::Position { invariant: false },
                    "FrontFacing" => naga::BuiltIn::FrontFacing,
                    "FragDepth" => naga::BuiltIn::FragDepth,
                    "LocalInvocationId" => naga::BuiltIn::LocalInvocationId,
                    "LocalInvocationIndex" => naga::BuiltIn::LocalInvocationIndex,
                    "GlobalInvocationId" => naga::BuiltIn::GlobalInvocationId,
                    "WorkGroupId" => naga::BuiltIn::WorkGroupId,
                    "NumWorkGroups" => naga::BuiltIn::NumWorkGroups,
                    "SampleIndex" => naga::BuiltIn::SampleIndex,
                    "SampleMask" => naga::BuiltIn::SampleMask,
                    _ => return None
                };

                // compile result
                let Ok((ty, _)) = self.get_type(ty.clone()) else { return None };
                let binding = naga::Binding::BuiltIn(builtin);
                Some((ty, Some(binding)))
            },
            "Group" => {
                if generics.len() != 1 { return None }

                // load arguments
                let syn::GenericArgument::Type(ty) =
                    generics[0] else { return None };
                let syn::Type::Path(ty) = ty else { return None };
                let Some(name) = ty.path.get_ident() else { return None };

                // save to target group 0
                let group_vec = self.groups.entry(0).or_insert_with(|| Vec::new());
                group_vec.push(name.to_string());

                Some((None, None))
            },
            _ => None
        }
    }

    pub(crate) fn decode_struct(
        &mut self,
        ident: &str,
        generics: &[&syn::GenericArgument]
    ) -> Option<(Option<naga::Handle<naga::Type>>, Option<naga::Binding>)> {
        // NO GENERICS
        if !generics.is_empty() { return None }
    
        // if we already built this type, return it
        if self.types.contains_key(ident) {
            return self.types.get(ident).map(|a| (Some(*a), None))
        }

        // get rust struct
        let Some(syn_struct) = self.pre_build_types.get(ident)
            else { return None };

        // setup
        let mut size = 0;
        let mut members = Vec::new();

        // convert rust struct fields to naga struct members
        for field in &syn_struct.fields {
            let name = field.ident.as_ref().map(|a| a.to_string());
            let Ok((ty_handle, binding)) = self.get_type(field.ty.clone())
                else { return None };
            let Some(ty_handle) = ty_handle
                else { return None };
            let ty = &self.naga_module.types[ty_handle];
            let ty_size = ty.inner.size(self.naga_module.to_ctx());
            size += ty_size;

            let member = naga::StructMember {
                binding,
                ty: ty_handle, name,
                offset: size - ty_size
            };
            members.push(member);
        }

        // compile final type
        let inner = naga::TypeInner::Struct { members, span: size };
        let ty = naga::Type { name: Some(ident.to_string()), inner };
        let handle = self.naga_module.types.insert(ty, naga::Span::UNDEFINED);
        self.types.insert(ident.to_string(), handle);

        Some((Some(handle), None))
    }

    pub(crate) fn get_bindable_global_var(
        &mut self, 
        name: String,
        source_ty: syn::Type,
        group_id: u32,
        binding_id: u32
    ) -> Result<naga::GlobalVariable, CompileError> {
        // get outer type identifier
        let syn::Type::Path(ty) = &source_ty else { return Err(CompileError::IllegalRustType(format!("{:?}", source_ty))) };
        let Some(outer_ident_seg) = ty.path.segments.last() else { return Err(CompileError::IllegalRustType(format!("{:?}", source_ty))) };
        let outer_ident = outer_ident_seg.ident.to_string();

        // get inner type
        let generics = match &outer_ident_seg.arguments {
            syn::PathArguments::AngleBracketed(gen_args) => 
                gen_args.args.iter().collect::<Vec<_>>(),
            _ => return Err(CompileError::IllegalRustType(format!("{:?}", source_ty))),
        };
        if generics.len() != 1 { return Err(CompileError::IllegalRustType(format!("{:?}", source_ty))); }
        let inner_ty = match &generics[0] {
            syn::GenericArgument::Type(ty) => ty,
            _ => return Err(CompileError::IllegalRustType(format!("{:?}", source_ty)))
        };
        let Ok((inner_ty, _)) = self.get_type(inner_ty.clone()) 
            else { return Err(CompileError::IllegalRustType(format!("{:?}", source_ty))) };
        let Some(inner_ty) = inner_ty
            else { return Err(CompileError::IllegalRustType(format!("{:?}", source_ty))) };

        // determine address space
        let space = match outer_ident.as_str() {
            "Uniform" => naga::AddressSpace::Uniform,
            _ => return Err(CompileError::IllegalRustType(format!("{:?}", source_ty)))
        };

        // build final global var
        Ok(naga::GlobalVariable {
            name: Some(name), space,
            binding: Some(naga::ResourceBinding { group: group_id, binding: binding_id }),
            ty: inner_ty,
            init: None,
            memory_decorations: naga::MemoryDecorations::empty()
        })
    }

    pub fn build(mut self, shader_fn: String) -> Result<naga::Module, CompileError> {
        let _ = self.get_function(shader_fn)?;

        // add groups
        for (group_id, group) in self.groups.clone() {
            let binding_counter = AtomicU32::new(0);

            for group in group.into_iter() {
                let Some(syn_struct) = 
                    self.pre_build_types.get(&group) else { return Err(CompileError::MissingGroupStruct) };

                for field in &syn_struct.fields {
                    let Some(field_name) = field.ident.as_ref().map(|a| a.to_string())
                        else { continue };
                    let var = self.get_bindable_global_var(
                        field_name,
                        field.ty.clone(), 
                        group_id, 
                        binding_counter.fetch_add(1, Ordering::Relaxed)
                    )?;
                    self.naga_module.global_variables.append(var, naga::Span::UNDEFINED);
                }
            }
        }

        return Ok(self.naga_module);
    }
}

pub fn convert_syn_file_to_wgsl(file: &syn::File, shader_fn: String) -> Result<String, CompileError> {
    // compile list of structures and functions
    let mut structs = AHashMap::<String, &syn::ItemStruct>::new();
    let mut functions = AHashMap::<String, &syn::ItemFn>::new();
    for item in &file.items {
        match item {
            syn::Item::Struct(item) => { structs.insert(item.ident.to_string(), item); },
            syn::Item::Fn(item) => { functions.insert(item.sig.ident.to_string(), item); },
            _ => panic!("Shader Containment Breach: Illegal Root Item: {:?}", item)
        }
    }

    // build naga module
    let builder = ModuleBuilder::new(structs, functions);
    let module = builder.build(shader_fn)?;

    // create naga validator
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all()
    );

    // validate the naga module and convert it to wgsl
    let info = validator.validate(&module).expect("Failed to validate with naga error");
    let wgsl = naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())
        .expect("Failed to serialize naga module to wgsl!");
    
    return Ok(wgsl);
}
