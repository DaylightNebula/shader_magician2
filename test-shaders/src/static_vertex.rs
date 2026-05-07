use magician_core::{*, glam::*};
use magician_macros::shader;

use crate::textures::test_sample;


pub struct CameraInput {
    pub camera_vp: Binding<0, Mat4>
}

pub struct VertexInput {
    pub position: Location<0, Vec3>,
    pub uvs: Location<1, Vec2>,
    pub normal: Location<2, Vec3>
}

pub struct InstanceInput {
    pub model_matrix_0: Location<5, Vec4>,
    pub model_matrix_1: Location<6, Vec4>,
    pub model_matrix_2: Location<7, Vec4>,
    pub model_matrix_3: Location<8, Vec4>,
    pub mat_id: Location<9, u32>
}

pub struct VertexOutput {
    pub clip_position: BuiltIn<{ BuiltInTy::Position as u32 }, Vec4>,
    pub uvs: Location<0, Vec2>,
    pub color: Location<1, Vec4>,
    pub world_normal: Location<2, Vec3>,
    pub world_position: Location<3, Vec3>,
    pub mat_id: Location<4, u32>
}

#[shader]
pub fn static_vertex_main(
    camera: Group<0, CameraInput>,
    model: ShaderInput<VertexInput>,
    instance: ShaderInput<InstanceInput>
) -> VertexOutput {
    let model_matrix = Mat4::from_cols(
        *instance.model_matrix_0, 
        *instance.model_matrix_1, 
        *instance.model_matrix_2, 
        *instance.model_matrix_3
    );
    let model_matrix_3x3 = Mat3::from_cols_array_2d(&[
        [instance.model_matrix_0.x, instance.model_matrix_0.y, instance.model_matrix_0.z],
        [instance.model_matrix_1.x, instance.model_matrix_1.y, instance.model_matrix_1.z],
        [instance.model_matrix_2.x, instance.model_matrix_2.y, instance.model_matrix_2.z]
    ]);

    let uvs = *model.uvs;
    let color = test_sample(uvs);
    let world_normal = (model_matrix_3x3 * *model.normal).normalize();
    let world_position_4 = model_matrix * Vec4::new(model.position.x, model.position.y, model.position.z, 1.0);
    let world_position = Vec3::new(world_position_4.x, world_position_4.y, world_position_4.z);
    let clip_position = camera.camera_vp.project_point3(world_position);

    return VertexOutput { 
        clip_position: BuiltIn::new(Vec4::new(clip_position.x, clip_position.y, clip_position.z, 0.0)),
        uvs: Location::new(uvs),
        color: Location::new(color),
        world_normal: Location::new(world_normal),
        world_position: Location::new(world_position),
        mat_id: Location::new(*instance.mat_id)
    }
}
