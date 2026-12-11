//! JNI entry points for `com.wansaw.netapp.NetspotCore` (Android).

use jni::objects::{JObject, JString};
use jni::sys::jstring;
use jni::JNIEnv;

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(|s| s.into()).unwrap_or_default()
}

fn out(env: &mut JNIEnv, s: String) -> jstring {
    env.new_string(s).map(|j| j.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[no_mangle]
pub extern "system" fn Java_com_wansaw_netapp_NetspotCore_start<'l>(mut env: JNIEnv<'l>, _this: JObject<'l>, cfg: JString<'l>) -> jstring {
    let json = text(&mut env, &cfg);
    let status = match serde_json::from_str::<crate::engine::Config>(&json) {
        Ok(c) => crate::engine::start(c),
        Err(e) => crate::engine::Status { error: format!("bad config: {e}"), ..Default::default() },
    };
    out(&mut env, serde_json::to_string(&status).unwrap_or_default())
}

#[no_mangle]
pub extern "system" fn Java_com_wansaw_netapp_NetspotCore_stop<'l>(_env: JNIEnv<'l>, _this: JObject<'l>) {
    crate::engine::stop();
}

#[no_mangle]
pub extern "system" fn Java_com_wansaw_netapp_NetspotCore_status<'l>(mut env: JNIEnv<'l>, _this: JObject<'l>) -> jstring {
    out(&mut env, serde_json::to_string(&crate::engine::status()).unwrap_or_default())
}

#[no_mangle]
pub extern "system" fn Java_com_wansaw_netapp_NetspotCore_syncLists<'l>(
    mut env: JNIEnv<'l>,
    _this: JObject<'l>,
    cache_dir: JString<'l>,
    urls_json: JString<'l>,
) -> jstring {
    let dir = text(&mut env, &cache_dir);
    let urls: Vec<String> = serde_json::from_str(&text(&mut env, &urls_json)).unwrap_or_default();
    let report = crate::engine::sync_lists(&dir, &urls);
    out(&mut env, serde_json::to_string(&report).unwrap_or_default())
}

#[no_mangle]
pub extern "system" fn Java_com_wansaw_netapp_NetspotCore_probeInternet<'l>(_env: JNIEnv<'l>, _this: JObject<'l>, timeout_ms: jni::sys::jlong) -> jni::sys::jlong {
    crate::engine::probe_internet(timeout_ms.clamp(500, 15_000) as u64)
}
