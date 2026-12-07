#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

const SERVICE: &str = "com.legos.studio";

fn entry() -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new(SERVICE, "paired-node")
}

#[tauri::command]
async fn load_pairing() -> Result<Option<String>, String> {
    match entry().and_then(|entry| entry.get_password()) {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
async fn save_pairing(value: String) -> Result<(), String> {
    entry().and_then(|entry| entry.set_password(&value))
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn clear_pairing() -> Result<(), String> {
    match entry().and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_deep_link::init())
        .invoke_handler(tauri::generate_handler![load_pairing, save_pairing, clear_pairing])
        .run(tauri::generate_context!())
        .expect("could not start Legos Studio");
}
