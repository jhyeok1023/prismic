//! 장면 하나의 정적 이미지를 여러 프레임에 나눠 GPU에 올린다. 한 번에 다 올리면 그동안 프레임이 멈춘다.

use prismic_gpu::{GpuError, ImageRgba8, TextureSetId};

use crate::window::Gpu;

/// 한 프레임에 올리는 이미지 바이트 상한. memcpy와 텍스처 생성이 vsync 한 주기(60Hz 16.7ms) 안에
/// 넉넉히 끝나는 양으로 잡은 조정값이다.
pub(crate) const TEXTURE_UPLOAD_BYTES_PER_FRAME: usize = 8 * 1024 * 1024;

/// 세트 하나의 정적 이미지 `0..image_count`를 차례로 올린다.
pub(crate) struct UploadQueue {
    set: TextureSetId,
    next: usize,
    image_count: usize,
}

impl UploadQueue {
    pub(crate) fn new(set: TextureSetId, image_count: usize) -> Self {
        Self {
            set,
            next: 0,
            image_count,
        }
    }

    pub(crate) fn is_done(&self) -> bool {
        self.next >= self.image_count
    }

    /// `budget_bytes`까지 올린다. `image_at(i)`가 `None`인 칸은 건너뛴다.
    pub(crate) fn pump<'a>(
        &mut self,
        gpu: &mut Gpu<'_>,
        budget_bytes: usize,
        image_at: impl Fn(usize) -> Option<ImageRgba8<'a>>,
    ) -> Result<(), GpuError> {
        self.pump_with(gpu, budget_bytes, image_at, |gpu, set, index, image| {
            gpu.upload_image(set, index, image)
        })
    }

    /// `pump`과 같고, 칸 하나를 올리는 방법을 `upload(gpu, set, index, image)`로 정한다.
    pub(crate) fn pump_with<'a>(
        &mut self,
        gpu: &mut Gpu<'_>,
        budget_bytes: usize,
        image_at: impl Fn(usize) -> Option<ImageRgba8<'a>>,
        mut upload: impl FnMut(
            &mut Gpu<'_>,
            TextureSetId,
            usize,
            &ImageRgba8<'_>,
        ) -> Result<(), GpuError>,
    ) -> Result<(), GpuError> {
        let end = end_within_budget(self.next, self.image_count, budget_bytes, |index| {
            image_at(index).map_or(0, |image| image.rgba.len())
        });
        while self.next < end {
            let index = self.next;
            self.next += 1;
            if let Some(image) = image_at(index) {
                upload(gpu, self.set, index, &image)?;
            }
        }
        Ok(())
    }
}

/// `next`부터 바이트 합이 `budget_bytes`를 넘지 않는 데까지의 끝(배타). 빈 칸(0바이트)은 예산을 쓰지 않는다.
/// 예산보다 큰 이미지도 멈추지 않도록 적어도 하나는 넣는다.
fn end_within_budget(
    next: usize,
    count: usize,
    budget_bytes: usize,
    size_of: impl Fn(usize) -> usize,
) -> usize {
    let mut used = 0;
    let mut end = next;
    while end < count {
        let size = size_of(end);
        if size > 0 && used > 0 && used + size > budget_bytes {
            break;
        }
        used += size;
        end += 1;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stops_before_exceeding_the_budget() {
        let sizes = [4, 4, 4, 4];
        assert_eq!(end_within_budget(0, 4, 8, |i| sizes[i]), 2);
        assert_eq!(end_within_budget(2, 4, 8, |i| sizes[i]), 4);
    }

    #[test]
    fn a_large_image_goes_alone() {
        let sizes = [2, 100, 2];
        assert_eq!(end_within_budget(0, 3, 8, |i| sizes[i]), 1);
        assert_eq!(end_within_budget(1, 3, 8, |i| sizes[i]), 2);
    }

    #[test]
    fn empty_slots_do_not_use_the_budget() {
        let sizes = [0, 8, 0, 0, 1];
        assert_eq!(end_within_budget(0, 5, 8, |i| sizes[i]), 4);
        assert_eq!(end_within_budget(5, 5, 8, |i| sizes[i]), 5);
    }
}
