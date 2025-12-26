//! C Foreign Function Interface for Zerobus SDK
//!
//! This module provides a C-compatible API for the Zerobus SDK, enabling
//! integration with C applications like rsyslog.
//!
//! # Safety
//! All functions marked `unsafe` require the caller to uphold safety invariants
//! documented in each function.
//!
//! # Threading
//! The FFI layer uses a single-threaded Tokio runtime by default.
//! All SDK operations are thread-safe and can be called from multiple threads.

use std::ffi::{CStr, CString};
use std::os::raw::c_char;
use std::ptr;
use std::sync::Mutex;
use tokio::runtime::{Runtime, Handle};

use crate::{
    ZerobusSdk, ZerobusStream, ZerobusError,
    TableProperties, StreamConfigurationOptions,
    databricks::zerobus::RecordType,
};

/// Opaque handle to ZerobusSdk instance
/// Safety: Must be created via zerobus_sdk_new() and destroyed via zerobus_sdk_destroy()
#[repr(C)]
pub struct ZerobusSdkHandle {
    _private: [u8; 0],
}

/// Opaque handle to ZerobusStream instance
/// Safety: Must be created via zerobus_stream_create() and destroyed via zerobus_stream_close()
#[repr(C)]
pub struct ZerobusStreamHandle {
    _private: [u8; 0],
}

/// Internal representation of SDK handle (not exposed to C)
struct SdkState {
    runtime: Runtime,
    sdk: ZerobusSdk,
    config: ZerobusConfigInternal,
}

/// Internal representation of stream handle (not exposed to C)
struct StreamState {
    runtime_handle: Handle,
    stream: Mutex<ZerobusStream>,
    table_properties: TableProperties,
}

/// Configuration for creating a Zerobus SDK instance
/// All string fields must be valid null-terminated UTF-8
#[repr(C)]
pub struct ZerobusConfig {
    /// Zerobus service endpoint (e.g., "https://shard.zerobus.region.cloud.databricks.com")
    pub zerobus_endpoint: *const c_char,

    /// Unity Catalog endpoint (e.g., "https://workspace.cloud.databricks.com")
    pub unity_catalog_endpoint: *const c_char,

    /// OAuth client ID
    pub client_id: *const c_char,

    /// OAuth client secret
    pub client_secret: *const c_char,

    /// Target table name (e.g., "catalog.schema.table")
    pub table_name: *const c_char,

    /// Maximum number of unacknowledged records in flight (default: 10000)
    pub max_inflight_records: u64,

    /// Enable automatic recovery on transient failures (default: true)
    pub recovery_enabled: bool,

    /// Recovery timeout in milliseconds (default: 15000)
    pub recovery_timeout_ms: u64,

    /// Backoff between recovery attempts in milliseconds (default: 2000)
    pub recovery_backoff_ms: u64,

    /// Maximum number of recovery retries (default: 4)
    pub recovery_retries: u32,

    /// Flush timeout in milliseconds (default: 300000)
    pub flush_timeout_ms: u64,

    /// Use single-threaded runtime (default: true)
    pub single_threaded: bool,
}

/// Internal configuration with owned strings
struct ZerobusConfigInternal {
    client_id: String,
    client_secret: String,
    table_name: String,
    stream_options: StreamConfigurationOptions,
}

/// Error codes returned by FFI functions
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZerobusStatus {
    /// Operation completed successfully
    Success = 0,

    /// Invalid argument (null pointer, invalid string, etc.)
    ErrorInvalidArgument = 1,

    /// Connection error (network failure, timeout, etc.)
    ErrorConnection = 2,

    /// Authentication failure (invalid credentials, expired token, etc.)
    ErrorAuthentication = 3,

    /// Permission denied (insufficient privileges)
    ErrorPermissionDenied = 4,

    /// Invalid table name or table does not exist
    ErrorInvalidTable = 5,

    /// Stream is closed or in invalid state
    ErrorStreamClosed = 6,

    /// Retryable error (transient failure, SDK will auto-recover)
    ErrorRetryable = 7,

    /// Flush timeout exceeded
    ErrorFlushTimeout = 8,

    /// Runtime error (failed to create Tokio runtime)
    ErrorRuntime = 9,

    /// Unknown error
    ErrorUnknown = 99,
}

/// Thread-local storage for last error message
thread_local! {
    static LAST_ERROR: std::cell::RefCell<Option<CString>> = std::cell::RefCell::new(None);
}

/// Get the last error message for the current thread
/// Returns NULL if no error or if message is not available
/// The returned pointer is valid until the next error or thread termination
#[no_mangle]
pub extern "C" fn zerobus_last_error_message() -> *const c_char {
    LAST_ERROR.with(|e| {
        e.borrow()
            .as_ref()
            .map(|s| s.as_ptr())
            .unwrap_or(ptr::null())
    })
}

/// Clear the last error message for the current thread
#[no_mangle]
pub extern "C" fn zerobus_clear_error() {
    LAST_ERROR.with(|e| *e.borrow_mut() = None);
}

/// Internal helper to set error message
fn set_error(msg: String) {
    if let Ok(cstring) = CString::new(msg) {
        LAST_ERROR.with(|e| *e.borrow_mut() = Some(cstring));
    }
}

/// Map ZerobusError to status code
fn map_error(err: &ZerobusError) -> ZerobusStatus {
    // Set error message
    set_error(err.to_string());

    // Map to status code based on error type
    // Since we don't have access to the internal error variants,
    // we use the is_retryable() method and string matching as fallback
    let err_string = err.to_string();

    if err_string.contains("invalid") || err_string.contains("Invalid") {
        ZerobusStatus::ErrorInvalidArgument
    } else if err_string.contains("table") || err_string.contains("Table") {
        ZerobusStatus::ErrorInvalidTable
    } else if err_string.contains("auth") || err_string.contains("Auth") || err_string.contains("token") {
        ZerobusStatus::ErrorAuthentication
    } else if err_string.contains("permission") || err_string.contains("Permission") {
        ZerobusStatus::ErrorPermissionDenied
    } else if err_string.contains("closed") || err_string.contains("Closed") {
        ZerobusStatus::ErrorStreamClosed
    } else if err_string.contains("flush") || err_string.contains("Flush") || err_string.contains("timeout") {
        ZerobusStatus::ErrorFlushTimeout
    } else if err_string.contains("connection") || err_string.contains("Connection") || err_string.contains("channel") {
        ZerobusStatus::ErrorConnection
    } else if err.is_retryable() {
        ZerobusStatus::ErrorRetryable
    } else {
        ZerobusStatus::ErrorUnknown
    }
}

/// Create a new Zerobus SDK instance
///
/// # Safety
/// - `config` must be a valid pointer to a ZerobusConfig struct
/// - All string fields in config must be valid null-terminated UTF-8 strings
/// - The returned handle must be destroyed with zerobus_sdk_destroy()
///
/// # Returns
/// - Valid handle on success
/// - NULL on failure (check zerobus_last_error_message() for details)
#[no_mangle]
pub unsafe extern "C" fn zerobus_sdk_new(
    config: *const ZerobusConfig
) -> *mut ZerobusSdkHandle {
    if config.is_null() {
        set_error("Config pointer is null".to_string());
        return ptr::null_mut();
    }

    let config = &*config;

    // Convert C strings to Rust strings with validation
    let zerobus_endpoint = match c_str_to_string(config.zerobus_endpoint, "zerobus_endpoint") {
        Ok(s) => s,
        Err(_) => return ptr::null_mut(),
    };

    let unity_catalog_endpoint = match c_str_to_string(config.unity_catalog_endpoint, "unity_catalog_endpoint") {
        Ok(s) => s,
        Err(_) => return ptr::null_mut(),
    };

    let client_id = match c_str_to_string(config.client_id, "client_id") {
        Ok(s) => s,
        Err(_) => return ptr::null_mut(),
    };

    let client_secret = match c_str_to_string(config.client_secret, "client_secret") {
        Ok(s) => s,
        Err(_) => return ptr::null_mut(),
    };

    let table_name = match c_str_to_string(config.table_name, "table_name") {
        Ok(s) => s,
        Err(_) => return ptr::null_mut(),
    };

    // Create Tokio runtime
    // Note: For FFI, we always use multi-threaded runtime to avoid deadlocks
    // when blocking on async operations that spawn background tasks
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .worker_threads(2)  // Use minimal threads for efficiency
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            set_error(format!("Failed to create runtime: {}", e));
            return ptr::null_mut();
        }
    };

    // Create SDK instance
    let sdk = match ZerobusSdk::new(zerobus_endpoint, unity_catalog_endpoint) {
        Ok(sdk) => sdk,
        Err(e) => {
            set_error(format!("Failed to create SDK: {}", e));
            return ptr::null_mut();
        }
    };

    // Build stream options for JSON ingestion
    let stream_options = StreamConfigurationOptions {
        max_inflight_records: config.max_inflight_records as usize,
        recovery: config.recovery_enabled,
        recovery_timeout_ms: config.recovery_timeout_ms,
        recovery_backoff_ms: config.recovery_backoff_ms,
        recovery_retries: config.recovery_retries,
        flush_timeout_ms: config.flush_timeout_ms,
        record_type: RecordType::Json,  // Use JSON format for FFI
        ..Default::default()
    };

    let config_internal = ZerobusConfigInternal {
        client_id,
        client_secret,
        table_name,
        stream_options,
    };

    let state = Box::new(SdkState {
        runtime,
        sdk,
        config: config_internal,
    });

    Box::into_raw(state) as *mut ZerobusSdkHandle
}

/// Create a new stream for ingesting data
///
/// # Safety
/// - `sdk` must be a valid handle returned by zerobus_sdk_new()
/// - The returned stream handle must be destroyed with zerobus_stream_close()
///
/// # Returns
/// - Valid stream handle on success
/// - NULL on failure (check zerobus_last_error_message() for details)
#[no_mangle]
pub unsafe extern "C" fn zerobus_stream_create(
    sdk: *mut ZerobusSdkHandle
) -> *mut ZerobusStreamHandle {
    if sdk.is_null() {
        set_error("SDK handle is null".to_string());
        return ptr::null_mut();
    }

    let sdk_state = &mut *(sdk as *mut SdkState);

    // Create descriptor for JSON ingestion (None for JSON, no protobuf schema)
    let descriptor_proto = None;

    let table_properties = TableProperties {
        table_name: sdk_state.config.table_name.clone(),
        descriptor_proto,
    };

    // Create stream using the runtime
    let stream = match sdk_state.runtime.block_on(async {
        sdk_state.sdk.create_stream(
            table_properties.clone(),
            sdk_state.config.client_id.clone(),
            sdk_state.config.client_secret.clone(),
            Some(sdk_state.config.stream_options.clone()),
        ).await
    }) {
        Ok(stream) => stream,
        Err(e) => {
            set_error(format!("Failed to create stream: {}", e));
            return ptr::null_mut();
        }
    };

    let stream_state = Box::new(StreamState {
        runtime_handle: sdk_state.runtime.handle().clone(),
        stream: Mutex::new(stream),
        table_properties,
    });

    Box::into_raw(stream_state) as *mut ZerobusStreamHandle
}

/// Ingest a JSON-formatted record into the stream
///
/// # Safety
/// - `stream` must be a valid handle returned by zerobus_stream_create()
/// - `json_data` must be a valid pointer to a buffer of at least `len` bytes
/// - The JSON data should match the target table schema
///
/// # Arguments
/// - `stream`: Stream handle
/// - `json_data`: Pointer to JSON string (not necessarily null-terminated)
/// - `len`: Length of JSON data in bytes
///
/// # Returns
/// - ZerobusStatus::Success on successful queuing
/// - Error status on failure
#[no_mangle]
pub unsafe extern "C" fn zerobus_ingest_json(
    stream: *mut ZerobusStreamHandle,
    json_data: *const c_char,
    len: usize,
) -> ZerobusStatus {
    if stream.is_null() {
        set_error("Stream handle is null".to_string());
        return ZerobusStatus::ErrorInvalidArgument;
    }

    if json_data.is_null() {
        set_error("JSON data pointer is null".to_string());
        return ZerobusStatus::ErrorInvalidArgument;
    }

    if len == 0 {
        set_error("JSON data length is zero".to_string());
        return ZerobusStatus::ErrorInvalidArgument;
    }

    let stream_state = &*(stream as *mut StreamState);

    // Copy JSON data to owned buffer
    let json_bytes = std::slice::from_raw_parts(json_data as *const u8, len).to_vec();

    // Convert to UTF-8 string for JSON ingestion
    let json_string = match String::from_utf8(json_bytes) {
        Ok(s) => s,
        Err(e) => {
            set_error(format!("JSON data is not valid UTF-8: {}", e));
            return ZerobusStatus::ErrorInvalidArgument;
        }
    };

    // Validate JSON (basic check)
    if let Err(e) = serde_json::from_str::<serde_json::Value>(&json_string) {
        set_error(format!("Invalid JSON: {}", e));
        return ZerobusStatus::ErrorInvalidArgument;
    }

    // Ingest record as JSON string
    let stream_guard = match stream_state.stream.lock() {
        Ok(guard) => guard,
        Err(e) => {
            set_error(format!("Failed to lock stream: {}", e));
            return ZerobusStatus::ErrorUnknown;
        }
    };

    let result = stream_state.runtime_handle.block_on(async {
        stream_guard.ingest_record(json_string).await
    });

    match result {
        Ok(_ack_future) => {
            // For now, we don't track individual ack futures in the FFI layer
            // They will be resolved during flush
            ZerobusStatus::Success
        }
        Err(e) => map_error(&e),
    }
}

/// Flush all pending records and wait for acknowledgments
///
/// # Safety
/// - `stream` must be a valid handle returned by zerobus_stream_create()
///
/// # Returns
/// - ZerobusStatus::Success when all pending records are acknowledged
/// - Error status on failure
#[no_mangle]
pub unsafe extern "C" fn zerobus_flush(
    stream: *mut ZerobusStreamHandle
) -> ZerobusStatus {
    if stream.is_null() {
        set_error("Stream handle is null".to_string());
        return ZerobusStatus::ErrorInvalidArgument;
    }

    let stream_state = &*(stream as *mut StreamState);

    let stream_guard = match stream_state.stream.lock() {
        Ok(guard) => guard,
        Err(e) => {
            set_error(format!("Failed to lock stream: {}", e));
            return ZerobusStatus::ErrorUnknown;
        }
    };

    let result = stream_state.runtime_handle.block_on(async {
        stream_guard.flush().await
    });

    match result {
        Ok(_) => ZerobusStatus::Success,
        Err(e) => map_error(&e),
    }
}

/// Close the stream and flush all pending records
///
/// # Safety
/// - `stream` must be a valid handle returned by zerobus_stream_create()
/// - After this call, the handle is invalid and must not be used
///
/// # Returns
/// - ZerobusStatus::Success when stream is closed successfully
/// - Error status on failure (stream is still destroyed)
#[no_mangle]
pub unsafe extern "C" fn zerobus_stream_close(
    stream: *mut ZerobusStreamHandle
) -> ZerobusStatus {
    if stream.is_null() {
        set_error("Stream handle is null".to_string());
        return ZerobusStatus::ErrorInvalidArgument;
    }

    let stream_state = Box::from_raw(stream as *mut StreamState);

    let mut stream_guard = match stream_state.stream.lock() {
        Ok(guard) => guard,
        Err(e) => {
            set_error(format!("Failed to lock stream: {}", e));
            return ZerobusStatus::ErrorUnknown;
        }
    };

    let result = stream_state.runtime_handle.block_on(async {
        stream_guard.close().await
    });

    // Drop the stream state
    drop(stream_guard);
    drop(stream_state);

    match result {
        Ok(_) => ZerobusStatus::Success,
        Err(e) => map_error(&e),
    }
}

/// Destroy the SDK instance and free all resources
///
/// # Safety
/// - `sdk` must be a valid handle returned by zerobus_sdk_new()
/// - All streams created from this SDK must be closed before destroying the SDK
/// - After this call, the handle is invalid and must not be used
#[no_mangle]
pub unsafe extern "C" fn zerobus_sdk_destroy(sdk: *mut ZerobusSdkHandle) {
    if sdk.is_null() {
        return;
    }

    let sdk_state = Box::from_raw(sdk as *mut SdkState);

    // Runtime will be shut down when dropped
    drop(sdk_state);
}

/// Get the version of the Zerobus SDK
/// Returns a static string with version information
#[no_mangle]
pub extern "C" fn zerobus_version() -> *const c_char {
    static VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");
    VERSION.as_ptr() as *const c_char
}

/// Check if an error status code represents a retryable error
#[no_mangle]
pub extern "C" fn zerobus_is_retryable(status: ZerobusStatus) -> bool {
    matches!(status, ZerobusStatus::ErrorRetryable | ZerobusStatus::ErrorConnection)
}

/// Helper function to convert C string to Rust String with validation
unsafe fn c_str_to_string(ptr: *const c_char, field_name: &str) -> Result<String, ()> {
    if ptr.is_null() {
        set_error(format!("{} is null", field_name));
        return Err(());
    }

    match CStr::from_ptr(ptr).to_str() {
        Ok(s) => Ok(s.to_string()),
        Err(e) => {
            set_error(format!("{} is not valid UTF-8: {}", field_name, e));
            Err(())
        }
    }
}
