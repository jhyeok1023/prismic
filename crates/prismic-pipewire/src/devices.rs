use std::cell::{Cell, RefCell};
use std::rc::Rc;

use pipewire as pw;
use pw::types::ObjectType;

use crate::OutputError;

const AUDIO_SINK_CLASS: &str = "Audio/Sink";

/// PipeWire 출력 장치(싱크 노드).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct OutputDevice {
    /// `StreamOptions::target_device`에 넘기는 값(`node.name`). 재부팅해도 유지된다.
    pub node_name: String,
    /// 사람이 읽는 이름(`node.description`). 없으면 `node_name`과 같다.
    pub description: String,
}

/// 지금 있는 오디오 싱크 노드를 `description` 순으로 돌려준다. 서버 왕복 한 번이 끝날 때까지 막는다.
///
/// # Errors
///
/// PipeWire 데몬에 연결하지 못하면 에러를 돌려준다.
pub fn list_output_devices() -> Result<Vec<OutputDevice>, OutputError> {
    pw::init();
    let main_loop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main_loop, None)?;
    let core = context.connect_rc(None)?;
    let registry = core.get_registry()?;

    let devices = Rc::new(RefCell::new(Vec::new()));
    let done = Rc::new(Cell::new(false));
    // 응답은 루프를 돌기 전까지 처리되지 않으므로 리스너보다 먼저 sync를 보내도 된다.
    let pending = core.sync(0)?;

    let _core_listener = core
        .add_listener_local()
        .done({
            let done = Rc::clone(&done);
            let main_loop = main_loop.clone();
            move |id, seq| {
                if id == pw::core::PW_ID_CORE && seq == pending {
                    done.set(true);
                    main_loop.quit();
                }
            }
        })
        .register();
    let _registry_listener = registry
        .add_listener_local()
        .global({
            let devices = Rc::clone(&devices);
            move |global| {
                if global.type_ != ObjectType::Node {
                    return;
                }
                let Some(props) = global.props else {
                    return;
                };
                if props.get(*pw::keys::MEDIA_CLASS) != Some(AUDIO_SINK_CLASS) {
                    return;
                }
                let Some(node_name) = props.get(*pw::keys::NODE_NAME) else {
                    return;
                };
                let description = props.get(*pw::keys::NODE_DESCRIPTION).unwrap_or(node_name);
                devices.borrow_mut().push(OutputDevice {
                    node_name: node_name.to_owned(),
                    description: description.to_owned(),
                });
            }
        })
        .register();

    while !done.get() {
        main_loop.run();
    }
    let mut devices = devices.take();
    devices.sort_by(|a, b| {
        a.description
            .cmp(&b.description)
            .then_with(|| a.node_name.cmp(&b.node_name))
    });
    Ok(devices)
}
