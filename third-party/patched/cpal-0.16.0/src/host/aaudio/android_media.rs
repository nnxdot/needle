use std::sync::Arc;

extern crate jni;

use self::jni::Executor;
use self::jni::{errors::Result as JResult, JNIEnv, JavaVM};

// constants from android.media.AudioFormat
pub const ENCODING_PCM_16BIT: i32 = 2;
pub const ENCODING_PCM_FLOAT: i32 = 4;
// Needle: 32-bit whole numbers (Android 12), which a bit-perfect USB DAC's mixer can ask for.
pub const ENCODING_PCM_32BIT: i32 = 22;
pub const CHANNEL_OUT_MONO: i32 = 4;
pub const CHANNEL_OUT_STEREO: i32 = 12;

fn with_attached<F, R>(closure: F) -> JResult<R>
where
    F: FnOnce(&mut JNIEnv) -> JResult<R>,
{
    // Needle: no context yet (a program with no app around it), or no Java VM, is an error,
    // never a panic.
    let android_context = std::panic::catch_unwind(ndk_context::android_context)
        .map_err(|_| self::jni::errors::Error::NullPtr("the Android context"))?;
    if android_context.vm().is_null() {
        return Err(self::jni::errors::Error::NullPtr("the Java VM"));
    }
    let vm = Arc::new(unsafe { JavaVM::from_raw(android_context.vm().cast())? });
    Executor::new(vm).with_attached(|env| {
        let result = closure(env);
        // Needle: a Java exception is never left pending on this thread (the next JNI call
        // on it would run with one pending: undefined, an abort with CheckJNI).
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
        result
    })
}

/// Needle: the answers Android gave, for the life of the process (a combination it does not
/// take stays so: its negative answer is kept too). Every output stream that opens lists its
/// formats (about 50 calls), at each song change too; asked once, later opens make no Java call.
type Key = (&'static str, i32, i32, i32);
static KNOWN: std::sync::Mutex<Option<std::collections::HashMap<Key, i32>>> =
    std::sync::Mutex::new(None);

/// Needle: the one thread that makes these Java calls. A thread that has just closed an AAudio
/// stream crashed in ART's `FindClass` (a null in the thread's JNI state, about 1 ms after
/// `AAudioStream_close` returned on it, one reopen in two on an emulator): the player's thread
/// closes and opens streams, so it never makes them itself. This thread stays attached to the
/// Java VM for the life of the process and only ever answers these questions.
type Ask = (Key, std::sync::mpsc::Sender<Option<i32>>);
static HELPER: std::sync::Mutex<Option<std::sync::mpsc::Sender<Ask>>> = std::sync::Mutex::new(None);

fn ask_java(key: Key) -> Option<i32> {
    let (class, sample_rate, channel_mask, format) = key;
    with_attached(|env| {
        let class = env.find_class(class)?;
        env.call_static_method(
            class,
            "getMinBufferSize",
            "(III)I",
            &[sample_rate.into(), channel_mask.into(), format.into()],
        )?
        .i()
    })
    .ok()
}

/// Needle: join the Java VM under this thread's name (the `jni` crate joins with no name, so
/// Android would call it "Thread-N"); the later calls find it joined.
fn join_java_named() {
    let Ok(context) = std::panic::catch_unwind(ndk_context::android_context) else {
        return;
    };
    let vm = context.vm() as *mut self::jni::sys::JavaVM;
    if vm.is_null() {
        return;
    }
    let mut env: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut args = self::jni::sys::JavaVMAttachArgs {
        version: self::jni::sys::JNI_VERSION_1_6,
        name: c"needle-android-media".as_ptr() as *mut std::ffi::c_char,
        group: std::ptr::null_mut(),
    };
    // SAFETY: a live Java VM (the app's), and arguments that live for the call.
    unsafe {
        if let Some(attach) = (**vm).AttachCurrentThreadAsDaemon {
            attach(vm, &mut env, &mut args as *mut _ as *mut std::ffi::c_void);
        }
    }
}

fn ask_on_helper(key: Key) -> Option<i32> {
    let (reply, answer) = std::sync::mpsc::channel();
    let sent = {
        let mut helper = HELPER.lock().unwrap_or_else(|e| e.into_inner());
        if helper.is_none() {
            let (tx, rx) = std::sync::mpsc::channel::<Ask>();
            let started = std::thread::Builder::new()
                .name("needle-android-media".into())
                .spawn(move || {
                    join_java_named();
                    for (key, reply) in rx {
                        let _ = reply.send(ask_java(key));
                    }
                });
            if started.is_ok() {
                *helper = Some(tx);
            }
        }
        helper
            .as_ref()
            .is_some_and(|tx| tx.send((key, reply)).is_ok())
    };
    if !sent {
        *HELPER.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return None;
    }
    answer
        .recv_timeout(std::time::Duration::from_secs(5))
        .ok()
        .flatten()
}

fn get_min_buffer_size(
    class: &'static str,
    sample_rate: i32,
    channel_mask: i32,
    format: i32,
) -> i32 {
    // Needle: Android returns negative values for parameters it does not take. Any failure
    // here (no context, a Java exception, a class not found, no answer) is "not known" (-1),
    // never a panic, and is asked again next time; every answer Android gave is kept.
    let key = (class, sample_rate, channel_mask, format);
    if let Some(known) = KNOWN
        .lock()
        .ok()
        .and_then(|known| known.as_ref().and_then(|k| k.get(&key).copied()))
    {
        return known;
    }
    match ask_on_helper(key) {
        Some(size) => {
            if let Ok(mut known) = KNOWN.lock() {
                known.get_or_insert_with(Default::default).insert(key, size);
            }
            size
        }
        None => -1,
    }
}

pub fn get_audio_track_min_buffer_size(sample_rate: i32, channel_mask: i32, format: i32) -> i32 {
    get_min_buffer_size(
        "android/media/AudioTrack",
        sample_rate,
        channel_mask,
        format,
    )
}

pub fn get_audio_record_min_buffer_size(sample_rate: i32, channel_mask: i32, format: i32) -> i32 {
    get_min_buffer_size(
        "android/media/AudioRecord",
        sample_rate,
        channel_mask,
        format,
    )
}
