use pipewire as pw;

pub(crate) fn new_thread_loop(name: &str) -> Result<pw::thread_loop::ThreadLoopRc, pw::Error> {
    pw::init();
    // SAFETY: pw_thread_loop_new는 pw_init 뒤에만 호출할 수 있고, 바로 위에서 pw::init()을 불렀다.
    // 속성 dict는 넘기지 않으므로 수명 조건이 없다.
    unsafe { pw::thread_loop::ThreadLoopRc::new(Some(name), None) }
}
