#ifndef ZEROBUS_BRIDGE_H
#define ZEROBUS_BRIDGE_H

#pragma once

#include <stdarg.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>

/**
 * Error codes returned by FFI functions
 */
typedef enum ZerobusStatus {
  /**
   * Operation completed successfully
   */
  Success = 0,
  /**
   * Invalid argument (null pointer, invalid string, etc.)
   */
  ErrorInvalidArgument = 1,
  /**
   * Connection error (network failure, timeout, etc.)
   */
  ErrorConnection = 2,
  /**
   * Authentication failure (invalid credentials, expired token, etc.)
   */
  ErrorAuthentication = 3,
  /**
   * Permission denied (insufficient privileges)
   */
  ErrorPermissionDenied = 4,
  /**
   * Invalid table name or table does not exist
   */
  ErrorInvalidTable = 5,
  /**
   * Stream is closed or in invalid state
   */
  ErrorStreamClosed = 6,
  /**
   * Retryable error (transient failure, SDK will auto-recover)
   */
  ErrorRetryable = 7,
  /**
   * Flush timeout exceeded
   */
  ErrorFlushTimeout = 8,
  /**
   * Runtime error (failed to create Tokio runtime)
   */
  ErrorRuntime = 9,
  /**
   * Unknown error
   */
  ErrorUnknown = 99,
} ZerobusStatus;

/**
 * Opaque handle to ZerobusSdk instance
 * Safety: Must be created via zerobus_sdk_new() and destroyed via zerobus_sdk_destroy()
 */
typedef struct ZerobusSdkHandle {
  uint8_t _private[0];
} ZerobusSdkHandle;

/**
 * Configuration for creating a Zerobus SDK instance
 * All string fields must be valid null-terminated UTF-8
 */
typedef struct ZerobusConfig {
  /**
   * Zerobus service endpoint (e.g., "https://shard.zerobus.region.cloud.databricks.com")
   */
  const char *zerobus_endpoint;
  /**
   * Unity Catalog endpoint (e.g., "https://workspace.cloud.databricks.com")
   */
  const char *unity_catalog_endpoint;
  /**
   * OAuth client ID
   */
  const char *client_id;
  /**
   * OAuth client secret
   */
  const char *client_secret;
  /**
   * Target table name (e.g., "catalog.schema.table")
   */
  const char *table_name;
  /**
   * Maximum number of unacknowledged records in flight (default: 10000)
   */
  uint64_t max_inflight_records;
  /**
   * Enable automatic recovery on transient failures (default: true)
   */
  bool recovery_enabled;
  /**
   * Recovery timeout in milliseconds (default: 15000)
   */
  uint64_t recovery_timeout_ms;
  /**
   * Backoff between recovery attempts in milliseconds (default: 2000)
   */
  uint64_t recovery_backoff_ms;
  /**
   * Maximum number of recovery retries (default: 4)
   */
  uint32_t recovery_retries;
  /**
   * Flush timeout in milliseconds (default: 300000)
   */
  uint64_t flush_timeout_ms;
  /**
   * Use single-threaded runtime (default: true)
   */
  bool single_threaded;
} ZerobusConfig;

/**
 * Opaque handle to ZerobusStream instance
 * Safety: Must be created via zerobus_stream_create() and destroyed via zerobus_stream_close()
 */
typedef struct ZerobusStreamHandle {
  uint8_t _private[0];
} ZerobusStreamHandle;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

/**
 * Get the last error message for the current thread
 * Returns NULL if no error or if message is not available
 * The returned pointer is valid until the next error or thread termination
 */
const char *zerobus_last_error_message(void);

/**
 * Clear the last error message for the current thread
 */
void zerobus_clear_error(void);

/**
 * Create a new Zerobus SDK instance
 *
 * # Safety
 * - `config` must be a valid pointer to a ZerobusConfig struct
 * - All string fields in config must be valid null-terminated UTF-8 strings
 * - The returned handle must be destroyed with zerobus_sdk_destroy()
 *
 * # Returns
 * - Valid handle on success
 * - NULL on failure (check zerobus_last_error_message() for details)
 */
struct ZerobusSdkHandle *zerobus_sdk_new(const struct ZerobusConfig *config);

/**
 * Create a new stream for ingesting data
 *
 * # Safety
 * - `sdk` must be a valid handle returned by zerobus_sdk_new()
 * - The returned stream handle must be destroyed with zerobus_stream_close()
 *
 * # Returns
 * - Valid stream handle on success
 * - NULL on failure (check zerobus_last_error_message() for details)
 */
struct ZerobusStreamHandle *zerobus_stream_create(struct ZerobusSdkHandle *sdk);

/**
 * Ingest a JSON-formatted record into the stream
 *
 * # Safety
 * - `stream` must be a valid handle returned by zerobus_stream_create()
 * - `json_data` must be a valid pointer to a buffer of at least `len` bytes
 * - The JSON data should match the target table schema
 *
 * # Arguments
 * - `stream`: Stream handle
 * - `json_data`: Pointer to JSON string (not necessarily null-terminated)
 * - `len`: Length of JSON data in bytes
 *
 * # Returns
 * - ZerobusStatus::Success on successful queuing
 * - Error status on failure
 */
enum ZerobusStatus zerobus_ingest_json(struct ZerobusStreamHandle *stream,
                                       const char *json_data,
                                       uintptr_t len);

/**
 * Flush all pending records and wait for acknowledgments
 *
 * # Safety
 * - `stream` must be a valid handle returned by zerobus_stream_create()
 *
 * # Returns
 * - ZerobusStatus::Success when all pending records are acknowledged
 * - Error status on failure
 */
enum ZerobusStatus zerobus_flush(struct ZerobusStreamHandle *stream);

/**
 * Close the stream and flush all pending records
 *
 * # Safety
 * - `stream` must be a valid handle returned by zerobus_stream_create()
 * - After this call, the handle is invalid and must not be used
 *
 * # Returns
 * - ZerobusStatus::Success when stream is closed successfully
 * - Error status on failure (stream is still destroyed)
 */
enum ZerobusStatus zerobus_stream_close(struct ZerobusStreamHandle *stream);

/**
 * Destroy the SDK instance and free all resources
 *
 * # Safety
 * - `sdk` must be a valid handle returned by zerobus_sdk_new()
 * - All streams created from this SDK must be closed before destroying the SDK
 * - After this call, the handle is invalid and must not be used
 */
void zerobus_sdk_destroy(struct ZerobusSdkHandle *sdk);

/**
 * Get the version of the Zerobus SDK
 * Returns a static string with version information
 */
const char *zerobus_version(void);

/**
 * Check if an error status code represents a retryable error
 */
bool zerobus_is_retryable(enum ZerobusStatus status);

#ifdef __cplusplus
} // extern "C"
#endif // __cplusplus

#endif /* ZEROBUS_BRIDGE_H */
