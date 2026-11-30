//! Contacts for search (Phase 8): `Contacts.java` through LauncherBridge.
//! Read-only, in memory, only with READ_CONTACTS.

pub use launcher_core::contacts::Contact;

#[cfg(target_os = "android")]
mod imp {
    use super::Contact;
    use crate::refs::{call_bridge, jstring};
    use jni::objects::JValue;

    pub fn granted() -> bool {
        call_bridge("contactsGranted", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("contactsGranted"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
        })
        .unwrap_or(false)
    }

    /// Every contact with a name. Slow: off the GPUI thread.
    pub fn list() -> Vec<Contact> {
        call_bridge("contactsList", |env, cls| {
            let v = env.call_static_method(cls, jni::jni_str!("contactsList"), jni::jni_sig!("()Ljava/lang/String;"), &[]).and_then(|v| v.l()).map_err(|e| e.to_string())?;
            Ok(jstring(env, v))
        })
        .map(|s| launcher_core::contacts::decode(&s))
        .unwrap_or_default()
    }

    pub fn open(c: &Contact) -> bool {
        call_bridge("contactsOpen", |env, cls| {
            let k = env.new_string(&c.lookup).map_err(|e| e.to_string())?;
            env.call_static_method(cls, jni::jni_str!("contactsOpen"), jni::jni_sig!("(JLjava/lang/String;)Z"), &[JValue::Long(c.id), JValue::Object(&k)])
                .and_then(|v| v.z())
                .map_err(|e| e.to_string())
        })
        .unwrap_or(false)
    }

    /// READ_CONTACTS prompt; only from the user's toggle.
    pub fn request() -> bool {
        call_bridge("contactsRequest", |env, cls| {
            env.call_static_method(cls, jni::jni_str!("contactsRequest"), jni::jni_sig!("()Z"), &[]).and_then(|v| v.z()).map_err(|e| e.to_string())
        })
        .unwrap_or(false)
    }
}

/// Desktop: `TANG_DEMO_CONTACTS=1` gives a few made-up people to search.
#[cfg(not(target_os = "android"))]
mod imp {
    use super::Contact;

    fn demo() -> bool {
        std::env::var("TANG_DEMO_CONTACTS").is_ok_and(|v| v == "1")
    }
    pub fn granted() -> bool {
        demo()
    }
    pub fn list() -> Vec<Contact> {
        if !demo() {
            return vec![];
        }
        launcher_core::contacts::decode("1\tdemo1\tAda Lovelace\n2\tdemo2\tGrace Hopper\n3\tdemo3\tKatherine Johnson\n")
    }
    pub fn open(c: &Contact) -> bool {
        crate::host::record(format!("open contact {}", c.name));
        true
    }
    pub fn request() -> bool {
        crate::host::record("request contacts permission".to_string());
        false
    }
}

pub use imp::*;
