//! 결과 화면 스킨 변환. 해석은 beatoraja `JsonResultSkinObjectLoader`(없으면 공통 `JsonSkinObjectLoader`)를 따른다.
//! CLEAR/FAILED 두 벌은 `load_result_skin`이 `system_ops`로 로드 때 op를 정해 읽으므로 변환은 같다(docs/adr/0009-result-screen.md).

use prismic_skin::SelectSkin;

use crate::Loaded;

pub(crate) fn convert(loaded: Loaded) -> SelectSkin {
    crate::decide::convert_screen(loaded)
}
