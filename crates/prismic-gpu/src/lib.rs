//! SDL_GPU를 sdl3-sys로 직접 호출하는 FFI 경계 크레이트. 이유는 docs/adr/0001-sdl-gpu-ffi-crate.md에 있다.

#![deny(unsafe_op_in_unsafe_fn)]

use std::ffi::{CStr, c_void};
use std::marker::PhantomData;
use std::mem::{MaybeUninit, offset_of, size_of};
use std::ptr;

use prismic_render::{BoxShape, ClipShape, SpriteInstance, SpriteList};
use sdl3::sys::gpu::*;
use sdl3::sys::pixels::SDL_FColor;
use sdl3::sys::properties::SDL_GetStringProperty;
use sdl3::sys::video::SDL_Window;
use sdl3::video::Window;

const DRIVER_NAME: &CStr = c"vulkan";
const SHADER_ENTRYPOINT: &CStr = c"main";
const VERTEX_SHADER_SPIRV: &[u8] = include_bytes!("../shaders/sprite.vert.spv");
const FRAGMENT_SHADER_SPIRV: &[u8] = include_bytes!("../shaders/sprite.frag.spv");
const VERTEX_SHADER_UNIFORM_BUFFER_COUNT: u32 = 1;
const FRAGMENT_SHADER_SAMPLER_COUNT: u32 = 1;
/// `clip`과 둥근 사각형.
const FRAGMENT_SHADER_STORAGE_BUFFER_COUNT: u32 = 2;
const FRAMES_IN_FLIGHT: u32 = 1;
const QUAD_VERTEX_COUNT: u32 = 4;
const BYTES_PER_PIXEL: u32 = 4;
/// 불투명한지 한 번에 확인하는 크기. 픽셀 단위로 나누어떨어져야 한다.
const PREMULTIPLY_BLOCK_BYTES: usize = 1024;
const WHITE_PIXEL: ImageRgba8<'_> = ImageRgba8 {
    width: 1,
    height: 1,
    rgba: &[u8::MAX; BYTES_PER_PIXEL as usize],
};
const CLEAR_COLOR: SDL_FColor = SDL_FColor {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

/// swapchain 표시 방식. 지원하지 않는 모드를 요청하면 `Vsync`를 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PresentMode {
    #[default]
    Vsync,
    Mailbox,
    Immediate,
}

impl PresentMode {
    fn to_sdl(self) -> SDL_GPUPresentMode {
        match self {
            Self::Vsync => SDL_GPU_PRESENTMODE_VSYNC,
            Self::Mailbox => SDL_GPU_PRESENTMODE_MAILBOX,
            Self::Immediate => SDL_GPU_PRESENTMODE_IMMEDIATE,
        }
    }
}

#[derive(Debug)]
pub struct GpuError {
    call: &'static str,
    message: String,
}

impl GpuError {
    fn from_sdl(call: &'static str) -> Self {
        Self {
            call,
            message: sdl3::get_error().to_string(),
        }
    }

    fn new(call: &'static str, message: String) -> Self {
        Self { call, message }
    }
}

impl std::fmt::Display for GpuError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} failed: {}", self.call, self.message)
    }
}

impl std::error::Error for GpuError {}

/// RGBA8, 행 우선, 위에서 아래로. `rgba.len() == width * height * 4`여야 한다.
/// 알파를 곱하지 않은 색이다. 올릴 때 premultiplied alpha로 바꾼다.
#[derive(Debug, Clone, Copy)]
pub struct ImageRgba8<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameStatus {
    Presented,
    /// swapchain 텍스처를 받지 못해(창 최소화 등) 그리지 않았다. `prepare`도 부르지 않았다.
    Skipped,
}

/// 매 프레임 내용을 바꾸는 텍스처(BGA 동영상)와 그 업로드용 transfer buffer.
struct StreamingTexture {
    texture: *mut SDL_GPUTexture,
    transfer_buffer: *mut SDL_GPUTransferBuffer,
    width: u32,
    height: u32,
    size_bytes: u32,
}

/// `SpriteRenderer::render_frame` 동안 스트리밍 텍스처에 새 내용을 올린다. 렌더 패스 전에 같은 command buffer에 기록된다.
pub struct TextureUploader<'a> {
    device: *mut SDL_GPUDevice,
    command_buffer: *mut SDL_GPUCommandBuffer,
    streaming: &'a [StreamingTexture],
    copy_pass: *mut SDL_GPUCopyPass,
}

impl TextureUploader<'_> {
    /// `slot`번 스트리밍 텍스처를 `rgba`(`ImageRgba8::rgba`와 같은 형식)로 바꾼다.
    /// 크기가 `SpriteRenderer::new`에 준 크기와 다르거나 슬롯이 없으면 아무것도 하지 않는다. 할당하지 않는다.
    pub fn upload(&mut self, slot: usize, rgba: &[u8]) {
        let Some(streaming) = self.streaming.get(slot) else {
            return;
        };
        if rgba.len() != streaming.size_bytes as usize {
            return;
        }
        self.upload_rows(slot, 0, rgba);
    }

    /// `slot`번 스트리밍 텍스처의 `first_row_px`행부터를 `rgba`(텍스처 폭 전체의 RGBA8 행들)로 바꾼다.
    /// `rgba`가 행 단위가 아니거나 텍스처 아래로 넘치거나 슬롯이 없으면 아무것도 하지 않는다. 할당하지 않는다.
    pub fn upload_rows(&mut self, slot: usize, first_row_px: u32, rgba: &[u8]) {
        let Some(streaming) = self.streaming.get(slot) else {
            return;
        };
        let row_bytes = (streaming.width * BYTES_PER_PIXEL) as usize;
        if rgba.is_empty() || !rgba.len().is_multiple_of(row_bytes) {
            return;
        }
        let Ok(row_count) = u32::try_from(rgba.len() / row_bytes) else {
            return;
        };
        if first_row_px
            .checked_add(row_count)
            .is_none_or(|end_row| end_row > streaming.height)
        {
            return;
        }
        // SAFETY: transfer buffer는 텍스처 전체(size_bytes) 크기로 만들었다. cycle=true라 GPU가 이전 내용을
        // 읽는 중이어도 SDL이 다른 내부 버퍼를 준다.
        let mapped =
            unsafe { SDL_MapGPUTransferBuffer(self.device, streaming.transfer_buffer, true) };
        if mapped.is_null() {
            return;
        }
        // SAFETY: 위에서 rgba.len()이 텍스처 안의 행들이라 size_bytes 이하임을 확인했고, mapped와 rgba는 겹치지 않는다.
        let staging = unsafe { std::slice::from_raw_parts_mut(mapped.cast(), rgba.len()) };
        write_premultiplied(rgba, staging);
        // SAFETY: 위에서 매핑했고 staging은 더 쓰지 않는다.
        unsafe { SDL_UnmapGPUTransferBuffer(self.device, streaming.transfer_buffer) };
        if self.copy_pass.is_null() {
            // SAFETY: command_buffer는 이 프레임에 받았고 아직 다른 패스가 열려 있지 않다.
            self.copy_pass = unsafe { SDL_BeginGPUCopyPass(self.command_buffer) };
            if self.copy_pass.is_null() {
                return;
            }
        }
        let source = SDL_GPUTextureTransferInfo {
            transfer_buffer: streaming.transfer_buffer,
            offset: 0,
            pixels_per_row: streaming.width,
            rows_per_layer: row_count,
        };
        let destination = SDL_GPUTextureRegion {
            texture: streaming.texture,
            y: first_row_px,
            w: streaming.width,
            h: row_count,
            d: 1,
            ..Default::default()
        };
        // SDL은 일부만 쓰더라도 텍스처 전체를 cycle하고 나머지 내용을 정의되지 않은 것으로 본다
        // (wiki.libsdl.org/SDL3/CategoryGPU "A Note On Cycling"). 그래서 전체를 덮을 때만 cycle한다.
        // cycle하지 않아도 되는 까닭: frames in flight가 1이라 swapchain을 받은 지금 이전 프레임의 읽기는 끝났고,
        // 이 command buffer에서는 copy pass가 render pass보다 먼저라 아직 이 텍스처를 읽은 명령이 없다.
        let cycle = row_count == streaming.height;
        // SAFETY: 영역은 텍스처 폭 전체의 행들이고 원본은 같은 크기의 RGBA8이다.
        unsafe { SDL_UploadToGPUTexture(self.copy_pass, &source, &destination, cycle) };
    }

    fn finish(&mut self) {
        if !self.copy_pass.is_null() {
            // SAFETY: copy_pass는 upload에서 열었고 아직 닫지 않았다.
            unsafe { SDL_EndGPUCopyPass(self.copy_pass) };
            self.copy_pass = ptr::null_mut();
        }
    }
}

/// 셰이더 `Projection` 유니폼 블록(std140)과 같은 배치.
#[repr(C)]
struct Projection {
    skin_size_px: [f32; 2],
    padding: [f32; 2],
}

/// 매 프레임 새로 채우는 GPU 버퍼와 그 업로드용 transfer buffer. 둘 다 있거나 둘 다 null이다.
#[derive(Debug, Clone, Copy)]
struct FrameBuffer {
    buffer: *mut SDL_GPUBuffer,
    transfer_buffer: *mut SDL_GPUTransferBuffer,
}

impl FrameBuffer {
    const NULL: Self = Self {
        buffer: ptr::null_mut(),
        transfer_buffer: ptr::null_mut(),
    };

    fn is_null(self) -> bool {
        self.buffer.is_null()
    }
}

/// `SpriteRenderer::create_texture_set`이 돌려주는 핸들. 해제한 세트의 핸들은 다시 쓰이지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureSetId(u64);

/// `SpriteRenderer::upload_resident_texture`가 돌려주는 핸들. 렌더러가 살아 있는 동안 유효하다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ResidentTextureId(usize);

/// 한 장면이 쓰는 텍스처 묶음과 그 좌표계.
struct TextureSet {
    id: TextureSetId,
    /// 정적 이미지 칸 다음에 스트리밍 텍스처가 이어진다. 아직 올리지 않았거나 없는 이미지는 null이다.
    textures: Vec<*mut SDL_GPUTexture>,
    /// 정적 이미지 칸마다 상주 텍스처를 빌려 쓰는지. 빌린 칸은 세트를 해제할 때 해제하지 않는다.
    borrowed: Vec<bool>,
    static_count: usize,
    streaming: Vec<StreamingTexture>,
    skin_size_px: [f32; 2],
}

/// 스킨 좌표계의 스프라이트를 창에 그린다. 창을 만든 스레드에서만 쓴다(raw 포인터를 들고 있어 `Send`가 아니다).
/// 장치는 창이 살아 있는 동안 하나만 두고, 장면마다 텍스처 세트를 만들고 해제한다.
pub struct SpriteRenderer<'w> {
    device: *mut SDL_GPUDevice,
    window: *mut SDL_Window,
    window_claimed: bool,
    pipeline: *mut SDL_GPUGraphicsPipeline,
    sampler: *mut SDL_GPUSampler,
    /// 텍스처 없이 색만 칠하는 배치에 바인드한다.
    white_texture: *mut SDL_GPUTexture,
    sets: Vec<TextureSet>,
    next_set_id: u64,
    /// 장면과 상관없이 렌더러가 끝날 때까지 두는 텍스처. 세트의 칸이 빌려 쓴다.
    resident: Vec<*mut SDL_GPUTexture>,
    instance_buffer: FrameBuffer,
    clip_buffer: FrameBuffer,
    box_buffer: FrameBuffer,
    instance_capacity: usize,
    missing_frame_buffers_logged: bool,
    last_swapchain_size_px: Option<[f32; 2]>,
    present_mode: PresentMode,
    _window: PhantomData<&'w Window>,
}

impl<'w> SpriteRenderer<'w> {
    /// Vulkan 장치를 만들고 `window`를 붙인다. 텍스처는 `create_texture_set`으로 따로 만든다.
    /// `instance_capacity`는 한 프레임의 최대 스프라이트 수다. Vulkan을 쓸 수 없으면 에러다.
    pub fn new(
        window: &'w Window,
        present_mode: PresentMode,
        instance_capacity: usize,
    ) -> Result<Self, GpuError> {
        // SAFETY: 이름은 정적 C 문자열이다. 반환값은 아래에서 null을 확인한다.
        let device =
            unsafe { SDL_CreateGPUDevice(SDL_GPU_SHADERFORMAT_SPIRV, false, DRIVER_NAME.as_ptr()) };
        if device.is_null() {
            return Err(GpuError::from_sdl("SDL_CreateGPUDevice"));
        }
        // 여기부터는 실패해도 Drop이 만든 것까지만 해제한다.
        let mut renderer = Self {
            device,
            window: window.raw(),
            window_claimed: false,
            pipeline: ptr::null_mut(),
            sampler: ptr::null_mut(),
            white_texture: ptr::null_mut(),
            sets: Vec::new(),
            next_set_id: 0,
            resident: Vec::new(),
            instance_buffer: FrameBuffer::NULL,
            clip_buffer: FrameBuffer::NULL,
            box_buffer: FrameBuffer::NULL,
            instance_capacity,
            missing_frame_buffers_logged: false,
            last_swapchain_size_px: None,
            present_mode,
            _window: PhantomData,
        };
        log::info!(
            "GPU driver: {}, device {}",
            renderer.driver_name(),
            renderer.device_description()
        );

        // SAFETY: device는 방금 만든 유효한 장치이고, window는 'w 동안 살아 있는 창이다.
        if !unsafe { SDL_ClaimWindowForGPUDevice(device, renderer.window) } {
            return Err(GpuError::from_sdl("SDL_ClaimWindowForGPUDevice"));
        }
        renderer.window_claimed = true;
        renderer.present_mode = renderer.configure_swapchain(present_mode)?;
        // SAFETY: device는 유효하다.
        if !unsafe { SDL_SetGPUAllowedFramesInFlight(device, FRAMES_IN_FLIGHT) } {
            return Err(GpuError::from_sdl("SDL_SetGPUAllowedFramesInFlight"));
        }
        renderer.pipeline = renderer.create_pipeline()?;
        renderer.sampler = renderer.create_sampler()?;
        renderer.white_texture = renderer.upload_new_texture(&WHITE_PIXEL)?;
        renderer.instance_buffer = renderer
            .create_frame_buffer::<SpriteInstance>(instance_capacity, SDL_GPU_BUFFERUSAGE_VERTEX)?;
        renderer.clip_buffer = renderer.create_frame_buffer::<ClipShape>(
            SpriteList::MAX_CLIPS,
            SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ,
        )?;
        renderer.box_buffer = renderer.create_frame_buffer::<BoxShape>(
            SpriteList::MAX_BOXES,
            SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ,
        )?;
        Ok(renderer)
    }

    /// 정적 이미지 칸 `image_count`개(비어 있음)와 스트리밍 텍스처(`streaming_sizes_px`, `[폭, 높이]`)를 가진 세트를 만든다.
    /// 정적 이미지는 `upload_image`로 채운다. 채우기 전의 칸을 가리키는 스프라이트는 그리지 않는다.
    /// `slot`번 스트리밍 텍스처의 이미지 인덱스는 `image_count + slot`이다.
    /// `skin_size_px`는 이 세트로 그릴 때의 스프라이트 좌표계 크기이고, 창에는 비율을 유지해 가운데에 맞춘다.
    pub fn create_texture_set(
        &mut self,
        image_count: usize,
        streaming_sizes_px: &[[u32; 2]],
        skin_size_px: [u32; 2],
    ) -> Result<TextureSetId, GpuError> {
        let id = TextureSetId(self.next_set_id);
        self.next_set_id += 1;
        let mut set = TextureSet {
            id,
            textures: vec![ptr::null_mut(); image_count],
            borrowed: vec![false; image_count],
            static_count: image_count,
            streaming: Vec::with_capacity(streaming_sizes_px.len()),
            skin_size_px: [skin_size_px[0] as f32, skin_size_px[1] as f32],
        };
        for &[width, height] in streaming_sizes_px {
            if let Err(error) = self.create_streaming_texture(&mut set, width, height) {
                self.release_set(&set);
                return Err(error);
            }
        }
        self.sets.push(set);
        Ok(id)
    }

    /// 세트 `set`의 정적 이미지 칸 `index`에 `image`를 올린다. 이미 있던 텍스처는 바꾼다.
    /// 이미지마다 command buffer를 하나 제출하므로, 한 프레임에 올리는 양은 호출자가 나눈다.
    /// 크기가 맞지 않는 이미지는 경고만 하고 칸을 비워 둔다. 세트나 칸이 없으면 에러다.
    pub fn upload_image(
        &mut self,
        set: TextureSetId,
        index: usize,
        image: &ImageRgba8<'_>,
    ) -> Result<(), GpuError> {
        let in_range = self
            .set(set)
            .is_some_and(|texture_set| index < texture_set.static_count);
        if !in_range {
            return Err(GpuError::new(
                "upload_image",
                format!("texture set {set:?} has no image slot {index}"),
            ));
        }
        let texture = self.upload_new_texture(image)?;
        self.replace_slot(set, index, texture, false);
        Ok(())
    }

    /// 장면과 상관없이 렌더러가 끝날 때까지 두는 텍스처를 만들어 `image`를 올린다.
    /// 장면이 바뀔 때마다 같은 이미지를 다시 올리지 않으려는 것이다. 한 프레임에 올리는 양은 호출자가 나눈다.
    ///
    /// # Errors
    ///
    /// 크기가 맞지 않거나 SDL이 텍스처를 만들거나 올리지 못하면 에러다.
    pub fn upload_resident_texture(
        &mut self,
        image: &ImageRgba8<'_>,
    ) -> Result<ResidentTextureId, GpuError> {
        let texture = self.upload_new_texture(image)?;
        self.resident.push(texture);
        Ok(ResidentTextureId(self.resident.len() - 1))
    }

    /// 세트 `set`의 정적 이미지 칸 `index`가 상주 텍스처 `texture`를 쓰게 한다. 세트를 해제해도 상주 텍스처는 남는다.
    ///
    /// # Errors
    ///
    /// 세트나 칸, 상주 텍스처가 없으면 에러다.
    pub fn bind_resident_texture(
        &mut self,
        set: TextureSetId,
        index: usize,
        texture: ResidentTextureId,
    ) -> Result<(), GpuError> {
        let in_range = self
            .set(set)
            .is_some_and(|texture_set| index < texture_set.static_count);
        let Some(&resident) = self.resident.get(texture.0).filter(|_| in_range) else {
            return Err(GpuError::new(
                "bind_resident_texture",
                format!(
                    "texture set {set:?} slot {index} or resident texture {texture:?} does not exist"
                ),
            ));
        };
        self.replace_slot(set, index, resident, true);
        Ok(())
    }

    fn replace_slot(
        &mut self,
        set: TextureSetId,
        index: usize,
        texture: *mut SDL_GPUTexture,
        borrowed: bool,
    ) {
        let Some(texture_set) = self.sets.iter_mut().find(|candidate| candidate.id == set) else {
            return;
        };
        let previous = std::mem::replace(&mut texture_set.textures[index], texture);
        let previous_borrowed = std::mem::replace(&mut texture_set.borrowed[index], borrowed);
        if !previous.is_null() && !previous_borrowed {
            // SAFETY: previous는 이 장치에서 만든 텍스처이고 세트가 소유했으며 세트에서 뺐다.
            // SDL은 GPU가 다 쓴 뒤에 해제한다.
            unsafe { SDL_ReleaseGPUTexture(self.device, previous) };
        }
    }

    /// 세트를 해제한다. 없는 세트면 아무것도 하지 않는다.
    pub fn destroy_texture_set(&mut self, set: TextureSetId) {
        if let Some(position) = self.sets.iter().position(|candidate| candidate.id == set) {
            let removed = self.sets.swap_remove(position);
            self.release_set(&removed);
        }
    }

    /// 한 프레임의 최대 스프라이트 수를 `instance_capacity` 이상으로 늘린다. 늘렸으면 `true`이고,
    /// 그 뒤로는 `new_sprite_list`로 목록을 새로 만들어야 늘어난 만큼 쓸 수 있다. 장면을 바꿀 때만 부른다.
    pub fn ensure_instance_capacity(&mut self, instance_capacity: usize) -> Result<bool, GpuError> {
        if instance_capacity <= self.instance_capacity {
            return Ok(false);
        }
        // 새 버퍼를 다 만든 뒤에 바꾼다. 실패하면 기존 버퍼와 용량이 그대로 남아 다음 프레임도 그릴 수 있다.
        let instance_buffer = self
            .create_frame_buffer::<SpriteInstance>(instance_capacity, SDL_GPU_BUFFERUSAGE_VERTEX)?;
        let previous = std::mem::replace(&mut self.instance_buffer, instance_buffer);
        self.instance_capacity = instance_capacity;
        self.release_frame_buffer(previous);
        Ok(true)
    }

    /// 이 버퍼를 쓰는 필드에서 뺀 뒤 한 번만 부른다.
    fn release_frame_buffer(&self, frame_buffer: FrameBuffer) {
        if frame_buffer.is_null() {
            return;
        }
        // SAFETY: 두 버퍼는 이 장치에서 만들었고 호출자가 한 번만 넘긴다. SDL은 GPU가 다 쓴 뒤에 해제한다.
        unsafe {
            SDL_ReleaseGPUBuffer(self.device, frame_buffer.buffer);
            SDL_ReleaseGPUTransferBuffer(self.device, frame_buffer.transfer_buffer);
        }
    }

    fn set(&self, set: TextureSetId) -> Option<&TextureSet> {
        self.sets.iter().find(|candidate| candidate.id == set)
    }

    fn release_set(&self, set: &TextureSet) {
        // SAFETY: 세트가 소유한 핸들은 모두 이 장치에서 만들었고 세트를 빼낸 뒤 한 번만 해제한다.
        // 빌린 상주 텍스처는 렌더러가 해제한다. SDL은 GPU가 다 쓴 뒤에 실제로 해제한다.
        // 스트리밍 텍스처는 textures에도 들어 있다.
        unsafe {
            for (index, &texture) in set.textures.iter().enumerate() {
                let borrowed = set.borrowed.get(index).copied().unwrap_or(false);
                if !texture.is_null() && !borrowed {
                    SDL_ReleaseGPUTexture(self.device, texture);
                }
            }
            for streaming in &set.streaming {
                SDL_ReleaseGPUTransferBuffer(self.device, streaming.transfer_buffer);
            }
        }
    }

    /// 실제로 적용된 표시 방식.
    pub fn present_mode(&self) -> PresentMode {
        self.present_mode
    }

    /// 좌표계 크기가 `skin_size_px`인 세트를 그릴 때 좌표 1px이 차지하는 화면 px 수. 마지막으로 그린 프레임의
    /// 화면 크기로 계산하고, 아직 그린 적이 없으면 `None`이다.
    pub fn screen_scale(&self, skin_size_px: [u32; 2]) -> Option<f32> {
        let skin_size_px = skin_size_px.map(|size_px| size_px as f32);
        Some(letterbox_scale(skin_size_px, self.last_swapchain_size_px?))
    }

    /// 이 렌더러가 한 프레임에 그릴 수 있는 만큼의 용량을 가진 빈 목록.
    pub fn new_sprite_list(&self) -> SpriteList {
        SpriteList::with_capacity(self.instance_capacity)
    }

    /// swapchain 텍스처를 받은 **뒤에** `prepare`로 `sprites`를 채우고 세트 `set`의 스트리밍 텍스처를 갱신한 뒤,
    /// `set`의 텍스처와 좌표계로 그린다. 없는 세트면 화면을 지우기만 한다.
    /// `prepare`의 마지막 인자는 화면 배율(`screen_scale`과 같은 값)이다.
    /// vsync면 swapchain을 받을 때 블록되므로, 화면에 쓸 시각은 `prepare` 안에서 잰다.
    /// 매 프레임 힙 할당을 하지 않는다.
    pub fn render_frame(
        &mut self,
        set: TextureSetId,
        sprites: &mut SpriteList,
        prepare: impl FnOnce(&mut SpriteList, &mut TextureUploader<'_>, f32),
    ) -> Result<FrameStatus, GpuError> {
        // SAFETY: device는 Drop 전까지 유효하다.
        let command_buffer = unsafe { SDL_AcquireGPUCommandBuffer(self.device) };
        if command_buffer.is_null() {
            return Err(GpuError::from_sdl("SDL_AcquireGPUCommandBuffer"));
        }
        let mut swapchain_texture = ptr::null_mut();
        let mut swapchain_width_px = 0;
        let mut swapchain_height_px = 0;
        // SAFETY: command_buffer는 방금 받았고 window는 이 장치에 붙어 있다. 출력 포인터는 지역 변수다.
        let acquired = unsafe {
            SDL_WaitAndAcquireGPUSwapchainTexture(
                command_buffer,
                self.window,
                &mut swapchain_texture,
                &mut swapchain_width_px,
                &mut swapchain_height_px,
            )
        };
        if !acquired {
            let error = GpuError::from_sdl("SDL_WaitAndAcquireGPUSwapchainTexture");
            // SAFETY: swapchain 텍스처를 받지 못했으므로 취소할 수 있다.
            unsafe { SDL_CancelGPUCommandBuffer(command_buffer) };
            return Err(error);
        }
        if swapchain_texture.is_null() {
            // SAFETY: 빈 command buffer도 제출해야 SDL이 회수한다.
            if !unsafe { SDL_SubmitGPUCommandBuffer(command_buffer) } {
                return Err(GpuError::from_sdl("SDL_SubmitGPUCommandBuffer"));
            }
            return Ok(FrameStatus::Skipped);
        }
        let swapchain_size_px = [swapchain_width_px as f32, swapchain_height_px as f32];
        self.last_swapchain_size_px = Some(swapchain_size_px);

        // 생성과 재할당이 버퍼를 다 만든 뒤에만 바꾸므로 null이면 안 되지만, null을 바인드하면 SDL이 확인하지 않고
        // 죽으므로 스프라이트만 빼고 그린다. swapchain을 받은 command buffer는 취소할 수 없어 끝까지 제출한다.
        let frame_buffers_ready = ![self.instance_buffer, self.clip_buffer, self.box_buffer]
            .into_iter()
            .any(FrameBuffer::is_null);
        if !frame_buffers_ready && !self.missing_frame_buffers_logged {
            log::error!("frame buffers are missing; drawing frames without sprites");
            self.missing_frame_buffers_logged = true;
        }

        sprites.clear();
        let texture_set = self.set(set);
        let (textures, streaming, skin_size_px) = match texture_set {
            Some(texture_set) => (
                texture_set.textures.as_slice(),
                texture_set.streaming.as_slice(),
                texture_set.skin_size_px,
            ),
            None => (&[][..], &[][..], [1.0, 1.0]),
        };
        let mut uploader = TextureUploader {
            device: self.device,
            command_buffer,
            streaming,
            copy_pass: ptr::null_mut(),
        };
        prepare(
            sprites,
            &mut uploader,
            letterbox_scale(skin_size_px, swapchain_size_px),
        );
        uploader.finish();
        let instance_count = if frame_buffers_ready {
            sprites.instances().len().min(self.instance_capacity)
        } else {
            0
        };
        if instance_count > 0 {
            self.upload_sprites(command_buffer, sprites, instance_count);
        }

        let color_target = SDL_GPUColorTargetInfo {
            texture: swapchain_texture,
            clear_color: CLEAR_COLOR,
            load_op: SDL_GPU_LOADOP_CLEAR,
            store_op: SDL_GPU_STOREOP_STORE,
            ..Default::default()
        };
        // SAFETY: color_target은 이 프레임의 swapchain 텍스처를 가리키고 호출 동안 살아 있다.
        let render_pass =
            unsafe { SDL_BeginGPURenderPass(command_buffer, &color_target, 1, ptr::null()) };
        if render_pass.is_null() {
            let error = GpuError::from_sdl("SDL_BeginGPURenderPass");
            // SAFETY: swapchain을 받은 command buffer는 취소할 수 없으므로 빈 채로 제출한다.
            unsafe { SDL_SubmitGPUCommandBuffer(command_buffer) };
            return Err(error);
        }
        let viewport = letterbox_viewport(skin_size_px, swapchain_size_px);
        let projection = Projection {
            skin_size_px,
            padding: [0.0; 2],
        };
        if instance_count > 0 {
            let instance_binding = SDL_GPUBufferBinding {
                buffer: self.instance_buffer.buffer,
                offset: 0,
            };
            let storage_buffers = [self.clip_buffer.buffer, self.box_buffer.buffer];
            // SAFETY: render_pass는 진행 중이고 파이프라인은 살아 있는 객체다. instance_count > 0이면
            // frame_buffers_ready였으므로 버퍼는 모두 null이 아니다. SDL은 바인드할 때 null을 확인하지 않는다.
            unsafe {
                SDL_BindGPUGraphicsPipeline(render_pass, self.pipeline);
                SDL_BindGPUVertexBuffers(render_pass, 0, &instance_binding, 1);
                SDL_BindGPUFragmentStorageBuffers(
                    render_pass,
                    0,
                    storage_buffers.as_ptr(),
                    FRAGMENT_SHADER_STORAGE_BUFFER_COUNT,
                );
            }
        }
        // SAFETY: render_pass와 command_buffer는 진행 중이고, 넘기는 포인터는 모두 이 블록의 지역 값을 가리킨다.
        // Projection은 repr(C)이고 셰이더의 std140 블록과 크기·배치가 같다.
        unsafe {
            SDL_SetGPUViewport(render_pass, &viewport);
            SDL_PushGPUVertexUniformData(
                command_buffer,
                0,
                (&projection as *const Projection).cast::<c_void>(),
                size_of::<Projection>() as u32,
            );
        }
        for batch in sprites.batches() {
            let texture = match batch.image {
                Some(image) => textures.get(image).copied().unwrap_or(ptr::null_mut()),
                None => self.white_texture,
            };
            let first = batch.first_instance as usize;
            let count = (batch.instance_count as usize).min(instance_count.saturating_sub(first));
            if texture.is_null() || count == 0 {
                continue;
            }
            let binding = SDL_GPUTextureSamplerBinding {
                texture,
                sampler: self.sampler,
            };
            // SAFETY: texture와 sampler는 이 장치에서 만든 살아 있는 객체이고,
            // 그리는 인스턴스 범위는 이번 프레임에 올린 instance_count 안이다.
            unsafe {
                SDL_BindGPUFragmentSamplers(render_pass, 0, &binding, 1);
                SDL_DrawGPUPrimitives(
                    render_pass,
                    QUAD_VERTEX_COUNT,
                    count as u32,
                    0,
                    batch.first_instance,
                );
            }
        }
        // SAFETY: render_pass는 위에서 시작했고 아직 끝내지 않았다. command_buffer는 한 번만 제출한다.
        unsafe { SDL_EndGPURenderPass(render_pass) };
        // SAFETY: 위와 같다.
        if !unsafe { SDL_SubmitGPUCommandBuffer(command_buffer) } {
            return Err(GpuError::from_sdl("SDL_SubmitGPUCommandBuffer"));
        }
        Ok(FrameStatus::Presented)
    }

    /// 문제 보고에서 GPU 모델과 드라이버 버전을 가려내려고 남긴다. SDL 3.4 장치 속성이다.
    fn device_description(&self) -> String {
        // SAFETY: device는 유효하다. 속성 묶음은 장치가 소유하고, 반환 문자열은 장치 수명 동안 유효하므로 바로 복사한다.
        let properties = unsafe { SDL_GetGPUDeviceProperties(self.device) };
        let read = |key: *const std::ffi::c_char| {
            // SAFETY: key는 NUL로 끝나는 SDL 상수이고 기본값은 정적 문자열이다. 반환값은 항상 NUL로 끝난다.
            unsafe {
                CStr::from_ptr(SDL_GetStringProperty(
                    properties,
                    key,
                    c"(unknown)".as_ptr(),
                ))
            }
            .to_string_lossy()
            .into_owned()
        };
        format!(
            "{} (driver {} {})",
            read(SDL_PROP_GPU_DEVICE_NAME_STRING),
            read(SDL_PROP_GPU_DEVICE_DRIVER_VERSION_STRING),
            read(SDL_PROP_GPU_DEVICE_DRIVER_INFO_STRING),
        )
    }

    fn driver_name(&self) -> String {
        // SAFETY: device는 유효하다. 반환 문자열은 장치 수명 동안 SDL이 소유하므로 바로 복사한다.
        let name = unsafe { SDL_GetGPUDeviceDriver(self.device) };
        if name.is_null() {
            return String::from("(unknown)");
        }
        // SAFETY: null이 아닌 SDL 문자열은 NUL로 끝난다.
        unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned()
    }

    fn configure_swapchain(&self, requested: PresentMode) -> Result<PresentMode, GpuError> {
        // SAFETY: device와 window는 유효하고 window는 이미 붙어 있다.
        let supported = unsafe {
            SDL_WindowSupportsGPUPresentMode(self.device, self.window, requested.to_sdl())
        };
        let applied = if supported {
            requested
        } else {
            log::warn!("present mode {requested:?} is not supported; falling back to Vsync");
            PresentMode::Vsync
        };
        // SAFETY: 위와 같다. VSYNC와 SDR 조합은 SDL이 항상 지원한다.
        let configured = unsafe {
            SDL_SetGPUSwapchainParameters(
                self.device,
                self.window,
                SDL_GPU_SWAPCHAINCOMPOSITION_SDR,
                applied.to_sdl(),
            )
        };
        if !configured {
            return Err(GpuError::from_sdl("SDL_SetGPUSwapchainParameters"));
        }
        log::info!("present mode: {applied:?}");
        Ok(applied)
    }

    fn create_shader(
        &self,
        code: &[u8],
        stage: SDL_GPUShaderStage,
        sampler_count: u32,
        storage_buffer_count: u32,
        uniform_buffer_count: u32,
    ) -> Result<*mut SDL_GPUShader, GpuError> {
        let info = SDL_GPUShaderCreateInfo {
            code_size: code.len(),
            code: code.as_ptr(),
            entrypoint: SHADER_ENTRYPOINT.as_ptr(),
            format: SDL_GPU_SHADERFORMAT_SPIRV,
            stage,
            num_samplers: sampler_count,
            num_storage_buffers: storage_buffer_count,
            num_uniform_buffers: uniform_buffer_count,
            ..Default::default()
        };
        // SAFETY: info가 가리키는 코드와 이름은 정적 데이터다.
        let shader = unsafe { SDL_CreateGPUShader(self.device, &info) };
        if shader.is_null() {
            return Err(GpuError::from_sdl("SDL_CreateGPUShader"));
        }
        Ok(shader)
    }

    fn create_pipeline(&self) -> Result<*mut SDL_GPUGraphicsPipeline, GpuError> {
        let vertex_shader = self.create_shader(
            VERTEX_SHADER_SPIRV,
            SDL_GPU_SHADERSTAGE_VERTEX,
            0,
            0,
            VERTEX_SHADER_UNIFORM_BUFFER_COUNT,
        )?;
        let fragment_shader = match self.create_shader(
            FRAGMENT_SHADER_SPIRV,
            SDL_GPU_SHADERSTAGE_FRAGMENT,
            FRAGMENT_SHADER_SAMPLER_COUNT,
            FRAGMENT_SHADER_STORAGE_BUFFER_COUNT,
            0,
        ) {
            Ok(shader) => shader,
            Err(error) => {
                // SAFETY: vertex_shader는 방금 만들었고 다른 곳에서 쓰지 않는다.
                unsafe { SDL_ReleaseGPUShader(self.device, vertex_shader) };
                return Err(error);
            }
        };

        let vertex_buffer = SDL_GPUVertexBufferDescription {
            slot: 0,
            pitch: size_of::<SpriteInstance>() as u32,
            input_rate: SDL_GPU_VERTEXINPUTRATE_INSTANCE,
            instance_step_rate: 0,
        };
        // clip과 shape는 이어진 u32 둘이라 하나의 uvec2로 읽는다.
        let attribute_layout = [
            (
                SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4,
                offset_of!(SpriteInstance, edges_px),
            ),
            (
                SDL_GPU_VERTEXELEMENTFORMAT_FLOAT2,
                offset_of!(SpriteInstance, origin_px),
            ),
            (
                SDL_GPU_VERTEXELEMENTFORMAT_UINT2,
                SpriteInstance::CLIP_AND_SHAPE_OFFSET,
            ),
            (
                SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4,
                offset_of!(SpriteInstance, uv),
            ),
            (
                SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4,
                offset_of!(SpriteInstance, color),
            ),
        ];
        let vertex_attributes: [SDL_GPUVertexAttribute; 5] = std::array::from_fn(|location| {
            let (format, offset) = attribute_layout[location];
            SDL_GPUVertexAttribute {
                location: location as u32,
                buffer_slot: 0,
                format,
                offset: offset as u32,
            }
        });
        // 텍스처와 색이 premultiplied alpha다. 가산은 `SpriteList`가 출력 알파를 0으로 만들어 같은 식으로 그린다.
        let color_target = SDL_GPUColorTargetDescription {
            // SAFETY: device와 window는 유효하고 window는 이미 붙어 있다.
            format: unsafe { SDL_GetGPUSwapchainTextureFormat(self.device, self.window) },
            blend_state: SDL_GPUColorTargetBlendState {
                src_color_blendfactor: SDL_GPU_BLENDFACTOR_ONE,
                dst_color_blendfactor: SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA,
                color_blend_op: SDL_GPU_BLENDOP_ADD,
                src_alpha_blendfactor: SDL_GPU_BLENDFACTOR_ONE,
                dst_alpha_blendfactor: SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA,
                alpha_blend_op: SDL_GPU_BLENDOP_ADD,
                enable_blend: true,
                ..Default::default()
            },
        };
        let info = SDL_GPUGraphicsPipelineCreateInfo {
            vertex_shader,
            fragment_shader,
            vertex_input_state: SDL_GPUVertexInputState {
                vertex_buffer_descriptions: &vertex_buffer,
                num_vertex_buffers: 1,
                vertex_attributes: vertex_attributes.as_ptr(),
                num_vertex_attributes: vertex_attributes.len() as u32,
            },
            primitive_type: SDL_GPU_PRIMITIVETYPE_TRIANGLESTRIP,
            rasterizer_state: SDL_GPURasterizerState {
                fill_mode: SDL_GPU_FILLMODE_FILL,
                cull_mode: SDL_GPU_CULLMODE_NONE,
                ..Default::default()
            },
            target_info: SDL_GPUGraphicsPipelineTargetInfo {
                color_target_descriptions: &color_target,
                num_color_targets: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: info 안의 포인터는 모두 이 함수의 지역 값을 가리키고 호출 동안 살아 있다.
        let pipeline = unsafe { SDL_CreateGPUGraphicsPipeline(self.device, &info) };
        let result = if pipeline.is_null() {
            Err(GpuError::from_sdl("SDL_CreateGPUGraphicsPipeline"))
        } else {
            Ok(pipeline)
        };
        // SAFETY: 셰이더는 파이프라인을 만든 뒤에는 필요 없고 다른 곳에서 쓰지 않는다.
        unsafe {
            SDL_ReleaseGPUShader(self.device, vertex_shader);
            SDL_ReleaseGPUShader(self.device, fragment_shader);
        }
        result
    }

    fn create_sampler(&self) -> Result<*mut SDL_GPUSampler, GpuError> {
        let info = SDL_GPUSamplerCreateInfo {
            min_filter: SDL_GPU_FILTER_LINEAR,
            mag_filter: SDL_GPU_FILTER_LINEAR,
            mipmap_mode: SDL_GPU_SAMPLERMIPMAPMODE_NEAREST,
            address_mode_u: SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE,
            address_mode_v: SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE,
            address_mode_w: SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE,
            ..Default::default()
        };
        // SAFETY: device는 유효하고 info는 지역 값이다.
        let sampler = unsafe { SDL_CreateGPUSampler(self.device, &info) };
        if sampler.is_null() {
            return Err(GpuError::from_sdl("SDL_CreateGPUSampler"));
        }
        Ok(sampler)
    }

    /// `T`를 `capacity`개 담는 버퍼를 만든다. 실패하면 이 호출에서 만든 것은 해제한다.
    fn create_frame_buffer<T>(
        &self,
        capacity: usize,
        usage: SDL_GPUBufferUsageFlags,
    ) -> Result<FrameBuffer, GpuError> {
        let size_bytes = buffer_size_bytes::<T>(capacity).ok_or_else(|| {
            GpuError::new(
                "create_frame_buffer",
                format!("buffer capacity {capacity} is too large"),
            )
        })?;
        let buffer_info = SDL_GPUBufferCreateInfo {
            usage,
            size: size_bytes,
            ..Default::default()
        };
        // SAFETY: device는 유효하고 info는 지역 값이다.
        let buffer = unsafe { SDL_CreateGPUBuffer(self.device, &buffer_info) };
        if buffer.is_null() {
            return Err(GpuError::from_sdl("SDL_CreateGPUBuffer"));
        }
        let transfer_info = SDL_GPUTransferBufferCreateInfo {
            usage: SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD,
            size: size_bytes,
            ..Default::default()
        };
        // SAFETY: 위와 같다.
        let transfer_buffer = unsafe { SDL_CreateGPUTransferBuffer(self.device, &transfer_info) };
        if transfer_buffer.is_null() {
            let error = GpuError::from_sdl("SDL_CreateGPUTransferBuffer");
            // SAFETY: buffer는 방금 만들었고 어디에도 넘기지 않았다.
            unsafe { SDL_ReleaseGPUBuffer(self.device, buffer) };
            return Err(error);
        }
        Ok(FrameBuffer {
            buffer,
            transfer_buffer,
        })
    }

    /// `instance_count`는 `instance_capacity` 이하여야 한다.
    fn upload_sprites(
        &self,
        command_buffer: *mut SDL_GPUCommandBuffer,
        sprites: &SpriteList,
        instance_count: usize,
    ) {
        // SAFETY: command_buffer는 아직 제출하지 않았고 렌더 패스도 시작하지 않았다.
        let copy_pass = unsafe { SDL_BeginGPUCopyPass(command_buffer) };
        if copy_pass.is_null() {
            log::error!("SDL_BeginGPUCopyPass failed: {}", sdl3::get_error());
            return;
        }
        let instances = &sprites.instances()[..instance_count];
        // SAFETY: copy_pass는 방금 시작했고 버퍼는 각각 그 형의 용량(instance_capacity, MAX_CLIPS, MAX_BOXES)만큼
        // 만들었다. SpriteList는 clip과 상자를 그 수까지만 받는다. 셋 다 f32·u32만 든 repr(C)이고 패딩이 없다.
        unsafe {
            self.upload_frame_buffer(copy_pass, self.instance_buffer, instances);
            self.upload_frame_buffer(copy_pass, self.clip_buffer, sprites.clips());
            self.upload_frame_buffer(copy_pass, self.box_buffer, sprites.boxes());
            SDL_EndGPUCopyPass(copy_pass);
        }
    }

    /// 매 프레임 같은 transfer buffer를 cycle로 다시 쓴다. GPU가 아직 이전 내용을 읽는 중이면 SDL이 다른 내부 버퍼를 준다.
    ///
    /// # Safety
    ///
    /// `copy_pass`는 진행 중이고, `target`은 `items`가 들어갈 크기의 null이 아닌 버퍼이며,
    /// `T`는 패딩이 없는 `repr(C)`여야 한다.
    unsafe fn upload_frame_buffer<T: Copy>(
        &self,
        copy_pass: *mut SDL_GPUCopyPass,
        target: FrameBuffer,
        items: &[T],
    ) {
        if items.is_empty() {
            return;
        }
        // SAFETY: transfer buffer는 호출자 약속대로 살아 있다.
        let mapped = unsafe { SDL_MapGPUTransferBuffer(self.device, target.transfer_buffer, true) };
        if mapped.is_null() {
            log::error!("SDL_MapGPUTransferBuffer failed: {}", sdl3::get_error());
            return;
        }
        let size_bytes = size_of_val(items);
        // SAFETY: mapped는 호출자 약속대로 size_bytes 이상 쓸 수 있고 items와 겹치지 않는다.
        unsafe {
            ptr::copy_nonoverlapping(items.as_ptr().cast::<u8>(), mapped.cast::<u8>(), size_bytes);
            SDL_UnmapGPUTransferBuffer(self.device, target.transfer_buffer);
        }
        let source = SDL_GPUTransferBufferLocation {
            transfer_buffer: target.transfer_buffer,
            offset: 0,
        };
        let destination = SDL_GPUBufferRegion {
            buffer: target.buffer,
            offset: 0,
            size: size_bytes as u32,
        };
        // SAFETY: 원본과 대상 모두 size_bytes 이상이고, copy_pass는 진행 중이다.
        unsafe { SDL_UploadToGPUBuffer(copy_pass, &source, &destination, true) };
    }

    fn create_streaming_texture(
        &self,
        set: &mut TextureSet,
        width: u32,
        height: u32,
    ) -> Result<(), GpuError> {
        let size_bytes = width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL))
            .filter(|&size| size > 0)
            .ok_or_else(|| {
                GpuError::new(
                    "create_streaming_texture",
                    format!("invalid streaming texture size {width}x{height}"),
                )
            })?;
        let texture = self.create_texture(width, height)?;
        let transfer_info = SDL_GPUTransferBufferCreateInfo {
            usage: SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD,
            size: size_bytes,
            ..Default::default()
        };
        // SAFETY: device는 유효하고 info는 지역 값이다.
        let transfer_buffer = unsafe { SDL_CreateGPUTransferBuffer(self.device, &transfer_info) };
        if transfer_buffer.is_null() {
            let error = GpuError::from_sdl("SDL_CreateGPUTransferBuffer");
            // SAFETY: texture는 방금 만들었고 다른 곳에서 쓰지 않는다.
            unsafe { SDL_ReleaseGPUTexture(self.device, texture) };
            return Err(error);
        }
        set.textures.push(texture);
        set.streaming.push(StreamingTexture {
            texture,
            transfer_buffer,
            width,
            height,
            size_bytes,
        });
        Ok(())
    }

    fn create_texture(&self, width: u32, height: u32) -> Result<*mut SDL_GPUTexture, GpuError> {
        let texture_info = SDL_GPUTextureCreateInfo {
            r#type: SDL_GPU_TEXTURETYPE_2D,
            format: SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM,
            usage: SDL_GPU_TEXTUREUSAGE_SAMPLER,
            width,
            height,
            layer_count_or_depth: 1,
            num_levels: 1,
            sample_count: SDL_GPU_SAMPLECOUNT_1,
            ..Default::default()
        };
        // SAFETY: device는 유효하고 info는 지역 값이다.
        let texture = unsafe { SDL_CreateGPUTexture(self.device, &texture_info) };
        if texture.is_null() {
            return Err(GpuError::from_sdl("SDL_CreateGPUTexture"));
        }
        Ok(texture)
    }

    /// 크기가 맞지 않으면 경고하고 null을 돌려준다.
    fn upload_new_texture(&self, image: &ImageRgba8<'_>) -> Result<*mut SDL_GPUTexture, GpuError> {
        let size_bytes = image
            .width
            .checked_mul(image.height)
            .and_then(|pixels| pixels.checked_mul(BYTES_PER_PIXEL))
            .filter(|&size| size > 0 && size as usize == image.rgba.len());
        let Some(size_bytes) = size_bytes else {
            log::warn!(
                "skipping image {}x{} with {} bytes",
                image.width,
                image.height,
                image.rgba.len()
            );
            return Ok(ptr::null_mut());
        };
        let texture = self.create_texture(image.width, image.height)?;
        if let Err(error) = self.copy_to_texture(texture, image, size_bytes) {
            // SAFETY: texture는 방금 만들었고 다른 곳에서 쓰지 않는다.
            unsafe { SDL_ReleaseGPUTexture(self.device, texture) };
            return Err(error);
        }
        Ok(texture)
    }

    fn copy_to_texture(
        &self,
        texture: *mut SDL_GPUTexture,
        image: &ImageRgba8<'_>,
        size_bytes: u32,
    ) -> Result<(), GpuError> {
        let transfer_info = SDL_GPUTransferBufferCreateInfo {
            usage: SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD,
            size: size_bytes,
            ..Default::default()
        };
        // SAFETY: device는 유효하고 info는 지역 값이다.
        let transfer_buffer = unsafe { SDL_CreateGPUTransferBuffer(self.device, &transfer_info) };
        if transfer_buffer.is_null() {
            return Err(GpuError::from_sdl("SDL_CreateGPUTransferBuffer"));
        }
        let result = self.submit_texture_upload(texture, transfer_buffer, image);
        // SAFETY: SDL은 제출된 복사가 끝난 뒤에 실제로 해제한다.
        unsafe { SDL_ReleaseGPUTransferBuffer(self.device, transfer_buffer) };
        result
    }

    fn submit_texture_upload(
        &self,
        texture: *mut SDL_GPUTexture,
        transfer_buffer: *mut SDL_GPUTransferBuffer,
        image: &ImageRgba8<'_>,
    ) -> Result<(), GpuError> {
        // SAFETY: transfer_buffer는 image.rgba 길이만큼의 크기로 방금 만들었다.
        let mapped = unsafe { SDL_MapGPUTransferBuffer(self.device, transfer_buffer, false) };
        if mapped.is_null() {
            return Err(GpuError::from_sdl("SDL_MapGPUTransferBuffer"));
        }
        // SAFETY: 매핑 영역은 rgba 길이와 같은 크기이고(upload_new_texture에서 확인) rgba와 겹치지 않는다.
        let staging = unsafe { std::slice::from_raw_parts_mut(mapped.cast(), image.rgba.len()) };
        write_premultiplied(image.rgba, staging);
        // SAFETY: 위에서 매핑했고 staging은 더 쓰지 않는다.
        unsafe { SDL_UnmapGPUTransferBuffer(self.device, transfer_buffer) };
        // SAFETY: device는 유효하다.
        let command_buffer = unsafe { SDL_AcquireGPUCommandBuffer(self.device) };
        if command_buffer.is_null() {
            return Err(GpuError::from_sdl("SDL_AcquireGPUCommandBuffer"));
        }
        // SAFETY: command_buffer는 방금 받았다.
        let copy_pass = unsafe { SDL_BeginGPUCopyPass(command_buffer) };
        if copy_pass.is_null() {
            let error = GpuError::from_sdl("SDL_BeginGPUCopyPass");
            // SAFETY: swapchain을 받지 않은 command buffer라 취소할 수 있다.
            unsafe { SDL_CancelGPUCommandBuffer(command_buffer) };
            return Err(error);
        }
        let source = SDL_GPUTextureTransferInfo {
            transfer_buffer,
            offset: 0,
            pixels_per_row: image.width,
            rows_per_layer: image.height,
        };
        let destination = SDL_GPUTextureRegion {
            texture,
            w: image.width,
            h: image.height,
            d: 1,
            ..Default::default()
        };
        // SAFETY: 영역은 텍스처 크기와 같고 원본은 같은 크기의 RGBA8 데이터다.
        unsafe {
            SDL_UploadToGPUTexture(copy_pass, &source, &destination, false);
            SDL_EndGPUCopyPass(copy_pass);
        }
        // SAFETY: command_buffer는 한 번만 제출한다.
        if !unsafe { SDL_SubmitGPUCommandBuffer(command_buffer) } {
            return Err(GpuError::from_sdl("SDL_SubmitGPUCommandBuffer"));
        }
        Ok(())
    }
}

/// 스킨 비율을 유지하면서 swapchain에 가장 크게 맞출 때의 배율.
fn letterbox_scale(skin_size_px: [f32; 2], swapchain_size_px: [f32; 2]) -> f32 {
    (swapchain_size_px[0] / skin_size_px[0]).min(swapchain_size_px[1] / skin_size_px[1])
}

/// 스킨을 swapchain 가운데에 가장 크게 맞춘다. 남는 곳은 클리어 색으로 둔다.
fn letterbox_viewport(skin_size_px: [f32; 2], swapchain_size_px: [f32; 2]) -> SDL_GPUViewport {
    let [width_px, height_px] = swapchain_size_px;
    let scale = letterbox_scale(skin_size_px, swapchain_size_px);
    let viewport_width_px = skin_size_px[0] * scale;
    let viewport_height_px = skin_size_px[1] * scale;
    SDL_GPUViewport {
        // 정수가 아니면 화면 픽셀에 맞춰 놓은 글자가 반 픽셀 어긋나 흐려진다.
        x: ((width_px - viewport_width_px) / 2.0).round(),
        y: ((height_px - viewport_height_px) / 2.0).round(),
        w: viewport_width_px,
        h: viewport_height_px,
        min_depth: 0.0,
        max_depth: 1.0,
    }
}

/// SDL 버퍼 크기는 u32라서 넘으면 `None`이다.
fn buffer_size_bytes<T>(capacity: usize) -> Option<u32> {
    capacity
        .checked_mul(size_of::<T>())
        .and_then(|size| u32::try_from(size).ok())
}

/// `rgba`를 premultiplied alpha로 바꿔 `out`에 쓴다. 길이는 같아야 한다.
/// 매핑한 GPU 메모리는 읽기가 느릴 수 있어 `out`은 쓰기만 한다.
fn write_premultiplied(rgba: &[u8], out: &mut [MaybeUninit<u8>]) {
    let blocks = rgba.chunks(PREMULTIPLY_BLOCK_BYTES);
    for (block, out_block) in blocks.zip(out.chunks_mut(PREMULTIPLY_BLOCK_BYTES)) {
        let (pixels, _) = block.as_chunks::<4>();
        // BGA 동영상은 매 프레임 올리고 모두 불투명하다. 복사만 하면 곱셈의 절반도 안 걸린다.
        if pixels.iter().fold(u8::MAX, |all, pixel| all & pixel[3]) == u8::MAX {
            out_block.write_copy_of_slice(block);
            continue;
        }
        let (out_pixels, _) = out_block.as_chunks_mut::<4>();
        for (&[r, g, b, a], out_pixel) in pixels.iter().zip(out_pixels) {
            *out_pixel = [
                multiply_unorm8(r, a),
                multiply_unorm8(g, a),
                multiply_unorm8(b, a),
                a,
            ]
            .map(MaybeUninit::new);
        }
    }
}

/// `round(a × b ÷ 255)`. 나눗셈 대신 시프트를 써서 컴파일러가 벡터화할 수 있다.
fn multiply_unorm8(a: u8, b: u8) -> u8 {
    let product = u16::from(a) * u16::from(b) + 128;
    ((product + (product >> 8)) >> 8) as u8
}

impl Drop for SpriteRenderer<'_> {
    fn drop(&mut self) {
        // SAFETY: 모든 핸들은 이 장치에서 만들었고 null이 아닌 것만 한 번씩 해제한다.
        // 장치가 쓰는 중인 자원을 해제하지 않도록 먼저 GPU가 끝나기를 기다린다.
        // window는 'w 동안 살아 있으므로 장치에서 떼어낼 때도 유효하다.
        unsafe {
            SDL_WaitForGPUIdle(self.device);
            for set in &self.sets {
                self.release_set(set);
            }
            for &texture in &self.resident {
                if !texture.is_null() {
                    SDL_ReleaseGPUTexture(self.device, texture);
                }
            }
            if !self.sampler.is_null() {
                SDL_ReleaseGPUSampler(self.device, self.sampler);
            }
            if !self.white_texture.is_null() {
                SDL_ReleaseGPUTexture(self.device, self.white_texture);
            }
            for frame_buffer in [self.instance_buffer, self.clip_buffer, self.box_buffer] {
                self.release_frame_buffer(frame_buffer);
            }
            if !self.pipeline.is_null() {
                SDL_ReleaseGPUGraphicsPipeline(self.device, self.pipeline);
            }
            if self.window_claimed {
                SDL_ReleaseWindowFromGPUDevice(self.device, self.window);
            }
            SDL_DestroyGPUDevice(self.device);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INSTANCE_SIZE_BYTES: usize = size_of::<SpriteInstance>();

    #[test]
    fn letterbox_keeps_the_aspect_ratio_and_starts_on_a_whole_pixel() {
        let viewport = letterbox_viewport([1920.0, 1080.0], [2560.0, 1601.0]);
        assert_eq!([viewport.w, viewport.h], [2560.0, 1440.0]);
        assert_eq!([viewport.x, viewport.y], [0.0, 81.0]);
    }

    #[test]
    fn buffer_size_is_capacity_times_item_size() {
        assert_eq!(buffer_size_bytes::<SpriteInstance>(0), Some(0));
        assert_eq!(
            buffer_size_bytes::<SpriteInstance>(4096),
            Some((4096 * INSTANCE_SIZE_BYTES) as u32)
        );
    }

    #[test]
    fn buffer_size_fits_up_to_u32_max() {
        let max_capacity = u32::MAX as usize / INSTANCE_SIZE_BYTES;
        assert_eq!(
            buffer_size_bytes::<SpriteInstance>(max_capacity),
            Some((max_capacity * INSTANCE_SIZE_BYTES) as u32)
        );
        assert_eq!(buffer_size_bytes::<SpriteInstance>(max_capacity + 1), None);
    }

    #[test]
    fn buffer_size_rejects_usize_overflow() {
        assert_eq!(buffer_size_bytes::<SpriteInstance>(usize::MAX), None);
    }

    /// 셰이더의 std430 구조체 배열 간격. `vec4`가 들어 있어 16바이트 배수로 올림한다.
    #[test]
    fn storage_buffer_items_match_the_shader_layout() {
        assert_eq!(size_of::<ClipShape>(), 48);
        assert_eq!(size_of::<BoxShape>(), 112);
    }

    #[test]
    fn unorm8_product_is_rounded_exactly() {
        for a in 0..=u8::MAX {
            for b in 0..=u8::MAX {
                let exact = (f64::from(a) * f64::from(b) / 255.0).round() as u8;
                assert_eq!(multiply_unorm8(a, b), exact, "{a} * {b}");
            }
        }
    }

    #[test]
    fn upload_multiplies_color_by_alpha_and_keeps_opaque_pixels() {
        let straight = [255, 100, 0, 128, 10, 20, 30, 255, 255, 255, 255, 0];
        let mut out = [MaybeUninit::uninit(); 12];
        write_premultiplied(&straight, &mut out);
        // SAFETY: write_premultiplied가 12바이트를 모두 썼다.
        let out = out.map(|byte| unsafe { byte.assume_init() });
        assert_eq!(out, [128, 50, 0, 128, 10, 20, 30, 255, 0, 0, 0, 0]);
    }

    #[test]
    fn upload_handles_opaque_and_transparent_blocks_side_by_side() {
        const SIZE_BYTES: usize = PREMULTIPLY_BLOCK_BYTES * 2 + 4;
        let mut straight = [200; SIZE_BYTES];
        let (opaque, translucent) = straight.split_at_mut(PREMULTIPLY_BLOCK_BYTES);
        for pixel in opaque.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        translucent[3] = 0;
        let mut out = [MaybeUninit::uninit(); SIZE_BYTES];
        write_premultiplied(&straight, &mut out);
        // SAFETY: write_premultiplied가 모든 바이트를 썼다.
        let out = out.map(|byte| unsafe { byte.assume_init() });
        let (out_opaque, out_translucent) = out.split_at(PREMULTIPLY_BLOCK_BYTES);
        assert_eq!(out_opaque, &straight[..PREMULTIPLY_BLOCK_BYTES]);
        assert_eq!(out_translucent[..4], [0; 4]);
        for pixel in out_translucent[4..].as_chunks::<4>().0 {
            assert_eq!(*pixel, [157, 157, 157, 200]);
        }
    }
}
