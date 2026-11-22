//! Hands the app's Java context to Rust at start, for the audio output: cpal asks Android for
//! its devices through it. The app calls `NativeBridge.initAndroid(context)` once, after
//! `System.loadLibrary("needle_mobile")`.
use jni::{JNIEnv, objects::JObject, sys::jobject};

/// Once a process: the context is kept for good (a second call would be a panic in the core's
/// sound library's context, which may be set once).
static ONCE: std::sync::Once = std::sync::Once::new();

#[unsafe(no_mangle)]
pub extern "system" fn Java_fyi_nnx_needle_NativeBridge_initAndroid(
    mut env: JNIEnv,
    _this: JObject,
    context: JObject,
) {
    // A panic must never leave a JNI call (it would end the app).
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ONCE.call_once(|| init(&mut env, context));
    }));
    // Nothing is left pending for the app's Java code.
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
}

fn init(env: &mut JNIEnv, context: JObject) {
    let Ok(vm) = env.get_java_vm() else {
        return;
    };
    // The application context lives as long as the app, so its global reference is kept.
    let context = env
        .call_method(
            &context,
            "getApplicationContext",
            "()Landroid/content/Context;",
            &[],
        )
        .and_then(|value| value.l())
        .ok()
        .filter(|c| !c.is_null())
        .unwrap_or(context);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    if context.is_null() {
        return;
    }
    let Ok(global) = env.new_global_ref(context) else {
        return;
    };
    let raw: jobject = global.as_obj().as_raw();
    std::mem::forget(global);
    // SAFETY: a live JavaVM and a global reference that is never released.
    unsafe { ndk_context::initialize_android_context(vm.get_java_vm_pointer().cast(), raw.cast()) };
}
