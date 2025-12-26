/**
 * Test program for Zerobus SDK C FFI
 *
 * This program validates the C API by creating an SDK instance,
 * attempting to create a stream, and handling errors properly.
 *
 * Note: This test will fail with authentication errors unless you
 * provide valid credentials and endpoints.
 *
 * Compile with:
 *   gcc -o test_ffi test_ffi.c -L../target/release -ldatabricks_zerobus_ingest_sdk -lpthread -ldl -lm
 */

#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "zerobus_bridge.h"

void print_error(const char *context) {
    const char *err = zerobus_last_error_message();
    if (err) {
        fprintf(stderr, "%s: %s\n", context, err);
    } else {
        fprintf(stderr, "%s: unknown error\n", context);
    }
}

int main(int argc, char **argv) {
    printf("Zerobus SDK FFI Test\n");
    printf("====================\n\n");

    // Display version
    const char *version = zerobus_version();
    printf("SDK Version: %s\n\n", version);

    // Test 1: Create SDK with invalid config (null pointers)
    printf("Test 1: NULL config pointer\n");
    ZerobusSdkHandle *sdk = zerobus_sdk_new(NULL);
    if (sdk == NULL) {
        printf("  ✓ Correctly rejected NULL config\n");
        print_error("  Expected error");
    } else {
        printf("  ✗ Should have rejected NULL config\n");
        zerobus_sdk_destroy(sdk);
        return 1;
    }

    // Test 2: Create SDK with mock configuration
    // NOTE: These are placeholder values - they will fail authentication
    // For real testing, provide actual credentials via environment variables
    printf("\nTest 2: Create SDK with mock configuration\n");

    const char *zerobus_endpoint = getenv("ZEROBUS_ENDPOINT");
    const char *uc_endpoint = getenv("UC_ENDPOINT");
    const char *client_id = getenv("CLIENT_ID");
    const char *client_secret = getenv("CLIENT_SECRET");
    const char *table_name = getenv("TABLE_NAME");

    if (!zerobus_endpoint || !uc_endpoint || !client_id || !client_secret || !table_name) {
        printf("  ⚠ Skipping real connection test (credentials not provided)\n");
        printf("  To test with real credentials, set environment variables:\n");
        printf("    ZEROBUS_ENDPOINT, UC_ENDPOINT, CLIENT_ID, CLIENT_SECRET, TABLE_NAME\n");

        // Use dummy values to test SDK creation (will fail on stream creation)
        zerobus_endpoint = "https://test.zerobus.us-east-1.cloud.databricks.com";
        uc_endpoint = "https://test.cloud.databricks.com";
        client_id = "test-client-id";
        client_secret = "test-client-secret";
        table_name = "catalog.schema.test_table";
    }

    ZerobusConfig config = {
        .zerobus_endpoint = zerobus_endpoint,
        .unity_catalog_endpoint = uc_endpoint,
        .client_id = client_id,
        .client_secret = client_secret,
        .table_name = table_name,
        .max_inflight_records = 1000,
        .recovery_enabled = true,
        .recovery_timeout_ms = 5000,
        .recovery_backoff_ms = 1000,
        .recovery_retries = 2,
        .flush_timeout_ms = 30000,
        .single_threaded = true,
    };

    sdk = zerobus_sdk_new(&config);
    if (sdk == NULL) {
        printf("  ✗ Failed to create SDK\n");
        print_error("  Error");
        return 1;
    }
    printf("  ✓ SDK created successfully\n");

    // Test 3: Create stream
    printf("\nTest 3: Create stream\n");
    ZerobusStreamHandle *stream = zerobus_stream_create(sdk);
    if (stream == NULL) {
        printf("  ⚠ Failed to create stream (expected with mock credentials)\n");
        print_error("  Expected error");
    } else {
        printf("  ✓ Stream created successfully\n");

        // Test 4: Ingest a JSON record
        printf("\nTest 4: Ingest JSON record\n");
        const char *json_data = "{\"facility\":1,\"severity\":6,\"timestamp\":\"2025-01-16T12:00:00Z\",\"hostname\":\"test\",\"message\":\"test message\"}";
        ZerobusStatus status = zerobus_ingest_json(stream, json_data, strlen(json_data));

        if (status == Success) {
            printf("  ✓ Record ingested successfully\n");

            // Test 5: Flush
            printf("\nTest 5: Flush stream\n");
            status = zerobus_flush(stream);
            if (status == Success) {
                printf("  ✓ Flush succeeded\n");
            } else {
                printf("  ✗ Flush failed with status: %d\n", status);
                print_error("  Error");
                printf("  Is retryable: %s\n", zerobus_is_retryable(status) ? "yes" : "no");
            }
        } else {
            printf("  ✗ Failed to ingest record, status: %d\n", status);
            print_error("  Error");
            printf("  Is retryable: %s\n", zerobus_is_retryable(status) ? "yes" : "no");
        }

        // Test 6: Close stream
        printf("\nTest 6: Close stream\n");
        status = zerobus_stream_close(stream);
        if (status == Success) {
            printf("  ✓ Stream closed successfully\n");
        } else {
            printf("  ⚠ Stream close reported status: %d\n", status);
            print_error("  Error");
        }
    }

    // Test 7: Destroy SDK
    printf("\nTest 7: Destroy SDK\n");
    zerobus_sdk_destroy(sdk);
    printf("  ✓ SDK destroyed\n");

    // Test 8: Test error handling with invalid JSON
    printf("\nTest 8: Invalid JSON handling\n");
    sdk = zerobus_sdk_new(&config);
    if (sdk != NULL) {
        stream = zerobus_stream_create(sdk);
        if (stream != NULL) {
            const char *invalid_json = "{this is not valid json}";
            ZerobusStatus status = zerobus_ingest_json(stream, invalid_json, strlen(invalid_json));

            if (status != Success) {
                printf("  ✓ Correctly rejected invalid JSON\n");
                print_error("  Expected error");
            } else {
                printf("  ✗ Should have rejected invalid JSON\n");
            }

            zerobus_stream_close(stream);
        }
        zerobus_sdk_destroy(sdk);
    }

    printf("\n====================\n");
    printf("FFI Test Complete\n");
    printf("\nNote: Some tests may show warnings/errors with mock credentials.\n");
    printf("For full validation, provide real credentials via environment variables.\n");

    return 0;
}
