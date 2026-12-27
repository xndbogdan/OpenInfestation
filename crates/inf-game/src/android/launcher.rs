//! JNI entry points for the Android pre-game launcher.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::ptr;

use jni_sys::{jchar, jobject, jsize, jstring, jvalue, JNIEnv};

unsafe fn java_string(env: *mut JNIEnv, value: jstring) -> String {
    if env.is_null() || value.is_null() {
        return String::new();
    }
    let table = *env;
    let functions = (*table).v1_6;
    let length = (functions.GetStringLength)(env, value);
    if length <= 0 {
        return String::new();
    }
    let chars = (functions.GetStringChars)(env, value, ptr::null_mut());
    if chars.is_null() {
        if (functions.ExceptionCheck)(env) {
            (functions.ExceptionClear)(env);
        }
        return String::new();
    }
    let units = std::slice::from_raw_parts(chars, length as usize);
    let text = String::from_utf16_lossy(units);
    (functions.ReleaseStringChars)(env, value, chars);
    text
}

unsafe fn new_string(env: *mut JNIEnv, value: &str) -> jstring {
    if env.is_null() {
        return ptr::null_mut();
    }
    let units: Vec<jchar> = value.encode_utf16().collect();
    let table = *env;
    let functions = (*table).v1_6;
    (functions.NewString)(env, units.as_ptr(), units.len() as jsize)
}

unsafe fn call_progress(env: *mut JNIEnv, activity: jobject, message: &str) {
    if env.is_null() || activity.is_null() {
        return;
    }
    let table = *env;
    let functions = (*table).v1_6;
    let class = (functions.GetObjectClass)(env, activity);
    if class.is_null() {
        (functions.ExceptionClear)(env);
        return;
    }
    let method = (functions.GetMethodID)(
        env,
        class,
        c"onNativeProgress".as_ptr(),
        c"(Ljava/lang/String;)V".as_ptr(),
    );
    if method.is_null() {
        (functions.ExceptionClear)(env);
        (functions.DeleteLocalRef)(env, class);
        return;
    }
    let message = new_string(env, message);
    if !message.is_null() {
        let args = [jvalue { l: message }];
        (functions.CallVoidMethodA)(env, activity, method, args.as_ptr());
        if (functions.ExceptionCheck)(env) {
            (functions.ExceptionClear)(env);
        }
        (functions.DeleteLocalRef)(env, message);
    }
    (functions.DeleteLocalRef)(env, class);
}

fn reply(env: *mut JNIEnv, run: impl FnOnce() -> String) -> jstring {
    let output = match catch_unwind(AssertUnwindSafe(run)) {
        Ok(output) => output,
        Err(_) => r#"{"ok":false,"error":"native launcher operation panicked"}"#.to_string(),
    };
    unsafe { new_string(env, &output) }
}

#[no_mangle]
#[allow(non_snake_case)]
pub extern "system" fn Java_org_openinfestation_port_LauncherActivity_nativeCheckFiles(
    env: *mut JNIEnv,
    _activity: jobject,
    data_root: jstring,
    settings_path: jstring,
) -> jstring {
    reply(env, || {
        let data_root = unsafe { java_string(env, data_root) };
        let settings_path = unsafe { java_string(env, settings_path) };
        crate::launcher_bridge::check_files(Path::new(&data_root), Path::new(&settings_path))
    })
}

#[no_mangle]
#[allow(non_snake_case)]
pub extern "system" fn Java_org_openinfestation_port_LauncherActivity_nativeInstallImage(
    env: *mut JNIEnv,
    activity: jobject,
    image_path: jstring,
    destination: jstring,
    settings_path: jstring,
) -> jstring {
    reply(env, || {
        let image_path = unsafe { java_string(env, image_path) };
        let destination = unsafe { java_string(env, destination) };
        let settings_path = unsafe { java_string(env, settings_path) };
        let mut progress = |line: &str| unsafe { call_progress(env, activity, line) };
        crate::launcher_bridge::install_image(
            Path::new(&image_path),
            Path::new(&destination),
            Path::new(&settings_path),
            &mut progress,
        )
    })
}

#[no_mangle]
#[allow(non_snake_case)]
pub extern "system" fn Java_org_openinfestation_port_LauncherActivity_nativeLoadOptions(
    env: *mut JNIEnv,
    _activity: jobject,
    data_root: jstring,
    settings_path: jstring,
) -> jstring {
    reply(env, || {
        let data_root = unsafe { java_string(env, data_root) };
        let settings_path = unsafe { java_string(env, settings_path) };
        crate::launcher_bridge::load_options(Path::new(&data_root), Path::new(&settings_path))
    })
}

#[no_mangle]
#[allow(non_snake_case)]
pub extern "system" fn Java_org_openinfestation_port_LauncherActivity_nativeSaveOptions(
    env: *mut JNIEnv,
    _activity: jobject,
    data_root: jstring,
    settings_path: jstring,
    options_json: jstring,
) -> jstring {
    reply(env, || {
        let data_root = unsafe { java_string(env, data_root) };
        let settings_path = unsafe { java_string(env, settings_path) };
        let options_json = unsafe { java_string(env, options_json) };
        crate::launcher_bridge::save_options(
            Path::new(&data_root),
            Path::new(&settings_path),
            &options_json,
        )
    })
}

#[no_mangle]
#[allow(non_snake_case)]
pub extern "system" fn Java_org_openinfestation_port_LauncherActivity_nativeFixSettings(
    env: *mut JNIEnv,
    _activity: jobject,
    data_root: jstring,
    settings_path: jstring,
) -> jstring {
    reply(env, || {
        let data_root = unsafe { java_string(env, data_root) };
        let settings_path = unsafe { java_string(env, settings_path) };
        crate::launcher_bridge::fix_settings(Path::new(&data_root), Path::new(&settings_path))
    })
}
