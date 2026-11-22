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

/// Needle: the answers Android gave, for the life of the process. Every output stream that
/// opens lists its formats (about 50 calls), at each song change too; asked once, later opens
/// make no Java call at all (Android's own call into its sound server, with no sound device
/// or while the old stream closes, is where an emulator crashed).
type Known = std::collections::HashMap<(&'static str, i32, i32, i32), i32>;
static KNOWN: std::sync::Mutex<Option<Known>> = std::sync::Mutex::new(None);

fn get_min_buffer_size(
    class: &'static str,
    sample_rate: i32,
    channel_mask: i32,
    format: i32,
) -> i32 {
    // Needle: Android returns negative values for parameters it does not take. Any failure
    // here (no context, a Java exception, a class not found) is "not known" too (-1), never a
    // panic; only answers that give a size are kept.
    let key = (class, sample_rate, channel_mask, format);
    if let Some(known) = KNOWN
        .lock()
        .ok()
        .and_then(|known| known.as_ref().and_then(|k| k.get(&key).copied()))
    {
        return known;
    }
    let asked = with_attached(|env| {
        let class = env.find_class(class)?;
        env.call_static_method(
            class,
            "getMinBufferSize",
            "(III)I",
            &[sample_rate.into(), channel_mask.into(), format.into()],
        )?
        .i()
    });
    match asked {
        Ok(size) => {
            if size > 0 {
                if let Ok(mut known) = KNOWN.lock() {
                    known.get_or_insert_with(Default::default).insert(key, size);
                }
            }
            size
        }
        Err(_) => -1,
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
