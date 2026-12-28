//! JNI-backed `spotifast::credentials::AndroidSealer` delegating to Kotlin's
//! hardware-backed `AndroidKeystoreSealer`.
//!
//! Caches a `Global<JObject>` during `nativeInitAndroid` so calls from Rust's
//! `"spotify-credentials"` background thread attach cleanly via `JavaVM`
//! without `FindClass` classloader issues.

use jni::objects::{Global, JByteArray, JObject};
use jni::{JavaVM, jni_sig, jni_str};
use spotifast::credentials::{AndroidSealer, Error as CredError};

pub struct KeystoreSealer {
    vm: JavaVM,
    target: Global<JObject<'static>>,
}

impl KeystoreSealer {
    pub fn new(vm: JavaVM, target: Global<JObject<'static>>) -> Self {
        Self { vm, target }
    }
}

impl AndroidSealer for KeystoreSealer {
    fn seal(&self, secret: &[u8], context: &[u8]) -> Result<Vec<u8>, CredError> {
        self.vm
            .attach_current_thread(|env| -> Result<Vec<u8>, jni::errors::Error> {
                let secret_arr = env.byte_array_from_slice(secret)?;
                let ctx_arr = env.byte_array_from_slice(context)?;
                let result = env
                    .call_method(
                        &self.target,
                        jni_str!("seal"),
                        jni_sig!("([B[B)[B"),
                        &[(&secret_arr).into(), (&ctx_arr).into()],
                    )?
                    .l()?;
                if result.is_null() {
                    return Err(jni::errors::Error::NullPtr("keystore seal returned null"));
                }
                let out_arr = unsafe { JByteArray::from_raw(env, result.into_raw()) };
                env.convert_byte_array(&out_arr)
            })
            .map_err(|_| CredError::Unavailable)
    }

    fn open(&self, sealed: &[u8], context: &[u8]) -> Result<Vec<u8>, CredError> {
        self.vm
            .attach_current_thread(|env| -> Result<Vec<u8>, jni::errors::Error> {
                let sealed_arr = env.byte_array_from_slice(sealed)?;
                let ctx_arr = env.byte_array_from_slice(context)?;
                let result = env
                    .call_method(
                        &self.target,
                        jni_str!("open"),
                        jni_sig!("([B[B)[B"),
                        &[(&sealed_arr).into(), (&ctx_arr).into()],
                    )?
                    .l()?;
                if result.is_null() {
                    return Err(jni::errors::Error::NullPtr("keystore open returned null"));
                }
                let out_arr = unsafe { JByteArray::from_raw(env, result.into_raw()) };
                env.convert_byte_array(&out_arr)
            })
            .map_err(|_| CredError::Unavailable)
    }
}
