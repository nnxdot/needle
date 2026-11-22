# cpal 0.16.0, patched for Needle

Android (AAudio) output and input also take 32-bit whole-number samples (`SampleFormat::I32`,
`AAUDIO_FORMAT_PCM_I32`, Android's `ENCODING_PCM_32BIT`), not only 16-bit and 32-bit float.
A bit-perfect USB DAC's mixer (Android 14) can ask for that format only, as the FiiO BTR17
does. The changes are marked "Needle" in src/host/aaudio.

Android (AAudio): no answer from Android can crash or panic the process (for upstream; the
changes are marked "Needle"):

- `android_media.rs`: `getMinBufferSize` no longer unwraps; a missing context or Java VM, a Java
  exception or a class not found is "not known" (-1); a pending Java exception is cleared after each
  call; answers that give a size are kept for the process, so the format listing that every output
  stream's open makes (about 50 Java calls, at each song change) asks Android once.
- `mod.rs`: when no size is known for any format (no sound device now), the default device still
  lists 48 and 44.1 kHz stereo in 16-bit and float with the size left to AAudio, so opening a stream
  is tried (and fails as an error) instead of there being no format at all.
- `java_interface/utils.rs`: `get_context` does not panic when no context was set; `with_attached`
  refuses a null Java VM or context and clears a pending Java exception.
- Not changed, worth a look upstream: `call_method_no_args_ret_int_array` reads into a vector of
  length 0, so a device's sample rates, channel counts and encodings always come back empty.
